//! End-to-end JSON-RPC tests with a deterministic fake cargo-rattle producer.
#![cfg(unix)]
mod common;
use common::*;
use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

#[test]
fn foundation_project_diagnostics_never_create_per_function_proofs() {
    let folder = std::env::temp_dir().join(format!("rattlekit-foundation-lsp-{}", std::process::id()));
    let _clean = RemoveOnDrop(folder.clone());
    copy_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/foundation"), &folder);
    let cargo = folder.join("cargo-mock");
    std::fs::write(&cargo, "#!/bin/sh\n[ \"$*\" = 'rattle prove --message-format json --offline' ] && [ -f Rattle.json ] || exit 3\nif [ -f slow ]; then sleep 1; fi\ncat result.jsonl\nexit $(cat result.status)\n").unwrap();
    std::fs::set_permissions(&cargo, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::copy(folder.join("refused.jsonl"), folder.join("result.jsonl")).unwrap();
    std::fs::write(folder.join("result.status"), "101\n").unwrap();
    let source = folder.join("src/lib.rt");
    let source_uri = uri(&source);
    let mut lsp = Lsp::start();
    let initialized = lsp.request("initialize", json!({"processId":null,"rootUri":uri(&folder),"capabilities":{},"initializationOptions":{"proofMode":"foundation","cargo":cargo,"lint":false,"timeoutSecs":10}}));
    assert_eq!(initialized["serverInfo"]["name"], "rattle-ls");
    lsp.notify("initialized", json!({}));
    lsp.open(&source_uri, &std::fs::read_to_string(&source).unwrap());
    lsp.save(&source_uri);
    let done = lsp.proof_done();
    assert_eq!(done["params"]["state"], "failed", "{done}");
    assert_eq!(done["params"]["goals"], 1);
    let panel = lsp.wait(Duration::from_secs(10), |v| v["method"] == "rattle/goals");
    assert_eq!(panel["params"]["functions"][0]["status"], "open");
    let found = lsp.latest_diagnostics(&source_uri);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(range(&found[0]).0, 4);
    assert!(found[0]["message"].as_str().unwrap().contains("approximate"));
    let lens = lsp.request("textDocument/codeLens", json!({"textDocument":{"uri":source_uri}}));
    assert_eq!(lens.as_array().unwrap().len(), 1);
    assert!(lens[0]["command"]["title"].as_str().unwrap().contains("check project"));

    // Editing an already-refused project immediately removes all old diagnostics and goals.
    let original = std::fs::read_to_string(&source).unwrap();
    lsp.change(&source_uri, 2, &format!("\n{original}"));
    lsp.wait(Duration::from_secs(10), |v| v["method"] == "rattle/status" && v["params"]["state"] == "changed");
    let panel = lsp.wait(Duration::from_secs(10), |v| v["method"] == "rattle/goals");
    assert_eq!(panel["params"]["state"], "changed");
    assert!(panel["params"]["functions"].as_array().unwrap().is_empty());
    assert!(lsp.latest_diagnostics(&source_uri).is_empty());
    lsp.change(&source_uri, 3, &original);

    std::fs::copy(folder.join("proved.jsonl"), folder.join("result.jsonl")).unwrap();
    std::fs::write(folder.join("result.status"), "0\n").unwrap();
    assert_eq!(lsp.request("rattle/prove", json!({"uri":source_uri,"function":"example"})), true);
    let done = lsp.proof_done();
    assert_eq!(done["params"]["state"], "partly", "{done}");
    assert!(done["params"]["message"].as_str().unwrap().contains("individual function coverage is not available"));
    let panel = lsp.wait(Duration::from_secs(10), |v| v["method"] == "rattle/goals");
    assert_eq!(panel["params"]["functions"].as_array().unwrap().len(), 0);

    // A watched project metadata edit removes even a successful aggregate outcome.
    lsp.notify("workspace/didChangeWatchedFiles", json!({"changes":[{"uri":uri(&folder.join("Rattle.json")),"type":2}]}));
    lsp.wait(Duration::from_secs(10), |v| v["method"] == "rattle/status" && v["params"]["state"] == "changed");
    let panel = lsp.wait(Duration::from_secs(10), |v| v["method"] == "rattle/goals");
    assert_eq!(panel["params"]["state"], "changed");
    assert!(panel["params"]["functions"].as_array().unwrap().is_empty());

    lsp.drain();
    // A check in flight must not restore its success after a subsequent editor change.
    std::fs::write(folder.join("slow"), "").unwrap();
    lsp.save(&source_uri);
    lsp.wait(Duration::from_secs(10), |v| v["method"] == "rattle/status" && v["params"]["state"] == "proving");
    lsp.change(&source_uri, 4, &format!("\n{original}"));
    lsp.wait(Duration::from_secs(10), |v| v["method"] == "rattle/status" && v["params"]["state"] == "changed");
    std::thread::sleep(Duration::from_millis(1300));
    // The following fresh run must be the next proof outcome, not the canceled run.
    std::fs::remove_file(folder.join("slow")).unwrap();
    lsp.change(&source_uri, 5, &original);

    // A successful process without its terminal record is no answer (including after a good run).
    std::fs::write(folder.join("result.jsonl"), "").unwrap();
    lsp.save(&source_uri);
    let done = lsp.proof_done();
    assert_eq!(done["params"]["state"], "error", "{done}");
    assert!(done["params"]["message"].as_str().unwrap().contains("missing prove-finished"));
}

#[test]
fn foundation_coverage_is_positive_local_historical_and_invalidated() {
    let folder = std::env::temp_dir().join(format!("rattlekit-foundation-coverage-{}", std::process::id()));
    let _clean = RemoveOnDrop(folder.clone());
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/foundation-upstream/proved");
    copy_dir(&fixture.join("package"), &folder);
    let cargo = folder.join("cargo-mock");
    std::fs::write(&cargo, "#!/bin/sh\n[ -f Rattle.json ] || exit 3\nif [ -f generate-lock ]; then touch Rattle.lock; sleep 1; fi\ncat result.jsonl\n").unwrap();
    std::fs::set_permissions(&cargo, std::fs::Permissions::from_mode(0o700)).unwrap();
    let raw = std::fs::read_to_string(fixture.join("output.jsonl")).unwrap();
    let mut partial: serde_json::Value = serde_json::from_str(&raw).unwrap();
    partial["checked_may_lack"] = json!(true);
    partial["checked"].as_array_mut().unwrap().remove(2); // main is unknown, not proved.
    std::fs::write(folder.join("result.jsonl"), partial.to_string()).unwrap();
    let source = folder.join("src/main.rt");
    let source_uri = uri(&source);
    let original = std::fs::read_to_string(&source).unwrap();
    let mut lsp = Lsp::start();
    lsp.request("initialize", json!({"processId":null,"rootUri":uri(&folder),"capabilities":{},"initializationOptions":{"proofMode":"foundation","cargo":cargo,"lint":false,"timeoutSecs":10}}));
    lsp.notify("initialized", json!({}));
    lsp.open(&source_uri, &original);
    lsp.save(&source_uri);
    let done = lsp.proof_done();
    assert_eq!(done["params"]["state"], "partly", "{done}");
    let message = done["params"]["message"].as_str().unwrap();
    assert!(message.contains("3 of 3 reported declarations"), "{message}");
    assert!(message.contains("coverage may be incomplete"));
    let panel = lsp.wait(Duration::from_secs(10), |v| v["method"] == "rattle/goals");
    let functions = panel["params"]["functions"].as_array().unwrap();
    assert_eq!(functions.len(), 3);
    assert!(functions.iter().all(|f| f["status"] == "checked" && f["note"].as_str().unwrap().contains("assumed foreign contracts")));
    assert!(!functions.iter().any(|f| f["compilerName"] == "main"));
    let lens = lsp.request("textDocument/codeLens", json!({"textDocument":{"uri":source_uri}}));
    assert_eq!(lens.as_array().unwrap().len(), 4);
    assert!(lens[1]["command"]["title"].as_str().unwrap().contains("covered last run"));
    assert!(lens[1]["command"]["arguments"].as_array().unwrap().len() == 1, "commands stay project-wide");
    // Discard the marker even if we haven't received the watched-file event.
    std::fs::write(&source, format!("{original}\n// changed on disk\n")).unwrap();
    let lens = lsp.request("textDocument/codeLens", json!({"textDocument":{"uri":source_uri}}));
    assert_eq!(lens.as_array().unwrap().len(), 1);
    // This client does not register/watch files. The periodic fallback must
    // actively withdraw the historical panel, not just hide a subsequent lens.
    lsp.wait(Duration::from_secs(12), |v| v["method"] == "rattle/status" && v["params"]["state"] == "changed");
    let panel = lsp.wait(Duration::from_secs(10), |v| v["method"] == "rattle/goals");
    assert_eq!(panel["params"]["state"], "changed");
    assert!(panel["params"]["functions"].as_array().unwrap().is_empty());

    // Restore the source and verify again. An externally created lockfile
    // changes the observed dependency metadata even if source text is unchanged.
    std::fs::write(&source, &original).unwrap();
    lsp.save(&source_uri);
    assert_eq!(lsp.proof_done()["params"]["state"], "partly");
    let panel = lsp.wait(Duration::from_secs(10), |v| v["method"] == "rattle/goals");
    assert_eq!(panel["params"]["functions"].as_array().unwrap().len(), 3);
    std::fs::write(folder.join("Rattle.lock"), "changed dependency metadata").unwrap();
    lsp.wait(Duration::from_secs(12), |v| v["method"] == "rattle/status" && v["params"]["state"] == "changed");
    let panel = lsp.wait(Duration::from_secs(10), |v| v["method"] == "rattle/goals");
    assert_eq!(panel["params"]["state"], "changed");
    assert!(panel["params"]["functions"].as_array().unwrap().is_empty());
    let lens = lsp.request("textDocument/codeLens", json!({"textDocument":{"uri":source_uri}}));
    assert_eq!(lens.as_array().unwrap().len(), 1);

    // cargo-rattle may generate its own Rattle.lock during prove. A watcher
    // notification for that output must not abort the run; the before/after
    // snapshot still prevents coverage markers for the changed inputs.
    std::fs::remove_file(folder.join("Rattle.lock")).unwrap();
    std::fs::write(folder.join("generate-lock"), "").unwrap();
    lsp.save(&source_uri);
    lsp.wait(Duration::from_secs(10), |v| v["method"] == "rattle/status" && v["params"]["state"] == "proving");
    for _ in 0..50 {
        if folder.join("Rattle.lock").exists() { break; }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(folder.join("Rattle.lock").exists());
    lsp.notify("workspace/didChangeWatchedFiles", json!({"changes":[{"uri":uri(&folder.join("Rattle.lock")),"type":1}]}));
    let done = lsp.wait(Duration::from_secs(10), |v| v["method"] == "rattle/status" &&
        matches!(v["params"]["state"].as_str(), Some("partly" | "changed" | "error")));
    assert_eq!(done["params"]["state"], "partly", "{done}");
    let panel = lsp.wait(Duration::from_secs(10), |v| v["method"] == "rattle/goals");
    assert!(panel["params"]["functions"].as_array().unwrap().is_empty());
}
