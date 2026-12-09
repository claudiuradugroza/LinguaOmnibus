# llm - Tiny LLM package for Lingua Omnibus

A small, educational language model package for Lingua Omnibus.

## Status

Experimental transformer implementation with BPE tokenizer, OpenMP threading,
and OpenCL GPU backend (with automatic CPU fallback). Not yet production-ready
and not able to run real models (Qwen, Llama, etc.) end-to-end.

What it actually does:
- **Transformer inference engine** (`transformer.c`): Llama-style decoder-only
  transformer with RMSNorm, RoPE, grouped-query attention, SwiGLU FFN, KV
  cache, final norm + lm_head. Char-level tokenizer (vocab 256). Weights
  randomly initialized so it runs without external files; optional flat-binary
  weight loading via `transformer_load_weights(path)`.
- **BPE tokenizer** (`tokenizer.c`): byte-level BPE with 256 base tokens plus
  learned merges. Encode/decode verified round-trip (including spaces and
  unknown chars). Non-ASCII UTF-8 is handled at byte level (multi-byte chars
  become multiple tokens - less efficient for non-Latin scripts).
- **GPU backend** (`gpu.c`): OpenCL matmul with automatic CPU fallback. Note: OpenCL is deprecated on Apple and minimally maintained by NVIDIA; Vulkan Compute / WebGPU recommended for future work.
- **Threading**: OpenMP parallelization in `matvec` (threshold >= 64 rows).
- **Legacy bigram model** (`engine.c`): char-level statistical generator, kept
  for the original end-to-end FFI demo.

What it does NOT do:
- No real model weights (random init only; loader reads a simple flat binary
  format, not GGUF/safetensors).
- No BPE training on large corpora integrated into the .lo API yet.
- No GPU by default (OpenCL SDK required; otherwise CPU fallback).
- Cannot run Qwen3-0.6B or any real model.

## What works

- **FFI**: `extern function` declarations call C kernels (tested with C backend)
- **File I/O**: reads training text from file, writes output (tested end-to-end)
- **Text generation**: `generate_text("ROMEO: ", 200)` produces generated text
- **SIMD types**: `f32x4`, `i32x4`, etc. compile to real SSE/AVX instructions
- **Native vector ops**: `a + b` on `f32x4` compiles to `_mm_add_ps`
- **BPE round-trip**: encode -> decode preserves spaces and unknown chars (merges are corpus-dependent; overfits on small training text)
- **Determinism**: 5 runs produce identical output (seeded RNG)
- **GPU backend**: OpenCL with automatic CPU fallback; not tested on real GPU (no OpenCL SDK in this env); GPU/CPU parity expected within float32 tolerance (~1e-5) due to FMA/ordering differences
- **All `.lo` files pass `loc check`**

## Layout

```
packages/llm/
  loc.toml
  README.md
  src/
    tensor.lo       # SIMD vector helpers (f32x4 operations)
    model.lo        # config + param count estimate
    tokenizer.lo    # char-level tokenizer + argmax + BPE externs
    inference.lo    # greedy decoding loop
    kernels.lo      # FFI declarations for SIMD kernels
    engine.lo       # FFI declarations for LLM engine + transformer + bpe + gpu
    engine.c        # char-level bigram model (C)
    engine_wrapper.c # LO-friendly wrapper (string-in/string-out)
    kernels.c       # reference C kernels
    transformer.c   # modern transformer inference engine (C)
    tokenizer.c     # BPE tokenizer (C)
    gpu.c           # OpenCL GPU backend with CPU fallback (C)
    main.lo         # entry point
  examples/
    generate.lo            # simple generation demo
    generate_text.lo       # end-to-end LLM demo
  tests/
    smoke_test.lo
```

## Build / check

```sh
# Type-check all .lo files
for f in packages/llm/src/*.lo packages/llm/examples/*.lo packages/llm/tests/*.lo; do
  loc check "$f"
done

# Compile transformer + tokenizer + gpu + engine + kernels
cc -O2 -fopenmp -Wno-deprecated-declarations -D_CRT_SECURE_NO_WARNINGS \
   packages/llm/src/transformer.c packages/llm/src/tokenizer.c packages/llm/src/gpu.c \
   packages/llm/src/engine_wrapper.c packages/llm/src/engine.c packages/llm/kernels/kernels.c \
   -o /tmp/llm_lib.so -shared
```

## License

Apache-2.0 (same as Lingua Omnibus).
