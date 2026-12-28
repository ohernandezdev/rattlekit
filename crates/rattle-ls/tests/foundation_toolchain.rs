#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;
use common::*;
use rattlekit_core::scratch::Scratch;
use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

#[test]
fn foundation_editor_discovers_installed_direct_tool_and_reports_missing_tool() {
    let temp = Scratch::new("rattle-ls-foundation-discovery").unwrap();
    let project = temp.path().join("project");
    let bin = temp.path().join("bin");
    let home = temp.path().join("home");
    copy_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/foundation"), &project);
    std::fs::create_dir(&bin).unwrap();
    std::fs::create_dir(&home).unwrap();

    let tool = bin.join("cargo-rattle");
    std::fs::write(&tool, "#!/bin/sh\n[ \"$*\" = 'prove --message-format json --offline' ] || exit 3\n/bin/cat refused.jsonl\nexit 101\n").unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o700)).unwrap();
    let source = project.join("src/lib.rt");
    let source_uri = uri(&source);
    let path = bin.to_str().unwrap();
    let mut lsp = Lsp::start_with(&[("PATH", path), ("HOME", home.to_str().unwrap()), ("RATTLE_LS_PLATFORM", "linux-x86_64")]);
    lsp.request("initialize", json!({"processId":null,"rootUri":uri(&project),"capabilities":{},"initializationOptions":{"proofMode":"foundation","lint":false,"timeoutSecs":10}}));
    lsp.notify("initialized", json!({}));
    lsp.open(&source_uri, &std::fs::read_to_string(&source).unwrap());
    lsp.save(&source_uri);
    let done = lsp.proof_done();
    assert_eq!(done["params"]["state"], "failed", "{done}");
    assert_eq!(done["params"]["goals"], 1);
    assert_eq!(lsp.latest_diagnostics(&source_uri).len(), 1);
    lsp.drain();

    // Removing the resolved executable withdraws the previous result, not just the status.
    std::fs::remove_file(tool).unwrap();
    lsp.save(&source_uri);
    let done = lsp.proof_done();
    assert_eq!(done["params"]["state"], "unavailable", "{done}");
    assert!(done["params"]["message"].as_str().unwrap().contains("not found"));
    assert!(lsp.latest_diagnostics(&source_uri).is_empty());
}
