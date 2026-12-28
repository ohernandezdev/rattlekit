# Use rattlekit with Rattle Foundation (no Bazel)

Rattle Foundation is an independent community fork of Rattle. Its downloadable compiler and proof
kit let you try Rattle without building the original compiler with Bazel. rattlekit's Foundation
backend is experimental and opt-in. The original Bazel backend remains the default.

## One-time setup

1. Use x86-64 Linux (with AVX2 and Python 3.11+). For Windows, ARM64 Linux or macOS, use a remote
   x86-64 Linux workspace (WSL on a suitable Windows machine, Remote SSH or an appropriate dev
   container). Native Windows Preview 4 can build and run code but does not prove it; the server's
   compiler-independent editing features work without either prover.
2. Follow [Foundation's installation instructions](https://rattlefoundation.org/install/) or obtain
   the [Preview 4 Linux release](https://github.com/rattle-foundation/rattle/releases/tag/v0.1.0-preview.4).
   Verify its published SHA-256 before unpacking. Only install software you trust: the previews
   are unsigned research software, not production-grade, and rattlekit does not install or update
   them for you. Set the executable bit and put the directory containing the standalone
   `cargo-rattle` on your shell's PATH, or use Foundation's normal `~/.rattle/current` install.
   There is no need to install Rust's Cargo to invoke the standalone command.
3. In a trusted terminal, run:

   ```sh
   cargo-rattle --version
   cargo-rattle new hello
   cd hello
   cargo-rattle prove --message-format json --offline
   ```

   The last command requires the installed proof kit and an available copy of any external
   dependencies. If it says a dependency archive is missing, obtain or vendor it explicitly in
   your terminal using the documented Foundation commands before retrying. Do not use a workspace
   or dependency source that you do not trust.

4. Open that trusted folder in the editor.

## VS Code and forks

Run **Rattle: Configure Foundation proofs** from the Command Palette and choose **Use Foundation**.
This sets `rattle.proofMode` to `foundation` in the workspace; it does not change the default for
other projects. You can also set it in Settings or `.vscode/settings.json`:

```json
{ "rattle.proofMode": "foundation" }
```

rattle-ls discovers an installed executable without running a shell, searching an absolute PATH
outside the project, then `~/.rattle/current/cargo-rattle`. A terminal whose PATH differs from the
editor's launch environment may need a restart of VS Code. If discovery still fails, set the
absolute path explicitly in Settings:

```json
{ "rattle.proofMode": "foundation", "rattle.cargoRattle": "/absolute/trusted/path/cargo-rattle" }
```

Alternatively, set `rattle.cargo` to a Cargo executable or Cargo-compatible wrapper to invoke
`cargo rattle prove` rather than the direct `cargo-rattle prove`. Set only one override (clear the
other), or neither for discovery. Relative executable paths are rejected. The status bar and
Rattle output channel report the command selected for a real proof or why it could not be found.

In this mode saves and explicit proof commands check the whole nearest `Rattle.json` project, not
just the selected function. They use `--offline` to prevent automatic dependency downloads.
Foundation mode does not enable the Bazel-specific check as you type.

The extension does **not** start its servers in Restricted Mode (an untrusted workspace).
A selected executable, a configured wrapper, and the project's compiler inputs may still run
with your privileges; use trusted workspaces and dependencies only. The offline flag is passed to
the Foundation toolchain, not an operating-system sandbox for arbitrary third-party wrappers.
The search path for Foundation invocations ignores relative entries and entries resolving inside
the project; the remaining installed programs and environment are assumed trusted.

## Other editors (LSP)

Follow the usual [rattlekit editor setup](../README.md#install). Set the client's
`initializationOptions` to `{"proofMode":"foundation"}` to enable discovery, or specify
`cargoRattle` / `cargo` as described above. These settings are available through the normal
`rattle` configuration section too. Other LSP clients must enforce workspace trust themselves.
With all settings left at defaults, the server continues to use Bazel.

## CLI and CI

To lint a trusted Foundation project using its installed toolchain:

```sh
rattle-lint --proofs foundation .
rattle-lint --proofs foundation --cargo-rattle /absolute/path/cargo-rattle .
rattle-lint --proofs foundation --cargo cargo .
```

The last two are alternatives to discovery, not extra requirements. As in the editor, the
Foundation command is invoked offline; if missing or invalid, the check is unanswered (exit 2),
never a passing proof. Static lint doesn't require any Foundation install.

Do not mistake a successful package verdict for universal program correctness. Tests are separate
from proofs, a standalone library proof is not a full executable proof, and assumptions and
unavailable declaration coverage limit what can honestly be reported. Consult
[Foundation's threat model](https://github.com/rattle-foundation/rattle/blob/main/rattle/docs/THREAT_MODEL.md).
