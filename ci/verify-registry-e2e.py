#!/usr/bin/env python3
"""End-to-end test for the public package registry (loregistry + lopm).

Starts a loregistry instance on a test port, publishes a test package with
`lopm publish --registry --token`, installs it with `lopm install --registry
--pubkey`, and verifies the installed package checks out with `lopm check`.

Validates the full registry protocol end-to-end:
- PUT publish with bearer token + X-LOPM-Signature
- GET download with X-LOPM-Signature header verification
- /index.json listing
- Signature verification on install
"""
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOPM = REPO_ROOT / "impl" / "target" / "release" / "lopm.exe"
if not LOPM.exists():
    LOPM = REPO_ROOT / "impl" / "target" / "release" / "lopm"
LOREGISTRY = REPO_ROOT / "impl" / "target" / "release" / "loregistry.exe"
if not LOREGISTRY.exists():
    LOREGISTRY = REPO_ROOT / "impl" / "target" / "release" / "loregistry"


def run(cmd, **kwargs):
    kwargs.setdefault("timeout", 30)
    kwargs.setdefault("stdin", subprocess.DEVNULL)
    return subprocess.run(cmd, capture_output=True, text=True, **kwargs)


def main() -> int:
    if not LOPM.exists() or not LOREGISTRY.exists():
        print("lopm or loregistry binary missing; build them first:")
        print("  cargo build --release -p lopm -p loregistry")
        return 1

    errors = 0
    with tempfile.TemporaryDirectory(prefix="loregistry-e2e-") as td:
        td = Path(td)
        registry_root = td / "registry"
        pkg_dir = td / "test-pkg"
        installed_root = td / "vendor"

        # 1. Start loregistry
        registry_proc = subprocess.Popen(
            [str(LOREGISTRY), "serve", "--root", str(registry_root),
             "--addr", "127.0.0.1:18422", "--token", "test-token"],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        )
        try:
            # Wait for server to be ready
            ready = False
            for _ in range(100):
                r = run(["python3", "-c",
                         "import urllib.request; "
                         "urllib.request.urlopen('http://127.0.0.1:18422/')"])
                if r.returncode == 0:
                    ready = True
                    break
                time.sleep(0.1)
            if not ready:
                print("FAIL: loregistry did not start")
                out, err = registry_proc.communicate()
                print(err.decode(errors="replace"))
                return 1

            # 2. Create a test package
            (pkg_dir / "src").mkdir(parents=True)
            (pkg_dir / "tests").mkdir(parents=True)
            (pkg_dir / "loc.toml").write_text(
                '[package]\nname = "test-pkg"\nversion = "0.1.0"\n'
                'description = "E2E test package"\nlicense = "Apache-2.0"\n'
                'authors = []\n\n[dependencies]\n\n[pons]\ndefault_lang = "en"\nlanguages = ["en"]\n',
                encoding="utf-8",
            )
            (pkg_dir / "src" / "main.lo").write_text(
                '#lingua: EN\nfunction main() returns Unit:\n    print("hello from test-pkg")\n    return ()\n',
                encoding="utf-8",
            )

            # 3. Generate a key pair for signing
            keygen = run([str(LOPM), "keygen"], cwd=td)
            if keygen.returncode != 0:
                print(f"FAIL: lopm keygen failed: {keygen.stderr}")
                errors += 1
            pubkey = (td / "lopm-key.pub").read_text().strip()
            print(f"Public key: {pubkey}")

            # 4. Publish to the registry
            env = os.environ.copy()
            publish = run(
                [str(LOPM), "publish", "--registry", "http://127.0.0.1:18422",
                 "--token", "test-token"],
                cwd=pkg_dir, env=env,
            )
            if publish.returncode != 0:
                print(f"FAIL: lopm publish failed: {publish.stderr}")
                errors += 1
            else:
                print("Publish: OK")

            # 5. Check the index
            idx = run(["python3", "-c",
                       "import urllib.request,json; "
                       "d=json.load(urllib.request.urlopen('http://127.0.0.1:18422/index.json')); "
                       "print([(p['name'],p['versions']) for p in d['packages']])"])
            if "test-pkg" not in idx.stdout:
                print(f"FAIL: test-pkg not in index: {idx.stdout}")
                errors += 1
            else:
                print("Index: OK")

            # 6. Install from the registry
            install = run(
                [str(LOPM), "install", "--registry", "http://127.0.0.1:18422",
                 "--pubkey", str(td / "lopm-key.pub"), "test-pkg"],
                cwd=td, env=env,
            )
            if install.returncode != 0:
                print(f"FAIL: lopm install failed: {install.stderr}")
                errors += 1
            else:
                print("Install: OK")

            # 7. Verify the installed package checks out
            installed = installed_root / "test-pkg-0.1.0"
            if not installed.exists():
                print(f"FAIL: installed package not found at {installed}")
                errors += 1
            else:
                check = run([str(LOPM), "check"], cwd=installed)
                if check.returncode != 0:
                    print(f"FAIL: installed package check failed: {check.stderr}")
                    errors += 1
                else:
                    print("Installed package check: OK")

        finally:
            registry_proc.terminate()
            try:
                registry_proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                registry_proc.kill()

    if errors:
        print(f"\nFAIL: {errors} registry e2e check(s) failed")
        return 1
    print("\nOK: registry e2e checks passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
