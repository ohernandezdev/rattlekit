#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use rattlekit_core::scratch::Scratch;

fn script(path: &Path, contents: &str) {
    std::fs::write(path, contents).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn foundation_lint_discovers_direct_installed_tool_and_ignores_project_path_commands() {
    let temp = Scratch::new("rattle-lint-foundation-discovery").unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/foundation");
    let project = temp.path().join("project");
    let home = temp.path().join("home");
    let installed = temp.path().join("installed");
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::create_dir(&home).unwrap();
    std::fs::create_dir(&installed).unwrap();
    for file in ["Rattle.json", "src/lib.rt", "refused.jsonl"] {
        std::fs::copy(fixture.join(file), project.join(file)).unwrap();
    }
    script(&project.join("cargo-rattle"), "#!/bin/sh\ntouch WAS_RUN\nexit 99\n");
    let executable = installed.join("cargo-rattle");
    script(&executable, "#!/bin/sh\n[ \"$*\" = 'prove --message-format json --offline' ] || exit 3\n/bin/cat refused.jsonl\nexit 101\n");
    let path = std::env::join_paths([Path::new("."), &project, &installed]).unwrap();
    let run = |path: &std::ffi::OsStr, flags: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_rattle-lint"))
            .args(["--format", "json", "--rule", "unproved-goal", "--proofs", "foundation"])
            .args(flags).arg(&project).current_dir(&project)
            .env("PATH", path).env("HOME", &home).output().unwrap()
    };
    let out = run(&path, &[]);
    assert_eq!(out.status.code(), Some(1), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stdout).contains("returns-clause-post"));
    assert!(!project.join("WAS_RUN").exists());

    // A configured direct command overrides discovery. If no command exists, fail closed even
    // when an executable named cargo-rattle is in the current project.
    let bad_path = std::env::join_paths([Path::new("."), &project]).unwrap();
    let out = run(&bad_path, &["--cargo-rattle", executable.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1), "{}", String::from_utf8_lossy(&out.stderr));
    let out = run(&bad_path, &["--fail-on", "never"]);
    assert_eq!(out.status.code(), Some(2), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stderr).contains("not found"));
    assert!(!project.join("WAS_RUN").exists());
}
