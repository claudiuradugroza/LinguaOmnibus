# Securitate (SAFETY) — lo-bin-addon

Acest document explică ce înseamnă `unsafe` în contextul addon-ului `lo-bin-addon`
și cum se gestionează memoria în siguranță.

## Ce înseamnă `unsafe`?

În Lingua Omnibus, o funcție marcată ca `unsafe` în `signatures.json` înseamnă
că compilatorul LO nu verifică siguranța memoriei pentru apelurile către acea
funcție. Responsabilitatea de a utiliza corect funcția este a programatorului.

### Exemplu

```lo
extern function get_message_alloc(msg: *u8, len: usize) -> *u8 // safety: unsafe
```

Aici, apelul `get_message_alloc` este `unsafe` deoarece:
- Pointerul returnat trebuie eliberat manual cu `free_message`
- Dacă pointerul este folosit după eliberare → behavior nedefinit
- Dacă `len` nu corespunde cu lungimea efectivă a datelor → citire/scris în afara limitelor

## Wrapper-e sigure

Pentru a reduce riscul, addon-ul generează automat wrapper-e LO pentru funcțiile
cu `companion_free`:

```lo
-- Wrapper generat automat:
function get_message_alloc_safe(msg: *u8, len: usize) -> *u8 {
    let ptr = get_message_alloc(msg, len)
    defer free_message(ptr)
    return ptr
}
```

Cuvântul cheie `defer` garantează că `free_message(ptr)` va fi apelat atunci
când variabila `ptr` ieșe din scop, chiar dacă apare o excepție.

## Regulile de aur pentru memorie

1. **Fiecare `get_message_alloc` trebuie să aibă un `free_message` corespunzător.**
2. **Nu elibera un pointer de două ori** (double-free returnează -2).
3. **Nu elibera un pointer care nu a fost alocat cu `get_message_alloc`** (returnează -1).
4. **`free_message(NULL)` este permis** și returnează 0.
5. **Nu folosi un pointer după eliberare** (use-after-free).

## Verificare cu AddressSanitizer

Pentru a detecta erori de memorie, compilează codul ASM/C cu sanitizere:

```bash
clang -c -fsanitize=address,undefined -o free_message.o free_message.c
```

Rulează testele cu ASan pentru a verifica că nu există leak-uri sau erori de memorie.
