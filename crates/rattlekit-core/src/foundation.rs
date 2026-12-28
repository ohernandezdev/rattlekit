//! Rattle Foundation's cargo rattle prove JSONL v1 protocol. This project-wide
//! diagnostic runner does not give evidence about per-declaration proof coverage.
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use serde::Deserialize;
use serde_json::Value;
use crate::compiler::{Goal, Message, Report, Severity};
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
    #[serde(default)] facts: Vec<Fact>,
    #[serde(default)] notes: Vec<String>,
    #[serde(default)] paste: Vec<Paste>,
}
#[derive(Debug, Deserialize)]
struct ErrorLine { id: usize, severity: String, message: String, file: Option<String>, line: Option<u32>, column: Option<u32> }

/// The reported verdict belongs to this project invocation only. `report.passed`
/// is intentionally never set: the upstream format supplies no declaration coverage.
#[derive(Debug)]
pub struct Run {
    pub report: Report,
    pub verdict: Verdict,
    pub exit_status: i32,
    pub goals: usize,
    pub errors: usize,
    pub limitations: Vec<String>,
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

/// Parse a complete stdout stream. V1 permits new reasons, never new versions.
/// Malformed records, duplicate/missing IDs or missing terminal status are errors.
pub fn parse(stdout: &str) -> Result<Run, String> {
    let mut groups = BTreeMap::<(String, String, String, u32, u32), Message>::new();
    let mut messages = Vec::new();
    let (mut goals, mut errors) = (0, 0);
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
                let g: GoalLine = serde_json::from_value(v).map_err(|e| bad(&e.to_string()))?;
                if g.id != goals + errors || g.line == 0 || g.column == 0 || g.declaration_at.line == 0 || g.declaration_at.column == 0 || !matches!(g.status.as_str(), "open" | "refused" | "timed_out") {
                    return Err(bad("invalid goal id, location or status"));
                }
                goals += 1;
                let key = (crate_name.clone(), g.file.clone(), g.declaration.clone(), g.declaration_at.line, g.declaration_at.column);
                let m = groups.entry(key).or_insert_with(|| Message {
                    severity: Severity::Error, message: format!("{} has unproved Foundation goals", g.declaration), file: Some(g.file),
                    line: g.declaration_at.line, column: g.declaration_at.column, width: 1, function: Some(g.declaration),
                    goals: Vec::new(), facts: Vec::new(), answer: None, notes: Vec::new(),
                });
                // The normal diagnostic reader uses the goal name to estimate the exact span.
                // Foundation's column is the first nonblank character, not an actual source span.
                let mut notes = g.notes;
                notes.push(format!("Foundation crate: {crate_name}; goal status: {}; source range is approximate (compiler reports line only).", g.status));
                // Facts are scoped to this goal, not the entire function. A later goal may no
                // longer have an earlier fact, so do not merge them into the function's fact list.
                if !g.facts.is_empty() {
                    let facts = g.facts.into_iter().map(|f| format!("{}{} : {}", if f.given { "given " } else { "" }, f.name, f.text)).collect::<Vec<_>>();
                    notes.push(format!("Known facts for this goal:\n{}", facts.join("\n")));
                }
                // The report's answer applies to the whole function; preserve per-goal suggestions as notes.
                for p in g.paste.into_iter().filter(|p| p.purpose == "answer") { notes.push(format!("Suggested proof:\n{}", p.text)); }
                m.goals.push(Goal { name: g.name, line: g.line, text: g.message, notes });
            }
            "error" => {
                let e: ErrorLine = serde_json::from_value(v).map_err(|e| bad(&e.to_string()))?;
                if e.id != goals + errors { return Err(bad("invalid error id")); }
                errors += 1;
                let severity = match e.severity.as_str() { "error" => Severity::Error, "warning" => Severity::Warning, _ => return Err(bad("unknown error severity")) };
                let located = e.line.is_some_and(|x| x > 0) && e.column.is_some_and(|x| x > 0);
                messages.push(Message { severity, message: e.message, file: if located { e.file } else { None }, line: e.line.unwrap_or(0), column: e.column.unwrap_or(0), width: 1, function: None, goals: Vec::new(), facts: Vec::new(), answer: None, notes: Vec::new() });
            }
            "prove-finished" => finished = Some(serde_json::from_value::<Finished>(v).map_err(|e| bad(&e.to_string()))?),
            _ => {} // v1 explicitly permits new reason values.
        }
    }
    let end = finished.ok_or("Foundation JSONL is missing prove-finished (incomplete proof run)")?;
    if (end.goals, end.errors) != (goals, errors) { return Err("Foundation JSONL diagnostic counts disagree with prove-finished".into()); }
    messages.extend(groups.into_values());
    let incomplete_errors = match (end.errors_found, end.errors_listed) {
        (None, None) => false,
        (Some(found), Some(listed)) if found >= listed => found > listed,
        _ => return Err("Foundation JSONL has inconsistent compiler error counts".into()),
    };
    if (end.verdict == Verdict::Proved) != (end.exit_status == 0) || (end.verdict == Verdict::Proved && (goals > 0 || incomplete_errors || messages.iter().any(|m| m.severity == Severity::Error))) {
        return Err("Foundation proved verdict contradicts diagnostics or exit status".into());
    }
    let mut limitations = Vec::new();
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
    Ok(Run { report: Report { messages, ..Default::default() }, verdict: end.verdict, exit_status: end.exit_status, goals, errors, limitations, message: end.message })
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
