# llm — Tiny LLM package for Lingua Omnibus

A small, educational language model package for Lingua Omnibus, inspired by [llm.asm](https://github.com/alesha-pro/llm.asm).

## Honest status

This package is **not** a real modern LLM runtime. It does not run transformer models (Qwen, Llama, etc.). It is a **char-level bigram model** — a statistical text generator that learns character transition probabilities from input text and generates new text by sampling.

What it actually does:
- Trains on a text file (builds bigram transition counts)
- Generates new text by sampling from learned probabilities
- Demonstrates end-to-end: file I/O → training → generation in LO

What it does NOT do:
- No transformer architecture (no attention, no FFN, no RMSNorm, no RoPE)
- No BPE tokenizer (char-level only)
- No weight loading from binary model files
- No GPU/accelerator support
- Cannot run Qwen3-0.6B or any real model

## What works

- **FFI**: `extern function` declarations call C kernels (tested with C backend)
- **File I/O**: reads training text from file, writes output (tested end-to-end)
- **Text generation**: `generate_text("ROMEO: ", 200)` produces generated text
- **SIMD types**: `f32x4`, `i32x4`, etc. compile to real SSE/AVX instructions
- **Native vector ops**: `a + b` on `f32x4` compiles to `_mm_add_ps`
- **All `.lo` files pass `loc check`**

## Layout

```
packages/llm/
  loc.toml
  README.md
  src/
    tensor.lo      # SIMD vector helpers (f32x4 operations)
    model.lo       # config + param count estimate
    tokenizer.lo   # char-level tokenizer + argmax
    inference.lo   # greedy decoding loop
    kernels.lo     # FFI declarations for SIMD kernels
    engine.lo      # FFI declarations for LLM engine
    engine.c       # char-level bigram model (C)
    engine_wrapper.c # LO-friendly wrapper (string-in/string-out)
    kernels.c      # reference C kernels (AVX2/asm to come)
    main.lo        # entry point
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

# Compile kernels
cc -O3 -march=native -c packages/llm/kernels/kernels.c -o /tmp/kernels.o
cc -O2 -Wno-deprecated-declarations -D_CRT_SECURE_NO_WARNINGS -c packages/llm/src/engine_wrapper.c -o /tmp/engine.o

# Compile and run end-to-end demo
loc build packages/llm/examples/generate_text.lo
# Then link with engine: clang generate_text.c engine_wrapper.c -o demo
```

## Roadmap to a real LLM in LO

1. **Arrays at runtime** — currently arrays are type-checked but not executed.
2. **BPE tokenizer** — replace char-level with byte-pair encoding.
3. **Transformer architecture** — attention, FFN, RMSNorm, RoPE.
4. **Weight loading** — read binary model files (GGUF/safetensors).
5. **Threading** — parallel matmul via std.thread.
6. **GPU backend** — CUDA/ROCm/OpenCL integration.

Then this package can host a full Qwen3-0.6B-style inference engine.

## License

Apache-2.0 (same as Lingua Omnibus).