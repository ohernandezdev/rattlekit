#!/usr/bin/env python3
"""Exercise the published Preview 4 protocol through actual rattlekit binaries.

Only the two checked-in synthetic projects are passed to the proof toolchain.
The script does not use a developer's existing project, HOME, cache, or credentials.
"""

import argparse
import json
import os
from pathlib import Path
import queue
import shlex
import shutil
import subprocess
import tempfile
import threading
import time

FIXTURES = Path(__file__).resolve().parents[2] / "tests/fixtures/foundation-preview4"
VERSIONS = {"cargo-rattle 0.1.0-preview.4+9e57822798fe", "cargo rattle 0.1.0-preview.4+9e57822798fe"}
TIMEOUT = 180


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def run(command, cwd, env, expected):
    command = [str(x) for x in command]
    result = subprocess.run(command, cwd=cwd, env=env, capture_output=True,
                            text=True, encoding="utf-8", timeout=TIMEOUT)
    require(result.returncode == expected,
            f"{command} in {cwd}: exit {result.returncode} != {expected}\n"
            f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}")
    return result


def check_report(result, refused):
    report = json.loads(result.stdout)
    findings = report["findings"]
    goals = [f for f in findings if f["rule"] == "unproved-goal"]
    if not refused:
        require(not goals, report)
        require("1 tests were not run" in result.stderr, result.stderr)
        require("standalone libraries" in result.stderr, result.stderr)
        return
    require(len(goals) == 1, report)
    goal = goals[0]
    require(goal["goal"]["name"] == "overflow_add-result", goal)
    require(goal["function"] == "midpoint", goal)
    require(goal["path"] == "src/main.rt", goal)
    require(goal["start"]["line"] == 8, goal)
    require("approximate" in goal["message"], goal)


class Lsp:
    """Minimal stdio JSON-RPC client; time-bound reads and answer server requests."""

    def __init__(self, binary, cwd, env, stderr):
        self.process = subprocess.Popen([binary], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        stderr=stderr, cwd=cwd, env=env)
        self.messages = queue.Queue()
        self.seen = []
        self.reader = threading.Thread(target=self.read, daemon=True)
        self.reader.start()
        self.request_id = 0

    def read(self):
        try:
            stream = self.process.stdout
            while True:
                length = None
                while True:
                    line = stream.readline()
                    if not line:
                        raise EOFError("language server closed stdout")
                    if not line.strip():
                        break
                    if line.lower().startswith(b"content-length:"):
                        length = int(line.split(b":", 1)[1])
                require(length is not None, "Missing Content-Length in LSP response")
                body = stream.read(length)
                require(len(body) == length, "Truncated LSP response")
                self.messages.put(json.loads(body))
        except Exception as error:
            self.messages.put(error)

    def send(self, message):
        body = json.dumps({"jsonrpc": "2.0", **message}).encode("utf-8")
        self.process.stdin.write(f"Content-Length: {len(body)}\r\n\r\n".encode() + body)
        self.process.stdin.flush()

    def wait(self, predicate):
        deadline = time.monotonic() + TIMEOUT
        for value in self.seen:
            if predicate(value):
                return value
        while time.monotonic() < deadline:
            try:
                value = self.messages.get(timeout=max(0.01, deadline - time.monotonic()))
            except queue.Empty:
                break
            if isinstance(value, Exception):
                raise value
            if "method" in value and "id" in value:
                self.send({"id": value["id"], "result": None})
                continue
            self.seen.append(value)
            if predicate(value):
                return value
        raise AssertionError(f"Timed out waiting for language server; saw {self.seen}")

    def request(self, method, params):
        self.request_id += 1
        request_id = self.request_id
        self.send({"id": request_id, "method": method, "params": params})
        value = self.wait(lambda msg: msg.get("id") == request_id)
        require("result" in value, value)
        return value["result"]

    def notify(self, method, params):
        self.send({"method": method, "params": params})

    def close(self):
        self.process.stdin.close()
        try:
            self.process.wait(timeout=15)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait()


def check_lsp(binary, cargo, root, env, refused, truncated=False):
    src = root / "src" / ("main.rt" if refused else "lib.rt")
    uri = src.as_uri()
    with tempfile.TemporaryFile() as stderr:
        lsp = Lsp(binary, root, env, stderr)
        try:
            reply = lsp.request("initialize", {"processId": None, "rootUri": root.as_uri(),
                                                "capabilities": {}, "initializationOptions": {
                                                    "proofMode": "foundation", "cargo": str(cargo),
                                                    "timeoutSecs": TIMEOUT - 10, "lint": False}})
            require(reply["serverInfo"]["name"] == "rattle-ls", reply)
            lsp.notify("initialized", {})
            lsp.notify("textDocument/didOpen", {"textDocument": {
                "uri": uri, "languageId": "rattle", "version": 1,
                "text": src.read_text(encoding="utf-8")}})
            lsp.notify("textDocument/didSave", {"textDocument": {"uri": uri}})
            done = lsp.wait(lambda v: v.get("method") == "rattle/status" and
                            v["params"]["state"] in ("proved", "partly", "built", "failed",
                                                      "error", "unavailable"))["params"]
            panel = lsp.wait(lambda v: v.get("method") == "rattle/goals" and
                             v["params"]["state"] == done["state"])["params"]
            diagnostics = [v["params"]["diagnostics"] for v in lsp.seen
                           if v.get("method") == "textDocument/publishDiagnostics"
                           and v["params"]["uri"] == uri]
            lens = lsp.request("textDocument/codeLens", {"textDocument": {"uri": uri}})
            # Preview 4 does not carry declaration coverage; never claim an individual function is proved.
            require(all(f["status"] != "proved" for f in panel["functions"]), panel)
            require(all(not x["command"]["title"].startswith("✓ proved") for x in lens), lens)
            if truncated:
                require(done["state"] == "error" and "missing prove-finished" in done["message"], done)
                require(not panel["functions"] and (not diagnostics or not diagnostics[-1]), panel)
            elif refused:
                require(done["state"] == "failed" and done["goals"] == 1, done)
                require(diagnostics and len(diagnostics[-1]) == 1, diagnostics)
                d = diagnostics[-1][0]
                require(d["range"]["start"]["line"] == 7 and "approximate" in d["message"], d)
                require(any(f.get("name") == "midpoint" and f["status"] == "open"
                            for f in panel["functions"]), panel)
            else:
                require(done["state"] == "partly", done)
                require("individual function coverage is not available" in done["message"], done)
                require("tests were not run" in done["message"], done)
                require(not diagnostics or not diagnostics[-1], diagnostics)
            label = "truncated actual capture (replay)" if truncated else root.name
            print(f"LSP {label}: {done['state']}; {done['goals']} goal(s)", flush=True)
        except Exception:
            stderr.seek(0)
            print("rattle-ls stderr:", stderr.read().decode("utf-8", "replace"), flush=True)
            print("LSP messages:", json.dumps(lsp.seen, ensure_ascii=False), flush=True)
            raise
        finally:
            lsp.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kit", type=Path, required=True, help="directory of checksum-verified Preview 4")
    parser.add_argument("--cargo", type=Path, required=True, help="actual Cargo binary (not the rustup shim)")
    parser.add_argument("--bin-dir", type=Path, required=True, help="directory of built rattle-lint and rattle-ls")
    args = parser.parse_args()
    kit, cargo, bin_dir = args.kit.resolve(), args.cargo.resolve(), args.bin_dir.resolve()
    lint, ls = bin_dir / "rattle-lint", bin_dir / "rattle-ls"
    with tempfile.TemporaryDirectory(prefix="rattlekit-preview4-") as temporary:
        work = Path(temporary).resolve()
        home = work / "home"
        home.mkdir()
        # Do not let the proof toolchain inherit credentials, a user's package paths or caches.
        env = {"PATH": f"{kit}:{cargo.parent}:/usr/bin:/bin", "HOME": str(home),
               "LANG": "C.UTF-8", "PYTHONDONTWRITEBYTECODE": "1", "LC_ALL": "C.UTF-8"}
        version = run([kit / "cargo-rattle", "--version"], work, env, 0).stdout.strip()
        require(version in VERSIONS, version)
        print(f"Testing {version}", flush=True)
        for name in ("proved", "refused"):
            refused = name == "refused"
            root = work / name
            shutil.copytree(FIXTURES / name, root)
            raw = run([cargo, "rattle", "prove", "--message-format", "json", "--offline"],
                      root, env, 101 if refused else 0)
            records = [json.loads(line) for line in raw.stdout.splitlines()]
            terminal = records[-1]
            require(terminal["reason"] == "prove-finished" and terminal["version"] == 1, terminal)
            require(terminal["verdict"] == name and terminal["goals"] == int(refused), terminal)
            require(terminal["exit_status"] == raw.returncode and terminal["errors"] == 0, terminal)
            if refused:
                require(any(r["reason"] == "goal" and r["name"] == "overflow_add-result"
                            and r["file"] == "src/main.rt" and r["line"] == 8 for r in records), records)
            else:
                require(terminal["alone"] == ["proved"] and terminal["tests_not_run"] == 1, terminal)
            print(f"Raw proof {name}: exit {raw.returncode}, {terminal['goals']} goal(s)", flush=True)
            capture = work / f"{name}.jsonl"
            capture.write_text(raw.stdout, encoding="utf-8")
            cli = [lint, "--format", "json", "--root", root]
            replay = run([*cli, "--from-foundation-json", capture, "--module-root", root, root],
                         work, env, int(refused))
            check_report(replay, refused)
            live = run([*cli, "--proofs", "foundation", "--cargo", cargo, root],
                       work, env, int(refused))
            check_report(live, refused)
            print(f"CLI {name}: real producer and captured JSONL agree", flush=True)
            # Later checks can legitimately reuse the producer's local cache; only the first raw
            # execution starts with a new project and empty HOME. Cache reuse is not an independent proof.
            check_lsp(ls, cargo, root, env, refused)
            if refused:
                capture.write_text("\n".join(raw.stdout.splitlines()[:-1]) + "\n", encoding="utf-8")
                truncated = run([*cli, "--from-foundation-json", capture, "--module-root", root,
                                 "--fail-on", "never", root], work, env, 2)
                require("missing prove-finished" in truncated.stderr, truncated.stderr)
                print("CLI truncated actual capture: exit 2, no proof verdict", flush=True)
                # Replay the same actual capture (minus its terminal record) through the LSP
                # process boundary. This wrapper is a deliberate transport fault, not a second prover.
                replay_cargo = work / "replay-truncated-cargo"
                replay_cargo.write_text(
                    "#!/bin/sh\n"
                    "case \"$*\" in 'rattle prove --message-format json'|'rattle prove --message-format json --offline') ;;"
                    " *) exit 3;; esac\n"
                    f"cat {shlex.quote(str(capture))}\nexit 101\n", encoding="utf-8")
                replay_cargo.chmod(0o700)
                check_lsp(ls, replay_cargo, root, env, refused=True, truncated=True)
        print("Foundation Preview 4 actual CLI/LSP smoke passed.", flush=True)


if __name__ == "__main__":
    main()
