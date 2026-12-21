# Changelog — lo-bin-addon

## [1.0.0] — 2026-12-18

### Adăugat
- Addon CLI `lo-bin-addon` pentru FFI către cod binar ASM
- Parsare și validare `signatures.json` cu mesaje de eroare detaliate
- Compilare ASM → .o pentru x86_64 și ARM64 (nasm / clang)
- Generare declarații `extern function` pentru LO
- Wrapper-e LO cu `defer` pentru `companion_free`
- Funcții companion `get_message_alloc` / `free_message` / `get_message_len`
- Integrare cu fluxul `loc build` (`loc build` cu fișiere .o)
- Test harness complet cu teste de integrare
- Suport multi-arhitectură (kernels/x86_64, kernels/aarch64, kernels/common)
- Documentație completă: README, ABI.md, SAFETY.md, TROUBLESHOOTING.md

### Deparse
- Versiunea inițială 1.0.0
