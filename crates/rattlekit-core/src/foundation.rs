//! Rattle Foundation's cargo rattle prove JSONL v1 protocol. This project-wide
//! runner uses only explicit positive declaration coverage, when the producer supplies it.
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use serde::Deserialize;
use serde_json::Value;
use crate::compiler::{Goal, GoalPrecision, Message, Report, Severity};
use crate::project::{self, Command};

pub fn root(path: &Path) -> Option<PathBuf> {
    project::find_up(path, &["Rattle.json"]).map(|p| project::canonical(&p))
}

pub fn command(root: &Path, cargo: &str) -> Command {
    Command { program: cargo.into(), args: ["rattle", "prove", "--message-format", "json", "--offline"].map(String::from).to_vec(), cwd: root.into() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict { Proved, Refused, TimedOut, Failed }

#[derive(Debug, Deserialize)]
struct Finished {
    verdict: Verdict,
    exit_status: i32,
    goals: usize,
    errors: usize,
    message: Option<String>,
    #[serde(default)] assumed: Vec<String>,
    #[serde(default)] assumed_may_lack: bool,
    #[serde(default)] axioms: Vec<String>,
    #[serde(default)] taken: Vec<String>,
    #[serde(default)] alone: Vec<String>,
    #[serde(default)] left_out: usize,
    errors_found: Option<usize>,
    errors_listed: Option<usize>,
    #[serde(default)] tests_not_run: usize,
    #[serde(default)] tests_not_run_may_be_more: bool,
    #[serde(default)] tests_not_proved: Vec<Value>,
    checked: Option<Vec<Checked>>,
    #[serde(default)] checked_may_lack: bool,
    #[serde(default)] unconfined: usize,
    #[serde(default)] without_contract: usize,
    #[serde(default)] contract_warnings: usize,
    #[serde(default)] contract_lint_skipped: bool,
}
#[derive(Debug, Deserialize)]
struct Position { line: u32, column: u32 }
#[derive(Debug, Deserialize)]
struct Fact { name: String, text: String, given: bool }
#[derive(Debug, Deserialize)]
struct Paste { purpose: String, text: String }
#[derive(Debug, Deserialize)]
struct GoalLine {
    id: usize,
    declaration: String,
    declaration_at: Position,
    name: String,
    message: String,
    file: String,
    line: u32,
    column: u32,
    status: String,
    exact_to: Option<String>,
    #[serde(default)] facts: Vec<Fact>,
    #[serde(default)] notes: Vec<String>,
    #[serde(default)] paste: Vec<Paste>,
}
#[derive(Debug, Deserialize)]
struct ErrorLine { id: usize, severity: String, message: String, file: Option<String>, line: Option<u32>, column: Option<u32> }

/// A compiler-supplied positive coverage record. Its coordinates are 1-based
/// character positions, with an exclusive end; not byte offsets.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Checked {
    #[serde(rename = "crate")]
    pub crate_name: String,
    pub declaration: String,
    pub file: String,
    pub line: u32,
    pub column: u32,
    pub end_line: u32,
    pub end_column: u32,
}

/// The reported verdict belongs to this project invocation only. `report.passed`
/// is never set; consumers use the explicit positive coverage records separately.
#[derive(Debug)]
pub struct Run {
    pub report: Report,
    pub verdict: Verdict,
    pub exit_status: i32,
    pub goals: usize,
    pub errors: usize,
    pub limitations: Vec<String>,
    /// None means an older producer, not an empty set of coverage.
    pub checked: Option<Vec<Checked>>,
    pub checked_may_lack: bool,
    message: Option<String>,
}
impl Run {
    pub fn check_exit(&self, status: Option<i32>) -> Result<(), String> {
        if status != Some(self.exit_status) {
            Err(format!("Foundation verdict exit status {} disagrees with the process ({status:?})", self.exit_status))
        } else { Ok(()) }
    }
    /// A failed, incomplete or unlocated error cannot appear to be a clean check.
    pub fn trouble(&self) -> Option<String> {
        match self.verdict {
            Verdict::Failed | Verdict::TimedOut => Some(format!("Foundation proof {:?}: {}", self.verdict, self.message.as_deref().unwrap_or("no reason reported"))),
            Verdict::Refused if self.report.messages.iter().any(|m| m.severity == Severity::Error && m.file.is_none()) => {
                Some(format!("Foundation proof refused with unlocated errors: {}", self.report.messages.iter().filter(|m| m.severity == Severity::Error && m.file.is_none()).map(|m| m.message.as_str()).collect::<Vec<_>>().join("; ")))
            }
            Verdict::Refused if !self.report.messages.iter().any(|m| m.severity == Severity::Error) => Some("Foundation refused the run without an error diagnostic".into()),
            _ => None,
        }
    }
}

/// Safely map a diagnostic relative to this Rattle.json, resolving links, without
/// allowing paths outside the project. Missing files cannot give usable ranges.
pub fn local_path(root: &Path, file: &str) -> Option<PathBuf> {
    let p = Path::new(file);
    if p.as_os_str().is_empty() || p.components().any(|c| !matches!(c, Component::Normal(_) | Component::CurDir)) { return None; }
    let path = project::canonical(&root.join(p));
    (path.starts_with(root) && path.is_file()).then_some(path)
}
pub fn resolve(run: &mut Run, root: &Path) {
    for m in &mut run.report.messages {
        if let Some(file) = &m.file {
            if let Some(path) = local_path(root, file) { m.file = Some(path.to_string_lossy().into_owned()); }
            else { m.message = format!("{} (unresolved Foundation path {file})", m.message); m.file = None; }
        }
        if m.file.is_none() && m.severity != Severity::Error {
            run.limitations.push(format!("unlocated warning: {}", m.message));
        }
    }
}

/// Strict character coordinate conversion. Unlike clamping a diagnostic range,
/// coverage must match both ends of a real function exactly.
fn offset(text: &str, line_starts: &[usize], line: u32, column: u32) -> Option<usize> {
    let line = line.checked_sub(1)? as usize;
    let col = column.checked_sub(1)? as usize;
    let start = *line_starts.get(line)?;
    let end = line_starts.get(line + 1).copied().unwrap_or(text.len());
    let contents = text.get(start..end)?.trim_end_matches(['\r', '\n']);
    if col == contents.chars().count() { Some(start + contents.len()) }
    else { contents.char_indices().nth(col).map(|(byte, _)| start + byte) }
}

struct SourceCoverage {
    text: String,
    line_starts: Vec<usize>,
    spans: BTreeMap<(usize, usize), Vec<String>>,
}
impl SourceCoverage {
    fn read(path: &Path) -> Option<Self> {
        // This is an editor-side convenience, not a second compiler. Withhold
        // markers for unusually large files instead of blocking editor requests.
        const MAX_SOURCE_BYTES: u64 = 8 * 1024 * 1024;
        if std::fs::metadata(path).ok()?.len() > MAX_SOURCE_BYTES { return None; }
        let text = std::fs::read_to_string(path).ok()?;
        if text.len() as u64 > MAX_SOURCE_BYTES { return None; }
        let line_starts = std::iter::once(0).chain(text.match_indices('\n').map(|(at, _)| at + 1)).collect();
        let outline = crate::outline::parse(&text);
        let mut spans = BTreeMap::<_, Vec<_>>::new();
        for f in outline.functions().filter(|f| f.body.is_some() && f.abi.is_none()) {
            spans.entry((f.span.start, f.span.end)).or_default().push(f.name.clone());
        }
        Some(Self { text, line_starts, spans })
    }
    fn matches(&self, entry: &Checked) -> bool {
        let (Some(start), Some(end)) = (offset(&self.text, &self.line_starts, entry.line, entry.column),
            offset(&self.text, &self.line_starts, entry.end_line, entry.end_column)) else { return false; };
        let Some(names) = self.spans.get(&(start, end)) else { return false; };
        start < end && names.len() == 1 && (entry.declaration == names[0] ||
            entry.declaration.strip_suffix(&names[0]).is_some_and(|p| p.ends_with('-')))
    }
}

/// Return only unambiguous source functions. Compiler expansions that point to
/// a macro invocation, wrong ranges, extern declarations and same-crate
/// duplicate coverage records cannot create a checked marker.
pub fn matched_coverage(run: &Run, root: &Path) -> Vec<(Checked, PathBuf)> {
    if run.verdict != Verdict::Proved { return Vec::new(); }
    let Some(entries) = &run.checked else { return Vec::new(); };
    let mut resolved = Vec::new();
    let mut ranges = BTreeMap::new();
    let mut names = BTreeMap::new();
    for entry in entries {
        *names.entry((entry.crate_name.clone(), entry.declaration.clone())).or_insert(0) += 1;
        if let Some(path) = local_path(root, &entry.file) {
            *ranges.entry((entry.crate_name.clone(), path, entry.line, entry.column, entry.end_line, entry.end_column)).or_insert(0) += 1;
        }
    }
    let mut sources = BTreeMap::new();
    let mut bytes = 0usize;
    for entry in entries {
        if entry.crate_name.is_empty() || entry.declaration.is_empty() { continue; }
        let Some(path) = local_path(root, &entry.file) else { continue; };
        if !matches!(path.extension().and_then(|x| x.to_str()), Some("rt" | "rs")) { continue; }
        if names[&(entry.crate_name.clone(), entry.declaration.clone())] != 1
            || ranges[&(entry.crate_name.clone(), path.clone(), entry.line, entry.column, entry.end_line, entry.end_column)] != 1 { continue; }
        let source = sources.entry(path.clone()).or_insert_with(|| {
            // Bound total parse/cache cost as well as each file's size.
            if bytes >= 32 * 1024 * 1024 { return None; }
            let source = SourceCoverage::read(&path)?;
            bytes += source.text.len();
            (bytes <= 32 * 1024 * 1024).then_some(source)
        });
        if source.as_ref().is_some_and(|source| source.matches(entry)) {
            resolved.push((entry.clone(), path));
        }
    }
    // Same physical function may be compiled in multiple crates; retain separate
    // labelled records. Conflicting records in one crate have already been excluded.
    resolved
}

/// Only local sources and proof inputs, not external dependencies, are tracked.
/// A bounded traversal avoids treating unreadable or aliased trees as evidence.
pub fn project_snapshot(root: &Path) -> Option<crate::snapshot::Snapshot> {
    let mut files = Vec::new();
    let mut dirs = vec![root.to_path_buf()];
    let mut visited = 0;
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).ok()? {
            let entry = entry.ok()?;
            let ty = entry.file_type().ok()?;
            let path = entry.path();
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') || matches!(name.to_str(), Some("target" | "node_modules" | "build" | "dist")) { continue; }
            visited += 1;
            if visited > 20_000 || ty.is_symlink() { return None; }
            if ty.is_dir() { dirs.push(path); }
            else if ty.is_file() && (matches!(path.extension().and_then(|x|x.to_str()), Some("rt" | "rs" | "antt")) || name == "Rattle.json" || name == "Rattle.lock") { files.push(path); }
        }
    }
    Some(crate::snapshot::Snapshot::take(&files))
}

/// Parse a complete stdout stream. V1 permits new reasons, never new versions.
/// Malformed records, duplicate/missing IDs or missing terminal status are errors.
pub fn parse(stdout: &str) -> Result<Run, String> {
    let mut groups = BTreeMap::<(String, String, String, u32, u32), Message>::new();
    let mut messages = Vec::new();
    let (mut goals, mut errors, mut ids, mut legacy_warnings) = (0, 0, 0, 0);
    let mut finished = None;
    for (i, line) in stdout.lines().enumerate() {
        if line.trim().is_empty() { continue; }
        let bad = |why: &str| format!("Foundation JSONL line {}: {why}", i + 1);
        if finished.is_some() { return Err(bad("record after prove-finished")); }
        let v: Value = serde_json::from_str(line).map_err(|e| bad(&e.to_string()))?;
        if v["version"].as_u64() != Some(1) { return Err(bad("unsupported or missing schema version")); }
        let reason = v["reason"].as_str().ok_or_else(|| bad("missing reason"))?;
        match reason {
            "goal" => {
                let crate_name = v["crate"].as_str().ok_or_else(|| bad("missing crate"))?.to_string();
                if v.get("exact_to").is_some_and(Value::is_null) { return Err(bad("null goal source precision")); }
                let g: GoalLine = serde_json::from_value(v).map_err(|e| bad(&e.to_string()))?;
                if g.id != ids || g.line == 0 || g.column == 0 || g.declaration_at.line == 0 || g.declaration_at.column == 0 || !matches!(g.status.as_str(), "open" | "refused" | "timed_out") {
                    return Err(bad("invalid goal id, location or status"));
                }
                goals += 1;
                ids += 1;
                let key = (crate_name.clone(), g.file.clone(), g.declaration.clone(), g.declaration_at.line, g.declaration_at.column);
                let m = groups.entry(key).or_insert_with(|| Message {
                    severity: Severity::Error, message: format!("{} has unproved Foundation goals", g.declaration), file: Some(g.file),
                    line: g.declaration_at.line, column: g.declaration_at.column, width: 1, function: Some(g.declaration),
                    goals: Vec::new(), facts: Vec::new(), answer: None, notes: Vec::new(),
                });
                // V1 older producers omit exact_to and retain the established estimate.
                // New producers say exactly which coordinate is reliable; never guess a
                // column from the goal name when they only know a line or function.
                let precision = match g.exact_to.as_deref() {
                    None => None,
                    Some("line") => Some(GoalPrecision::Line),
                    Some("function") => Some(GoalPrecision::Function),
                    Some(_) => return Err(bad("unsupported goal source precision")),
                };
                let mut notes = g.notes;
                let location = if precision == Some(GoalPrecision::Function) { "compiler reports function only" } else { "compiler reports line only" };
                notes.push(format!("Foundation crate: {crate_name}; goal status: {}; source range is approximate ({location}).", g.status));
                // Facts are scoped to this goal, not the entire function. A later goal may no
                // longer have an earlier fact, so do not merge them into the function's fact list.
                if !g.facts.is_empty() {
                    let facts = g.facts.into_iter().map(|f| format!("{}{} : {}", if f.given { "given " } else { "" }, f.name, f.text)).collect::<Vec<_>>();
                    notes.push(format!("Known facts for this goal:\n{}", facts.join("\n")));
                }
                // The report's answer applies to the whole function; preserve per-goal suggestions as notes.
                for p in g.paste.into_iter().filter(|p| p.purpose == "answer") { notes.push(format!("Suggested proof:\n{}", p.text)); }
                m.goals.push(Goal { name: g.name, line: if precision == Some(GoalPrecision::Function) { g.declaration_at.line } else { g.line }, text: g.message, notes, precision });
            }
            "error" => {
                let legacy = v.get("exact_to").is_none();
                let located_precision = match v.get("exact_to") {
                    None => true, // Preview 4's original stream
                    Some(Value::String(s)) if s == "column" => true,
                    Some(Value::Null) => false,
                    Some(_) => return Err(bad("unsupported error source precision")),
                };
                let e: ErrorLine = serde_json::from_value(v).map_err(|e| bad(&e.to_string()))?;
                if e.id != ids { return Err(bad("invalid error id")); }
                ids += 1;
                let severity = match e.severity.as_str() { "error" => Severity::Error, "warning" => Severity::Warning, _ => return Err(bad("unknown error severity")) };
                if severity == Severity::Error { errors += 1; }
                else if legacy { legacy_warnings += 1; }
                let located = located_precision && e.line.is_some_and(|x| x > 0) && e.column.is_some_and(|x| x > 0);
                messages.push(Message { severity, message: e.message, file: if located { e.file } else { None }, line: e.line.unwrap_or(0), column: e.column.unwrap_or(0), width: 1, function: None, goals: Vec::new(), facts: Vec::new(), answer: None, notes: Vec::new() });
            }
            "prove-finished" => finished = Some(serde_json::from_value::<Finished>(v).map_err(|e| bad(&e.to_string()))?),
            _ => {} // v1 explicitly permits new reason values.
        }
    }
    let end = finished.ok_or("Foundation JSONL is missing prove-finished (incomplete proof run)")?;
    // The original Preview 4 producer counted every error-shaped record in
    // prove-finished.errors, including warnings. New exact_to records follow the
    // documented severity-only count. Missing exact_to is ambiguous in v1, so
    // permit the legacy warning contribution without relaxing true error counts.
    // Diagnostic IDs, independently of this count, still cover every record.
    if end.goals != goals || end.errors < errors || end.errors > errors + legacy_warnings {
        return Err("Foundation JSONL diagnostic counts disagree with prove-finished".into());
    }
    messages.extend(groups.into_values());
    let incomplete_errors = match (end.errors_found, end.errors_listed) {
        (None, None) => false,
        (Some(found), Some(listed)) if found >= listed => found > listed,
        _ => return Err("Foundation JSONL has inconsistent compiler error counts".into()),
    };
    if (end.verdict == Verdict::Proved) != (end.exit_status == 0) || (end.verdict == Verdict::Proved && (goals > 0 || incomplete_errors || messages.iter().any(|m| m.severity == Severity::Error))) {
        return Err("Foundation proved verdict contradicts diagnostics or exit status".into());
    }
    // Coverage is only legal in successful runs. Never promote malformed entries
    // into a positive claim or silently treat an absent list as full coverage.
    if end.verdict != Verdict::Proved && end.checked.is_some() {
        return Err("Foundation supplied checked coverage for a non-proved run".into());
    }
    let mut limitations = Vec::new();
    if end.checked_may_lack { limitations.push("compiler declaration coverage may be incomplete".into()); }
    if end.unconfined > 0 { limitations.push(format!("{} unconfined functions", end.unconfined)); }
    if end.without_contract > 0 { limitations.push(format!("{} functions without their own contract", end.without_contract)); }
    if end.contract_warnings > 0 { limitations.push(format!("{} contract warnings", end.contract_warnings)); }
    if end.contract_lint_skipped { limitations.push("compiler contract lint unavailable".into()); }
    for (label, values) in [("accepted logic axioms", end.axioms), ("assumed foreign contracts", end.assumed), ("trusted earlier results, not proved in this run", end.taken), ("standalone libraries (not a whole-program check)", end.alone)] {
        if !values.is_empty() { limitations.push(format!("{label}: {}", values.join(", "))); }
    }
    if end.assumed_may_lack { limitations.push("foreign contract list may be incomplete".into()); }
    if end.left_out > 0 { limitations.push(format!("{} files were not read", end.left_out)); }
    if end.tests_not_run > 0 { limitations.push(format!("{} tests were not run", end.tests_not_run)); }
    if end.tests_not_run_may_be_more { limitations.push("the count of tests not run may be incomplete".into()); }
    if !end.tests_not_proved.is_empty() { limitations.push(format!("test functions in {} other packages were not proved", end.tests_not_proved.len())); }
    if let (Some(found), Some(listed)) = (end.errors_found, end.errors_listed) {
        if found > listed { limitations.push(format!("compiler listed only {listed} of {found} errors")); }
    }
    Ok(Run { report: Report { messages, ..Default::default() }, verdict: end.verdict, exit_status: end.exit_status, goals, errors, limitations, checked: end.checked, checked_may_lack: end.checked_may_lack, message: end.message })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const REFUSED: &str = include_str!("../../../tests/fixtures/foundation/refused.jsonl");
    const PROVED: &str = include_str!("../../../tests/fixtures/foundation/proved.jsonl");

    #[test]
    fn structured_goal_and_run_verdict_are_distinct() {
        let refused = parse(REFUSED).unwrap();
        assert_eq!(refused.verdict, Verdict::Refused);
        assert_eq!(refused.goals, 1);
        assert!(refused.trouble().is_none());
        assert!(refused.check_exit(Some(101)).is_ok());
        assert!(refused.check_exit(Some(0)).is_err());
        assert!(refused.check_exit(None).is_err());
        let message = &refused.report.messages[0];
        assert_eq!(message.line, 2);
        assert_eq!(message.goals[0].line, 5);
        assert!(message.goals[0].notes.join(" ").contains("approximate"));
        assert!(message.goals[0].notes.join(" ").contains("example-proof known"));
        assert!(message.facts.is_empty());
        assert!(message.goals[0].notes.join(" ").contains("given x : ℕ"));
        let proved = parse(PROVED).unwrap();
        assert_eq!(proved.verdict, Verdict::Proved);
        assert!(!proved.report.passed, "run-wide verdict cannot prove individual functions");
        assert!(proved.limitations.join("\n").contains("assumed foreign contracts: external"));
        assert!(proved.limitations.join("\n").contains("trusted earlier results"));
    }

    #[test]
    fn incomplete_or_conflicting_streams_do_not_pass() {
        for stream in [
            String::new(),
            REFUSED.lines().next().unwrap().into(),
            PROVED.replace("\"version\":1", "\"version\":2"),
            REFUSED.replace("\"goals\":1", "\"goals\":0"),
            REFUSED.replace("\"verdict\":\"refused\",\"exit_status\":101", "\"verdict\":\"proved\",\"exit_status\":0"),
            format!("{PROVED}\n{{}}"),
            PROVED.replace("\"goals\":0", "\"goals\":0,\"errors_found\":4,\"errors_listed\":1"),
            REFUSED.replace("\"id\":0", "\"id\":1"),
        ] { assert!(parse(&stream).is_err(), "accepted {stream}"); }
        assert!(parse(&format!("{}\n{PROVED}", json!({"reason":"future","version":1}))).is_ok());
        assert!(parse(&format!("{}\n{PROVED}", json!({"reason":"future","version":2}))).is_err());
    }

    #[test]
    fn actual_upstream_new_producer_fixtures() {
        let fixtures = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/foundation-upstream"));
        let proved = parse(include_str!("../../../tests/fixtures/foundation-upstream/proved/output.jsonl")).unwrap();
        assert_eq!(proved.checked.as_ref().unwrap().len(), 4);
        assert!(proved.limitations.join(" ").contains("unconfined"));
        assert!(!proved.report.passed);
        let root = project::canonical(&fixtures.join("proved/package"));
        let matched = matched_coverage(&proved, &root);
        assert_eq!(matched.iter().map(|(e, _)| e.declaration.as_str()).collect::<Vec<_>>(), ["midpoint", "impl-Counter-left", "main", "tests-halfway"]);

        let mut partial = proved;
        partial.checked_may_lack = true;
        let entries = partial.checked.as_mut().unwrap();
        let mut wrong = entries[0].clone();
        wrong.file = "../src/main.rt".into();
        entries.push(wrong);
        let mut duplicate = entries[0].clone();
        entries.push(duplicate.clone());
        duplicate.crate_name = "second".into();
        entries.push(duplicate);
        // Reject ambiguous records in the same crate, but keep a separately identified crate.
        let matched = matched_coverage(&partial, &root);
        assert_eq!(matched.len(), 4);
        assert!(matched.iter().any(|(e, _)| e.crate_name == "second" && e.declaration == "midpoint"));
        assert!(!matched.iter().any(|(e, _)| e.crate_name == "proved" && e.declaration == "midpoint"));

        let mut refused = parse(include_str!("../../../tests/fixtures/foundation-upstream/refused/output.jsonl")).unwrap();
        let root = project::canonical(&fixtures.join("refused/package"));
        resolve(&mut refused, &root);
        let diags = crate::diagnostics::from_report(&refused.report, &crate::diagnostics::path_mapper(root, None), &crate::diagnostics::Disk);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].range.start_col, 0);
        assert_eq!(diags[0].range.start_line, 7);
        assert_eq!(diags[0].range.end_col, "    (a + b) / 2".chars().count() as u32);
        assert!(refused.checked.is_none());
    }

    #[test]
    fn explicit_precision_and_warnings_are_not_proved_errors() {
        let warning = json!({"reason":"error","version":1,"id":0,"severity":"warning","message":"note","file":"src/lib.rt","line":2,"column":3,"exact_to":null});
        let end = json!({"reason":"prove-finished","version":1,"verdict":"proved","exit_status":0,"goals":0,"errors":0,"checked":[],"checked_may_lack":true});
        let run = parse(&format!("{warning}\n{end}")).unwrap();
        assert_eq!(run.errors, 0);
        assert_eq!(run.checked, Some(Vec::new()));
        assert!(run.checked_may_lack);
        assert!(run.report.messages[0].file.is_none());
        let mut old_warning = warning.clone();
        old_warning.as_object_mut().unwrap().remove("exact_to");
        let old_end = json!({"reason":"prove-finished","version":1,"verdict":"proved","exit_status":0,"goals":0,"errors":0});
        let old = parse(&format!("{old_warning}\n{old_end}")).unwrap();
        assert_eq!(old.errors, 0);
        assert!(old.checked.is_none());
        assert_eq!(old.report.messages[0].column, 3);
        let mut legacy_end = old_end.clone();
        legacy_end["errors"] = json!(1);
        let legacy = parse(&format!("{old_warning}\n{legacy_end}")).unwrap();
        assert_eq!(legacy.verdict, Verdict::Proved);
        assert_eq!(legacy.errors, 0, "wire warning counts are not true errors");
        legacy_end["errors"] = json!(2);
        assert!(parse(&format!("{old_warning}\n{legacy_end}")).is_err());
        let mut column_warning = warning;
        column_warning["exact_to"] = json!("column");
        let column = parse(&format!("{column_warning}\n{end}")).unwrap();
        assert_eq!(column.report.messages[0].file.as_deref(), Some("src/lib.rt"));
        let mut contradictory = end.clone();
        contradictory["errors"] = json!(1);
        assert!(parse(&format!("{column_warning}\n{contradictory}")).is_err());
        let mut real_error = column_warning.clone();
        real_error["severity"] = json!("error");
        assert!(parse(&format!("{real_error}\n{contradictory}")).is_err(), "proved with a real error must be rejected");
        // Mixed streams may count legacy warnings only, never exact_to warnings.
        let mut second_warning = column_warning;
        second_warning["id"] = json!(1);
        assert!(parse(&format!("{old_warning}\n{second_warning}\n{contradictory}")).is_ok());
        contradictory["errors"] = json!(2);
        assert!(parse(&format!("{old_warning}\n{second_warning}\n{contradictory}")).is_err());
        let exact = REFUSED.replace("\"status\":\"refused\"", "\"status\":\"refused\",\"exact_to\":\"function\"");
        let run = parse(&exact).unwrap();
        assert_eq!(run.report.messages[0].goals[0].line, run.report.messages[0].line);
        assert_eq!(run.report.messages[0].goals[0].precision, Some(GoalPrecision::Function));
        let bad_end = end.to_string().replace("\"verdict\":\"proved\"", "\"verdict\":\"refused\"").replace("\"exit_status\":0", "\"exit_status\":101");
        assert!(parse(&bad_end).is_err());
    }

    #[test]
    fn diagnostics_and_failures() {
        let error = json!({"reason":"error","version":1,"id":0,"severity":"error","message":"bad setup","file":null,"line":null,"column":null});
        let end = json!({"reason":"prove-finished","version":1,"verdict":"refused","exit_status":101,"goals":0,"errors":1});
        let run = parse(&format!("{error}\n{end}")).unwrap();
        assert!(run.trouble().unwrap().contains("bad setup"));
        let timed = json!({"reason":"prove-finished","version":1,"verdict":"timed_out","exit_status":101,"goals":0,"errors":0,"message":"time limit"});
        assert!(parse(&timed.to_string()).unwrap().trouble().unwrap().contains("time limit"));
        let root = super::root(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/foundation/src/lib.rt"))).unwrap();
        assert!(local_path(&root, "src/lib.rt").is_some());
        assert!(local_path(&root, "../lint_demo/src/lib.rt").is_none());
        let mut run = parse(&REFUSED.replace("src/lib.rt", "../lint_demo/src/lib.rt")).unwrap();
        resolve(&mut run, &root);
        assert!(run.trouble().is_some());
    }
}
