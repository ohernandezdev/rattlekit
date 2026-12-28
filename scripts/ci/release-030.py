#!/usr/bin/env python3
"""One-shot 0.3.0 release assembly. No network, credentials, tag or publication."""
import argparse
import hashlib
import io
import json
from pathlib import Path
import subprocess
import sys
import tarfile
import zipfile

VERSION = "0.3.0"
REPO = "ohernandezdev/rattlekit"
SOURCE_TREE = "3b74e3f9c8ece0f3597456583dd23eaefddc1799"
LINUX_COMMIT = "ffd95b3213d49a76cb8661b7eaff49f255847607"
WINDOWS_COMMIT = "06e369c938fdcf643267c90f80aa29810685b88a"
WINDOWS_RUN = 52377499099
WINDOWS = {
    "x64": (18085770556, "b94229763c5269b0e257e537cac25e0d1aa042fff8d397e7011f9302dfd372f2"),
    "arm64": (18085441270, "58e2c425e0b43e0446351d5435c42c8aadb10fc23756189907527f186358121d"),
}
TARGET = {
    "linux-x64": "x86_64-unknown-linux-musl",
    "linux-arm64": "aarch64-unknown-linux-musl",
    "alpine-x64": "x86_64-unknown-linux-musl",
    "alpine-arm64": "aarch64-unknown-linux-musl",
    "win32-x64": "x86_64-pc-windows-msvc",
    "win32-arm64": "aarch64-pc-windows-msvc",
}


def need(ok, what):
    if not ok:
        raise ValueError(what)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def vsix_name(platform):
    return f"rattle-language-support-{platform}-{VERSION}.vsix"


def archive_name(target):
    ext = "zip" if "windows" in target else "tar.gz"
    return f"rattlekit-{VERSION}-{target}.{ext}"


def filenames(platforms):
    return {vsix_name(p) for p in platforms} | {archive_name(TARGET[p]) for p in platforms}


LINUX_PLATFORMS = ("linux-x64", "linux-arm64", "alpine-x64", "alpine-arm64")


def entries(mapping):
    return [{"name": name, "bytes": len(data), "sha256": sha(data)} for name, data in sorted(mapping.items())]


def sums(mapping):
    return "".join(f'{a["sha256"]}  {a["name"]}\n' for a in entries(mapping)).encode("ascii")


def check_receipt(bundle, platforms, commit):
    expected = filenames(platforms)
    need(set(bundle) == expected | {"SHA256SUMS", "build-receipt.json"}, "unexpected/missing artifact files")
    assets = {k: bundle[k] for k in expected}
    need(bundle["SHA256SUMS"].replace(b"\r\n", b"\n") == sums(assets), "artifact SHA256SUMS mismatch")
    receipt = json.loads(bundle["build-receipt.json"])
    need(receipt["source_tree"] == SOURCE_TREE and receipt["source_commit"] == commit, "wrong source commit/tree")
    need(receipt["version"] == VERSION and receipt["artifacts"] == entries(assets), "wrong receipt version/bytes/checksums")
    if len(platforms) == 1:
        target = TARGET[platforms[0]]
        need(receipt["target"] == target and receipt["native_editing_smoke"] == "passed" and
             receipt["windows_proof_execution"] == "unsupported (gate checked)", "Windows receipt lacks native smoke")
    else:
        need(receipt["native_editing_smoke"] == "passed" and receipt["foundation_preview4_smoke"] == "passed" and
             receipt["arm64_runtime"] == "not tested (cross-compiled)", "Linux receipt lacks required smoke")
    return assets


def checked_zip(data, expected=None):
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        names = z.namelist()
        need(len(names) == len(set(names)), "duplicate ZIP members")
        need(expected is None or set(names) == expected, "unexpected ZIP layout")
        need(sum(i.file_size for i in z.infolist()) < 128 << 20, "oversize ZIP")
        return {name: z.read(name) for name in names}


def outer(path, digest, platforms, commit):
    data = path.read_bytes()
    need(sha(data) == digest, f"outer artifact ZIP digest mismatch: {path.name}")
    return check_receipt(checked_zip(data, filenames(platforms) | {"SHA256SUMS", "build-receipt.json"}),
                         platforms, commit)


def native_archive(data, target, root):
    windows = "windows" in target
    suffix = ".exe" if windows else ""
    folder = f"rattlekit-{VERSION}-{target}"
    names = {f"{folder}/{name}" for name in
             ("LICENSE", "NOTICE", "THIRD_PARTY_LICENSES.txt", "rattle-ls" + suffix, "rattle-lint" + suffix)}
    if windows:
        files = checked_zip(data, names)
    else:
        with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as t:
            members = t.getmembers()
            regular = [m for m in members if m.isfile()]
            need(len(regular) == len(names) and {m.name for m in regular} == names and
                 all(m.isfile() or (m.isdir() and m.name.rstrip("/") == folder) for m in members),
                 "unexpected tar layout")
            need(sum(m.size for m in regular) < 128 << 20, "oversize tar")
            files = {m.name: t.extractfile(m).read() for m in regular}
            for m in regular:
                if m.name.endswith(("rattle-ls", "rattle-lint")):
                    need((m.mode & 0o700) == 0o700, "native executable mode missing")
    for name in ("LICENSE", "NOTICE", "THIRD_PARTY_LICENSES.txt"):
        need(files[f"{folder}/{name}"] == (root / name).read_bytes(), f"license mismatch: {name}")
    return [files[f"{folder}/rattle-{name}{suffix}"] for name in ("ls", "lint")]


def inspect_native(data, root, fmt, arch):
    # The same executable inspector used by check-vsix.mjs; verify both CLI and server.
    code = """
import fs from 'node:fs';
import {pathToFileURL} from 'node:url';
const [, modulePath, format, arch] = process.argv;
const {inspect} = await import(pathToFileURL(modulePath).href);
const found = inspect(fs.readFileSync(0));
if (found.format !== format || found.arch !== arch || found.problems.length) {
  throw new Error(JSON.stringify(found));
}
"""
    subprocess.run(["node", "--input-type=module", "-e", code, str(root / "scripts/binaries.mjs"), fmt, arch],
                   input=data, check=True)


def validate_assets(assets, root, output):
    need(set(assets) == filenames(tuple(TARGET)), "wrong release asset set")
    output.mkdir(parents=True, exist_ok=False)
    for name, data in sorted(assets.items()):
        (output / name).write_bytes(data)
    binaries = {}
    for platform, target in TARGET.items():
        windows = platform.startswith("win32-")
        fmt = "pe" if windows else "elf"
        arch = "arm64" if platform.endswith("arm64") else "x64"
        suffix = ".exe" if windows else ""
        if target not in binaries:
            binaries[target] = native_archive(assets[archive_name(target)], target, root)
            for binary in binaries[target]:
                inspect_native(binary, root, fmt, arch)
        with zipfile.ZipFile(output / vsix_name(platform)) as z:
            need(z.read("extension/server/rattle-ls" + suffix) == binaries[target][0],
                 f"{platform} VSIX server differs from archive")
            need(z.read("extension/THIRD_PARTY_LICENSES.txt") == (root / "THIRD_PARTY_LICENSES.txt").read_bytes(),
                 f"{platform} VSIX license differs from source")
        subprocess.run(["node", str(root / "scripts/check-vsix.mjs"), str(output / vsix_name(platform)),
                        "--python", sys.executable], check=True)
    (output / "SHA256SUMS").write_bytes(sums(assets))


def linux_receipt(dist):
    need({p.name for p in dist.iterdir()} == filenames(LINUX_PLATFORMS) | {"SHA256SUMS"},
         "unexpected Linux build output")
    assets = {name: (dist / name).read_bytes() for name in filenames(LINUX_PLATFORMS)}
    need((dist / "SHA256SUMS").read_bytes() == sums(assets), "Linux build SHA256SUMS mismatch")
    receipt = dict(source_commit=LINUX_COMMIT, source_tree=SOURCE_TREE, version=VERSION,
                   native_editing_smoke="passed", foundation_preview4_smoke="passed",
                   arm64_runtime="not tested (cross-compiled)", artifacts=entries(assets))
    (dist / "build-receipt.json").write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")


def assemble(args):
    linux = outer(args.linux, args.linux_digest, LINUX_PLATFORMS, LINUX_COMMIT)
    x64 = outer(args.windows_x64, WINDOWS["x64"][1], ("win32-x64",), WINDOWS_COMMIT)
    arm64 = outer(args.windows_arm64, WINDOWS["arm64"][1], ("win32-arm64",), WINDOWS_COMMIT)
    validate_assets({**linux, **x64, **arm64}, args.source.resolve(), args.output.resolve())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    receipt = sub.add_parser("linux-receipt")
    receipt.add_argument("dist", type=Path)
    combine = sub.add_parser("assemble")
    combine.add_argument("--linux", required=True, type=Path)
    combine.add_argument("--linux-digest", required=True)
    combine.add_argument("--windows-x64", required=True, type=Path)
    combine.add_argument("--windows-arm64", required=True, type=Path)
    combine.add_argument("--source", required=True, type=Path)
    combine.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    if args.command == "linux-receipt":
        linux_receipt(args.dist)
    else:
        assemble(args)
