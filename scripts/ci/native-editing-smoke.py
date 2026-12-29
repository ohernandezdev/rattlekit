#!/usr/bin/env python3
"""Exercise packaged native binaries without needing any Rattle compiler.

On Windows the automatic proof backend must also report unsupported, not claim
a proof. Never run this with a cross-compiled binary on a different architecture.
"""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("foundation_smoke", Path(__file__).with_name("foundation-preview4-smoke.py"))
rpc = importlib.util.module_from_spec(spec)
spec.loader.exec_module(rpc)
rpc.TIMEOUT = 30


def sandbox_env(home):
    # The native executables need system paths, but no developer credentials,
    # package caches, executable overrides or project-specific environment.
    env = {"HOME": str(home), "USERPROFILE": str(home), "TEMP": str(home),
           "TMP": str(home), "TMPDIR": str(home), "LANG": "C.UTF-8"}
    if os.name == "nt":
        system = os.environ.get("SystemRoot", r"C:\Windows")
        env.update(SystemRoot=system, WINDIR=system,
                   PATH=os.pathsep.join([str(Path(system) / "System32"), system]))
    else:
        env["PATH"] = "/usr/bin:/bin"
    return env


def smoke(bin_dir, version, windows):
    suffix = ".exe" if os.name == "nt" else ""
    lint = bin_dir / f"rattle-lint{suffix}"
    ls = bin_dir / f"rattle-ls{suffix}"
    rpc.require(windows == (os.name == "nt"), "Requested smoke platform does not match the running OS")
    with tempfile.TemporaryDirectory(prefix="rattlekit-native-smoke-") as directory:
        work = Path(directory).resolve()
        home = work / "home"
        home.mkdir()
        env = sandbox_env(home)
        for binary, name in [(lint, "rattle-lint"), (ls, "rattle-ls")]:
            result = rpc.run([binary, "--version"], work, env, 0)
            rpc.require(result.stdout.strip() == f"{name} {version}", result.stdout)
        print(f"Native CLI/server version: {version}", flush=True)

        fixture = work / "lint_demo"
        shutil.copytree(ROOT / "tests/fixtures/lint_demo", fixture)
        result = rpc.run([lint, "--format", "json", "--root", fixture, fixture], work, env, 0)
        findings = json.loads(result.stdout)["findings"]
        rpc.require(len(findings) == 12, findings)
        rpc.require(any(f["rule"] == "spaceless-operator" for f in findings), findings)
        print("Static lint: all 12 expected fixture findings", flush=True)

        project = work / "project"
        shutil.copytree(ROOT / "tests/fixtures/foundation-preview4/proved", project)
        src = project / "src/lib.rt"
        uri = src.as_uri()
        with tempfile.TemporaryFile() as stderr:
            lsp = rpc.Lsp(ls, project, env, stderr)
            try:
                reply = lsp.request("initialize", {
                    "processId": None, "rootUri": project.as_uri(), "capabilities": {},
                    "initializationOptions": {"proofMode": "foundation" if windows else "dev",
                                              "proofOnSave": False, "checkOnChange": False, "lint": False}
                })
                rpc.require(reply["serverInfo"] == {"name": "rattle-ls", "version": version}, reply)
                lsp.notify("initialized", {})
                lsp.notify("textDocument/didOpen", {"textDocument": {
                    "uri": uri, "languageId": "rattle", "version": 1,
                    "text": src.read_text(encoding="utf-8")
                }})
                symbols = lsp.request("textDocument/documentSymbol", {"textDocument": {"uri": uri}})
                rpc.require(any(s["name"] == "double" for s in symbols), symbols)
                print("Native LSP initialize + document symbols passed", flush=True)
                if windows:
                    # No explicit remote wrapper: the automatic backend must stop
                    # at the native Windows platform gate before invoking a prover.
                    result = rpc.run([lint, "--proofs", "foundation", "--fail-on", "never", project],
                                     work, env, 2)
                    rpc.require("x86-64 Linux" in result.stderr, result.stderr)
                    accepted = lsp.request("rattle/prove", {"uri": uri})
                    rpc.require(accepted is False, accepted)
                    unavailable = lsp.wait(lambda v: v.get("method") == "rattle/status" and
                                           v["params"]["state"] == "unavailable")["params"]
                    rpc.require("x86-64 Linux" in unavailable["message"], unavailable)
                    print("Windows proof gate: CLI exit 2, LSP unavailable; no proof run", flush=True)
                # LSP's parameterless shutdown/exit requests must omit params entirely.
                lsp.request_id += 1
                request_id = lsp.request_id
                lsp.send({"id": request_id, "method": "shutdown"})
                stopped = lsp.wait(lambda v: v.get("id") == request_id)
                rpc.require("result" in stopped and stopped["result"] is None, stopped)
                lsp.send({"method": "exit"})
            except Exception:
                stderr.seek(0)
                print(stderr.read().decode("utf-8", "replace"), file=sys.stderr)
                raise
            finally:
                lsp.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin-dir", required=True, type=Path)
    parser.add_argument("--version", required=True)
    parser.add_argument("--windows", action="store_true", help="Require native Windows and its proof gate")
    args = parser.parse_args()
    smoke(args.bin_dir.resolve(), args.version, args.windows)
