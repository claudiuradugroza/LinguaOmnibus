#!/usr/bin/env python3
"""
End-to-end checks for `linguadb` embedded persistent database (SPEC-08 subset).

CLI coverage + library transaction/concurrency tests run separately via
`cargo test -p linguadb`. No network. Honest scope documented in
impl/linguadb/src/lib.rs.
"""
import os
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

LINGUADB = exe("linguadb")

def run(args, db):
    env = os.environ.copy()
    env["LINGUADB_DIR"] = db
    p = subprocess.run(
        [str(LINGUADB), *args],
        capture_output=True,
        timeout=30,
        env=env,
        cwd=REPO_ROOT,
    )
    return (
        p.returncode,
        p.stdout.decode("utf-8", "replace").strip(),
        p.stderr.decode("utf-8", "replace").strip(),
    )

def main() -> int:
    tmp = tempfile.mkdtemp(prefix="linguadb-test-")
    db = os.path.join(tmp, "data")
    checks = 0
    failures = 0

    def expect(condition, name, detail=""):
        nonlocal checks, failures
        checks += 1
        if condition:
            print(f"  OK: {name}")
        else:
            failures += 1
            print(f"  FAIL: {name} {str(detail)[:300]}")

    try:
        rc, out, err = run(["version"], db)
        expect(rc == 0 and "linguadb" in out, "version", err)

        rc, out, err = run(["create", "users", "id:Integer,name:String,age:Integer"], db)
        expect(rc == 0, "create table", err)

        rc, out, err = run(["insert", "users", 'id=1,name="Alice",age=30'], db)
        expect(rc == 0, "insert quoted", err + out)
        rc, out, err = run(["insert", "users", "id=2,name=Bob,age=25"], db)
        expect(rc == 0, "insert bareword", err + out)
        rc, out, err = run(["insert", "users", "id=3,name=Carol,age=40"], db)
        expect(rc == 0, "insert third", err + out)

        rc, out, err = run(["insert", "users", "id=x,name=Bad,age=1"], db)
        expect(rc != 0 and "type mismatch" in (err + out), "reject integer type mismatch", err + out)
        rc, out, err = run(["insert", "users", "id=4,name=Dave"], db)
        expect(rc != 0, "reject missing column", err + out)
        rc, out, err = run(["insert", "users", "id=4,name=Dave,age=1,extra=x"], db)
        expect(rc != 0, "reject unknown column", err + out)

        rc, out, err = run(["select", "users"], db)
        expect(rc == 0 and "Alice" in out and "Bob" in out and "Carol" in out, "select all", out + err)
        expect("(3 row(s))" in out, "row count", out)

        rc, out, err = run(["select", "users", "id = 1"], db)
        expect(rc == 0 and "Alice" in out and "Bob" not in out, "WHERE eq", out + err)
        rc, out, err = run(["select", "users", "id > 1"], db)
        expect("Alice" not in out and "Bob" in out and "Carol" in out, "WHERE gt", out)
        rc, out, err = run(["select", "users", "id != 1 AND name = Bob"], db)
        expect("Bob" in out and "Carol" not in out, "WHERE AND", out)
        rc, out, err = run(["select", "users", "id = 1 OR id = 3"], db)
        expect("Alice" in out and "Carol" in out and "Bob" not in out, "WHERE OR", out)
        rc, out, err = run(["select", "users", "(id = 1 OR id = 2) AND name = Bob"], db)
        expect("Bob" in out and "Alice" not in out, "WHERE parens", out)
        rc, out, err = run(["select", "users", "age >= 30 AND age < 40"], db)
        expect("Alice" in out and "Carol" not in out, "WHERE numeric range", out)
        rc, out, err = run(["select", "users", "name = 'Alice'"], db)
        expect("Alice" in out, "WHERE single-quoted value", out)

        rc, out, err = run(["update", "users", "name=Alicia", "id = 1"], db)
        expect(rc == 0 and "Updated 1 row(s)" in out, "update one", err + out)
        rc, out, err = run(["select", "users", "id = 1"], db)
        expect("Alicia" in out, "update applied", out)
        rc, out, err = run(["update", "users", "age=99"], db)
        expect("Updated 3 row(s)" in out, "update all", out)
        rc, out, err = run(["update", "users", "age=abc", "id = 1"], db)
        expect(rc != 0, "reject invalid update type", err + out)
        rc, out, err = run(["update", "users", "name=X", "id = 999"], db)
        expect(rc == 0 and "Updated 0 row(s)" in out, "update no match", out)

        rc, out, err = run(["delete", "users", "id = 999"], db)
        expect("Deleted 0 row(s)" in out, "delete no match", out)
        rc, out, err = run(["delete", "users", "id = 2"], db)
        expect("Deleted 1 row(s)" in out, "delete one", out + err)
        rc, out, err = run(["select", "users", "id = 2"], db)
        expect("(0 row(s))" in out, "delete applied", out)

        # persistence across restart
        rc, out, err = run(["select", "users", "name = Alicia"], db)
        expect("Alicia" in out, "persistence restart read", out + err)

        # Unicode
        rc, out, err = run(["insert", "users", 'id=5,name="你好，مرحبا",age=1'], db)
        expect(rc == 0, "insert unicode", err + out)
        rc, out, err = run(["select", "users", "id = 5"], db)
        expect("你好，مرحبا" in out, "unicode roundtrip", out)

        rc, out, err = run(["schema", "users"], db)
        expect(rc == 0 and "id\tInteger" in out, "schema", out + err)
        rc, out, err = run(["tables"], db)
        expect(rc == 0 and "users" in out, "tables list", out)

        rc, out, err = run(["select", "users", "bogus = 1"], db)
        expect(rc != 0, "reject unknown condition column", err + out)
        rc, out, err = run(["select", "users", "id = "], db)
        expect(rc != 0, "reject malformed condition", err + out)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)

    print(f"\n{checks} checks, {failures} failure(s)")
    return 1 if failures else 0

if __name__ == "__main__":
    sys.exit(main())
