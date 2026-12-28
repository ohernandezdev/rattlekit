//! CLI tests against explicitly synthetic, historical Couplet reports.
use std::path::{Path, PathBuf};
use std::process::Command;
use rattlekit_core::scratch::Scratch;
use serde_json::{json, Value};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/couplet").join(name)
}
fn report(name: &str) -> Value { serde_json::from_slice(&std::fs::read(fixture(name)).unwrap()).unwrap() }
fn run(path: &Path, flag: &str, args: &[&str]) -> (i32, String, String) {
    // No executable search path, no Rattle checkout; import must never run anything.
    let out = Command::new(env!("CARGO_BIN_EXE_rattle-lint")).arg(flag).arg(path).args(args)
        .env("PATH", "").output().unwrap();
    (out.status.code().unwrap_or(-1), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
}
fn run_json(value: Value, flag: &str, args: &[&str]) -> (i32, String, String) {
    let temp = Scratch::new("couplet-import").unwrap();
    let path = temp.path().join("report.json");
    std::fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
    run(&path, flag, args)
}
const CHECK: &str = "--from-couplet-json";
const COMPARE: &str = "--from-couplet-compare-json";

#[test]
fn check_is_advisory_or_strict_independent_of_proof_fail_on() {
    let (code, human, err) = run(&fixture("check-mixed.json"), CHECK, &[]);
    assert_eq!(code, 0, "{err}");
    assert!(human.contains("historical") && human.contains("No proof verification"));
    assert!(human.contains("warning[couplet-loose]") && human.contains("warning[couplet-impossible]") && human.contains("note[couplet-accepted]"));
    assert!(human.contains("340282366920938463463374607431768211455"));
    assert!(!human.contains("unproved-goal") && !human.contains("compile-error"));
    let (code, out, err) = run(&fixture("check-mixed.json"), CHECK, &["--format", "json", "--contract-policy", "strict", "--fail-on", "never"]);
    assert_eq!(code, 1, "{err}");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["findings"], json!([])); // Not source-lint or compiler diagnostics.
    assert_eq!(v["mode"], "couplet_import");
    let analysis = &v["contract_analysis"];
    assert_eq!(analysis["source_verified"], false);
    assert_eq!(analysis["report"]["producer_exit_code"], 2);
    assert_eq!(analysis["assessment"], "concerns_reported");
    assert_eq!(analysis["gate_exit_code"], 1);
    assert_eq!(analysis["report"]["crates"][0]["functions"][0]["result"], "tight");
    assert!(analysis["report"]["crates"][0]["functions"][0]["existence"].as_str().unwrap().contains("weren't checked"));
}

#[test]
fn compare_keeps_regression_and_incompleteness_distinct() {
    let (code, out, err) = run(&fixture("compare-mixed.json"), COMPARE, &["--format", "sarif", "--contract-policy", "regressions"]);
    assert_eq!(code, 2, "{err}"); // An incomplete gate dominates producer exit 1.
    let sarif: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(sarif["version"], "2.1.0");
    let run = &sarif["runs"][0];
    assert_eq!(run["properties"]["contract_analysis"]["assessment"], "incomplete");
    let findings = run["results"].as_array().unwrap();
    assert!(findings.iter().any(|f| f["ruleId"] == "couplet-weaker" && f["level"] == "warning"));
    assert!(findings.iter().any(|f| f["ruleId"] == "couplet-retyped" && f["level"] == "note"));
    assert!(findings.iter().all(|f| f.get("locations").is_none() && f["properties"]["source_verified"] == false));
    assert!(run.get("originalUriBaseIds").is_none());
    let mut v = report("compare-mixed.json");
    let c = &mut v["crates"][0];
    c["exports_changed"] = false.into(); c["unread_public"] = 0.into();
    c["functions"].as_array_mut().unwrap().retain(|f| !matches!(f["change"].as_str(), Some("unknown" | "retyped")));
    assert_eq!(run_json(v, COMPARE, &["--contract-policy", "regressions"]).0, 1);
}

#[test]
fn incomplete_empty_ledger_and_no_fail_do_not_silently_pass_a_gate() {
    assert_eq!(run(&fixture("check-incomplete.json"), CHECK, &[]).0, 0);
    let (code, human, _) = run(&fixture("check-incomplete.json"), CHECK, &["--contract-policy", "strict"]);
    assert_eq!(code, 2); assert!(human.contains("final build failed") && human.contains("public functions reported unread"));
    let mut base = report("check-mixed.json");
    base["exit_code"] = 0.into();
    // A producer --no-fail report can hide semantic concerns, but not the import policy.
    assert_eq!(run_json(base.clone(), CHECK, &["--contract-policy", "strict"]).0, 1);
    base["crates"][0]["functions"].as_array_mut().unwrap().retain(|f| f["verdict"] == "accepted");
    assert_eq!(run_json(base.clone(), CHECK, &["--contract-policy", "strict"]).0, 1); // ledger not authenticated
    base["crates"][0]["functions"] = json!([]);
    assert_eq!(run_json(base, CHECK, &["--contract-policy", "strict"]).0, 2);
    let error = json!({"schema_version":1,"version":"0.8.0","exit_code":2,"crates":[],"error":"missing toolchain"});
    assert_eq!(run_json(error.clone(), CHECK, &["--contract-policy", "strict"]).0, 2);
    assert_eq!(run_json(error, COMPARE, &["--contract-policy", "regressions"]).0, 2);
}

#[test]
fn schema_operation_and_status_validation_reject_invalid_reports() {
    let base = report("check-mixed.json");
    let mut bad = base.clone(); bad["schema_version"] = 2.into();
    assert_eq!(run_json(bad, CHECK, &[]).0, 2);
    let mut bad = base.clone(); bad["crates"][0]["functions"][0]["verdict"] = "invented".into();
    assert_eq!(run_json(bad, CHECK, &[]).0, 2);
    let mut bad = base.clone(); bad["exit_code"] = 1.into();
    assert_eq!(run_json(bad, CHECK, &[]).0, 2);
    let mut bad = base.clone(); bad["crates"][0]["functions"][1].as_object_mut().unwrap().remove("counterexample");
    assert_eq!(run_json(bad, CHECK, &[]).0, 2);
    let mut bad = base.clone(); bad["crates"][0]["functions"][0]["reading"] = json!({});
    assert_eq!(run_json(bad, CHECK, &[]).0, 2);
    assert_eq!(run_json(base.clone(), COMPARE, &[]).0, 2);
    assert_eq!(run_json(report("compare-mixed.json"), CHECK, &[]).0, 2);
    let temp = Scratch::new("couplet-invalid").unwrap();
    let path = temp.path().join("truncated.json");
    std::fs::write(&path, b"{\"schema_version\": 1,").unwrap();
    assert_eq!(run(&path, CHECK, &[]).0, 2);
    let bogus = temp.path().join("missing.json");
    assert_eq!(run(&bogus, CHECK, &[]).0, 2);
    let huge = temp.path().join("huge.json");
    std::fs::File::create(&huge).unwrap().set_len(16*1024*1024+1).unwrap();
    assert_eq!(run(&huge, CHECK, &[]).0, 2);
    // Report-only mode must not touch the user's project or execute a command even if flags conflict.
    assert_eq!(run(&fixture("check-mixed.json"), CHECK, &["--proofs", "foundation"]).0, 2);
    assert_eq!(run(&fixture("check-mixed.json"), CHECK, &["/source"]).0, 2);
    assert_eq!(run(&fixture("check-mixed.json"), CHECK, &["--contract-policy", "regressions"]).0, 2);
}

#[test]
fn producer_text_never_becomes_a_path_or_terminal_control() {
    let mut v = report("check-mixed.json");
    v["crates"][0]["crate"] = "../../outside\u{001b}[2J\nspoof".into();
    v["crates"][0]["functions"][0]["detail"] = "x\u{202e}y".into();
    let (code, human, err) = run_json(v, CHECK, &[]);
    assert_eq!(code, 0, "{err}");
    assert!(human.contains("../../outside\\u{1b}[2J\\nspoof"));
    assert!(!human.contains('\u{001b}') && !human.contains('\u{202e}') && !human.contains("\nspoof"));
}

#[test]
fn producer_clean_and_no_fail_unknown_cases_are_not_proof_guarantees() {
    let mut check = report("check-mixed.json");
    check["exit_code"] = 0.into();
    check["crates"][0]["functions"].as_array_mut().unwrap().retain(|f| f["verdict"] == "tight");
    let (code, out, err) = run_json(check.clone(), CHECK, &["--format", "json", "--contract-policy", "strict"]);
    assert_eq!(code, 0, "{err}");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["contract_analysis"]["source_verified"], false);
    assert_eq!(v["contract_analysis"]["assessment"], "no_flagged_concerns_reported");
    // Missing final build cannot authorize a gate, even though Couplet exit 0 is present.
    let mut missing = check.clone();
    missing["crates"][0].as_object_mut().unwrap().remove("final_build");
    assert_eq!(run_json(missing, CHECK, &["--contract-policy", "strict"]).0, 2);
    for reason in ["unsupported", "build", "timeout", "undecided", "no_input", "no_answer"] {
        let mut unknown = check.clone();
        unknown["crates"][0]["functions"][0] = json!({"function":"unknown","verdict":"unknown","name":"DRAFT","detail":"not settled","reason":reason,"why":"synthetic missing answer"});
        // Producer --no-fail masks these; the importer gate must not.
        assert_eq!(run_json(unknown, CHECK, &["--contract-policy", "strict"]).0, 2, "{reason}");
    }
    let duplicate = check["crates"][0].clone();
    check["crates"].as_array_mut().unwrap().push(duplicate);
    assert_eq!(run_json(check, CHECK, &["--contract-policy", "strict"]).0, 2);
    let mut compare = report("compare-mixed.json");
    compare["exit_code"] = 0.into();
    compare["crates"][0]["unread_public"] = 0.into();
    compare["crates"][0]["exports_changed"] = false.into();
    compare["crates"][0]["functions"].as_array_mut().unwrap().retain(|f| matches!(f["change"].as_str(), Some("safe" | "same" | "stronger" | "new" | "bare")));
    let (code, out, err) = run_json(compare, COMPARE, &["--format", "json", "--contract-policy", "regressions"]);
    assert_eq!(code, 0, "{err}");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["contract_analysis"]["assessment"], "no_flagged_concerns_reported");
    assert_eq!(v["contract_analysis"]["source_verified"], false);
}

#[test]
fn contradictory_or_incomplete_headlines_cannot_pass_import_gates() {
    let mut tight = report("check-mixed.json");
    tight["exit_code"] = 0.into();
    tight["crates"][0]["functions"].as_array_mut().unwrap().retain(|f| f["verdict"] == "tight");
    let check_gate = ["--contract-policy", "strict"];
    for (field, bad) in [
        ("name", json!("COUPLET")), ("detail", json!("")), ("strategy", Value::Null),
        ("existence", Value::Null), ("existence", json!("no result at an allowed input")),
        ("counterexample", json!({"inputs":{"x":0},"r":0,"s":1})),
        ("reason", json!("no_answer")), ("allowed_input", Value::Null), ("asks", json!("more")),
    ] {
        let mut v = tight.clone(); v["crates"][0]["functions"][0][field] = bad;
        assert_eq!(run_json(v, CHECK, &check_gate).0, 2, "{field}");
    }
    let mut unknown = tight;
    unknown["exit_code"] = 2.into();
    // Couplet can retain pair/witness evidence after downgrading an unsuccessful witness to DRAFT.
    unknown["crates"][0]["functions"][0] = json!({"function":"downgraded","verdict":"unknown","name":"DRAFT","reason":"build","why":"witness failed","detail":"Rattle couldn't verify both witness bodies", "counterexample":{"inputs":{"x":0},"r":0,"s":1},"witness":{"0":"accepted","1":"refused"}});
    let (code, out, err) = run_json(unknown, CHECK, &["--format", "json", "--contract-policy", "strict"]);
    assert_eq!(code, 2, "{err}");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["contract_analysis"]["assessment"], "incomplete");

    let mut cmp = report("compare-mixed.json"); cmp["exit_code"] = 0.into();
    cmp["crates"][0]["exports_changed"] = false.into(); cmp["crates"][0]["unread_public"] = 0.into();
    cmp["crates"][0]["functions"].as_array_mut().unwrap().retain(|f| f["change"] == "safe");
    for (field,bad) in [
        ("asks",json!("more")), ("promises",json!("less")), ("marks",json!("unknown")),
        ("marks",Value::Null), ("asks",Value::Null), ("detail",json!("")), ("name",json!("ONE-LINER")),
    ] {
        let mut v=cmp.clone();v["crates"][0]["functions"][0][field]=bad;
        assert_eq!(run_json(v,COMPARE,&["--contract-policy","regressions"]).0,2,"{field}");
    }
    let mut same=cmp.clone(); same["crates"][0]["functions"][0] = json!({"function":"f","change":"same","detail":"no change"});
    assert_eq!(run_json(same,COMPARE,&["--contract-policy","regressions"]).0,2);
    let mut stronger=cmp; stronger["crates"][0]["functions"][0] = json!({"function":"f","change":"stronger","marks":"more","detail":"returns now"});
    assert_eq!(run_json(stronger,COMPARE,&["--contract-policy","regressions"]).0,2); // a changed mark should have its explanation
}

#[test]
fn actual_pinned_preview4_captures_replay_as_historical_reports() {
    let (code, out, err) = run(&fixture("check-preview4-real.json"), CHECK, &["--format", "json", "--contract-policy", "strict"]);
    assert_eq!(code, 1, "{err}");
    let v: Value = serde_json::from_str(&out).unwrap();
    let a = &v["contract_analysis"];
    assert_eq!(a["source_verified"], false);
    assert_eq!(a["assessment"], "concerns_reported");
    assert_eq!(a["report"]["producer_exit_code"],1);
    assert_eq!(a["report"]["crates"][0]["functions"][0]["result"], "loose");
    assert_eq!(a["report"]["crates"][1]["functions"][0]["result"], "tight");
    assert_eq!(a["report"]["crates"][1]["functions"][0]["strategy"], "omega");
    let (code, out, err) = run(&fixture("compare-preview4-real.json"), COMPARE, &["--format", "json", "--contract-policy", "regressions"]);
    assert_eq!(code,1,"{err}");
    let v: Value = serde_json::from_str(&out).unwrap();
    let a = &v["contract_analysis"];
    assert_eq!(a["source_verified"], false);
    assert_eq!(a["assessment"], "concerns_reported");
    assert_eq!(a["report"]["crates"][0]["functions"][0]["promises"], "less");
}
