#!/usr/bin/env python3
"""
End-to-end checks for lofmt (formatter), lopm (package manager),
lolsp (language server) in spec-0.1.

Runs the built binaries on temporary packages/files and verifies observable
behavior. No network. See README + docs/proof.md.
"""
import json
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
    p = BIN / name
    return p

LOFMT = exe("lofmt")
LOPM = exe("lopm")
LOLSP = exe("lolsp")

errors = 0
checks = 0

def expect(condition, name, detail=""):
    global errors, checks
    checks += 1
    if condition:
        print(f"  OK: {name}")
    else:
        errors += 1
        print(f"  FAIL: {name} {detail[:300]}")

def run(tool, args, cwd=None, input_bytes=None):
    proc = subprocess.run(
        [str(tool), *args],
        capture_output=True,
        timeout=60,
        cwd=cwd or REPO_ROOT,
    )
    return proc.returncode, (proc.stdout + proc.stderr).decode("utf-8", "replace")

# ---------------- lofmt ----------------
def test_lofmt():
    print("== lofmt ==")
    workroot = Path(tempfile.mkdtemp(prefix="loc-lofmt-test-"))
    try:
        src = workroot / "test.lo"
        messy = (
            "#lingua: EN   \n\n\nfunction main() returns Unit:   \n"
            "    print(\"x\")  \n\n\n\n"
        )
        src.write_bytes(messy.encode("utf-8"))

        rc, out = run(LOFMT, [str(src), "--check"])
        expect(rc != 0 and "DIFF" in out, "lofmt --check rejects messy", out)

        rc, out = run(LOFMT, [str(src)])
        expect(rc == 0, "lofmt formats", out)

        text = src.read_bytes().decode("utf-8")
        expect("   \n" not in text, "trailing whitespace removed")
        expect(not text.startswith("\n"), "leading blank lines removed")
        expect(text.endswith("\n") and not text.endswith("\n\n"), "single trailing newline")
        expect("\n    print(\"x\")\n" in text, "leading indentation preserved")
        expect("\r" not in text, "CRLF normalized")

        rc, out = run(LOFMT, [str(src), "--check"])
        expect(rc == 0 and "OK" in out, "lofmt --check passes after format", out)

        rc, out = run(LOFMT, [str(src), "--ast", "--check"])
        expect(rc == 0, "lofmt --ast --check passes", out)

        bad = workroot / "bad.lo"
        bad.write_bytes(b"#lingua: EN\nfunction main(:\n")
        rc, out = run(LOFMT, [str(bad), "--ast"])
        expect(rc != 0, "lofmt --ast rejects unparseable source", out)

        bom = workroot / "bom.lo"
        bom.write_bytes(b"\xef\xbb\xbf#lingua: EN\n")
        rc, out = run(LOFMT, [str(bom), "--ast"])
        expect(rc != 0, "lofmt --ast rejects BOM source", out)
    finally:
        shutil.rmtree(workroot, ignore_errors=True)

# ---------------- lopm ----------------
def test_lopm():
    print("== lopm ==")
    workroot = Path(tempfile.mkdtemp(prefix="loc-lopm-test-"))
    try:
        rc, out = run(LOPM, ["init", "my-package"], cwd=workroot)
        expect(rc == 0, "lopm init", out)
        pkg = workroot / "my-package"
        expect((pkg / "loc.toml").exists(), "loc.toml created")
        expect((pkg / "src" / "main.lo").exists(), "src/main.lo created")
        expect((pkg / "tests").is_dir(), "tests/ created")
        expect((pkg / "src" / "main.lo").read_bytes()[:1] != b"\xef", "BOM-free source")

        rc, out = run(LOPM, ["check"], cwd=pkg)
        expect(rc == 0, "lopm check", out)

        rc, out = run(LOPM, ["version"])
        expect(rc == 0 and "lopm" in out, "lopm version", out)

        # Package signing (PKG-029 extension): keygen before publish so that
        # the staged package is signed.
        rc, out = run(LOPM, ["keygen"], cwd=pkg)
        expect(rc == 0 and (pkg / "lopm-key.pk8").exists() and (pkg / "lopm-key.pub").exists(),
               "lopm keygen", out)

        rc, out = run(LOPM, ["publish"], cwd=pkg)
        expect(rc == 0, "lopm publish", out)
        staged = pkg / ".lopm-packages" / "my-package-0.1.0"
        expect(staged.is_dir(), "publish staged local package")
        expect((staged / "loc.toml").exists(), "package loc.toml")
        expect((staged / "src" / "main.lo").exists(), "package src/main.lo")
        expect((staged / "CHECKSUMS.sha256").exists(), "publish wrote checksums")
        expect((staged / "CHECKSUMS.sha256.sig").exists(), "publish wrote signature")
        expect("staged locally" in out, "honest publish message", out)

        rc, out = run(LOPM, ["verify", str(staged)], cwd=pkg)
        expect(rc == 0 and "Signature verified" in out, "verify signed package", out)

        # Tampering must be rejected (checksums) - fail closed.
        main_lo = staged / "src" / "main.lo"
        original = main_lo.read_bytes()
        main_lo.write_bytes(original + b"// tampered\n")
        rc, out = run(LOPM, ["verify", str(staged)], cwd=pkg)
        expect(rc != 0 and "checksum mismatch" in out, "verify rejects tampered file", out)
        main_lo.write_bytes(original)

        # invalid package checks fail
        bad = workroot / "bad"
        (bad / "src").mkdir(parents=True)
        (bad / "loc.toml").write_text('[package]\nname = "x"\nversion = "not-semver"\n', encoding="utf-8")
        rc, out = run(LOPM, ["check"], cwd=bad)
        expect(rc != 0 and "semver" in out, "lopm check rejects bad version", out)

        # local directory install into consumer/vendor
        consumer = workroot / "consumer"
        consumer.mkdir()
        rc, out = run(LOPM, ["install", str(pkg)], cwd=consumer)
        expect(rc == 0, "lopm install <local-dir>", out)
        installed = consumer / "vendor" / "my-package"
        expect(installed.is_dir(), "vendor/my-package created")
        expect((installed / "loc.toml").exists(), "installed loc.toml")

        rc, out = run(LOPM, ["list", "--vendor"], cwd=consumer)
        expect(rc == 0 and "my-package" in out, "lopm list --vendor", out)

        # Signed install: verifies the signature via --pubkey.
        shutil.rmtree(consumer / "vendor", ignore_errors=True)
        rc, out = run(LOPM, ["install", str(staged), "--pubkey", str(pkg / "lopm-key.pub")], cwd=consumer)
        expect(rc == 0 and "Signature verified" in out, "install verifies signature", out)

        # remote registry not implemented
        rc, out = run(LOPM, ["install"], cwd=consumer)
        expect(rc != 0 and "not implemented" in out.lower() or "remote" in out.lower(), "remote install rejected honestly", out)
    finally:
        shutil.rmtree(workroot, ignore_errors=True)

# ---------------- lolsp ----------------
def send(proc, msg):
    body = json.dumps(msg).encode("utf-8")
    proc.stdin.write(b"Content-Length: " + str(len(body)).encode() + b"\r\n\r\n" + body)
    proc.stdin.flush()

def read_msg(proc):
    headers = {}
    while True:
        line = proc.stdout.readline().decode("utf-8")
        if not line:
            return None
        line = line.strip()
        if not line:
            break
        if ":" in line:
            k, v = line.split(":", 1)
            headers[k.strip().lower()] = v.strip()
    n = int(headers.get("content-length", "0"))
    if n == 0:
        return None
    return json.loads(proc.stdout.read(n).decode("utf-8"))

def test_lolsp():
    print("== lolsp ==")
    src_text = (
        "#lingua: EN\n"
        "function add(a: int32, b: int32) returns int32:\n"
        "    return a + b\n\n"
        "function main() returns Unit:\n"
        "    var total = add(1, 2)\n"
        "    print(total)   \n"
        "    return Unit\n"
    )
    proc = subprocess.Popen([str(LOLSP)], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    try:
        uri = "file:///test.lo"

        send(proc, {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}})
        m = read_msg(proc)
        caps = m["result"]["capabilities"]
        expect(caps.get("documentFormattingProvider"), "formattingProvider advertised")
        expect(caps.get("hoverProvider"), "hoverProvider advertised")
        expect(caps.get("definitionProvider"), "definitionProvider advertised")
        expect(caps.get("completionProvider"), "completionProvider advertised")
        expect(caps.get("diagnosticProvider"), "diagnosticProvider advertised")
        expect(caps.get("renameProvider"), "renameProvider advertised")

        send(proc, {"jsonrpc": "2.0", "method": "initialized", "params": {}})
        send(proc, {"jsonrpc": "2.0", "method": "textDocument/didOpen",
                    "params": {"textDocument": {"uri": uri, "text": src_text}}})
        diag = read_msg(proc)
        expect(diag["method"] == "textDocument/publishDiagnostics", "didOpen diagnostics published")
        expect(diag["params"]["diagnostics"] == [], "clean source no diagnostics", json.dumps(diag))

        req = [10]
        def query(method, params_extra=None, req_id=None):
            req[0] += 1
            rid = req_id if req_id is not None else req[0]
            params = {"textDocument": {"uri": uri}}
            params.update(params_extra or {})
            send(proc, {"jsonrpc": "2.0", "id": rid, "method": method, "params": params})
            return read_msg(proc)

        m = query("textDocument/completion", {"position": {"line": 0, "character": 0}})
        labels = [c["label"] for c in m["result"]]
        for wanted in ["print", "match", "async", "await", "spawn", "len", "concat", "db_select"]:
            expect(wanted in labels, f"completion includes {wanted}")

        m = query("textDocument/hover", {"position": {"line": 5, "character": 9}})
        hover = m["result"]["contents"]["value"]
        expect("var total" in hover or "**total**" in hover or "total" in hover, "hover returns local symbol", hover)

        m = query("textDocument/hover", {"position": {"line": 1, "character": 9}})
        hover = m["result"]["contents"]["value"]
        expect("function add(" in hover, "hover returns function signature", hover)

        m = query("textDocument/definition", {"position": {"line": 5, "character": 10}})
        loc = m["result"]
        expect(loc and loc["range"]["start"]["line"] == 5, "definition finds var", json.dumps(loc))

        m = query("textDocument/definition", {"position": {"line": 5, "character": 18}})
        loc = m["result"]
        expect(loc and loc["range"]["start"]["line"] == 1, "definition finds function", json.dumps(loc))

        m = query("textDocument/prepareRename", {"position": {"line": 5, "character": 10}})
        prep = m["result"]
        expect(prep and prep.get("placeholder") == "total", "prepareRename returns placeholder", json.dumps(prep))

        m = query("textDocument/rename", {"position": {"line": 5, "character": 10}, "newName": "suma"})
        edit = m["result"]
        changes = edit["changes"][uri]
        expect(len(changes) == 2, "rename edits both occurrences of total", json.dumps(edit))
        expect(all(e["newText"] == "suma" for e in changes), "rename edits use the new name")

        m = query("textDocument/rename", {"position": {"line": 0, "character": 0}, "newName": "x"})
        expect(m["result"] is None, "rename outside a word returns null")

        # Unicode-aware rename: Romanian identifier with diacritics.
        uri2 = "file:///test-ro.lo"
        ro_text = (
            "#lingua: RO\n"
            "funcție main() returnează Unit:\n"
            "    variabilă numără = 1\n"
            "    print(numără)\n"
            "    returnează ()\n"
        )
        send(proc, {"jsonrpc": "2.0", "method": "textDocument/didOpen",
                    "params": {"textDocument": {"uri": uri2, "text": ro_text}}})
        read_msg(proc)  # diagnostics notification
        send(proc, {"jsonrpc": "2.0", "id": 99, "method": "textDocument/rename",
                    "params": {"textDocument": {"uri": uri2},
                               "position": {"line": 2, "character": 16},
                               "newName": "contor"}})
        m = read_msg(proc)
        changes = m["result"]["changes"][uri2]
        expect(len(changes) == 2, "rename handles non-ASCII identifiers", json.dumps(m))

        m = query("textDocument/formatting", {"options": {}})
        edits = m["result"]
        expect(isinstance(edits, list) and len(edits) == 1, "formatting returns full-document edit")
        new_text = edits[0]["newText"]
        expect("   \n" not in new_text, "formatting trims trailing whitespace", new_text)

        # diagnostics for bad source
        send(proc, {"jsonrpc": "2.0", "method": "textDocument/didOpen",
                    "params": {"textDocument": {"uri": "file:///bad.lo", "text": "#lingua: EN\nfunction main(:\n"}}})
        diag = read_msg(proc)
        expect(diag["params"]["diagnostics"], "diagnostics on invalid source", json.dumps(diag))

        send(proc, {"jsonrpc": "2.0", "id": 99, "method": "shutdown", "params": {}})
        read_msg(proc)
    finally:
        proc.terminate()

def main() -> int:
    test_lofmt()
    test_lopm()
    test_lolsp()
    print(f"\n{checks} checks, {errors} failure(s)")
    return 1 if errors else 0

if __name__ == "__main__":
    sys.exit(main())
