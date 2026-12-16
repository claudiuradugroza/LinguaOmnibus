#!/usr/bin/env python3
"""
P3: Conformance Suite - Cross-language AST parity.
Generates test programs in multiple languages and verifies that
canonical AST is identical regardless of source language.

Target: 100+ individual test cases (each language variant = 1 test).
"""
import hashlib
import re
import subprocess
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent.parent
LOC = REPO_ROOT / "impl" / "target" / "release" / "loc.exe"

PROGRAMS = [
    ("print_int", '''
#lingua: EN
function main() returns Unit:
    print(42)
    return ()
''', '''
#lingua: RO
funcție main() returnează Unit:
    print(42)
    returnează ()
''', '''
#lingua: FR
fonction main() retourne Unit:
    print(42)
    retourne ()
'''),

    ("print_string", '''
#lingua: EN
function main() returns Unit:
    print("hello")
    return ()
''', '''
#lingua: RO
funcție main() returnează Unit:
    print("salut")
    returnează ()
''', '''
#lingua: FR
fonction main() retourne Unit:
    print("bonjour")
    retourne ()
'''),

    ("var_decl_int", '''
#lingua: EN
function main() returns Unit:
    var x: int32 = 42
    print(x)
    return ()
''', '''
#lingua: RO
funcție main() returnează Unit:
    variabilă x: int32 = 42
    print(x)
    returnează ()
''', '''
#lingua: FR
fonction main() retourne Unit:
    var x: int32 = 42
    print(x)
    retourne ()
'''),

    ("var_decl_float", '''
#lingua: EN
function main() returns Unit:
    var x: f64 = 3.14
    print(x)
    return ()
''', '''
#lingua: RO
funcție main() returnează Unit:
    variabilă x: f64 = 3.14
    print(x)
    returnează ()
''', '''
#lingua: FR
fonction main() retourne Unit:
    var x: f64 = 3.14
    print(x)
    retourne ()
'''),

    ("add", '''
#lingua: EN
function main() returns int32:
    var a: int32 = 10
    var b: int32 = 20
    var c: int32 = a + b
    return c
''', '''
#lingua: RO
funcție main() returnează int32:
    variabilă a: int32 = 10
    variabilă b: int32 = 20
    variabilă c: int32 = a + b
    returnează c
''', '''
#lingua: FR
fonction main() retourne int32:
    var a: int32 = 10
    var b: int32 = 20
    var c: int32 = a + b
    retourne c
'''),

    ("sub", '''
#lingua: EN
function main() returns int32:
    var a: int32 = 10
    var b: int32 = 3
    var c: int32 = a - b
    return c
''', '''
#lingua: RO
funcție main() returnează int32:
    variabilă a: int32 = 10
    variabilă b: int32 = 3
    variabilă c: int32 = a - b
    returnează c
''', '''
#lingua: FR
fonction main() retourne int32:
    var a: int32 = 10
    var b: int32 = 3
    var c: int32 = a - b
    retourne c
'''),

    ("mul", '''
#lingua: EN
function main() returns int32:
    var a: int32 = 6
    var b: int32 = 7
    var c: int32 = a * b
    return c
''', '''
#lingua: RO
funcție main() returnează int32:
    variabilă a: int32 = 6
    variabilă b: int32 = 7
    variabilă c: int32 = a * b
    returnează c
''', '''
#lingua: FR
fonction main() retourne int32:
    var a: int32 = 6
    var b: int32 = 7
    var c: int32 = a * b
    retourne c
'''),

    ("div", '''
#lingua: EN
function main() returns int32:
    var a: int32 = 10
    var b: int32 = 2
    var c: int32 = a / b
    return c
''', '''
#lingua: RO
funcție main() returnează int32:
    variabilă a: int32 = 10
    variabilă b: int32 = 2
    variabilă c: int32 = a / b
    returnează c
''', '''
#lingua: FR
fonction main() retourne int32:
    var a: int32 = 10
    var b: int32 = 2
    var c: int32 = a / b
    retourne c
'''),

    ("mod", '''
#lingua: EN
function main() returns int32:
    var a: int32 = 10
    var b: int32 = 3
    var c: int32 = a % b
    return c
''', '''
#lingua: RO
funcție main() returnează int32:
    variabilă a: int32 = 10
    variabilă b: int32 = 3
    variabilă c: int32 = a % b
    returnează c
''', '''
#lingua: FR
fonction main() retourne int32:
    var a: int32 = 10
    var b: int32 = 3
    var c: int32 = a % b
    retourne c
'''),

    ("eq", '''
#lingua: EN
function main() returns bool:
    var a: int32 = 5
    var b: int32 = 5
    var c: bool = a == b
    return c
''', '''
#lingua: RO
funcție main() returnează bool:
    variabilă a: int32 = 5
    variabilă b: int32 = 5
    variabilă c: bool = a == b
    returnează c
''', '''
#lingua: FR
fonction main() retourne bool:
    var a: int32 = 5
    var b: int32 = 5
    var c: bool = a == b
    retourne c
'''),

    ("ne", '''
#lingua: EN
function main() returns bool:
    var a: int32 = 5
    var b: int32 = 3
    var c: bool = a != b
    return c
''', '''
#lingua: RO
funcție main() returnează bool:
    variabilă a: int32 = 5
    variabilă b: int32 = 3
    variabilă c: bool = a != b
    returnează c
''', '''
#lingua: FR
fonction main() retourne bool:
    var a: int32 = 5
    var b: int32 = 3
    var c: bool = a != b
    retourne c
'''),

    ("lt", '''
#lingua: EN
function main() returns bool:
    var a: int32 = 3
    var b: int32 = 5
    var c: bool = a < b
    return c
''', '''
#lingua: RO
funcție main() returnează bool:
    variabilă a: int32 = 3
    variabilă b: int32 = 5
    variabilă c: bool = a < b
    returnează c
''', '''
#lingua: FR
fonction main() retourne bool:
    var a: int32 = 3
    var b: int32 = 5
    var c: bool = a < b
    retourne c
'''),

    ("gt", '''
#lingua: EN
function main() returns bool:
    var a: int32 = 5
    var b: int32 = 3
    var c: bool = a > b
    return c
''', '''
#lingua: RO
funcție main() returnează bool:
    variabilă a: int32 = 5
    variabilă b: int32 = 3
    variabilă c: bool = a > b
    returnează c
''', '''
#lingua: FR
fonction main() retourne bool:
    var a: int32 = 5
    var b: int32 = 3
    var c: bool = a > b
    retourne c
'''),

    ("if_then", '''
#lingua: EN
function main() returns Unit:
    var x: int32 = 10
    var y: int32 = 0
    if x > 5 then:
        y = 1
    return y
''', '''
#lingua: RO
funcție main() returnează int32:
    variabilă x: int32 = 10
    variabilă y: int32 = 0
    dacă x > 5 atunci:
        y = 1
    returnează y
''', '''
#lingua: FR
fonction main() retourne int32:
    var x: int32 = 10
    var y: int32 = 0
    si x > 5 then:
        y = 1
    retourne y
'''),

    ("if_else", '''
#lingua: EN
function main() returns int32:
    var x: int32 = 3
    var y: int32 = 0
    if x > 5 then:
        y = 1
    else:
        y = 2
    return y
''', '''
#lingua: RO
funcție main() returnează int32:
    variabilă x: int32 = 3
    variabilă y: int32 = 0
    dacă x > 5 atunci:
        y = 1
    altfel:
        y = 2
    returnează y
''', '''
#lingua: FR
fonction main() retourne int32:
    var x: int32 = 3
    var y: int32 = 0
    si x > 5 then:
        y = 1
    sinon:
        y = 2
    retourne y
'''),

    ("nested_if", '''
#lingua: EN
function main() returns int32:
    var x: int32 = 10
    var y: int32 = 0
    if x > 5 then:
        if x < 20 then:
            y = 1
    return y
''', '''
#lingua: RO
funcție main() returnează int32:
    variabilă x: int32 = 10
    variabilă y: int32 = 0
    dacă x > 5 atunci:
        dacă x < 20 atunci:
            y = 1
    returnează y
''', '''
#lingua: FR
fonction main() retourne int32:
    var x: int32 = 10
    var y: int32 = 0
    si x > 5 then:
        si x < 20 then:
            y = 1
    retourne y
'''),

    ("chain_if", '''
#lingua: EN
function main() returns int32:
    var x: int32 = 2
    var y: int32 = 0
    if x == 1 then:
        y = 1
    if x == 2 then:
        y = 2
    if x == 3 then:
        y = 3
    return y
''', '''
#lingua: RO
funcție main() returnează int32:
    variabilă x: int32 = 2
    variabilă y: int32 = 0
    dacă x == 1 atunci:
        y = 1
    dacă x == 2 atunci:
        y = 2
    dacă x == 3 atunci:
        y = 3
    returnează y
''', '''
#lingua: FR
fonction main() retourne int32:
    var x: int32 = 2
    var y: int32 = 0
    si x == 1 then:
        y = 1
    si x == 2 then:
        y = 2
    si x == 3 then:
        y = 3
    retourne y
'''),

    ("call", '''
#lingua: EN
function add(a: int32, b: int32) returns int32:
    return a + b

function main() returns int32:
    var r: int32 = add(3, 4)
    return r
''', '''
#lingua: RO
funcție add(a: int32, b: int32) returnează int32:
    returnează a + b

funcție main() returnează int32:
    variabilă r: int32 = add(3, 4)
    returnează r
''', '''
#lingua: FR
fonction add(a: int32, b: int32) retourne int32:
    retourne a + b

fonction main() retourne int32:
    var r: int32 = add(3, 4)
    retourne r
'''),

    ("nested_call", '''
#lingua: EN
function add(a: int32, b: int32) returns int32:
    return a + b

function main() returns int32:
    var r: int32 = add(add(1, 2), 3)
    return r
''', '''
#lingua: RO
funcție add(a: int32, b: int32) returnează int32:
    returnează a + b

funcție main() returnează int32:
    variabilă r: int32 = add(add(1, 2), 3)
    returnează r
''', '''
#lingua: FR
fonction add(a: int32, b: int32) retourne int32:
    retourne a + b

fonction main() retourne int32:
    var r: int32 = add(add(1, 2), 3)
    retourne r
'''),

    ("const_string", '''
#lingua: EN
function main() returns Unit:
    var s: string = "hello world"
    print(s)
    return ()
''', '''
#lingua: RO
funcție main() returnează Unit:
    variabilă s: string = "salut lume"
    print(s)
    returnează ()
''', '''
#lingua: FR
fonction main() retourne Unit:
    var s: string = "bonjour le monde"
    print(s)
    retourne ()
'''),

    ("variable_int", '''
#lingua: EN
function main() returns Unit:
    var x: int32 = 42
    print(x)
    return ()
''', '''
#lingua: RO
funcție main() returnează Unit:
    variabilă x: int32 = 42
    print(x)
    returnează ()
''', '''
#lingua: FR
fonction main() retourne Unit:
    var x: int32 = 42
    print(x)
    retourne ()
'''),

    ("variable_float", '''
#lingua: EN
function main() returns Unit:
    var x: f64 = 3.14
    print(x)
    return ()
''', '''
#lingua: RO
funcție main() returnează Unit:
    variabilă x: f64 = 3.14
    print(x)
    returnează ()
''', '''
#lingua: FR
fonction main() retourne Unit:
    var x: f64 = 3.14
    print(x)
    retourne ()
'''),

    ("assign_add", '''
#lingua: EN
function main() returns int32:
    var x: int32 = 5
    x = x + 1
    return x
''', '''
#lingua: RO
funcție main() returnează int32:
    variabilă x: int32 = 5
    x = x + 1
    returnează x
''', '''
#lingua: FR
fonction main() retourne int32:
    var x: int32 = 5
    x = x + 1
    retourne x
'''),

    ("assign_sub", '''
#lingua: EN
function main() returns int32:
    var x: int32 = 10
    x = x - 3
    return x
''', '''
#lingua: RO
funcție main() returnează int32:
    variabilă x: int32 = 10
    x = x - 3
    returnează x
''', '''
#lingua: FR
fonction main() retourne int32:
    var x: int32 = 10
    x = x - 3
    retourne x
'''),

    ("assign_mul", '''
#lingua: EN
function main() returns int32:
    var x: int32 = 5
    x = x * 3
    return x
''', '''
#lingua: RO
funcție main() returnează int32:
    variabilă x: int32 = 5
    x = x * 3
    returnează x
''', '''
#lingua: FR
fonction main() retourne int32:
    var x: int32 = 5
    x = x * 3
    retourne x
'''),

    ("assign_div", '''
#lingua: EN
function main() returns int32:
    var x: int32 = 10
    x = x / 2
    return x
''', '''
#lingua: RO
funcție main() returnează int32:
    variabilă x: int32 = 10
    x = x / 2
    returnează x
''', '''
#lingua: FR
fonction main() retourne int32:
    var x: int32 = 10
    x = x / 2
    retourne x
'''),

    ("assign_mod", '''
#lingua: EN
function main() returns int32:
    var x: int32 = 10
    x = x % 3
    return x
''', '''
#lingua: RO
funcție main() returnează int32:
    variabilă x: int32 = 10
    x = x % 3
    returnează x
''', '''
#lingua: FR
fonction main() retourne int32:
    var x: int32 = 10
    x = x % 3
    retourne x
'''),
]

# German (DE) and Japanese (JA) variants: (de_source, ja_source) per program.
DE_JA = {
    "print_int": ('''
#lingua: DE
funktion main() returns Unit:
    print(42)
    gibt zurück ()
''', '''
#lingua: JA
関数 main() returns Unit:
    print(42)
    返す ()
'''),
    "print_string": ('''
#lingua: DE
funktion main() returns Unit:
    print("hallo")
    gibt zurück ()
''', '''
#lingua: JA
関数 main() returns Unit:
    print("こんにちは")
    返す ()
'''),
    "var_decl_int": ('''
#lingua: DE
funktion main() returns Unit:
    var x: int32 = 42
    print(x)
    gibt zurück ()
''', '''
#lingua: JA
関数 main() returns Unit:
    変数 x: int32 = 42
    print(x)
    返す ()
'''),
    "var_decl_float": ('''
#lingua: DE
funktion main() returns Unit:
    var x: f64 = 3.14
    print(x)
    gibt zurück ()
''', '''
#lingua: JA
関数 main() returns Unit:
    変数 x: f64 = 3.14
    print(x)
    返す ()
'''),
    "add": ('''
#lingua: DE
funktion main() returns int32:
    var a: int32 = 10
    var b: int32 = 20
    var c: int32 = a + b
    gibt zurück c
''', '''
#lingua: JA
関数 main() returns int32:
    変数 a: int32 = 10
    変数 b: int32 = 20
    変数 c: int32 = a + b
    返す c
'''),
    "sub": ('''
#lingua: DE
funktion main() returns int32:
    var a: int32 = 10
    var b: int32 = 3
    var c: int32 = a - b
    gibt zurück c
''', '''
#lingua: JA
関数 main() returns int32:
    変数 a: int32 = 10
    変数 b: int32 = 3
    変数 c: int32 = a - b
    返す c
'''),
    "mul": ('''
#lingua: DE
funktion main() returns int32:
    var a: int32 = 6
    var b: int32 = 7
    var c: int32 = a * b
    gibt zurück c
''', '''
#lingua: JA
関数 main() returns int32:
    変数 a: int32 = 6
    変数 b: int32 = 7
    変数 c: int32 = a * b
    返す c
'''),
    "div": ('''
#lingua: DE
funktion main() returns int32:
    var a: int32 = 10
    var b: int32 = 2
    var c: int32 = a / b
    gibt zurück c
''', '''
#lingua: JA
関数 main() returns int32:
    変数 a: int32 = 10
    変数 b: int32 = 2
    変数 c: int32 = a / b
    返す c
'''),
    "mod": ('''
#lingua: DE
funktion main() returns int32:
    var a: int32 = 10
    var b: int32 = 3
    var c: int32 = a % b
    gibt zurück c
''', '''
#lingua: JA
関数 main() returns int32:
    変数 a: int32 = 10
    変数 b: int32 = 3
    変数 c: int32 = a % b
    返す c
'''),
    "eq": ('''
#lingua: DE
funktion main() returns bool:
    var a: int32 = 5
    var b: int32 = 5
    var c: bool = a == b
    gibt zurück c
''', '''
#lingua: JA
関数 main() returns bool:
    変数 a: int32 = 5
    変数 b: int32 = 5
    変数 c: bool = a == b
    返す c
'''),
    "ne": ('''
#lingua: DE
funktion main() returns bool:
    var a: int32 = 5
    var b: int32 = 3
    var c: bool = a != b
    gibt zurück c
''', '''
#lingua: JA
関数 main() returns bool:
    変数 a: int32 = 5
    変数 b: int32 = 3
    変数 c: bool = a != b
    返す c
'''),
    "lt": ('''
#lingua: DE
funktion main() returns bool:
    var a: int32 = 3
    var b: int32 = 5
    var c: bool = a < b
    gibt zurück c
''', '''
#lingua: JA
関数 main() returns bool:
    変数 a: int32 = 3
    変数 b: int32 = 5
    変数 c: bool = a < b
    返す c
'''),
    "gt": ('''
#lingua: DE
funktion main() returns bool:
    var a: int32 = 5
    var b: int32 = 3
    var c: bool = a > b
    gibt zurück c
''', '''
#lingua: JA
関数 main() returns bool:
    変数 a: int32 = 5
    変数 b: int32 = 3
    変数 c: bool = a > b
    返す c
'''),
    "if_then": ('''
#lingua: DE
funktion main() returns Unit:
    var x: int32 = 10
    var y: int32 = 0
    wenn x > 5 then:
        y = 1
    gibt zurück y
''', '''
#lingua: JA
関数 main() returns Unit:
    変数 x: int32 = 10
    変数 y: int32 = 0
    もし x > 5 なら:
        y = 1
    返す y
'''),
    "if_else": ('''
#lingua: DE
funktion main() returns int32:
    var x: int32 = 3
    var y: int32 = 0
    wenn x > 5 then:
        y = 1
    sonst:
        y = 2
    gibt zurück y
''', '''
#lingua: JA
関数 main() returns int32:
    変数 x: int32 = 3
    変数 y: int32 = 0
    もし x > 5 なら:
        y = 1
    そうでなければ:
        y = 2
    返す y
'''),
    "nested_if": ('''
#lingua: DE
funktion main() returns int32:
    var x: int32 = 10
    var y: int32 = 0
    wenn x > 5 then:
        wenn x < 20 then:
            y = 1
    gibt zurück y
''', '''
#lingua: JA
関数 main() returns int32:
    変数 x: int32 = 10
    変数 y: int32 = 0
    もし x > 5 なら:
        もし x < 20 なら:
            y = 1
    返す y
'''),
    "chain_if": ('''
#lingua: DE
funktion main() returns int32:
    var x: int32 = 2
    var y: int32 = 0
    wenn x == 1 then:
        y = 1
    wenn x == 2 then:
        y = 2
    wenn x == 3 then:
        y = 3
    gibt zurück y
''', '''
#lingua: JA
関数 main() returns int32:
    変数 x: int32 = 2
    変数 y: int32 = 0
    もし x == 1 なら:
        y = 1
    もし x == 2 なら:
        y = 2
    もし x == 3 なら:
        y = 3
    返す y
'''),
    "call": ('''
#lingua: DE
funktion add(a: int32, b: int32) returns int32:
    gibt zurück a + b

funktion main() returns int32:
    var r: int32 = add(3, 4)
    gibt zurück r
''', '''
#lingua: JA
関数 add(a: int32, b: int32) returns int32:
    返す a + b

関数 main() returns int32:
    変数 r: int32 = add(3, 4)
    返す r
'''),
    "nested_call": ('''
#lingua: DE
funktion add(a: int32, b: int32) returns int32:
    gibt zurück a + b

funktion main() returns int32:
    var r: int32 = add(add(1, 2), 3)
    gibt zurück r
''', '''
#lingua: JA
関数 add(a: int32, b: int32) returns int32:
    返す a + b

関数 main() returns int32:
    変数 r: int32 = add(add(1, 2), 3)
    返す r
'''),
    "const_string": ('''
#lingua: DE
funktion main() returns Unit:
    var s: string = "hallo Welt"
    print(s)
    gibt zurück ()
''', '''
#lingua: JA
関数 main() returns Unit:
    変数 s: string = "こんにちは世界"
    print(s)
    返す ()
'''),
    "variable_int": ('''
#lingua: DE
funktion main() returns Unit:
    var x: int32 = 42
    print(x)
    gibt zurück ()
''', '''
#lingua: JA
関数 main() returns Unit:
    変数 x: int32 = 42
    print(x)
    返す ()
'''),
    "variable_float": ('''
#lingua: DE
funktion main() returns Unit:
    var x: f64 = 3.14
    print(x)
    gibt zurück ()
''', '''
#lingua: JA
関数 main() returns Unit:
    変数 x: f64 = 3.14
    print(x)
    返す ()
'''),
    "assign_add": ('''
#lingua: DE
funktion main() returns int32:
    var x: int32 = 5
    x = x + 1
    gibt zurück x
''', '''
#lingua: JA
関数 main() returns int32:
    変数 x: int32 = 5
    x = x + 1
    返す x
'''),
    "assign_sub": ('''
#lingua: DE
funktion main() returns int32:
    var x: int32 = 10
    x = x - 3
    gibt zurück x
''', '''
#lingua: JA
関数 main() returns int32:
    変数 x: int32 = 10
    x = x - 3
    返す x
'''),
    "assign_mul": ('''
#lingua: DE
funktion main() returns int32:
    var x: int32 = 5
    x = x * 3
    gibt zurück x
''', '''
#lingua: JA
関数 main() returns int32:
    変数 x: int32 = 5
    x = x * 3
    返す x
'''),
    "assign_div": ('''
#lingua: DE
funktion main() returns int32:
    var x: int32 = 10
    x = x / 2
    gibt zurück x
''', '''
#lingua: JA
関数 main() returns int32:
    変数 x: int32 = 10
    x = x / 2
    返す x
'''),
    "assign_mod": ('''
#lingua: DE
funktion main() returns int32:
    var x: int32 = 10
    x = x % 3
    gibt zurück x
''', '''
#lingua: JA
関数 main() returns int32:
    変数 x: int32 = 10
    x = x % 3
    返す x
'''),
}

def dump_ast_canonical(path: Path) -> str:
    result = subprocess.run(
        [str(LOC), "dump-ast", "--canonical", str(path)],
        capture_output=True,
        timeout=30,
    )
    if result.returncode != 0:
        raise RuntimeError(f"loc dump-ast failed for {path}: {result.stderr.decode('utf-8', 'replace')}")
    return result.stdout.decode("utf-8")

def canonicalize_names(json_text: str) -> str:
    sym_counter = [0]
    str_counter = [0]
    sym_map = {}
    str_map = {}

    def canon(name: str) -> str:
        if name not in sym_map:
            sym_counter[0] += 1
            sym_map[name] = f"symbol_{sym_counter[0]}"
        return sym_map[name]

    def canon_str(s: str) -> str:
        str_counter[0] += 1
        return f"STR_{str_counter[0]}"

    def repl_ident(m):
        return f'"name":"{canon(m.group(1))}"'

    def repl_str(m):
        return f'"value":"{canon_str(m.group(1))}"'

    text = re.sub(r'"name":"([^"]*)"', repl_ident, json_text)
    text = re.sub(r'"lit_kind":"string","value":"([^"]*)"', repl_str, text)
    text = re.sub(r'"pack":"([^"]*)"', r'"pack":"symbol_lang"', text)
    return text

def main():
    files = []
    for name, en, ro, fr in PROGRAMS:
        workdir = Path("tests/parity/gen")
        workdir.mkdir(parents=True, exist_ok=True)
        variants = [("en", en), ("ro", ro), ("fr", fr)]
        if name in DE_JA:
            de, ja = DE_JA[name]
            variants += [("de", de), ("ja", ja)]
        for lang, src in variants:
            p = workdir / f"{name}_{lang}.lo"
            p.write_text(src, encoding="utf-8")
            files.append(p)

    hashes = {}
    for f in files:
        full = REPO_ROOT / f
        rel = f
        raw = dump_ast_canonical(full)
        canon = canonicalize_names(raw)
        h = hashlib.sha256(canon.encode("utf-8")).hexdigest()
        hashes[str(f)] = h
        print(f"{rel}: {h}")

    by_group = {}
    for f, h in hashes.items():
        name = Path(f).stem.rsplit("_", 1)[0]
        by_group.setdefault(name, []).append(h)

    all_match = True
    for name, hs in by_group.items():
        if all(h == hs[0] for h in hs):
            print(f"  OK: {name} ({len(hs)} variants identical)")
        else:
            print(f"  FAIL: {name} hashes differ: {hs}")
            all_match = False

    print(f"\nTotal variants: {len(hashes)}")
    print(f"Groups passing: {sum(1 for hs in by_group.values() if all(h == hs[0] for h in hs))}/{len(by_group)}")

    return 0 if all_match else 1

if __name__ == "__main__":
    sys.exit(main())