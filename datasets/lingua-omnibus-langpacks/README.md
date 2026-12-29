---
language:
  - en
  - ro
  - de
  - ja
  - es
  - ru
  - fr
  - ar
  - zh
license: apache-2.0
pretty_name: Lingua Omnibus Language Packs
tags:
  - lingua-omnibus
  - programming-language
  - language-packs
---

# Lingua Omnibus — Language Packs Dataset

This dataset contains the official language packs for **[Lingua Omnibus](https://github.com/claudiuradugroza/LinguaOmnibus)** — a multilingual programming language where every program written in any supported language produces the same canonical AST and LIR structure.

## Dataset Contents

| File | Description |
|------|-------------|
| `keywords.json` | Keyword mappings for each language (see below) |
| `examples/*.lo` | Example programs for tested languages |

## Language Packs (30 total)

All 30 packs have translated keyword sets. End-to-end coverage (examples,
AST/LIR parity, and the supported backend subset) exists for a subset:

| Coverage | Packs |
|----------|-------|
| Reference (examples + parity + backend equivalence) | en, ro, de, ja, es, ru |
| Partially exercised (examples + parity) | fr, ar, zh |
| Translated keywords only | it, nl, pl, pt, ko, hi, tr, sv, da, no, fi, cs, hu, el, he, th, vi, id, uk, bg, hr |

The current verification numbers are kept in the main repository:
[README](https://github.com/claudiuradugroza/LinguaOmnibus#readme) and
[IMPLEMENTATION_STATUS.md](https://github.com/claudiuradugroza/LinguaOmnibus/blob/main/IMPLEMENTATION_STATUS.md).

## Format

Each language pack is a `keywords.json` file:

```json
{
  "iso": "en",
  "name": "English",
  "script": "Latin",
  "direction": "ltr",
  "unicode_normalization": "NFC",
  "grammar_variant": "svo",
  "version": "2026-11-20",
  "keywords": {
    "KW_FUNCTION": ["function", "FUNCTION"],
    "KW_RETURN": ["return", "RETURN"],
    "KW_RETURNS": ["returns", "RETURNS"],
    ...
  }
}
```

### Key fields

| Field | Description |
|-------|-------------|
| `iso` | ISO 639-1 language code |
| `name` | Human-readable language name |
| `script` | Script family (Latin, Cyrillic, Arabic, CJK, Greek, Hebrew, Thai, Devanagari, Hangul) |
| `direction` | Writing direction (`ltr` or `rtl`) |
| `unicode_normalization` | Unicode normalization form (always `NFC`) |
| `grammar_variant` | Grammar variant (`svo` for Subject-Verb-Object) |
| `version` | ISO 8601 date of last update |
| `keywords` | Map of keyword ID → array of keyword strings |

### Keyword ID reference

| Keyword ID | English meaning | Example (EN) |
|------------|-----------------|--------------|
| `KW_FUNCTION` | function declaration | `function` |
| `KW_RETURN` | return statement | `return` |
| `KW_RETURNS` | return type annotation | `returns` |
| `KW_VAR` | variable declaration | `var` |
| `KW_CONST` | constant declaration | `const` |
| `KW_IF` | if conditional | `if` |
| `KW_ELSE` | else branch | `else` |
| `KW_WHILE` | while loop | `while` |
| `KW_FOR` | for loop | `for` |
| `KW_IN` | in keyword | `in` |
| `KW_BREAK` | break statement | `break` |
| `KW_CONTINUE` | continue statement | `continue` |
| `KW_MATCH` | match statement | `match` |
| `KW_STRUCT` | struct declaration | `struct` |
| `KW_ENUM` | enum declaration | `enum` |
| `KW_INTERFACE` | interface declaration | `interface` |
| `KW_IMPL` | impl declaration | `impl` |
| `KW_IMPORT` | import statement | `import` |
| `KW_EXPORT` | export statement | `export` |
| `KW_THEN` | then keyword | `then` |
| `KW_TRUE` | boolean true | `true` |
| `KW_FALSE` | boolean false | `false` |
| `KW_UNIT` | unit type/value | `unit` |
| `KW_NULL` | null literal | `null` |
| `KW_AND` | logical AND | `and` |
| `KW_OR` | logical OR | `or` |
| `KW_NOT` | logical NOT | `not` |
| `KW_QUANTUM` | quantum effect | `quantum` |
| `KW_QUBIT` | qubit type | `qubit` |
| `KW_MEASURE` | measure operation | `measure` |
| `KW_EFFECT` | effect declaration | `effect` |
| `KW_WITH` | effects clause | `with` |
| `KW_TRY` | try keyword | `try` |
| `KW_CATCH` | catch keyword | `catch` |
| `KW_RESULT` | Result type | `result` |
| `KW_OPTION` | Option type | `option` |
| `KW_ASYNC` | async function | `async` |
| `KW_AWAIT` | await expression | `await` |
| `KW_SPAWN` | spawn expression | `spawn` |
| `KW_DB` | database effect | `db` |
| `KW_SELECT` | select query | `select` |
| `KW_INSERT` | insert query | `insert` |
| `KW_UPDATE` | update query | `update` |
| `KW_NETWORK` | network effect | `network` |
| `KW_PUB` | public visibility | `pub` |

## Dataset Structure

```
lingua-omnibus-langpacks/
├── README.md                 # This dataset card
├── en/keywords.json          # English pack
├── ro/keywords.json          # Romanian pack
├── fr/keywords.json          # French pack
├── ar/keywords.json          # Arabic pack
├── zh/keywords.json          # Chinese pack
├── ru/keywords.json          # Russian pack
├── ja/keywords.json          # Japanese pack
├── de/keywords.json          # German pack
├── es/keywords.json          # Spanish pack
├── ...                       # ... all 30 packs
└── examples/                 # Example .lo programs
    ├── hello-world/
    │   ├── hello-en.lo
    │   ├── hello-ro.lo
    │   ├── hello-fr.lo
    │   ├── hello-ar.lo
    │   ├── hello-zh.lo
    │   ├── hello-ru.lo
    │   └── hello-ja.lo
    └── fibonacci/
        ├── fibonacci-en.lo
        ├── fibonacci-ro.lo
        ├── fibonacci-fr.lo
        ├── fibonacci-ar.lo
        ├── fibonacci-zh.lo
        ├── fibonacci-ru.lo
        └── fibonacci-ja.lo
```

## Usage

### Loading in Python (datasets library)

```python
from datasets import load_dataset

ds = load_dataset("vemeth/lingua-omnibus-langpacks")
```

### Using in Lingua Omnibus

Copy a `keywords.json` into `langpacks/{iso}/` in the Lingua Omnibus repository, then add example `.lo` files. The lexer automatically detects the `#lingua: XX` directive at the top of source files.

## Specification

This dataset implements **SPEC-01** of the Lingua Omnibus specification. See [`spec/00-conventions.md`](https://github.com/claudiuradugroza/LinguaOmnibus/tree/main/spec/00-conventions.md) and [`spec/02-grammar.md`](https://github.com/claudiuradugroza/LinguaOmnibus/tree/main/spec/02-grammar.md) in the main repository.

## Related

- **Model**: [vemeth/LinguaOmnibus](https://huggingface.co/vemeth/LinguaOmnibus) - the trainable decoder-only transformer from `packages/llm`
- **Playground**: [vemeth/lingua-omnibus-playground](https://huggingface.co/spaces/vemeth/lingua-omnibus-playground)
- **Studio**: the desktop UI lives in `studio/` in the main repository

## License

Apache-2.0 — same as the Lingua Omnibus compiler.

## Citation

```bibtex
@dataset{claudiuradugroza_2026_linguaomnibus_langpacks,
  author = {Claudiu Radu Groza},
  title = {Lingua Omnibus Language Packs},
  year = 2026,
  publisher = {Hugging Face},
  url = {https://huggingface.co/datasets/vemeth/lingua-omnibus-langpacks}
}
```
