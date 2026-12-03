# Borrow Checker — Lingua Omnibus

Sistemul de ownership și borrow checking al Lingua Omnibus este inspirat de Rust, dar adaptat la limbile localizate și la un AST unificat.

## Stare curentă (SPEC-0.1)

| Funcționalitate | Stare | Comentarii |
|---|---|---|
| Move checking | Implementat | O variabilă mutată nu mai poate fi folosită (`M0101_use_after_move`) |
| Shared borrows (`&x`) | Implementat | Multe referințe imutabile pot coexista (`MEM-010`) |
| Mutable borrows (`&mut x`) | Implementat | Acces exclusiv (`MEM-011`) |
| Aliasing rules | Implementat | `&mut` + orice alt borrow = conflict (`M0201`/`M0202`) |
| NLL (Non-Lexical Lifetimes) | Implementat | Borrările sunt eliberate la ultima folosință, nu la sfârșitul scopului |
| Return local reference (M0204) | Implementat | Returnarea `&local` este respinsă, inclusiv prin intermediari |
| Closure capture by move | Implementat | `move \|x\| { ... }` mută variabilele în closure |
| Closure capture by shared ref | Implementat | `\|x\| capture(y by ref) { ... }` împrumută `y` |
| Closure capture by mut ref | Implementat | `\|x\| capture(y by mut) { ... }` împrumută exclusiv |
| Closure returning local borrow | Implementat (reținut) | `return &local` din closure este respins (`M0204`) |
| Move valoare împrumutată | Implementat | Nu se poate muta o variabilă împrumutată |
| Alocare prin valoare împrumutată | Implementat | Nu se poate atribuie unei variabile împrumutate |
| Reborrows | Neimplementat | Următorul pas natural |
| Lifetime-uri pe tipuri (explicite) | Nu | Nu e necesar încă |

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

// Closure by move:
var base = 10         variabilă baza = 10       var base = 10
var f = move \|n\|    variabilă f = move \|n\|  var f = move \|n\|
  { base + n }        { baza + n }              { base + n }
var r = f(5)          variabilă r = f(5)        var r = f(5)
print(r)              print(r)                  print(r)
```

Toate variantele produc **LIR byte-identical**.

## Limitări cunoscute (documentate)

1. **Reborrows și nested borrows** — nu sunt încă susținute. Exemplu: `var r2 = &mut r1` unde `r1 = &x`. Este următorul „gotcha” clasic.

2. **Return of local references** — implementat (`M0204`). Returnarea unei referințe la o variabilă locală este respinsă, inclusiv prin intermediari (`var r = &x; return r`). Returnarea referințelor la parametri de funcție este permisă.

3. **Lifetime-uri parametrizate pe tipuri de funcție** — nu sunt încă implementate. Nu se pot exprima lucruri de genul: `fn first<'a>(s: &'a string) -> &'a string`. Pentru SPEC-0.1 / stadiul actual, ce este implementat este suficient și corect.

## Design

Borrările sunt urmărite în `borrow_stack`, o stivă paralelă cu environment-ul de variabile. Fiecare intrare conține:
- Numele variabilei împrumutate (`borrowed_var`)
- Tipul de borție (`Shared` / `Mutable`)

La crearea unei noi borrări, sistemul verifică toate borrările active pentru a detecta conflicte de aliasing conform SPEC-04 MEM-010/011/012/013.

La sfârșit fiecărui statement, borrările ale căror variabilă nu mai are referințe vii sunt eliberate (NLL). La sfârșit scop, toate borrările rămase sunt eliberate ca rețea de siguranță.

## Closures — Captură de variabile

Closure-urile pot captura variabile din scopul înconjurător în trei moduri:

1. **`move \|x\| { ... }`** — mută variabilele non-Copy în closure. Variabila originală devînt neaccesibilă după mutare.

2. **`\|x\| capture(y by ref) { ... }`** — împrumută `y` ca referință partagée. `y` poate fi citit dar nu modificat în timp ce closure-ul e vivo.

3. **`\|x\| capture(y by mut) { ... }`** — împrumută `y` ca referință mutabilă exclusivă. Nicio altă referință (imutabilă sau mutabilă) la `y` nu poate exista în timp ce closure-ul e vivo.

## Roadmap

1. Reborrows & nested borrows (`&mut &x`, `&mut &mut x`)
2. Return local reference complet (lifetime tracking pentru referințe returnate)
3. Borrow checker integrat cu LIR emit (verificări la nivel de cod generat)
4. Lifetime-uri parametrizate pe tipuri de funcție