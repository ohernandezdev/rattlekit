# Couplet JSON schema 1 import fixtures

The `*-mixed.json` and `check-incomplete.json` files are hand-authored compatibility cases based on Couplet 0.8.0's [schema documentation](https://github.com/notrabbits/rattle-couplet/blob/a06aaa5d34420d77c1425db829cc00487bb47859/docs/json.md) and its documented weak/tight example. **They are not real stdout captures and do not establish that Couplet was executed or that any contract was proved.** Public `reports/` files in Couplet's repository are older bare per-crate artifacts; the current `--json` envelope is the format tested here. The synthetic fixture functions and paths do not point to source files.

- `check-mixed.json`: reported tight, loose, accepted, revised and impossible results. Its producer exit is 2 (impossible); the explicit strict import policy treats the reported concern as exit 1 if all selected analysis completed.
- `check-incomplete.json`: a mix of unknown, unread, skipped, failed-build and empty report rows. Not a complete analysis, even if a producer or `--no-fail` would call some rows successful.
- `compare-mixed.json`: reported weaker, gone, retyped, unknown, safe, stronger, same, new and bare; incomplete coverage takes precedence in the import gate even though the producer uses exit 1 for weaker/gone first.

## Actual Preview 4 producer captures

`check-preview4-real.json` and `compare-preview4-real.json` are unmodified stdout from Couplet 0.8.0 at [`a06aaa5d34420d77c1425db829cc00487bb47859`](https://github.com/notrabbits/rattle-couplet/tree/a06aaa5d34420d77c1425db829cc00487bb47859) (Apache-2.0), on the two small upstream [`bigger_weak`](https://github.com/notrabbits/rattle-couplet/tree/a06aaa5d34420d77c1425db829cc00487bb47859/examples/bigger_weak) and [`bigger_fixed`](https://github.com/notrabbits/rattle-couplet/tree/a06aaa5d34420d77c1425db829cc00487bb47859/examples/bigger_fixed) examples. The source `couplet.py` SHA-256 was `cc7987b15af7ec9361f6c9d92ad562b782002fb8af3e292fcabc9b6be2a3ef89`. Explicit Foundation Linux x86-64 Preview 4 toolchain reported `0.1.0-preview.4+9e57822798fe`; its published archive SHA-256 was `28c8ecdd1abdf68c17d87b962b176458b3c00cf6e19b6eb7bab692b1baa77ef8`.

The capture was obtained in a filesystem-isolated Bubblewrap process (read-only script and toolchain, fresh writable fixture folder/HOME, empty acceptance ledger and attempts directory, no inherited credentials or host HOME, socket creation blocked by seccomp and verified with EPERM). Only public synthetic examples were analysed. Each command was externally bounded to 240 seconds:

```sh
python3 /work/couplet-src/couplet.py check --minutes 1 --json /work/projects/bigger_weak /work/projects/bigger_fixed
python3 /work/couplet-src/couplet.py compare /work/projects/bigger_fixed /work/projects/bigger_weak --json
```

Both commands returned 1 as recorded in JSON. The first reports a loose result with confirmed witness bodies and a tight result, both with a passed final build and zero unread public functions; the second reports weaker promises with an example. This is historical output for these examples, not current compiler verification or an audit of general Couplet correctness. Tests replay the captured JSON only; there is no Couplet download/execution in the test suite or importer.
