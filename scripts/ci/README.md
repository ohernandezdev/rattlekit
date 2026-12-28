# CI and local reproduction

The GitHub Actions workflow runs the workspace's locked Rust test suite (including synthetic Foundation and Bazel replay/mock tests), plus a separate **actual Foundation Preview 4** CLI/LSP smoke on x86-64 Linux. The workflow does not pretend the tests which self-skip without a bootstrapped Bazel Rattle compiler are live Bazel proof tests.

The Foundation job downloads only `v0.1.0-preview.4/rattle-x86_64-linux.tar.xz`, checks the published SHA-256 against a fixed repository pin and checks the compiler commit embedded in the kit. This pins the bytes of a published **unsigned** research preview, not a proof of the compiler's soundness or a from-source reproducible build. The smoke uses new temporary copies of two synthetic projects, an isolated HOME and a small environment. It never uses credentials or a user's own project. Run it only on a trusted checkout; the kit/compiler is not suitable for untrusted source inputs. On GitHub we use an ephemeral hosted runner, `pull_request` rather than `pull_request_target`, and read-only contents permissions. We do not configure a self-hosted run or persist checkout credentials.

To reproduce locally with x86-64 Linux, AVX2, Python >=3.11, Rustup, `curl`, `tar` and `sha256sum`:

```sh
rustup toolchain install 1.101.0 --profile minimal
cargo +1.101.0 test --locked --workspace
cargo +1.101.0 build --locked -p rattle-lint -p rattle-ls
work=$(mktemp -d)
scripts/ci/install-foundation-preview4.sh "$work/kit"
python3 scripts/ci/foundation-preview4-smoke.py \
    --kit "$work/kit" --cargo "$(rustup which --toolchain 1.101.0 cargo)" \
    --bin-dir target/debug
rm -rf "$work"
```

A local copy of the exact archive can be supplied as `RATTLE_PREVIEW4_ARCHIVE=/path/to/rattle-x86_64-linux.tar.xz`; the same hash is enforced before extraction. No cached binary is trusted as a substitute for checking the archive. The smoke checks fresh real producer output, file replay, live linter execution, a deliberately truncated capture even with `--fail-on never` (and replay of that transport fault through the LSP), and stdio LSP proof status, diagnostics, goals and code lenses. Preview 4 has no declaration coverage, so no individual function is declared proved. Later invocations in the same project may reuse the producer's local proof cache, and are not represented as new independent proofs.

For **real Bazel regression coverage**, provide an already bootstrapped compatible Anthropic Rattle checkout (the existing fixture baseline is commit `3237c1496`) and Bazelisk on a trusted machine:

```sh
RATTLE_SRC=/absolute/path/to/rattle RATTLE_BAZEL=/absolute/path/to/bazel \
  RATTLEKIT_REQUIRE_RATTLE=1 cargo +1.101.0 test --locked --workspace
```

This explicit flag makes missing compiler prerequisites fail rather than self-skip. That heavier run is outside the hosted Preview 4 CI job; existing Bazel fixtures and mock regressions still execute in its regular Rust suite.

## Native Windows release artifacts (not publication)

The `Native Windows artifacts` workflow is separate from the Linux proof smoke.
It runs on release-branch pushes, manual dispatches, and relevant CI-script pull
requests using independent native x64 (`windows-latest`) and ARM64
(`windows-11-arm`) hosted runners. A failure on one does not cancel the other.
The Windows jobs use the runner's installed Visual Studio C++ components and
Windows SDK, pinned Rust 1.101.0, and Node 24.24.0. They require the correct
native MSVC compiler/linker and installed static CRT libraries; they never
install a new SDK, accept an SDK license, or use cargo-xwin.

Each successful job runs the locked Rust suite and extension test suite,
builds the actual executables with static CRT, validates their PE architecture
and imports, packages the native VSIX and CLI ZIP, and runs an editing smoke
from the extracted ZIP. The smoke covers version, lint, LSP initialization and
document symbols, and checks that automatic Foundation proof reports its
unsupported Windows platform instead of falsely claiming success. This is not
a Windows proof test. Existing Bazel tests needing a bootstrapped compiler may
self-skip.

Download a job's artifacts from its successful Actions run: the VSIX, native
binary ZIP, SHA256SUMS, and build-receipt.json (source commit/tree, architecture
and actual artifact hashes). The workflow never signs, tags, creates a release,
publishes to a marketplace, or persists checkout credentials. Verify the
recorded source commit/tree and checksums before adding artifacts to a release.

Local reproduction on a trusted native Windows machine with Rustup, Python
3.12+, Node 24.24.0, Git for Windows (including unzip), and already installed
native MSVC/SDK:

```powershell
# In an LF checkout, with a matching native Windows host/toolchain:
./scripts/ci/build-windows.ps1 -Architecture x64
python scripts/ci/package-windows.py --target x86_64-pc-windows-msvc --bin-dir target/windows-release-x64/x86_64-pc-windows-msvc/release --output "$env:TEMP/rattlekit-windows-x64"
```

For native ARM64, substitute `arm64` and `aarch64-pc-windows-msvc` in the
corresponding paths. The packager rejects non-Windows execution and a nonempty
output directory.
