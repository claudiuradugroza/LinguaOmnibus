#!/usr/bin/env python3
"""End-to-end check: lopm publish/install against the loregistry server.

Requires built binaries:
  impl/target/release/lopm
  impl/target/release/loregistry

Publishes packages/pons into a temporary registry, then installs it back and
verifies the Ed25519 signature and the extracted vendor tree.
"""
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
EXE = ".exe" if sys.platform == "win32" else ""
LOPM = REPO_ROOT / "impl" / "target" / "release" / f"lopm{EXE}"
LOREGISTRY = REPO_ROOT / "impl" / "target" / "release" / f"loregistry{EXE}"


def free_port() -> int:
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def wait_for_port(port: int, timeout: float = 10.0) -> None:
    deadline = time.time() + timeout
    while time.time() < deadline:
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=0.2):
                return
        except OSError:
            time.sleep(0.1)
    raise RuntimeError(f"registry did not start on port {port}")


def run(args, cwd: Path) -> str:
    result = subprocess.run(args, cwd=cwd, capture_output=True, text=True)
    if result.returncode != 0:
        raise RuntimeError(
            f"{' '.join(map(str, args))} failed:\n{result.stdout}\n{result.stderr}"
        )
    return result.stdout


def package_version(manifest: Path) -> str:
    for line in manifest.read_text(encoding="utf-8").splitlines():
        stripped = line.strip()
        if stripped.startswith("version"):
            return stripped.split("=", 1)[1].strip().strip('"')
    raise RuntimeError(f"no version in {manifest}")


def main() -> int:
    for binary in (LOPM, LOREGISTRY):
        if not binary.exists():
            print(f"missing {binary}; build it first", file=sys.stderr)
            return 1

    base = Path(tempfile.mkdtemp(prefix="lo-registry-"))
    server = None
    try:
        root = base / "registry"
        work = base / "work"
        install = base / "install"
        for directory in (root, work, install):
            directory.mkdir(parents=True)
        shutil.copytree(REPO_ROOT / "packages" / "pons", work / "pons")

        port = free_port()
        server = subprocess.Popen(
            [str(LOREGISTRY), "serve", "--root", str(root), "--addr", f"127.0.0.1:{port}"],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        wait_for_port(port)

        version = package_version(work / "pons" / "loc.toml")
        registry = f"http://127.0.0.1:{port}"
        run([str(LOPM), "keygen"], work / "pons")
        run([str(LOPM), "publish", "--registry", registry], work / "pons")
        run(
            [
                str(LOPM),
                "install",
                "--registry",
                registry,
                f"pons@{version}",
                "--pubkey",
                str(work / "pons" / "lopm-key.pub"),
            ],
            install,
        )

        installed = install / "vendor" / f"pons-{version}"
        if not (installed / "loc.toml").exists():
            raise RuntimeError(f"missing extracted package at {installed}")
        print(f"OK: published and installed pons@{version} through loregistry")
        return 0
    finally:
        if server is not None:
            server.terminate()
            try:
                server.wait(timeout=5)
            except subprocess.TimeoutExpired:
                server.kill()
        shutil.rmtree(base, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
