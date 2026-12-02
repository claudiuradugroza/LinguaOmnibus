# Borrow Checker — Lingua Omnibus

Sistemul de ownership și borrow checking al Lingua Omnibus este inspirat de Rust, dar adaptat la limbile localizate și la un AST unificat.

## Stare curentă (SPEC-0.1)

| Funcționalitate | Stare | Comentarii |
|---|---|---|
| Move checking | Implementat | O variabilă mutată nu mai poate fi folosită (`M0101_use_after_move`) |
| Shared borrows (`&x`) | Implementat | Multe referințe imutabile pot coexista (`MEM-010`) |
| Mutable borrows (`&mut x`) | Implementat | Acces exclusiv (`MEM-011`) |
| Aliasing rules | Implementat | `&mut` + orice alt borrow = conflict (`M0201`/`M0202`) |
| NLL (Non-Lexical Lifetimes) | Parțial | Borrările sunt eliberate la ultima folosință, nu la sfârșitul scopului |
| Return local reference | Parțial | Returnarea `&local` este respinsă (`M0204_return_local_ref`) |
| Move valoare împrumutată | Implementat | Nu se poate muta o variabilă împrumutată |
| Alocare prin valoare împrumutată | Implementat | Nu se poate atribuie unei variabile împrumutate |

## Exemple (EN / RO / FR)

```text
English:              Română:                   Franceză:
--------------------  --------------------    --------------------
var s1 = "hello"      variabilă s1 = "hello"   var s1 = "hello"
var s2 = s1           variabilă s2 = s1         var s2 = s1
# print(s1)           # print(s1)               # print(s1)
                      # M0101_use_after_move    # M0101_use_after_move

var r1 = &x           variabilă r1 = &x         var r1 = &x
var r2 = &x           variabilă r2 = &x         var r2 = &x
# var r3 = &mut x     # var r3 = &mut x         # var r3 = &mut x
                      # M0201_borrow_conflict   # M0201_borrow_conflict
```

Toate variantele produc **LIR byte-identical**.

## Limitări cunoscute (documentate)

1. **Reborrows și nested borrows** — nu sunt încă susținută. Exemplu: `var r2 = &mut r1` unde `r1 = &x`. Este următorul „gotcha” clasic.

2. **Return of local references** — parțial implementat (`M0204`). Returnarea unei referințe la o variabilă locală este respinsă, dar verificarea lifetime-ului pentru referințe returnate din funcții este incompletă.

3. **NLL scope boundary** — borrările sunt eliberate la ultima folosință în cadrul funcției curente. În cazurile de edge (borrări peste funcții sau structuri complexe), verificarea este conservativă.

## Design

Borrările sunt urmărite în `borrow_stack`, o stivă paralelă cu environment-ul de variabile. Fiecare intrare conține:
- Numele variabilei împrumutate (`borrowed_var`)
- Tipul de borție (`Shared` / `Mutable`)

La crearea unei noi borrări, sistemul verifică toate borrările active pentru a detecta conflicts de aliasing conform SPEC-04 MEM-010/011/012/013.

La sfârșit fiecărui statement, borrările ale căror variabilă nu mai are referințe vii sunt eliberate (NLL). La sfârșit scop, toate borrările rămase sunt eliberate ca rețea de siguranță.

## Roadmap

1. Reborrows & nested borrows (`&mut &x`, `&mut &mut x`)
2. Return local reference complet (lifetime tracking pentru referințe returnate)
3. Borrow checker integrat cu LIR emit (verificări la nivel de cod generat)