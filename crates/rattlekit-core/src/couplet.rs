//! Read-only import of saved Couplet schema-1 `check` or `compare` JSON.
//!
//! The report identifies crates and functions, not source locations or the exact
//! current source. Never convert these rows into compiler diagnostics or proof
//! verdicts. The caller deliberately imports historical, unauthenticated data.
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation { Check, Compare }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Policy { Advisory, Strict, Regressions }
impl Policy {
    pub fn applies(self, op: Operation) -> bool {
        matches!((self, op), (Self::Advisory, _) | (Self::Strict, Operation::Check) | (Self::Regressions, Operation::Compare))
    }
}

#[derive(Debug, Deserialize)]
struct WireReport {
    schema_version: u32,
    version: String,
    exit_code: u8,
    crates: Vec<WireCrate>,
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct WireCrate {
    #[serde(rename = "crate")]
    name: String,
    functions: Vec<WireFunction>,
    checker: Option<String>,
    target: Option<String>,
    unread_public: Option<u64>,
    final_build: Option<String>,
    compared_with: Option<String>,
    error: Option<String>,
    skipped: Option<String>,
    #[serde(default)] exports_changed: bool,
    proposal: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct WireFunction {
    function: String,
    verdict: Option<String>,
    change: Option<String>,
    name: Option<String>,
    detail: String,
    why: Option<String>,
    reason: Option<String>,
    strategy: Option<String>,
    existence: Option<String>,
    #[serde(default, deserialize_with = "present_json")]
    allowed_input: Option<Value>,
    asks: Option<String>,
    promises: Option<String>,
    marks: Option<String>,
    marks_why: Option<String>,
    how: Option<String>,
    asks_example: Option<ComparisonExample>,
    promises_example: Option<ComparisonExample>,
    counterexample: Option<Counterexample>,
    witness: Option<BTreeMap<String, String>>,
    reading: Option<Value>,
    guess: Option<Value>,
    found: Option<Value>,
}

// Validate presence and shape, but do not reinterpret arbitrarily large numbers
// or other AnTT values. Display Couplet's own textual detail instead.
#[derive(Debug, Deserialize)]
struct Counterexample { inputs: serde_json::Map<String, Value>, r: Value, s: Value }
#[derive(Debug, Deserialize)]
struct ComparisonExample { inputs: serde_json::Map<String, Value>, result: Option<Value> }

// Unlike Option<Value>'s default, retain an explicit JSON null separately from an
// omitted field. Upstream writes allowed_input:null specifically for a no-input DRAFT.
fn present_json<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Impact { Concern, Incomplete, Advisory }

#[derive(Debug, Serialize)]
pub struct Finding {
    pub rule: &'static str,
    pub impact: Impact,
    pub crate_index: Option<usize>,
    pub crate_name: Option<String>,
    pub function: Option<String>,
    pub message: String,
}
impl Finding {
    pub fn level(&self) -> &'static str { if self.impact == Impact::Concern { "warning" } else { "note" } }
}

#[derive(Debug, Serialize)]
pub struct FunctionReport {
    pub function: String,
    pub result: String,
    pub detail: String,
    pub reason: Option<String>,
    pub why: Option<String>,
    pub strategy: Option<String>,
    pub existence: Option<String>,
    pub asks: Option<String>,
    pub promises: Option<String>,
    pub marks: Option<String>,
    pub marks_why: Option<String>,
    pub how: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct CrateReport {
    #[serde(rename = "crate")]
    pub name: String,
    pub target: Option<String>,
    pub checker: Option<String>,
    pub compared_with: Option<String>,
    pub unread_public: Option<u64>,
    pub final_build: Option<String>,
    pub exports_changed: bool,
    pub functions: Vec<FunctionReport>,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub operation: Operation,
    pub schema_version: u32,
    pub producer_version: String,
    pub producer_exit_code: u8,
    pub crates: Vec<CrateReport>,
    pub findings: Vec<Finding>,
}
impl Report {
    pub fn incomplete(&self) -> bool { self.findings.iter().any(|f| f.impact == Impact::Incomplete) }
    pub fn concerns(&self) -> usize { self.findings.iter().filter(|f| f.impact == Impact::Concern).count() }
    pub fn assessment(&self) -> &'static str {
        if self.incomplete() { "incomplete" }
        else if self.concerns() > 0 { "concerns_reported" }
        else if self.findings.iter().any(|f| f.rule == "couplet-accepted") { "ledger_acceptance_reported" }
        else { "no_flagged_concerns_reported" }
    }
    pub fn gate(&self, policy: Policy) -> u8 {
        if policy == Policy::Advisory { return 0; }
        if self.incomplete() { return 2; }
        // A saved report cannot authenticate the ledger that accepted a loose contract.
        if self.concerns() > 0 || (policy == Policy::Strict && self.findings.iter().any(|f| f.rule == "couplet-accepted")) { 1 } else { 0 }
    }
}

// Producer text is untrusted. Prevent a path, function or ledger reason from
// drawing fake terminal lines, escape sequences or bidi-reordered status text.
fn visible(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_control() || matches!(c, '\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}') {
            out.extend(c.escape_default());
        } else { out.push(c); }
    }
    out
}
fn optional(s: Option<String>) -> Option<String> { s.map(|s| visible(&s)) }
fn nonempty(s: &str) -> bool { !s.trim().is_empty() }

fn check_name(verdict: &str) -> Option<&'static str> {
    Some(match verdict {
        "tight" => "ONE-LINER", "loose" => "COUPLET", "accepted" => "FREE VERSE",
        "changed" => "REVISED", "unknown" => "DRAFT", "impossible" => "WRITER'S BLOCK",
        _ => return None,
    })
}

// Couplet 0.8's documented existence cases (not a proof of intended correctness).
// If a later schema-1 producer changes the prose, don't turn that into a gate pass.
fn understood_tight_existence(s: &str) -> bool {
    let s = s.strip_prefix("total and verified; ").unwrap_or(s);
    matches!(s,
        "a result exists for every allowed input" |
        "a result exists for every allowed input with lists of up to a million items, longer ones weren't checked" |
        "a result exists for every allowed input unless the code runs out of room, by Rattle's proof of #[total]" |
        "a result confirmed at every allowed input tried, other inputs weren't checked")
}

/// The comparison's machine-readable subfields must not contradict its headline.
/// `change_of` in the producer computes weaker first, then unknown, then stronger
/// or same/safe. Some results (e.g. unchanged files or gone/new) don't run that comparison.
/// Return a reason to withhold a gate pass if supportive evidence is missing.
fn validate_comparison(f: &WireFunction, result: &str) -> Result<Option<&'static str>, String> {
    let (a, p, m) = (f.asks.as_deref(), f.promises.as_deref(), f.marks.as_deref());
    if !matches!(a, None | Some("same" | "less" | "no more" | "more" | "unknown"))
        || !matches!(p, None | Some("same" | "more" | "no less" | "less" | "unknown"))
        || !matches!(m, None | Some("same" | "more" | "less" | "unknown")) {
        return Err("unrecognized Couplet comparison subfield".into());
    }
    let worse = a == Some("more") || p == Some("less") || m == Some("less");
    let better = a == Some("less") || p == Some("more") || m == Some("more");
    let unknown = [a,p,m].contains(&Some("unknown"));
    let all_same = a == Some("same") && p == Some("same") && m == Some("same");
    let complete_pair = a.is_some() && p.is_some() && m.is_some();
    let contradiction = match result {
        "safe" => worse || better || unknown || all_same,
        "stronger" => worse || unknown,
        "same" | "bare" => worse || better || unknown || matches!(a, Some("no more")) || matches!(p, Some("no less")),
        "weaker" => !worse && complete_pair,
        _ => false,
    };
    if contradiction { return Err("Couplet comparison headline contradicts asks/promises/marks".into()); }
    // The pinned producer supplies an example for changed pre/postconditions and
    // a reason for changed marks. Missing evidence is incomplete, not a clean gate.
    let asks_evidence = !matches!(a, Some("less" | "more")) || f.asks_example.as_ref().is_some_and(|e| { let _ = &e.inputs; true });
    let promises_evidence = !matches!(p, Some("less" | "more")) || f.promises_example.as_ref().is_some_and(|e| { let _ = &e.inputs; e.result.is_some() });
    let marks_evidence = !matches!(m, Some("less" | "more")) || f.marks_why.as_deref().is_some_and(nonempty);
    if !asks_evidence || !promises_evidence || !marks_evidence {
        return Ok(Some("Comparison lacks a reported example or reason for a changed subfield."));
    }
    if (f.asks_example.is_some() && !matches!(a, Some("less" | "more")))
        || (f.promises_example.is_some() && !matches!(p, Some("less" | "more")))
        || (f.marks_why.is_some() && !matches!(m, Some("less" | "more"))) {
        return Ok(Some("Comparison has an example or reason inconsistent with its subfield."));
    }
    if unknown { return Ok(Some("A comparison subfield is unknown.")); }
    if matches!(result, "safe" | "stronger" | "weaker") && !nonempty(&f.detail) {
        return Ok(Some("Comparison lacks its explanatory detail."));
    }
    if f.how.is_some() && result != "same" {
        return Ok(Some("Unexpected unchanged-source explanation for this comparison result."));
    }
    let supported = match result {
        "safe" => complete_pair && (a == Some("no more") || p == Some("no less")),
        // Marks can establish stronger/weaker even for a pair with no contract.
        "stronger" => better && (complete_pair || (a.is_none() && p.is_none() && m == Some("more"))),
        "weaker" => worse && (complete_pair || (a.is_none() && p.is_none() && m == Some("less"))),
        "same" => all_same || (a.is_none() && p.is_none() && m.is_none() && f.how.as_deref() == Some("no file outside proofs/ changed")),
        "bare" => a.is_none() && p.is_none() && matches!(m, None | Some("same")),
        "new" | "gone" => a.is_none() && p.is_none() && m.is_none(),
        _ => true,
    };
    Ok((!supported).then_some("Comparison headline lacks the supporting subfields or unchanged-source explanation from the producer."))
}

/// The selected operation is authoritative: both commands share the same envelope.
/// Validate producer exit counts but never use exit 0 as evidence of completeness.
/// Check's --no-fail legitimately replaces semantic exit codes with 0.
pub fn parse(bytes: &[u8], operation: Operation) -> Result<Report, String> {
    let raw: WireReport = serde_json::from_slice(bytes).map_err(|e| format!("invalid Couplet JSON: {e}"))?;
    if raw.schema_version != 1 { return Err(format!("unsupported Couplet schema {}; expected 1", raw.schema_version)); }
    if !nonempty(&raw.version) || raw.exit_code > 2 { return Err("invalid Couplet version or exit_code".into()); }
    let mut report = Report { operation, schema_version: 1, producer_version: visible(&raw.version), producer_exit_code: raw.exit_code, crates: Vec::new(), findings: Vec::new() };
    let mut add = |rule, impact, i, c: Option<&str>, f: Option<&str>, message: String| report.findings.push(Finding {
        rule, impact, crate_index: i, crate_name: c.map(visible), function: f.map(visible), message: visible(&message),
    });
    if let Some(error) = &raw.error {
        if !nonempty(error) || !raw.crates.is_empty() || raw.exit_code != 2 { return Err("inconsistent Couplet command error report".into()); }
        add("couplet-unavailable", Impact::Incomplete, None, None, None, format!("Couplet reported a command error: {error}"));
        return Ok(report);
    }
    if operation == Operation::Compare && raw.crates.len() != 1 { return Err("Couplet compare must report one new crate (or a command error)".into()); }
    let (mut operational, mut check_incomplete, mut concern, mut compare_incomplete) = (false, false, false, false);
    let mut names = BTreeSet::new();
    if raw.crates.is_empty() {
        add("couplet-unavailable", Impact::Incomplete, None, None, None, "No crate was reported; nothing was checked".into());
    }
    for (i, c) in raw.crates.into_iter().enumerate() {
        if !nonempty(&c.name) { return Err("empty Couplet crate identity".into()); }
        if c.proposal.is_some() || (operation == Operation::Check && (c.compared_with.is_some() || c.exports_changed))
            || (operation == Operation::Compare && !c.compared_with.as_deref().is_some_and(nonempty)) {
            return Err(format!("report does not match selected {:?} operation", operation));
        }
        if !names.insert(c.name.clone()) {
            add("couplet-unavailable", Impact::Incomplete, Some(i), Some(&c.name), None,
                "Ambiguous reported crate identity; separate reports may refer to different folders".into());
        }
        let mut functions = Vec::new();
        let mut fn_names = BTreeSet::new();
        if c.error.is_some() && c.skipped.is_some() { return Err("Couplet crate cannot be both an error and skipped".into()); }
        if let Some(why) = c.error.as_ref().or(c.skipped.as_ref()) {
            if !nonempty(why) || !c.functions.is_empty() { return Err("invalid skipped or failed Couplet crate".into()); }
            operational = true;
            add("couplet-unavailable", Impact::Incomplete, Some(i), Some(&c.name), None, format!("Crate not checked: {why}"));
        } else {
            if operation == Operation::Check && c.unread_public.is_none() {
                return Err("Couplet check crate lacks unread_public (not a complete check report)".into());
            }
            if c.functions.is_empty() {
                add("couplet-unavailable", Impact::Incomplete, Some(i), Some(&c.name), None, "No functions were reported for this crate".into());
            }
            if !c.checker.as_deref().is_some_and(nonempty) {
                add("couplet-unavailable", Impact::Incomplete, Some(i), Some(&c.name), None, "Compiler/checker identity was not reported".into());
            }
        }
        if let Some(n) = c.unread_public.filter(|&n| n > 0) {
            check_incomplete = true;
            compare_incomplete = true;
            add("couplet-unread", Impact::Incomplete, Some(i), Some(&c.name), None, format!("{n} public functions reported unread; coverage is incomplete"));
        }
        if let Some(built) = &c.final_build {
            match built.as_str() {
                "passed" => {},
                "FAILED" => add("couplet-unavailable", Impact::Incomplete, Some(i), Some(&c.name), None,
                    "Couplet's final build failed; this is not a report of current compiler diagnostics".into()),
                _ => return Err("unrecognized Couplet final_build status".into()),
            }
        }
        if c.exports_changed {
            compare_incomplete = true;
            add("couplet-exports", Impact::Incomplete, Some(i), Some(&c.name), None, "Exports changed; Couplet cannot resolve all public re-exports".into());
        }
        for f in c.functions {
            if !nonempty(&f.function) || !fn_names.insert(f.function.clone()) { return Err("empty or duplicate function identity in Couplet crate".into()); }
            if f.reading.is_some() || f.guess.is_some() || f.found.is_some() { return Err("expected a Couplet check/compare report, not read/skim/hunt".into()); }
            let result = match operation {
                Operation::Check if f.change.is_none() && f.name.as_deref().is_some_and(nonempty) => f.verdict.as_deref(),
                Operation::Compare if f.verdict.is_none() => f.change.as_deref(),
                _ => None,
            }.ok_or("Couplet function does not match selected report operation")?;
            let mut issue = |rule, impact, message: &str| add(rule, impact, Some(i), Some(&c.name), Some(&f.function), message.into());
            if operation == Operation::Check {
                if f.asks.is_some() || f.promises.is_some() || f.marks.is_some() || f.how.is_some()
                    || f.asks_example.is_some() || f.promises_example.is_some() || f.marks_why.is_some() {
                    return Err("Couplet check function contains comparison evidence".into());
                }
                if check_name(result) != f.name.as_deref() { return Err("Couplet verdict and display name disagree".into()); }
                if !nonempty(&f.detail) { return Err("Couplet check result lacks explanatory detail".into()); }
                if matches!(result, "tight" | "loose" | "accepted" | "changed" | "impossible") && !f.strategy.as_deref().is_some_and(nonempty) {
                    return Err("settled Couplet result lacks its strategy".into());
                }
                if matches!(result, "tight" | "loose" | "accepted" | "changed") && !f.existence.as_deref().is_some_and(nonempty) {
                    return Err("Couplet result lacks its existence assessment".into());
                }
                if result != "unknown" && f.reason.is_some() {
                    return Err("settled Couplet verdict contradicts its unresolved reason code".into());
                }
                if matches!(result, "tight" | "impossible") && (f.counterexample.is_some() || f.witness.is_some()) {
                    return Err("Couplet verdict contradicts its counterexample or witness".into());
                }
                if matches!(result, "tight" | "loose" | "accepted" | "changed") && f.allowed_input.as_ref().is_some_and(Value::is_null) {
                    return Err("settled Couplet verdict contradicts its missing allowed input".into());
                }
            } else {
                if f.name.is_some() || f.strategy.is_some() || f.existence.is_some() || f.allowed_input.is_some()
                    || f.counterexample.is_some() || f.witness.is_some() {
                    return Err("Couplet comparison function contains check evidence".into());
                }
                if let Some(why) = validate_comparison(&f, result)? { issue("couplet-unavailable", Impact::Incomplete, why); }
            }
            match (operation, result) {
                (Operation::Check, "tight") => {
                    if !understood_tight_existence(f.existence.as_deref().unwrap_or("")) {
                        issue("couplet-unavailable", Impact::Incomplete, "Unrecognized existence assessment on a tight contract; no gate pass inferred.");
                    }
                }, // At most one answer under the contract; not intended correctness.
                (Operation::Check, "loose" | "changed" | "accepted") => {
                    let pair = f.counterexample.as_ref().ok_or("loose/changed/accepted Couplet result lacks its counterexample")?;
                    // Read the fields to ensure the wire shape is present. Do not compare numeric values:
                    // serde_json's default representation can round huge inputs. The producer's detail is retained.
                    if pair.r.is_null() || pair.s.is_null() { return Err("Couplet counterexample lacks concrete result values".into()); }
                    let _ = &pair.inputs;
                    // `--no-witness` omits this field; a reported failed witness on a
                    // settled pair is incomplete. Unknown verdicts can retain failed witnesses.
                    if f.witness.as_ref().is_some_and(|w| w.len() != 2 || w.values().any(|v| v != "accepted")) {
                        issue("couplet-unavailable", Impact::Incomplete, "Reported witness checks do not confirm both bodies.");
                    }
                    if matches!(result, "accepted" | "changed") && !f.why.as_deref().is_some_and(nonempty) {
                        return Err("ledger-related Couplet result lacks its reason".into());
                    }
                    if result == "accepted" {
                        issue("couplet-accepted", Impact::Advisory, "Producer reports an intentionally loose contract accepted by a ledger; the importer does not authenticate that ledger.");
                    } else {
                        concern = true;
                        issue(if result == "loose" { "couplet-loose" } else { "couplet-revised" }, Impact::Concern,
                            if result == "loose" { "Couplet reports two different answers satisfying the contract; this need not be a defect." }
                            else { "Couplet reports a loose contract no longer covered by its previous ledger acceptance." });
                    }
                }
                (Operation::Check, "impossible") => {
                    if !f.why.as_deref().is_some_and(nonempty) { return Err("impossible Couplet result lacks its reason".into()); }
                    check_incomplete = true; // Producer uses exit 2, separate from a genuine incomplete check.
                    issue("couplet-impossible", Impact::Concern, "Couplet reports an impossible contract or admissible input with no answer; this is not a compiler/proof failure report.");
                }
                (Operation::Check, "unknown") => {
                    if !matches!(f.reason.as_deref(), Some("unsupported" | "build" | "timeout" | "undecided" | "no_input" | "no_answer"))
                        || !f.why.as_deref().is_some_and(nonempty) { return Err("unknown Couplet verdict lacks a recognized reason and explanation".into()); }
                    check_incomplete = true;
                    issue("couplet-unknown", Impact::Incomplete, "Couplet did not settle the contract; no positive or negative proof is inferred.");
                }
                (Operation::Compare, "weaker" | "gone") => {
                    concern = true;
                    issue(if result == "weaker" { "couplet-weaker" } else { "couplet-gone" }, Impact::Concern,
                        if result == "weaker" { "Couplet reports a possible regression in the contract or marks." }
                        else { "Couplet reports a function gone; a re-export or other source change may affect this conclusion." });
                }
                (Operation::Compare, "unknown" | "retyped") => {
                    compare_incomplete = true;
                    issue(if result == "unknown" { "couplet-unknown" } else { "couplet-retyped" }, Impact::Incomplete,
                        "Couplet did not establish contract compatibility for this function.");
                }
                (Operation::Compare, "stronger" | "safe" | "new" | "same" | "bare") => {},
                _ => return Err(format!("unsupported Couplet {:?} result '{}'", operation, visible(result))),
            }
            if operation == Operation::Check && result != "unknown" && c.final_build.as_deref() != Some("passed") {
                issue("couplet-unavailable", Impact::Incomplete, "No successful final build was reported for this verdict.");
            }
            functions.push(FunctionReport { function: visible(&f.function), result: result.into(), detail: visible(&f.detail),
                reason: optional(f.reason), why: optional(f.why), strategy: optional(f.strategy), existence: optional(f.existence),
                asks: optional(f.asks), promises: optional(f.promises), marks: optional(f.marks), marks_why: optional(f.marks_why), how: optional(f.how) });
        }
        report.crates.push(CrateReport { name: visible(&c.name), target: optional(c.target), checker: optional(c.checker),
            compared_with: optional(c.compared_with), unread_public: c.unread_public, final_build: c.final_build,
            exports_changed: c.exports_changed, functions });
    }
    let expected = match operation {
        Operation::Check if operational || check_incomplete => 2,
        Operation::Compare if concern => 1, // Match upstream precedence, independently of our gate.
        Operation::Compare if operational || compare_incomplete => 2,
        _ if concern => 1,
        _ => 0,
    };
    if raw.exit_code != expected && !(operation == Operation::Check && !operational && raw.exit_code == 0) {
        return Err(format!("Couplet exit_code {} contradicts its reported {:?} results (expected {expected})", raw.exit_code, operation));
    }
    Ok(report)
}
