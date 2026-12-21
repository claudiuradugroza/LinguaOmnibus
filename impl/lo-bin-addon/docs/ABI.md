# Contractul de Apelare (ABI) — lo-bin-addon

Acest document descrie contractul de apelare (ABI) între codul Lingua Omnibus (LO)
și codul binar (ASM/C) apelat prin FFI.

## Convenții de apelare

| Platformă | Convenție | Detalii |
|-----------|-----------|---------|
| x86_64 Linux | System V AMD64 ABI | Registri: RDI, RSI, RDX, RCX, R8, R9 pentru argumente int/pointer |
| ARM64 Linux | AAPCS64 | Registri: X0-X7 pentru argumente |

## Transmiterea argumentelor

### Tipuri scalare (i8-u64, usize)
Transmise direct în registrele corespunzătoare (RDI, RSI, etc. pe x86_64).

### Pointer-e (*u8, *u64, *usize, **u8)
Transmise ca adrese de memorie în registre de pointer.

### String-uri (str)
Un string LO este transmis ca **doi argumenturi separate**:
1. `*u8` — pointer către date (în primul registru disponibil)
2. `usize` — lungimea în octeți (în al doilea registru disponibil)

**Nu este folosit `char*` NUL-terminat.**

### Valoare de return
- `i32`, `i64`, `u32`, `u64`, `usize` — în RAX (x86_64) / X0 (ARM64)
- `*u8`, `*u64`, `*usize` — pointer în RAX / X0
- `void` — nu returnează valoare

## Memorie

### Alocare
Funcțiile care returnează string-uri trebuie să aloce memorie folosind
`get_message_alloc(msg, len)` care returnează un pointer cu header de metadate.

### Eliberare
Toate string-urile alocate trebuie eliberate cu `free_message(ptr)` care returnează:
- `0` — eliberare reușită
- `-1` — pointer invalid
- `-2` — double-free

### Header de metadate
Fiecare alocare are un header de 12 octeți înaintea datelor:
```c
typedef struct {
    uint32_t magic;   /* ALLOC_MAGIC = 0x4C4F4F4F */
    uint32_t flags;   /* 0 */
    size_t  len;      /* Lungimea datelor */
} alloc_header_t;
```

## Exemplu de apel ASM (x86_64)

```asm
; int fast_add(int a, int b)
;   RDI = a, RSI = b
;   Returnează RAX = a + b

global fast_add
section .text
fast_add:
    mov eax, edi
    add eax, esi
    ret
```

## Exemplu de apel ASM cu string

```asm
; int print_len(const char* msg, size_t len)
;   RDI = pointer, RSI = len
;   Returnează RAX = len

global print_len
section .text
print_len:
    mov rax, rsi
    ret
```
