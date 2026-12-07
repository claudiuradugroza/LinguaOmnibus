#!/usr/bin/env python3
"""
End-to-end checks for `lodoc` doc generator.

Doc comments (LEX-084 `///`, `/** */`), Markdown rendering, `--output`,
Bidi stripping (LEX-085) + `--preserve-bidi`, BOM/UTF-8 hygiene,
multi-language keyword recognition.
"""
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
BIN = REPO_ROOT / "impl" / "target" / "release"

def exe(name: str) -> Path:
    p = BIN / f"{name}.exe"
    if p.exists():
        return p
    return BIN / name

LODOC = exe("lodoc")

errors = 0
checks = 0

def expect(condition, name, detail=""):
    global errors, checks
    checks += 1
    if condition:
        print(f"  OK: {name}")
    else:
        errors += 1
        print(f"  FAIL: {name} {str(detail)[:300]}")

def run(args):
    p = subprocess.run([str(LODOC), *args], capture_output=True, timeout=60, cwd=REPO_ROOT)
    return p.returncode, p.stdout.decode("utf-8", "replace"), p.stderr.decode("utf-8", "replace")

def main() -> int:
    workroot = Path(tempfile.mkdtemp(prefix="loc-lodoc-test-"))
    try:
        src = workroot / "sample.lo"
        src.write_bytes(
            b"#lingua: EN\n"
            b"/// Add two numbers.\n/// Returns the sum.\n"
            b"function add(a: int32, b: int32) returns int32:\n    return a + b\n\n"
            b"/** Greeting doc.\n * More detail.\n */\n"
            b"pub function main() returns Unit:\n    return Unit\n\n"
            b"/// Color choice.\nenum Color:\n    Red\n\n"
            b"/// A user record.\nstruct User:\n    name: string\n\n"
            b"/// Undocumented check\n// regular comment between doc and decl\n"
            b"function documented() returns Unit:\n    return Unit\n"
        )

        rc, out, err = run([str(src)])
        expect(rc == 0, "lodoc renders", err)
        expect("# Documentation for" in out, "title")
        expect("## Functions" in out, "functions section")
        expect("### `add`" in out, "add heading")
        expect("function add(a: int32, b: int32) returns int32" in out, "add signature")
        expect("Add two numbers." in out and "Returns the sum." in out, "line doc content")
        expect("### `main`" in out, "pub main")
        expect("Greeting doc." in out and "More detail." in out, "block doc content")
        expect("## Enums" in out and "### `Color`" in out, "enum doc")
        expect("## Structs" in out and "### `User`" in out, "struct doc")
        expect("### `documented`" in out, "doc separated by regular comment")

        # no docs
        empty = workroot / "empty.lo"
        empty.write_bytes(b"#lingua: EN\nfunction main() returns Unit:\n    return Unit\n")
        rc, out, err = run([str(empty)])
        expect("No documented declarations found." in out, "no docs message", out)

        # output dir
        outdir = workroot / "docs"
        rc, out, err = run([str(src), "--output", str(outdir)])
        expect(rc == 0 and (outdir / "sample.md").exists(), "--output writes md", err + out)
        written = (outdir / "sample.md").read_bytes().decode("utf-8")
        expect("Add two numbers." in written, "written content")
        expect(not (outdir / "sample.md").read_bytes().startswith(b"\xEF\xBB\xBF"), "BOM-free output")

        # Bidi strip + preserve
        bidi_char = "‮"
        bidi = workroot / "bidi.lo"
        bidi_content = "#lingua: EN\n/// " + bidi_char + "evil\nfunction x() returns Unit:\n    return Unit\n"
        bidi.write_bytes(bidi_content.encode("utf-8"))
        rc, out, err = run([str(bidi), "--output", str(workroot / "plain")])
        plain = (workroot / "plain" / "bidi.md").read_bytes().decode("utf-8")
        expect(bidi_char not in plain, "Bidi stripped by default (LEX-085)")
        rc, out, err = run([str(bidi), "--output", str(workroot / "keep"), "--preserve-bidi"])
        keep = (workroot / "keep" / "bidi.md").read_bytes().decode("utf-8")
        expect(bidi_char in keep, "Bidi kept with --preserve-bidi")

        # BOM + invalid UTF-8 rejected
        bom = workroot / "bom.lo"
        bom.write_bytes(b"\xef\xbb\xbf#lingua: EN\nfunction main() returns Unit:\n    return Unit\n")
        rc, out, err = run([str(bom)])
        expect(rc != 0, "reject BOM source", err + out)
        bad = workroot / "bad.lo"
        bad.write_bytes(b"#lingua: EN\nfunction main() returns Unit:\n    return Unit\n\xff\xfe")
        rc, out, err = run([str(bad)])
        expect(rc != 0, "reject invalid UTF-8", err + out)

        # multilingual keyword recognition
        ro = workroot / "ro.lo"
        ro.write_bytes(
            "#lingua: RO\n/// Adaugă numere.\nfuncție adauga(a: int32) returnează int32:\n    returnează a\n".encode("utf-8")
        )
        rc, out, err = run([str(ro)])
        expect("### `adauga`" in out and "Adaugă numere." in out, "RO doc-comment + keyword", out + err)

        fr = workroot / "fr.lo"
        fr.write_bytes(
            "#lingua: FR\n/// Salut.\nfonction saluer() retourne Unit:\n    retourne\n".encode("utf-8")
        )
        rc, out, err = run([str(fr)])
        expect("### `saluer`" in out or "### `saluer`" in out, "FR keyword", out + err)
    finally:
        shutil.rmtree(workroot, ignore_errors=True)

    print(f"\n{checks} checks, {errors} failure(s)")
    return 1 if errors else 0

if __name__ == "__main__":
    sys.exit(main())
