# Why not translation?

A common first reaction to Lingua Omnibus is: *"Isn't this just auto-translation of an existing language?"*

The answer is **no**. Translation and localization are fundamentally different things, and Lingua Omnibus is built on localization, not translation.

## Translation vs. Localization

| Aspect | Translation (auto-translate) | Localization (Lingua Omnibus) |
|--------|------------------------------|-------------------------------|
| What is translated | Source code text | Keywords and syntax surface |
| When it happens | After the program is written | At parse time, by the lexer |
| Semantic model | Changes with language | Canonical, language-independent |
| Risk | Meaning drift, bugs introduced by MT | None - AST is identical across languages |
| Tooling | External post-processor | Built into the compiler |

## How Lingua Omnibus works

1. **The lexer** reads `#lingua: <code>` and selects the corresponding language pack.
2. **Keywords are mapped** to canonical slots (`KW_FUNCTION`, `KW_RETURN`, ...) by the pack. `fonction`, `function`, and `関数` all map to `KW_FUNCTION`.
3. **The parser** produces a **canonical AST** that contains no language-specific tokens. Identifiers, literals, and structure are language-neutral.
4. **LIR and bytecode** are generated from the canonical AST. They are byte-identical across languages for the same semantic program.
5. **The binary** is the same regardless of source language.

## Why this is not "just translation"

- **No machine translation.** The compiler does not translate text; it recognizes keywords from a curated, human-reviewed language pack.
- **No semantic drift.** Because the AST is canonical, a program written in Romanian has exactly the same meaning as one written in Japanese. There is no "approximate" equivalence.
- **No post-processing.** Localization happens during lexing, inside the compiler, with full type-checking and error reporting in the user's language.
- **Errors are localized too.** Diagnostics use the language pack's messages, not translated English strings.

## The real goal

Lingua Omnibus does not try to replace English in programming. It tries to **remove the requirement** that a programmer must know English to express a universal semantic intent. The AST, the IR, and the binary remain global and interoperable.

> Localized syntax, universal semantics.