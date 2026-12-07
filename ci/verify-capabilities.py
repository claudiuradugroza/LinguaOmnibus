#!/usr/bin/env python3
"""
Verify SPEC-11 capability checking (opt-in `--sandbox` + `--capabilities`,
`[capabilities]` in lopm.toml). Default mode remains permissive.
"""
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOC = REPO_ROOT / "impl" / "target" / "release" / "loc.exe"
if not LOC.exists():
    LOC = REPO_ROOT / "impl" / "target" / "release" / "loc"

CAPABILITIES = ["io", "database", "network", "filesystem", "quantum"]

errors = 0
checks = 0


def run_check(file: Path, sandbox=False, caps="", extra=None, cwd=None):
    args = [str(LOC), "check", str(file)]
    if sandbox:
        args.append("--sandbox")
    if caps:
        args.extend(["--capabilities", caps])
    proc = subprocess.run(
        args + (extra or []),
        capture_output=True,
        text=True,
        timeout=60,
        cwd=cwd or REPO_ROOT,
    )
    return proc.returncode, (proc.stdout + proc.stderr).strip()


def expect(condition, name, detail=""):
    global errors, checks
    checks += 1
    if condition:
        print(f"  OK: {name}")
    else:
        errors += 1
        print(f"  FAIL: {name} {detail}")


def expect_denied(rc, out, name):
    expect(rc != 0 and "E0401" in out, name, out[-300:])


def expect_ok(rc, out, name):
    expect(rc == 0, name, out[-300:])


def main() -> int:
    hello = REPO_ROOT / "examples" / "hello-world" / "hello-en.lo"
    database = REPO_ROOT / "examples" / "database" / "database-en.lo"
    quantum = REPO_ROOT / "examples" / "quantum" / "quantum-en.lo"

    # 1. Default (no sandbox) remains permissive.
    rc, out = run_check(hello)
    expect_ok(rc, out, "default mode: hello-world checks without sandbox")

    # 2. Sandbox default-deny for print (io).
    rc, out = run_check(hello, sandbox=True)
    expect_denied(rc, out, "sandbox: print requires io")

    # 3. Grant io.
    rc, out = run_check(hello, sandbox=True, caps="io")
    expect_ok(rc, out, "sandbox + io: hello-world OK")

    # 4. Wrong capability does not help.
    rc, out = run_check(hello, sandbox=True, caps="quantum")
    expect_denied(rc, out, "sandbox + quantum only: print still denied")

    # 5. Comma-separated + multiple capabilities.
    rc, out = run_check(database, sandbox=True, caps="database")
    expect_denied(rc, out, "sandbox + database only: print io still denied")
    rc, out = run_check(database, sandbox=True, caps="database,io")
    expect_ok(rc, out, "sandbox + database,io: database OK")

    # 6. Quantum effect + operations.
    rc, out = run_check(quantum, sandbox=True, caps="quantum")
    expect_denied(rc, out, "sandbox + quantum only: print io still denied")
    rc, out = run_check(quantum, sandbox=True, caps="quantum,io")
    expect_ok(rc, out, "sandbox + quantum,io: quantum OK")

    # 7. lopm.toml [capabilities] grants + CLI merge.
    workroot = Path(tempfile.mkdtemp(prefix="loc-cap-test-"))
    try:
        local = workroot / hello.name
        shutil.copy2(hello, local)
        (workroot / "lopm.toml").write_text(
            "[capabilities]\nio = true\nquantum = false\nnetwork = true\n",
            encoding="utf-8",
        )
        rc, out = run_check(local, sandbox=True)
        expect_ok(rc, out, "sandbox: lopm.toml [capabilities] io=true grants")
        # CLI adds another grant.
        rc, out = run_check(local, sandbox=True, caps="database")
        expect_ok(rc, out, "sandbox: CLI --capabilities merges with lopm.toml")
    finally:
        shutil.rmtree(workroot, ignore_errors=True)

    print(f"\n{checks} checks, {errors} failure(s)")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
