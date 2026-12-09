# Lingua Omnibus — Language Packs Dataset

This dataset contains the official language packs for **[Lingua Omnibus](https://github.com/claudiuradugroza/LinguaOmnibus)** — a multilingual programming language where every program written in any supported language produces the same canonical AST and LIR structure.

## Dataset Contents

| File | Description |
|------|-------------|
| `keywords.json` | Keyword mappings for each language (see below) |
| `examples/*.lo` | Example programs for tested languages |

## Language Packs (30 total)

| # | Language | ISO | Script | Status | Keywords | Examples |
|---|----------|-----|--------|--------|----------|----------|
| 1 | English | en | Latin | ✅ End-to-end tested | ✅ Full | ✅ hello-world, fibonacci |
| 2 | Romanian | ro | Latin | ✅ End-to-end tested | ✅ Full | ✅ hello-world, fibonacci |
| 3 | French | fr | Latin | ✅ Tested (parity) | ✅ Full | ✅ hello-world, fibonacci |
| 4 | Arabic | ar | Arabic (RTL) | ✅ End-to-end tested | ✅ Full | ✅ hello-world, fibonacci |
| 5 | Chinese | zh | CJK | ✅ End-to-end tested | ✅ Full | ✅ hello-world, fibonacci |
| 6 | Russian | ru | Cyrillic | ✅ End-to-end tested | ✅ Full | ✅ hello-world, fibonacci |
| 7 | Japanese | ja | CJK | ✅ End-to-end tested | ✅ Full | ✅ hello-world, fibonacci |
| 8 | German | de | Latin | ⚠️ Stub | ⚠️ Keywords only | |
| 9 | Spanish | es | Latin | ⚠️ Stub | ⚠️ Keywords only | |
| 10 | Portuguese | pt | Latin | ⚠️ Stub | ⚠️ Keywords only | |
| 11 | Italian | it | Latin | ⚠️ Stub | ⚠️ Keywords only | |
| 12 | Dutch | nl | Latin | ⚠️ Stub | ⚠️ Keywords only | |
| 13 | Polish | pl | Latin | ⚠️ Stub | ⚠️ Keywords only | |
| 14 | Swedish | sv | Latin | ⚠️ Stub | ⚠️ Keywords only | |
| 15 | Danish | da | Latin | ⚠️ Stub | ⚠️ Keywords only | |
| 16 | Norwegian | no | Latin | ⚠️ Stub | ⚠️ Keywords only | |
| 17 | Finnish | fi | Latin | ⚠️ Stub | ⚠️ Keywords only | |
| 18 | Czech | cs | Latin | ⚠️ Stub | ⚠️ Keywords only | |
| 19 | Hungarian | hu | Latin | ⚠️ Stub | ⚠️ Keywords only | |
| 20 | Greek | el | Greek | ⚠️ Stub | ⚠️ Keywords only | |
| 21 | Hebrew | he | Hebrew (RTL) | ⚠️ Stub | ⚠️ Keywords only | |
| 22 | Thai | th | Thai | ⚠️ Stub | ⚠️ Keywords only | |
| 23 | Vietnamese | vi | Latin | ⚠️ Stub | ⚠️ Keywords only | |
| 24 | Indonesian | id | Latin | ⚠️ Stub | ⚠️ Keywords only | |
| 25 | Ukrainian | uk | Cyrillic | ⚠️ Stub | ⚠️ Keywords only | |
| 26 | Bulgarian | bg | Cyrillic | ⚠️ Stub | ⚠️ Keywords only | |
| 27 | Croatian | hr | Latin | ⚠️ Stub | ⚠️ Keywords only | |
| 28 | Korean | ko | Hangul | ⚠️ Stub | ⚠️ Keywords only | |
| 29 | Hindi | hi | Devanagari | ⚠️ Stub | ⚠️ Keywords only | |
| 30 | Turkish | tr | Latin | ⚠️ Stub | ⚠️ Keywords only | |

### Status legend
- **✅ End-to-end tested**: Full keyword set + example programs compiled and run in Lingua Omnibus
- **⚠️ Stub**: Keywords defined but no end-to-end example programs yet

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
├── de/keywords.json          # German pack (stub)
├── es/keywords.json          # Spanish pack (stub)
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
