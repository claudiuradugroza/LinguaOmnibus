# Depanare (TROUBLESHOOTING) — lo-bin-addon

Erori frecvente și soluțiile lor.

## E1: `unsupported alloca type 'Point'`

**Cauză:** Încercare de alocare a unui tip de struct care nu este definit în C backend.

**Soluție:** Asigură-te că structura este declarată în `signatures.json` și că tipurile câmpurilor sunt suportate.

## E2: `undefined reference to 'fast_add'`

**Cauză:** Fișierul .o nu a fost linkat corect sau simbolul nu este exportat.

**Soluție:**
1. Verifică că fișierul ASM are `global fast_add`
2. Verifică că `.o` conține simbolul: `nm build/fast_add.o | grep fast_add`
3. Asigură-te că `.o` este transmis lui `loc build`

## E3: `malformed getfield` / `malformed setfield`

**Cauză:** Sintaxa greșită în LIR pentru accesarea câmpurilor struct.

**Soluție:** Asigură-te că `getfield` și `setfield` au formatul:
```
%reg = getfield %obj, field_name
setfield %obj, field_name, %val
```

## E4: `symbol 'fast_add' not found in object file`

**Cauză:** Simbolul nu este exportat din fișierul ASM.

**Soluție:** Adaugă `global fast_add` la începutul fișierului ASM.

## E5: `Double-free detected (-2)`

**Cauză:** Un pointer este eliberat de două ori.

**Soluție:** Folosește wrapper-ele generate cu `defer` pentru a evita eliberările manuale.

## E6: `Invalid pointer (-1)`

**Cauză:** `free_message` este apelat cu un pointer care nu a fost alocat cu `get_message_alloc`.

**Soluție:** Asigură-te că toate pointerii eliberați provin din `get_message_alloc`.

## E7: `loc build: command not found`

**Cauza:** Compilatorul `loc` nu este în PATH.

**Soluție:** Adaugă `impl/target/release` în PATH sau calea completă către `loc.exe`.

## E8: `nasm: command not found`

**Cauza:** NASM nu este instalat.

**Soluție:** Instalează NASM sau folosește clang:
```bash
clang -c -target x86_64-linux-gnu -o file.o file.asm
```

## E9: String-uri trunchiate la NUL

**Cauza:** `strlen` se oprește la primul octet NUL.

**Soluție:** Folosește tipul `str` (pointer + lungime) în loc de `char*` NUL-terminat.
