"""Check locally built artifacts in a clean directory, without registry access."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import venv
import zipfile


TESTS = Path(__file__).resolve().parent
DIST = TESTS.parent / "dist"
WINDOWS = os.name == "nt"
SUFFIX = ".exe" if WINDOWS else ""


def verify_manifest():
    files = {}
    for line in (DIST / "SHA256SUMS").read_text(encoding="ascii").splitlines():
        digest, name = line.split("  ", 1)
        assert name == Path(name).name and name not in files, name
        path = DIST / name
        assert hashlib.sha256(path.read_bytes()).hexdigest() == digest, name
        files[name] = path
    wheel, = [path for path in files.values() if path.suffix == ".whl"]
    package, = [path for path in files.values() if path.suffix == ".tgz"]
    assert set(files) == {wheel.name, package.name, "unrender" + SUFFIX,
                          "unrender-server" + SUFFIX, "dashboard.zip", "LICENSE",
                          "README.md", "unrender.example.toml"}
    print(f"SHA-256 verified for {len(files)} files", flush=True)
    return wheel, package


def verify(work, browser):
    wheel, package = verify_manifest()
    binary = DIST / ("unrender" + SUFFIX)
    server = DIST / ("unrender-server" + SUFFIX)
    env = {**os.environ, "UNRENDER_CONFIG": str(DIST / "unrender.example.toml")}

    def run(*args, capture=False):
        return subprocess.run(args, cwd=work, env=env, check=True, timeout=120, text=True,
                              stdout=subprocess.PIPE if capture else None).stdout

    version = json.loads(run(binary, "doctor", capture=True))["version"]
    assert "serve " not in run(binary, "--help", capture=True)
    assert "--origin" in run(server, "serve", "--help", capture=True)
    assert run(server, "version", capture=True).strip() == f"unrender {version}"
    with zipfile.ZipFile(DIST / "dashboard.zip") as archive:
        assert all(name.startswith("dashboard/dist/") and ".." not in Path(name).parts
                   for name in archive.namelist())
        archive.extractall(work)
    for name in ("index.html", "THIRD-PARTY.txt"):
        assert (work / "dashboard/dist" / name).is_file()

    venv.create(work / "venv", with_pip=True)
    python = work / "venv" / ("Scripts/python.exe" if WINDOWS else "bin/python")
    run(python, "-I", "-m", "pip", "--isolated", "install", "--no-index", "--no-deps", wheel)
    run(python, "-I", "-c", """
import importlib.metadata as metadata
from pathlib import Path
import sys
import unrender

assert Path(unrender.__file__).is_relative_to(sys.prefix)
assert metadata.version('unrender') == sys.argv[1]
assert any(f.name == 'LICENSE' for f in metadata.files('unrender'))
""", version)

    (work / "package.json").write_text('{"private":true}', encoding="utf-8")
    run("npm.cmd" if WINDOWS else "npm", "install", "--offline", "--ignore-scripts",
        "--no-audit", "--no-fund", package)
    module = work / "node_modules/unrender-engine"
    metadata = json.loads((module / "package.json").read_text(encoding="utf-8"))
    assert metadata["version"] == version
    assert metadata["os"] == [run("node", "-p", "process.platform", capture=True).strip()]
    assert metadata["cpu"] == [run("node", "-p", "process.arch", capture=True).strip()]
    assert (module / "LICENSE").read_bytes() == (DIST / "LICENSE").read_bytes()
    assert (module / "index.d.ts").is_file()
    shim = work / "node_modules/.bin" / ("unrender.cmd" if WINDOWS else "unrender")
    assert run(shim, "version", capture=True).strip() == f"unrender {version}"
    run(python, "-I", TESTS / "integrations.py", "--binary", binary, "--node-package", module,
        *(["--browser"] if browser else []))
    options = [] if browser else ["--http-only"]
    run(sys.executable, TESTS / "dashboard.py", "--binary", server, *options)
    print(f"Local distribution {version} passed" + ("" if browser else " (browser test skipped)"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--browser", action="store_true", help="Also test the extracted UI in Chrome")
    args = parser.parse_args()
    if not __debug__:
        raise SystemExit("Run distribution checks with Python assertions enabled")
    with tempfile.TemporaryDirectory(prefix="unrender-dist-") as tmp:
        verify(Path(tmp).resolve(), args.browser)
