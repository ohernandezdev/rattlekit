# Foundation Preview 4 live smoke fixtures

Two deliberately small projects, independent of Bazel and external dependencies.

- `proved`: a library with a bounded `double` function and one test. A proof of this library does not run its tests or constitute a whole-program proof.
- `refused`: an overflowing midpoint, which the published Preview 4 toolchain refuses with goal `overflow_add-result` at line 8. The older JSONL format reports the line, not an exact expression span.

The fixture examples follow Rattle Foundation's [Preview 4 sources](https://github.com/rattle-foundation/rattle/tree/9e57822798fe1ee3dd8db771fc9cd88ac631c053/stack/cargo-rattle) (Apache-2.0). The live smoke generates JSONL from the pinned release afresh, rather than passing off synthetic streams as compiler output. Do not edit the fixture line layout without updating the test assertions. The protocol fixtures in `../foundation` still cover the mock producer used by routine workspace tests.
