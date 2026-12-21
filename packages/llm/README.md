# llm - Tiny LLM package for Lingua Omnibus

A small, educational language model package for Lingua Omnibus.

## Status

**A real, trainable decoder-only transformer** (GPT/Llama-style) written in
portable C, plus a legacy char-level bigram model and a BPE tokenizer
prototype. It is a genuine transformer that learns from text - not a
production LLM runtime, and it cannot load Qwen/Llama weights.

What it actually does:

- **Transformer engine** (`transformer.c`): byte-level (vocab 256)
  decoder-only transformer with learned token + positional embeddings,
  pre-LayerNorm blocks, causal multi-head self-attention, GELU feed-forward
  network, a separate output head (`lm_head`), and cross-entropy next-token
  loss.
  - **Training**: manual backpropagation through every operation, AdamW
    optimizer with warmup + cosine decay, mini-batch random windows.
  - **Generation**: temperature / top-k sampling (or greedy with
    `LLM_TEMP=0`).
  - **Persistence**: binary weight save/load (`transformer_save_weights` /
    `transformer_load_weights`).
  - **Self-test**: exhaustive finite-difference gradient check plus an
    overfit check (`transformer_self_test`).
- **BPE tokenizer** (`tokenizer.c`): byte-level BPE with 256 base tokens plus
  learned merges. Encode/decode verified round-trip (including spaces and
  unknown chars). Non-ASCII UTF-8 is handled at byte level (multi-byte chars
  become multiple tokens - less efficient for non-Latin scripts).
- **GPU backend** (`gpu.c`): OpenCL matmul with automatic CPU fallback. Note:
  OpenCL is deprecated on Apple and minimally maintained by NVIDIA; Vulkan
  Compute / WebGPU recommended for future work.
- **Threading**: optional OpenMP parallelization of the matrix kernels
  (compile with `-fopenmp`).
- **Legacy bigram model** (`engine.c`): char-level statistical generator,
  kept for the original end-to-end FFI example.

What it does NOT do:

- No real model weights (it trains from scratch; the weight format is a
  simple flat binary, not GGUF/safetensors).
- Cannot run Qwen3-0.6B or any real pretrained model.
- No GPU by default (OpenCL SDK required; otherwise CPU fallback).

## What works

- **Real transformer training**: loss falls from ~5.5 (uniform over 256
  bytes) to ~1.6 after 1500 steps on the bundled corpus, and generated text
  is recognizable English.
- **Gradient check**: all analytic gradients match finite differences on
  every parameter for several tiny configs.
- **FFI**: `extern function` declarations call C kernels (tested with the C
  backend)
- **File I/O**: reads training text from file
- **Text generation**: `transformer_generate_text("Alice ", 400)`
- **SIMD types**: `f32x4`, `i32x4`, etc. compile to real SSE/AVX instructions
- **Native vector ops**: `a + b` on `f32x4` compiles to `_mm_add_ps`
- **BPE round-trip**: encode -> decode preserves spaces and unknown chars
- **Determinism**: same seed -> identical training and sampling
- **All `.lo` files pass `loc check`**

## Layout

```
packages/llm/
  loc.toml
  README.md
  data/
    corpus.txt      # public-domain training text (Alice in Wonderland)
  src/
    tensor.lo       # SIMD vector helpers (f32x4 operations)
    model.lo        # config + param count estimate
    tokenizer.lo    # char-level tokenizer + argmax + BPE externs
    inference.lo    # greedy decoding loop
    kernels.lo      # FFI declarations for SIMD kernels
    engine.lo       # FFI declarations for transformer + bigram + BPE
    engine.c        # char-level bigram model (legacy, C)
    engine_wrapper.c# LO-friendly wrapper (string-in/string-out)
    kernels.c       # reference C kernels
    transformer.c   # trainable decoder-only transformer (C)
    tokenizer.c     # BPE tokenizer (C)
    gpu.c           # OpenCL GPU backend with CPU fallback (C)
    main.lo         # entry point
  examples/
    generate.lo       # simple generation example
    generate_text.lo  # end-to-end transformer LLM example
  tests/
    smoke_test.lo
    transformer_test.c
```

## Build / check

```sh
# Type-check all .lo files
for f in packages/llm/src/*.lo packages/llm/examples/*.lo packages/llm/tests/*.lo; do
  loc check "$f"
done
```

Build and run the transformer example (from the repository root):

```sh
loc build packages/llm/examples/generate_text.lo   # writes generate_text.c
clang -O3 -fopenmp -D_CRT_SECURE_NO_WARNINGS \
      packages/llm/examples/generate_text.c \
      packages/llm/src/transformer.c \
      -o packages/llm/examples/generate_text.bin
./packages/llm/examples/generate_text.bin
```

Run the gradient-check / training self-test:

```sh
clang -O2 -D_CRT_SECURE_NO_WARNINGS \
      packages/llm/src/transformer.c packages/llm/tests/transformer_test.c \
      -o transformer_test
./transformer_test
```

Training knobs (environment variables, all optional):

| Variable | Default | Meaning |
|---|---|---|
| `LLM_STEPS` | 1500 | optimizer steps |
| `LLM_BATCH` | 8 | sequences per step |
| `LLM_LR` | 0.006 | peak learning rate |
| `LLM_WARMUP` | 50 | warmup steps |
| `LLM_SEED` | 1234 | RNG seed |
| `LLM_TEMP` | 0.8 | sampling temperature (0 = greedy) |
| `LLM_TOPK` | 40 | top-k sampling cutoff |

## License

Apache-2.0 (same as Lingua Omnibus). The bundled `data/corpus.txt` is
*Alice's Adventures in Wonderland* by Lewis Carroll, public domain.
