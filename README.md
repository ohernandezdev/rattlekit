<p align="center"><img src="docs/media/logo-256.png" width="128" height="128" alt="rattlekit: an orange snake forming a check mark"></p>

# rattlekit

Editor support for [Rattle](https://github.com/anthropics/rattle), Anthropic's Rust-like language
whose contracts and proofs are written in AnTT. **Unofficial**: not made or endorsed by Anthropic.
Apache-2.0.

Rattle came out on 2026-12-17 as a research preview with a compiler, a formatter and a proof
checker, but no editor support for `.rt` files. rattlekit adds it:

- **rattle-ls**, a language server: the compiler's open proof goals as errors on the code that made
  them, syntax and type errors as you type, completions, signature help and hover with contracts,
  `\to` input for `→`, outline, go to definition, formatting with Rattle's own formatter, and a
  "proved / not proved" code lens per function.
- **tree-sitter-rattle**, a tree-sitter grammar that extends tree-sitter-rust with contracts, ghosts,
  levels, pins and `asm fn`, and injects AnTT's own grammar into contracts. It parses 99.79% of the
  8,007 `.rt` files in Rattle's repository with no error.
- **A TextMate grammar** for `.rt`, with AnTT highlighted inside contract braces.
- **rattle-lint**, a linter: unproved goals from the real compiler, contracts that mislead (from
  Rattle's threat model), `unsafe` without a contract, foreign axioms, builds that skip proofs.
  Human, JSON and SARIF output, and a GitHub Action.
- **Editor packages**: VS Code (and VS Code forks via Open VSX) with a panel of open goals, Neovim,
  Helix, Emacs, Zed and JetBrains IDEs.

![VS Code: the Goals panel lists each open goal under its function, with the values that break it](docs/media/vscode-goals-panel.png)

## What works where

Proof execution through either backend requires x86-64 Linux. The original Anthropic Rattle
compiler uses Bazel; Rattle Foundation's standalone Preview 4 can prove on Linux and build/run
(but not prove) on Windows. Compiler-independent editor and lint features need neither toolchain.
Foundation proof support is experimental and opt-in.

| | x86-64 Linux | ARM64 Linux | macOS | Windows |
|---|---|---|---|---|
| Highlighting, snippets, `\name` input | ✓ | ✓ | ✓ | ✓ |
| Outline, hover, go to definition, completions, signature help | ✓ | ✓ | ✓ | ✓ |
| rattle-lint's static rules, in the editor and on the command line | ✓ | ✓ | ✓ | ✓ |
| Proofs and Goals panel | original Bazel checkout or Foundation Preview 4 | from an x86-64 Linux dev container¹ or Remote SSH | from an x86-64 Linux dev container¹ or Remote SSH | from WSL, a dev container¹ or Remote SSH |
| Errors as you type (Bazel) / compiler formatting | with a built original Rattle checkout | remote x86-64 Linux | remote x86-64 Linux | remote x86-64 Linux |
| 0.2.0 validation (historical) | VS Code, end to end, with proofs | server editing tests in an emulator | not run on a Mac | VS Code on Windows 11 x64, without proofs |
| 0.3.0 validation | workspace and extension tests; real Foundation Preview 4 via CLI and LSP | not retested | not retested | not retested |

¹ An x86-64 one. In a remote window VS Code installs the x86-64 Linux package by itself.

Where proofs can't run, rattle-ls says why in one message, and then only in the status bar.

![VS Code: the goal that the tactic doesn't prove, on the `return` that made it](docs/media/vscode-goal-hover.png)

The bug above is `return Some(low)` where a binary search should return `Some(mid)`. The code
compiles and passes a quick test; Rattle's prover refuses it because the `ensures hit` clause no
longer holds, and rattle-ls puts that refusal on the `return`, with the goal's statement.

![Hover a call to read the contract that it has to meet](docs/media/vscode-contract-hover.png)

![Neovim: tree-sitter-rattle colors the code and AnTT, rattle-ls shows the same goal](docs/media/neovim-goal.png)

## How it works

### Default Bazel backend

| When | rattle-ls runs | You see |
|---|---|---|
| You save a `.rt` or an `.antt` file | for each crate that the file is in, `bazel run //pkg:name.dev` (a cached proof trial, ~2 s for a small crate) or, with `proofMode = "build"`, `bazel build //pkg:name` | each goal that the tactic doesn't prove, as an error on its line, with the goal's name and statement, and the stub the compiler suggests for `proofs/` |
| You type | `rattle build --unproved` on a copy of the crate with your unsaved buffers (~70 ms) | syntax and type errors |
| You ask for one function (its code lens, its row in the panel) | `bazel run //pkg:name.dev -- --only FUNCTION --no-callees` | that function's goals. The others' goals stay; if you edited anything since their proof, they say so |
| You hover, or type a name or a call | its own outline of the crate and of Rattle's standard library | the function's signature, clauses and marks; completions |
| You format | `rattle_format`, from your Rattle checkout, on a copy | the lines that change |

The compiler prints each open goal's line but not its column. rattle-ls finds the column from
the goal's name (`returns-…` → the `return`, `in_bounds-items` → `items[..]`, `loop-low-…` → the
loop's head, `search-requires-…` → the call, `overflow_add-mid` → the expression assigned to `mid`),
and underlines the whole line when the name has no known form. See
[`crates/rattlekit-core/src/goals.rs`](crates/rattlekit-core/src/goals.rs).

### Optional Rattle Foundation backend (experimental)

[Rattle Foundation's cargo-rattle](https://github.com/rattle-foundation/rattle/blob/main/stack/cargo-rattle/PROVE-JSON.md) can emit version 1 JSONL proof diagnostics. It is an independent project. Bazel remains the default. To try the Foundation backend, install its standalone cargo-rattle (no Cargo or Bazel needed) and set `rattle.proofMode` to `foundation`. The executable is discovered on the installed PATH or in ~/.rattle/current; set `rattle.cargoRattle` for a direct executable, or `rattle.cargo` for an explicit Cargo-compatible wrapper. Proofs run offline. Other LSP clients can supply `{"proofMode":"foundation"}` as initialization options. See [the setup guide](docs/foundation-setup.md).

Saving a file or invoking the proof command now runs `cargo-rattle prove --message-format json --offline` (or its Cargo-wrapper equivalent) in the nearest ancestor containing `Rattle.json`. The command checks the project rather than a selected function. Open goals, errors and warnings are shown in the editor; new producers with `exact_to` underline the compiler's reported line or declaration rather than guessing a column. Older Preview 4 streams retain the labelled approximation. Only project-relative diagnostic paths resolving inside that project are underlined. This mode does not run Bazel's check-as-you-type. Newer v1 producers may report `checked` on a successful run. The Goals panel and lenses identify only explicit entries whose full source span uniquely matches a real local declaration and whose observed local inputs stayed unchanged during the run, labelled “covered last run” (including any reported limitations in the panel). This is historical coverage, not an unconditional per-function proof or a guarantee of contract strength or external dependency freshness. Unlisted declarations are unknown, even when `checked_may_lack` is absent; the original Preview 4 producer has no coverage list. Multiple crates using the same source are labelled separately. The local snapshot compares file metadata for visible project sources, proof files and Rattle manifests (bounded to 20,000 entries); hidden and generated build directories and external dependencies are not tracked. Symlinked or unreadable trees and oversized coverage sources withhold coverage markers. Watched-file events withdraw settled markers immediately, and a bounded five-second polling fallback withdraws them even in clients without file watchers. A rerun is necessary after changes outside this observable scope. A failed, truncated, malformed or unsupported-version stream is an error, never a successful check. Assumptions and other reported limits are included in the run status. Observed project edits or watched source/metadata changes withdraw the last result and cancel an active check; rerun manually after changes that the editor does not observe (including external dependencies). The default Bazel checker and its proof guarantees are unchanged.

For CI, `rattle-lint --proofs foundation PATH` runs each discovered Foundation project; optionally supply `--cargo CMD` (Cargo wrapper) or `--cargo-rattle CMD` (direct executable). To examine a saved capture, use `rattle-lint --from-foundation-json goals.jsonl --module-root PATH PATH`. JSON, SARIF and human output continue to work. A check with no reliable answer exits with 2. A successful project verdict is reported as such, not as evidence for individual functions.

### What “proved” means in the default Bazel backend

A function is called proved only when all of this holds; otherwise its line says why not, or offers
to prove it:

- **This crate's own check passed**, in its own words: the trial's last line, or Bazel's record that
  the target was built with its proofs. A dependency's messages, an exit with no message, or a
  timeout prove nothing. When some goals are open, a second trial of only the other functions has to
  pass before they are called proved.
- **The compiler has that function**, in its own list of the crate's functions (`rattle mir`, with
  the options that Bazel uses), and the file is one that the crate's `mod`s lead to, with every
  `#[cfg]` on the way known and true. Which crates a package has, their roots and which modules are
  `unproved` come from `bazel query` and Bazel's own command, not from reading BUILD.bazel.
- **Nothing that the crate rests on has changed since**, on disk or in an open editor: every source
  file that Bazel names for it (dependencies, specs, proofs, BUILD files, the rules, the compiler),
  and the module's Bazel settings. A new comment counts too. If you undo the edit, "proved" is back.

This adds about 1.2 s to each check of a small crate, with or without open goals. On 42 of Rattle's own programs, all 236 functions were called proved, as they should be.

With no Rattle checkout, the standard library is a copy of its public signatures and contracts at
Rattle commit 3237c1496 ([`std.rt`](crates/rattlekit-core/data/std.rt)), which rattle-ls carries.

## Requirements

For Foundation without Bazel, see [the standalone toolchain setup guide](docs/foundation-setup.md)
for offline discovery, editor configuration and explicit command overrides.

To edit, none. For Bazel proofs, type errors and formatting:

- x86-64 Linux, the supported native proof platform.
- A Rattle checkout with the compiler built (`rattle/build/rattle`; Rattle's README explains the
  4–6 hour bootstrap) and Bazelisk installed as `bazel`.
- Your crate in a Bazel package with a `rattle_binary` or `rattle_library` rule, inside the Rattle
  module or a module that depends on it (Rattle's `tests/outside` shows how).

## Install

### rattle-ls and rattle-lint

Download the binaries listed on the desired [GitHub release](https://github.com/ohernandezdev/rattlekit/releases).
Archives contain both programs and their licenses. The Linux packages use static musl binaries.
The 0.2.0 release provided Linux and Windows packages; use the actual assets listed for each later
release. macOS packages require native validation before publishing.

For example, when the 0.3.0 x86-64 Linux asset is available:

```sh
version=0.3.0
target=x86_64-unknown-linux-musl
archive=rattlekit-$version-$target.tar.gz
base=https://github.com/ohernandezdev/rattlekit/releases/download/v$version
(
  set -e
  curl -fLO "$base/$archive"
  curl -fLO "$base/SHA256SUMS"
  awk -v file="$archive" '$2 == file' SHA256SUMS | sha256sum --check -
  tar xzf "$archive"
  mkdir -p ~/.local/bin
  install -m 755 "rattlekit-$version-$target/rattle-ls" "rattlekit-$version-$target/rattle-lint" ~/.local/bin/
)
```

For Windows, select the matching `*-pc-windows-msvc.zip` asset if available and verify its
SHA-256 using the same release's checksum file.

Or build them: `cargo install --git https://github.com/ohernandezdev/rattlekit rattle-ls rattle-lint`.

The VS Code extension bundles its own rattle-ls; every other editor needs it on `PATH`.

### VS Code (and Cursor, VSCodium, code-server)

Install **Rattle Language Support (unofficial)** from the Marketplace or Open VSX, or build it:

```sh
# Use Rust 1.101.0, matching CI and the license inventory.
scripts/build-all.sh linux-x64      # or darwin-arm64, win32-x64, ..; with no argument, all eight
# NATIVE_MUSL=1 scripts/build-all.sh linux-x64   # on a matching x86-64 Linux host, without Zig
code --install-extension dist/rattle-language-support-linux-x64-0.3.0.vsix
```

Settings are under `rattle.*`: `proofMode` (`dev` by default, `build`, or experimental
`foundation`), `proofOnSave`, `checkOnChange`, `lint`, `bazel`, `cargoRattle`, `cargo`,
`compiler`, `formatter`, `bazelArgs`, `niceness`, `timeoutSecs`, `codeLens`, `server.path`,
`antt.path`. **Rattle: Configure Foundation proofs** enables the experimental backend only in
the current trusted workspace. **Rattle: Prove this crate now** and **Rattle: Prove this function**
run a proof check; Foundation always checks the whole project. If `antt` is on PATH, `.antt`
files also get AnTT's own `antt lsp`. The extension does not start servers in untrusted folders.

### Neovim (0.11+)

Add the plugin folder to your runtime path; it sets the file types and enables the servers:

```lua
vim.opt.runtimepath:append('/path/to/rattlekit/editors/neovim')
```

or, with lazy.nvim, `{ dir = '/path/to/rattlekit/editors/neovim' }`. It defines `rattle_ls`
(`editors/neovim/lsp/rattle_ls.lua`) and, when `antt` is installed, `antt_lsp`. `:RattleProve` checks
the current crate, and `:RattleProveFunction` the function at the cursor.

For tree-sitter highlighting, build the parsers into the plugin folder once (needs the
`tree-sitter` CLI 0.25+ and a C compiler): `editors/neovim/install-parsers.sh`. It builds
tree-sitter-rattle and tree-sitter-antt and copies their queries, and the plugin starts them for
`.rt` files, with AnTT injected into contracts. Without them, `.rt` is colored as Rust.

### Helix

Append [`editors/helix/languages.toml`](editors/helix/languages.toml) to
`~/.config/helix/languages.toml`, set the two grammar paths to your clone, then run
`hx --grammar build` and copy the queries as its comments say.

### Emacs (eglot)

```elisp
(load "/path/to/rattlekit/editors/emacs/rattle-mode.el")
(add-hook 'rattle-mode-hook #'eglot-ensure)
```

### Zed

**zed: install dev extension** and choose `editors/zed`. It starts `rattle-ls` from `PATH` (or
`lsp.rattle-ls.binary.path` in your settings) for `.rt`, and `antt lsp` for `.antt`, and colors
both with tree-sitter-rattle and tree-sitter-antt, which Zed builds from this repository.

### JetBrains (IntelliJ, RustRover, CLion…)

See [`editors/jetbrains/README.md`](editors/jetbrains/README.md): the TextMate bundle for colors and
LSP4IJ for the server.

### tree-sitter

See [`tree-sitter-rattle/README.md`](tree-sitter-rattle/README.md) for its nodes, queries and
coverage. Any editor that takes a tree-sitter grammar can use `tree-sitter-rattle/` (and
`tree-sitter-antt/` for the injection).

### Other editors

Any LSP client works: run `rattle-ls` over stdio for files of language `rattle` (`*.rt`). Settings
go in `initializationOptions` (camelCase, as in VS Code without the `rattle.` prefix). The TextMate
grammar is [`editors/textmate/rattle.tmLanguage.json`](editors/textmate/rattle.tmLanguage.json); it
embeds `source.antt` from [`antt.tmLanguage.json`](editors/textmate/antt.tmLanguage.json).

A client can also use three things that LSP has no words for. `rattle/goals` (a notification) has the
open goals of each function after a proof run, which VS Code's panel shows; `rattle/status` says what
the server is doing; and the request `rattle/prove` takes `{ uri }`, `{ uri, position }` or
`{ uri, function }` and proves the crate or that function. The types are in
[`crates/rattle-ls/src/proofs.rs`](crates/rattle-ls/src/proofs.rs).

## rattle-lint

For optional historical contract-strength and regression reports from Couplet, see the [saved report import guide](docs/couplet-import.md). This reads JSON only and does not run Couplet.

A linter whose rules read Rattle's own structures: the compiler's report of open goals, the
contracts in `.rt` files, the `rattle_*` rules in BUILD files. Most come from Rattle's
[threat model](https://github.com/anthropics/rattle/blob/main/rattle/docs/THREAT_MODEL_DETAILS.md),
which lists contracts that the compiler accepts with no warning but that say less than they read.

```sh
rattle-lint path/to/crate                      # static rules, human output
rattle-lint --proofs dev path/to/crate         # also run the proof check and report open goals
rattle-lint --format sarif -o out.sarif .      # for GitHub code scanning
bazel build //... 2>&1 | tee proof.log; rattle-lint --from-log proof.log .   # goals from a CI log
```

```text
warning[spaceless-operator]: `n+1` is one name in AnTT, not an expression; put spaces around `+`
  --> src/lib.rt:18:24
   |
18 |     ensures { result ≡ n+1 }
   |                        ^^^
   = help: In AnTT, `n+1` and `x∷[]` are single names. Put spaces around every operator: `n + 1`, `x ∷ []`.
```

Formats: `human` (default), `json`, `sarif` (2.1.0, validated against the OASIS schema). It exits
with 1 when a finding is at least `--fail-on` (default `error`), and with 2 on bad usage or when a
proof check gave no answer: Bazel failed for a reason that it doesn't know, no crate was found, or the
log is of such a run. That holds with `--fail-on never` too. `--rule` and
`--disable` pick rules; `--list-rules` lists them. [`examples/github-action/rattle-lint.yml`](examples/github-action/rattle-lint.yml)
runs it in GitHub Actions and uploads to code scanning. rattle-ls runs the static rules on open
files too (setting `lint`).

On Rattle's own repository (8,007 `.rt` files) the static rules take 1.4 s. Most of what they find
there is `missing-contract` (5,903: Rattle's guide says most of the library has no functional
contracts yet) and test fixtures that break rules on purpose; the clause rules
(`misleading-pattern`, `spaceless-operator`, `mixed-script`, `hash-collision`) find nothing in it.

### Rules

#### unproved-goal

*error*. A goal that the crate's tactic and proofs don't prove. Read the goal and the facts the compiler prints. If the goal is false, fix the code, its contract or an invariant; otherwise answer it in proofs/.

#### compile-error

*error*. An error that the compiler reported while checking proofs. Fix the error; no proof is checked until the crate compiles.

#### unproved-build

*warning*. A build file, flag or script that skips proofs. `proved = False`, `proves_on_build = False`, `unproved = [..]` and `rattle build --unproved` build code that no theorem covers; in Rattle such code can corrupt memory even when it is safe. Keep them out of release paths.

#### ffi-axiom

*warning*. A foreign function, whose contract is taken as an axiom. A verified program that calls foreign code assumes each foreign contract; one false axiom voids every guarantee, memory safety included (THREAT_MODEL.md, With foreign code). A clause-free import is assumed safe at any arguments. Read each contract as the logic means it, and prefer `&mut` or `requires*` for pointers.

#### proof-axioms

*note*. A crate that lets its proofs use axioms. Every verdict that depends on this crate holds only if these axioms do (THREAT_MODEL.md, With axioms in proofs).

#### missing-contract

*warning*. A public function in a `#![total]` crate with no `requires` or `ensures`. Its proof shows only that it is safe and total; it promises callers nothing about its result. State what it computes with `ensures`.

#### unchecked-unsafe

*warning*. An `unsafe` block in a function that has no contract. Rattle verifies unsafe code, but the facts it relies on have to come from the function's contract. With none, it must hold for any argument, which usually needs a proof by hand; state the precondition with `requires` or `requires*`.

#### misleading-pattern

*warning*. A constant's name or a suffixed literal in a clause's pattern, which binds a variable and matches anything. `Some LIMIT ↦ ..` matches any `Some`, and so do `Some 1u8`, `Some -1` and `Some 'a'` (THREAT_MODEL_DETAILS.md, Contracts that mislead). Compare instead: `result ≡ Some types.LIMIT`.

#### spaceless-operator

*warning*. An operator with no spaces around it in a clause, which AnTT reads as part of a name. In AnTT, `n+1` and `x∷[]` are single names. Put spaces around every operator: `n + 1`, `x ∷ []`.

#### new-in-requires

*warning*. A reference's `.new` in a precondition. `.new` is the value when the borrow ends, so a `requires` that reads it can make the contract empty (THREAT_MODEL_DETAILS.md). Use `.old` for the value at the call.

#### io-without-always

*warning*. A function with `requires io` or `ensures io` but no `always io`. Without `always io`, a function may do any IO between its start and its end; `ensures io { .. }` alone allows any system call (THREAT_MODEL_DETAILS.md).

#### trivial-clause

*warning*. `ensures { ⊤ }`, which says nothing, or `requires { ⊥ }`, which no caller can meet. A clause that is `⊤` leaves no goal, and a `requires` that is `⊥` makes every claim about the function vacuous.

#### hash-collision

*warning*. A claim that allows an unnamed hash collision, which is always true. `result ≡ file ⊎ Collision` holds of any result, since some two inputs always share a hash. Name the inputs: `result ≡ file ⊎ Collide result file` (REFERENCE.md).

#### mixed-script

*warning*. A name that mixes Latin letters with look-alike Cyrillic or Greek ones. A name can look like another, such as `result`, through a letter from another alphabet (THREAT_MODEL_DETAILS.md). Retype it in one script.

## Honest limits

- **Rattle is a research preview.** Its syntax and its compiler's messages will change, and
  rattle-ls reads those messages as text.
- **Columns are recovered, not reported.** See "How it works".
- **`dev` mode is a trial.** It rechecks what changed with a cache and gives no verdict; only a
  build (`proofMode = "build"`, or `bazel build` yourself) verifies the whole program.
- **Typing checks need the standard library built** (`bazel-bin/library/*/*.rti`, which any proved
  build of a crate leaves behind) and work for crates that depend only on it.
- **Hover, completions and go to definition are syntactic.** They know a variable's type only when
  its declaration shows it, so a method call may offer several candidates.
- **One function's check takes the others' contracts as they are**, and also covers functions whose
  names start the same, since the compiler takes a prefix.
- **"Proved" is given sparingly.** Any edit, even to a comment, takes it back for the whole crate and
  for the crates above it, until the next check. These say "not checked" although their check may have
  passed: `#[test]` functions, in both modes; functions in a module that a macro writes, or behind a
  `#[cfg]` or `#[cfg_attr]` that rattle-ls can't settle; methods in an `impl Type<'_>`; two functions
  that it can't tell apart; and a
  function whose name begins the name of one with open goals (`add`, when `add_all` has some).
- **A `select()` as the value of `proved`** on a `rattle_binary` is not read in `proofMode = "build"`:
  functions can say "proved" though the branch that Bazel took is `False`. `dev` mode is right.
- **Saving two crates of one package at once** may check only the last one; the other says "changed
  since its proof".
- **"Proved" assumes what the crate assumes**: its axioms, and the contracts of foreign functions.
  rattle-lint lists both.
- **rattle-ls doesn't see everything that could change a proof.** It doesn't watch environment
  variables, `/etc/bazel.bazelrc` or files that a `.bazelrc` imports. When another program changes a
  file outside the folders that your editor watches, "proved" goes within about 5 seconds, not at once.
- **Saving while a proof runs restarts it.** Rattle's threat model warns that editing during a
  build can leave a result about the earlier text; rattle-ls kills the old run first, but a
  verdict you rely on should come from a clean `bazel build`.

## Development

```sh
cargo test                                # unit tests; LSP and linter tests against a real Rattle
cd editors/vscode && npm test             # grammar, panel and snippet tests
scripts/build-all.sh                      # every package and program, in dist/; publishes nothing
cd tree-sitter-rattle && tree-sitter test # grammar corpus tests
cd editors/vscode/e2e && npm ci           # then, in real VS Code, from the .vsix in dist/:
xvfb-run -a -s "-screen 0 3840x2400x24" env SCALE=2 node run.mjs     # squiggles and hovers
xvfb-run -a -s "-screen 0 1920x1200x24" node features.mjs            # panel, completions, messages
node host.mjs --vsix FILE.vsix            # what needs no Rattle, on Linux, macOS or Windows
```

The LSP tests and the VS Code end-to-end test need a bootstrapped Rattle at `RATTLE_SRC` (default
`~/tools/rattle-try/src/rattle`); they copy a fixture into `tests/programs/` of that checkout and
delete it afterwards. Without Rattle the LSP tests skip; set `RATTLEKIT_REQUIRE_RATTLE=1` to make
that an error.

## Credits and license

The logo was made with OpenAI's image model for this project; its master is
[`docs/media/logo-openai-1024.png`](docs/media/logo-openai-1024.png).

Rattle and AnTT are by Anthropic PBC under the Apache License 2.0. rattlekit is Apache-2.0 too;
see [LICENSE](LICENSE) and [NOTICE](NOTICE) for the parts that it copies or ports from Rattle and
AnTT. The programs and the VS Code package contain other projects' code: their licenses are in
[THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt), which `scripts/licenses.mjs` writes and each
download includes.
