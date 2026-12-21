# lo-bin-addon

Addon CLI pentru **Lingua Omnibus** care permite apelarea de cod binar (ASM)
din cod LO prin **FFI (Foreign Function Interface)**.

## Vizualizare rapidă (5 minute)

### 1. Instalare

```bash
cd impl/lo-bin-addon
cargo build --release
```

### 2. Scrie un fișier `signatures.json`

```json
{
  "version": "1.0",
  "abi": "c",
  "functions": [
    {
      "name": "fast_add",
      "symbol": "fast_add",
      "parameters": [
        {"name": "a", "type": "i32", "mode": "in"},
        {"name": "b", "type": "i32", "mode": "in"}
      ],
      "return_type": "i32",
      "safety": "safe"
    }
  ]
}
```

### 3. Generează declarațiile LO

```bash
./target/release/lo-bin-addon gen-decls \
  --signatures examples/signatures.json \
  --out examples/demo/ffi.lo
```

### 4. Scrie codul LO care apelează funcția binară

```lo
#lingua: EN
include "ffi.lo"

function main() returns Unit:
    var result = fast_add(21, 21)
    print(result)  -- afișează 42
    return ()
```

### 5. Compilează și rulează

```bash
# Compilează ASM în .o
./target/release/lo-bin-addon build \
  kernels/x86_64/fast_add.asm \
  --signatures examples/signatures.json \
  --out build/

# Rulează loc build cu fișierul .o
loc build examples/demo/demo.lo build/fast_add.o -o demo
./demo
```

## Comenzi CLI

| Comandă | Descriere |
|---------|-----------|
| `lo-bin-addon build <asm> --signatures <json> --out <dir>` | Compilează ASM în .o |
| `lo-bin-addon gen-decls --signatures <json> --out <file.lo>` | Generează declarații `extern function` |
| `lo-bin-addon check --signatures <json>` | Validează signatures.json |
| `lo-bin-addon integrate --signatures <json> --loc <main.lo> --out <dir>` | Integrează în fluxul `loc build` |
| `lo-bin-addon --version` | Afișează versiunea |

## Limbaje și tipuri suportate

| Tip signatures.json | Tip LO | Observații |
|---------------------|--------|------------|
| `i8` | `i8` | Integer 8 biți |
| `i16` | `i16` | Integer 16 biți |
| `i32` | `i32` | Integer 32 biți |
| `i64` | `i64` | Integer 64 biți |
| `u8` | `u8` | Unsigned 8 biți |
| `u16` | `u16` | Unsigned 16 biți |
| `u32` | `u32` | Unsigned 32 biți |
| `u64` | `u64` | Unsigned 64 biți |
| `usize` | `usize` | Dimensiune pointer |
| `*u8` | `*u8` | Pointer la octet |
| `*const u8` | `*u8` | Pointer constant (măpat ca *u8) |
| `*u64` | `*u64` | Pointer la u64 |
| `**u8` | `**u8` | Pointer la pointer |
| `*usize` | `*usize` | Pointer la size_t |
| `str` | `str` | String LO (mapat ca `(*u8, usize)`) |

## Arhitecturi suportate

| Arhitectură | Flag CLI | Assembler |
|-------------|----------|-----------|
| x86_64 Linux | `x86_64-unknown-linux-gnu` | nasm / clang |
| ARM64 Linux | `aarch64-unknown-linux-gnu` | clang |

## Wrapper-e sigure

Funcțiile cu `companion_free` primește automat un wrapper LO cu `defer`:

```lo
-- Generat automat:
function get_message_alloc_safe(msg: *u8, len: usize) -> *u8 {
    let ptr = get_message_alloc(msg, len)
    defer free_message(ptr)
    return ptr
}
```

## Documente

- `docs/ABI.md` — Contractul de apelare detaliat
- `docs/SAFETY.md` — Ce înseamnă `unsafe` și gestionarea memoriei
- `docs/TROUBLESHOOTING.md` — Erori frecvente și soluții

## Exemplu complet

Vezi `examples/demo/` pentru un exemplu complet care demonstrează toate funcționalitățile.
