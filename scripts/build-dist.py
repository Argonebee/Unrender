"""Build local, platform-specific release candidates without publishing."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import zipfile


ROOT = Path(__file__).resolve().parents[1]
NPM = "npm.cmd" if os.name == "nt" else "npm"
SUFFIX = ".exe" if os.name == "nt" else ""
RELEASE = ROOT / os.environ.get("CARGO_TARGET_DIR", "target") / "release"


def run(*command, cwd=ROOT):
    subprocess.run(command, cwd=cwd, check=True)


def npm_build(project):
    run(NPM, "ci", "--no-audit", "--no-fund", cwd=project)
    run(NPM, "run", "build", cwd=project)


def node_package(out):
    source = ROOT / "bindings/node"
    npm_build(source)
    run(NPM, "run", "check", cwd=source)
    # Only this host's addon and CLI are included. Let npm reject other hosts.
    platform, arch = json.loads(subprocess.check_output(
        ["node", "-p", "JSON.stringify([process.platform, process.arch])"], cwd=ROOT
    ))
    manifest = json.loads((source / "package.json").read_text(encoding="utf-8"))
    manifest.update(os=[platform], cpu=[arch])
    del manifest["scripts"], manifest["devDependencies"]
    with tempfile.TemporaryDirectory() as tmp:
        package = Path(tmp)
        for name in manifest["files"]:
            if name == "bin/":
                (package / name).mkdir()
                name += "unrender" + SUFFIX
            shutil.copy2(source / name, package / name)
        for name in ("LICENSE", "README.md"):
            shutil.copy2(ROOT / name, package)
        (package / "package.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
        run(NPM, "pack", "--ignore-scripts", "--offline", "--pack-destination", out, cwd=package)


def build(out):
    for name in ("LICENSE", "README.md", "unrender.example.toml"):
        shutil.copy2(ROOT / name, out)
    run(sys.executable, "-m", "maturin", "build", "--locked", "--release",
        "-m", "bindings/python/Cargo.toml", "-i", sys.executable, "--out", out)
    node_package(out)
    run("cargo", "build", "--locked", "--release", "-p", "unrender-cli", "--features", "server")
    shutil.copy2(RELEASE / ("unrender" + SUFFIX), out / ("unrender-server" + SUFFIX))
    # Leave target/release in the same state as the default setup scripts.
    run("cargo", "build", "--locked", "--release")
    shutil.copy2(RELEASE / ("unrender" + SUFFIX), out)
    npm_build(ROOT / "dashboard")
    with zipfile.ZipFile(out / "dashboard.zip", "w", zipfile.ZIP_DEFLATED) as archive:
        for path in sorted((ROOT / "dashboard/dist").rglob("*")):
            if path.is_file():
                archive.write(path, path.relative_to(ROOT))
    checksums = []
    for path in sorted(out.iterdir()):
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        checksums.append(f"{digest}  {path.name}\n")
    (out / "SHA256SUMS").write_text("".join(checksums), encoding="ascii", newline="\n")


if __name__ == "__main__":
    destination = ROOT / "dist"
    destination.mkdir(exist_ok=True)
    # A failed build must not mix old artifacts into a new manifest.
    with tempfile.TemporaryDirectory(dir=destination) as tmp:
        stage = Path(tmp)
        build(stage)
        for path in stage.iterdir():
            if path.name != "SHA256SUMS":
                path.replace(destination / path.name)
        (stage / "SHA256SUMS").replace(destination / "SHA256SUMS")
    print("Built local candidates in dist/. Run python tests/distribution.py to verify.")
