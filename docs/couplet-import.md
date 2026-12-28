# Import Couplet contract analysis (experimental)

[Couplet](https://github.com/notrabbits/rattle-couplet) is a separate project for studying what Rattle contracts allow, including underdetermined results and changes to existing contracts. rattle-lint optionally reads its **saved JSON schema 1** reports. It does not install or run Couplet, access source paths from the report, or imply endorsement or proof verification.

Use a trusted, separately installed Couplet toolchain and a trusted project to obtain a report, for example:

```sh
couplet check --json /path/to/crate > check.json
couplet compare --since v1.0 /path/to/crate --json > compare.json
```

Keep the report even when Couplet returns nonzero. Its [JSON protocol and exit codes](https://github.com/notrabbits/rattle-couplet/blob/a06aaa5d34420d77c1425db829cc00487bb47859/docs/json.md) distinguish concerns and incomplete runs; `--no-fail` can mask several verdicts. The importer inspects the report itself, not just its declared exit code.

```sh
rattle-lint --from-couplet-json check.json
rattle-lint --from-couplet-json check.json --format json --contract-policy strict
rattle-lint --from-couplet-compare-json compare.json --format sarif --contract-policy regressions
```

The flags select **report-only mode**: no implicit source scan, no compiler or subprocess, no dependency installation, and no use of paths embedded in the input. They cannot be combined with source paths, proof execution, compiler-log imports or source lint rule selection. Each accepts a complete regular JSON file up to 16 MiB. Older bare per-crate `work/reports` files are not the current schema-1 envelope. The selected operation is explicit because `check` and `compare` share an outer schema. The importer rejects unsupported versions, malformed reports, contradictory declared exit codes, mismatched verdict names and unexpected result types. Settled check verdicts need their expected supporting evidence; positive comparison results cannot contradict the producer's asks/promises/marks and need the supporting comparison fields or its unchanged-file explanation. Missing or unfamiliar supporting evidence cannot earn a gate pass. Unknown optional fields are ignored.

## What the importer means

- `loose` (COUPLET), `changed` (REVISED), `impossible` (WRITER'S BLOCK), and compare `weaker`/`gone` are reported concerns, not compiler errors or proof failures. A contract with several acceptable results can be intentional. `gone` may involve re-exports; do not conclude that an actual caller breaks from this alone.
- `unknown`, unread public functions, skipped/error/empty crates, a missing checker or unsuccessful final build, ambiguous identities, and compare `retyped`/changed exports are incomplete evidence. No proof answer is invented for any of them.
- `tight` describes the producer's contract uniqueness result, not intended correctness; inspect existence and model limitations. `accepted` is the producer's ledger decision, not a proof of strength. An imported ledger is not authenticated. `safe`/`same` on compare do not prove complete API compatibility; `bare` means there was no contract to compare.
- Reports lack trustworthy source revisions and source coordinates. Every finding is historical and locationless: human output identifies reported crates/functions; JSON keeps results in `contract_analysis`, separate from source-lint `findings`; SARIF emits locationless results with reported identities in properties, not invented physical locations. Textual producer detail is preserved (including very large numbers) rather than reinterpreting arbitrary counterexample values. The original report remains the source of full structured evidence.

## Optional policies

- `advisory` (default): exit 0 for a structurally valid saved report, including reported concerns or incomplete analysis. This is successful **import**, not successful analysis. Invalid input or output errors exit 2.
- `strict` for `check`: exit 1 for reported loose, revised or impossible contracts, or for ledger-accepted contracts (the importer cannot authenticate the ledger). An incomplete analysis takes precedence and exits 2. Exit 0 means no such concern and no known incomplete coverage **in the imported report**, not a fresh verification or trusted gate on current code.
- `regressions` for `compare`: exit 1 for reported weaker/gone contracts or functions, 2 when reported analysis is incomplete, otherwise 0. The precedence is deliberately more conservative than the producer's when concerns and incompleteness coexist.

These policies are separate from regular `--fail-on`; `--fail-on never` does not bypass a requested contract policy. Imported JSON is not authenticated; CI must run its own trusted producer, capture its report and maintain revision/provenance independently. Couplet itself is research software with limitations, and an external or stale report cannot certify untrusted source.

See the schema compatibility fixtures in `tests/fixtures/couplet`: hand-authored adversarial cases plus actual historical Preview 4 check/compare stdout for the upstream weak/fixed examples. The importer tests replay the JSON only; importing a report never executes Couplet.
