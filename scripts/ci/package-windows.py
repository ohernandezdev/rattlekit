#!/usr/bin/env python3
"""Package native MSVC Windows release binaries; build artifacts only, never publish."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import zipfile

ROOT = Path(__file__).resolve().parents[2]
TARGETS = {
    "x86_64-pc-windows-msvc": ("win32-x64", "x64"),
    "aarch64-pc-windows-msvc": ("win32-arm64", "arm64"),
}
PROGRAMS = ("rattle-ls.exe", "rattle-lint.exe")
LICENSES = ("LICENSE", "NOTICE", "THIRD_PARTY_LICENSES.txt")


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def run(args, cwd=ROOT, env=None, capture=False):
    return subprocess.run([str(x) for x in args], cwd=cwd, env=env, check=True,
                          capture_output=capture, text=capture, encoding="utf-8" if capture else None)


def source_version():
    package = json.loads((ROOT / "editors/vscode/package.json").read_text(encoding="utf-8"))
    cargo = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    version = package["version"]
    if version != cargo["workspace"]["package"]["version"]:
        raise ValueError("Cargo and VS Code versions disagree")
    return version


def archive_binaries(archive, folder, bin_dir, root=ROOT):
    """The same top-level archive layout as build-all.sh, with the actual built files."""
    with zipfile.ZipFile(archive, "x", compression=zipfile.ZIP_DEFLATED) as z:
        for name in PROGRAMS:
            z.write(bin_dir / name, f"{folder}/{name}")
        for name in LICENSES:
            z.write(root / name, f"{folder}/{name}")


def verify_bundle(archive, vsix, folder, bin_dir, root=ROOT):
    expected = {f"{folder}/{name}" for name in PROGRAMS + LICENSES}
    with zipfile.ZipFile(archive) as z, zipfile.ZipFile(vsix) as v:
        if set(z.namelist()) != expected:
            raise ValueError("Release archive has missing or extra entries")
        for name in PROGRAMS:
            if z.read(f"{folder}/{name}") != (bin_dir / name).read_bytes():
                raise ValueError(f"Archive {name} differs from built executable")
        for name in LICENSES:
            if z.read(f"{folder}/{name}") != (root / name).read_bytes():
                raise ValueError(f"Archived {name} differs from source inventory")
        if v.read("extension/server/rattle-ls.exe") != z.read(f"{folder}/rattle-ls.exe"):
            raise ValueError("VSIX server differs from the archived server")
        if v.read("extension/THIRD_PARTY_LICENSES.txt") != (root / "THIRD_PARTY_LICENSES.txt").read_bytes():
            raise ValueError("VSIX license inventory differs from source")


def checksum_file(output, paths):
    entries = [{"name": p.name, "bytes": p.stat().st_size, "sha256": digest(p)}
               for p in sorted(paths, key=lambda p: p.name)]
    (output / "SHA256SUMS").write_text(
        "".join(f'{entry["sha256"]}  {entry["name"]}\n' for entry in entries),
        encoding="ascii", newline="\n")
    return entries


def validator_env():
    """check-vsix uses Info-ZIP; the hosted runner has Git for Windows installed."""
    env = os.environ.copy()
    if shutil.which("unzip", path=env.get("PATH")):
        return env
    git = shutil.which("git")
    if git:
        for ancestor in Path(git).parents:
            directory = ancestor / "usr/bin"
            if (directory / "unzip.exe").is_file():
                env["PATH"] = str(directory) + os.pathsep + env.get("PATH", "")
                return env
    raise RuntimeError("Missing unzip for the existing VSIX validator (check Git for Windows usr/bin)")


def check_binaries(bin_dir, architecture):
    # Also validate rattle-lint.exe, not merely the VSIX's bundled rattle-ls.exe.
    javascript = r"""
import fs from 'node:fs';
import {pathToFileURL} from 'node:url';
const [, modulePath, expected, ...files] = process.argv;
const {inspect} = await import(pathToFileURL(modulePath).href);
for (const file of files) {
  const result = inspect(fs.readFileSync(file));
  console.log(file, JSON.stringify(result));
  if (result.format !== 'pe' || result.arch !== expected || result.problems.length) {
    throw new Error('Wrong PE architecture or non-static CRT imports');
  }
}
"""
    run(["node", "--input-type=module", "-e", javascript, ROOT / "scripts/binaries.mjs",
         architecture, *(bin_dir / name for name in PROGRAMS)])


def npm(args, cwd):
    # Use the runner's command wrapper explicitly on Windows. The arguments
    # here are fixed build operations, not data from a project or subprocess.
    if os.name == "nt":
        run([os.environ["COMSPEC"], "/d", "/c", "npm.cmd", *args], cwd)
    else:
        run(["npm", *args], cwd)


def package(target, bin_dir, output):
    if os.name != "nt":
        raise RuntimeError("Windows artifacts must be packaged and smoke-tested on a native Windows runner")
    vsix_target, architecture = TARGETS[target]
    version = source_version()
    if output.exists() and any(output.iterdir()):
        raise RuntimeError("Refusing to overwrite an existing artifact directory")
    output.mkdir(parents=True, exist_ok=True)
    for name in PROGRAMS:
        if not (bin_dir / name).is_file():
            raise FileNotFoundError(bin_dir / name)
    check_binaries(bin_dir, architecture)

    # Package exact tracked sources, like build-all.sh; never include host
    # caches, local settings or an existing extension server directory.
    run(["git", "diff", "--quiet", "HEAD", "--"])
    commit = run(["git", "rev-parse", "HEAD"], capture=True).stdout.strip()
    tree = run(["git", "rev-parse", "HEAD^{tree}"], capture=True).stdout.strip()
    folder = f"rattlekit-{version}-{target}"
    archive = output / f"{folder}.zip"
    vsix = output / f"rattle-language-support-{vsix_target}-{version}.vsix"
    with tempfile.TemporaryDirectory(prefix="rattlekit-win-stage-") as work_name:
        work = Path(work_name).resolve()
        staging = work / "staging"
        staging.mkdir()
        sources = work / "sources.tar"
        run(["git", "archive", "--format=tar", "--output", sources, "HEAD",
             "editors/vscode", "editors/textmate", "THIRD_PARTY_LICENSES.txt",
             "tests/fixtures/sorted_search/src/main.rt", "crates/rattlekit-core/src/symbols.rs"])
        with tarfile.open(sources) as tar:
            tar.extractall(staging, filter="data")  # Python 3.12+, safe local staging.
        ext = staging / "editors/vscode"
        npm(["ci", "--ignore-scripts", "--no-audit", "--no-fund"], ext)
        npm(["test"], ext)
        npm(["run", "build"], ext)
        (ext / "server").mkdir()
        shutil.copy2(bin_dir / "rattle-ls.exe", ext / "server/rattle-ls.exe")
        # Call VSCE's JS entry point; no shell, and no store publication command.
        run(["node", ext / "node_modules/@vscode/vsce/vsce",
             "package", "--target", vsix_target, "--out", vsix], ext)

        archive_binaries(archive, folder, bin_dir)
        run(["node", ROOT / "scripts/check-vsix.mjs", vsix], env=validator_env())
        verify_bundle(archive, vsix, folder, bin_dir)
        # Execute exactly the archived binaries. This is native editing smoke,
        # not a Windows proof claim. The proof-backend unsupported gate is tested.
        unpacked = work / "unpacked"
        with zipfile.ZipFile(archive) as z:
            z.extractall(unpacked)
        run([sys.executable, ROOT / "scripts/ci/native-editing-smoke.py",
             "--bin-dir", unpacked / folder, "--version", version, "--windows"])

    artifacts = checksum_file(output, [archive, vsix])
    receipt = {"source_commit": commit, "source_tree": tree, "target": target,
               "version": version, "native_editing_smoke": "passed",
               "windows_proof_execution": "unsupported (gate checked)",
               "binary_sha256": {name: digest(bin_dir / name) for name in PROGRAMS},
               "artifacts": artifacts}
    (output / "build-receipt.json").write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(receipt, indent=2), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", choices=TARGETS, required=True)
    parser.add_argument("--bin-dir", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    package(args.target, args.bin_dir.resolve(), args.output.resolve())
