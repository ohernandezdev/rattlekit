//! Saved contract report import is deliberately independent of source linting and proof runs.
use std::io::{Read, Write};
use std::path::Path;
use std::process::ExitCode;
use std::fmt::Write as _;

use rattlekit_core::couplet::{self, Report, Operation, Policy};
use serde_json::{json, Value};

// A report can contain huge counterexamples. Avoid unbounded allocation and never
// read a stream/device from an imported path as if it were a completed saved file.
const MAX_REPORT_BYTES: u64 = 16 * 1024 * 1024;
const NOTICE: &str = "Imported historical Couplet report; source, checker, ledger and completeness not independently verified. These results are not compiler diagnostics or proof guarantees.";

fn read(path: &Path) -> Result<Vec<u8>, String> {
    // Check before opening, to avoid blocking on a FIFO in normal usage.
    let meta = std::fs::metadata(path).map_err(|e| format!("cannot access Couplet report: {e}"))?;
    if !meta.is_file() || meta.len() > MAX_REPORT_BYTES { return Err("Couplet report must be a regular file of at most 16 MiB".into()); }
    let file = std::fs::File::open(path).map_err(|e| format!("cannot open Couplet report: {e}"))?;
    let mut bytes = Vec::new();
    file.take(MAX_REPORT_BYTES + 1).read_to_end(&mut bytes).map_err(|e| format!("cannot read Couplet report: {e}"))?;
    if bytes.len() as u64 > MAX_REPORT_BYTES { return Err("Couplet report exceeds 16 MiB".into()); }
    Ok(bytes)
}

fn payload(report: &Report, policy: Policy) -> Value {
    json!({
        "notice": NOTICE,
        "source_verified": false,
        "policy": policy,
        "assessment": report.assessment(),
        "gate_exit_code": report.gate(policy),
        "report": report,
    })
}

fn human(report: &Report, policy: Policy) -> String {
    let mut out = format!("{NOTICE}\nCouplet {} {:?} (schema {}, producer exit {})\n", report.producer_version, report.operation, report.schema_version, report.producer_exit_code);
    for (index, c) in report.crates.iter().enumerate() {
        let _ = writeln!(out, "\n[{}] {}", index + 1, c.name);
        if let Some(target) = &c.target { let _ = writeln!(out, "  target: {target}"); }
        if let Some(checker) = &c.checker { let _ = writeln!(out, "  checker: {checker}"); }
        if let Some(old) = &c.compared_with { let _ = writeln!(out, "  compared with: {old}"); }
        if let Some(final_build) = &c.final_build { let _ = writeln!(out, "  final build reported: {final_build}"); }
        for f in &c.functions {
            let _ = writeln!(out, "  {}: {}{}", f.function, f.result,
                if f.detail.is_empty() { String::new() } else { format!(" — {}", f.detail) });
            if let Some(existence) = &f.existence { let _ = writeln!(out, "    existence: {existence}"); }
            if let Some(why) = &f.why { let _ = writeln!(out, "    explanation: {why}"); }
        }
    }
    for f in &report.findings {
        let crate_label = f.crate_name.as_deref().unwrap_or("report");
        let function = f.function.as_ref().map(|name| format!("::{name}")).unwrap_or_default();
        let _ = writeln!(out, "{}[{}] {crate_label}{function}: {}", f.level(), f.rule, f.message);
    }
    let _ = writeln!(out, "\nAssessment: {}; policy {:?}; exit {}. No proof verification was performed.", report.assessment(), policy, report.gate(policy));
    out
}

fn sarif(report: &Report, policy: Policy) -> Value {
    // SARIF locations are optional. A saved Couplet report does not include physical
    // source coordinates or a verified revision, so do not fabricate them.
    let mut rules = std::collections::BTreeMap::new();
    for f in &report.findings {
        rules.entry(f.rule).or_insert_with(|| json!({"id": f.rule,
            "shortDescription": {"text": f.rule.replace('-', " ")},
            "defaultConfiguration": {"level": f.level()}}));
    }
    let results: Vec<_> = report.findings.iter().map(|f| json!({
        "ruleId": f.rule,
        "level": f.level(),
        "message": {"text": format!("{} — {}", f.message, NOTICE)},
        "properties": {"reported_crate": f.crate_name, "reported_crate_index": f.crate_index,
                        "reported_function": f.function, "impact": f.impact, "source_verified": false},
    })).collect();
    json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {"driver": {"name": "rattle-lint Couplet import", "version": env!("CARGO_PKG_VERSION"),
                "informationUri": "https://github.com/ohernandezdev/rattlekit", "rules": rules.into_values().collect::<Vec<_>>()}},
            "properties": {"contract_analysis": payload(report, policy)},
            "results": results,
        }]
    })
}

pub fn execute(path: &Path, operation: Operation, policy: Policy, format: &str, output: Option<&Path>) -> ExitCode {
    let result = read(path).and_then(|bytes| couplet::parse(&bytes, operation));
    let report = match result {
        Ok(r) => r,
        Err(e) => { eprintln!("rattle-lint: {e}; no contract assessment is available"); return ExitCode::from(2); }
    };
    let text = match format {
        "json" => serde_json::to_string_pretty(&json!({"tool": "rattle-lint", "version": env!("CARGO_PKG_VERSION"),
            "mode": "couplet_import", "findings": [], "contract_analysis": payload(&report, policy)})).unwrap() + "\n",
        "sarif" => serde_json::to_string_pretty(&sarif(&report, policy)).unwrap() + "\n",
        _ => human(&report, policy),
    };
    let written = match output { Some(p) => std::fs::write(p, text), None => std::io::stdout().write_all(text.as_bytes()) };
    if let Err(e) = written { eprintln!("rattle-lint: {e}"); return ExitCode::from(2); }
    ExitCode::from(report.gate(policy))
}
