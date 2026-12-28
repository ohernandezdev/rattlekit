//! Locating an already-installed Foundation command. Discovery deliberately does not run
//! anything, read a project's executable paths, or install a toolchain.
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use crate::{foundation, project::Command};

/// The selected command and the filtered executable search path inherited by its subprocesses.
#[derive(Debug)]
pub struct Toolchain {
    pub command: Command,
    pub path: OsString,
}

/// `cargo` is the legacy explicit Cargo-compatible wrapper; `cargo_rattle` is the direct
/// executable. With neither, look for the installed standalone command (Cargo is not needed).
pub fn discover(root: &Path, cargo: &str, cargo_rattle: &str) -> Result<Toolchain, String> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    let path = std::env::var_os("PATH");
    locate(root, cargo, cargo_rattle, path.as_deref(), home.as_deref().map(Path::new))
}

fn beneath(path: &Path, root: &Path) -> bool {
    path.starts_with(root) || path.canonicalize().is_ok_and(|p| p.starts_with(root))
}

/// Windows native programs commonly omit .exe in a user's explicit command setting. Search
/// that extension without expanding PATHEXT or silently choosing a .cmd/.bat script instead.
fn command_names(name: &str, windows: bool) -> Vec<String> {
    if windows && Path::new(name).extension().is_none() {
        vec![format!("{name}.exe"), name.into()]
    } else {
        vec![name.into()]
    }
}

fn locate(root: &Path, cargo: &str, cargo_rattle: &str, path: Option<&OsStr>, home: Option<&Path>) -> Result<Toolchain, String> {
    let root = root.canonicalize().map_err(|e| format!("Cannot locate Foundation project {}: {e}", root.display()))?;
    // Relative or empty PATH entries could resolve into the working directory when the prover
    // is started. Exclude workspace directories and symlink aliases of those directories too.
    let paths: Vec<PathBuf> = path.into_iter().flat_map(std::env::split_paths)
        .filter(|dir| dir.is_absolute() && !beneath(dir, &root)).collect();
    let cargo = cargo.trim();
    let cargo_rattle = cargo_rattle.trim();
    let explicit = match (cargo.is_empty(), cargo_rattle.is_empty()) {
        (false, false) => return Err("Set only one Foundation command: rattle.cargo (a Cargo wrapper) or rattle.cargoRattle (direct cargo-rattle).".into()),
        (false, true) => Some((cargo, true)),
        (true, false) => Some((cargo_rattle, false)),
        (true, true) => None,
    };
    let find = |name: &str, dirs: &[PathBuf]| -> Option<PathBuf> {
        let names = command_names(name, cfg!(windows));
        dirs.iter().flat_map(|dir| names.iter().map(move |name| dir.join(name)))
            .find(|p| executable(p) && !beneath(p, &root))
    };
    let (program, via_cargo) = if let Some((name, via_cargo)) = explicit {
        let path = Path::new(name);
        let found = if path.is_absolute() {
            // An explicit absolute setting is a user's choice (including a wrapper in a trusted
            // project), unlike autodiscovery. Relative paths are never used as commands.
            executable(path).then(|| path.to_owned())
        } else if path.file_name() == Some(path.as_os_str()) && !name.contains(['/', '\\']) {
            find(name, &paths)
        } else {
            None
        };
        (found.ok_or_else(|| format!("Foundation command '{name}' is not an executable at an absolute path or on the installed PATH. Check the command setting."))?, via_cargo)
    } else {
        let name = if cfg!(windows) { "cargo-rattle.exe" } else { "cargo-rattle" };
        let current = home.filter(|p| p.is_absolute()).map(|p| p.join(".rattle/current"));
        let found = find(name, &paths).or_else(|| current.as_ref().and_then(|dir| find(name, std::slice::from_ref(dir))));
        (found.ok_or_else(|| "Foundation cargo-rattle was not found on the installed PATH or in ~/.rattle/current. Install the supported Foundation release on x86-64 Linux, then restart your editor; or set rattle.cargoRattle (direct executable) / rattle.cargo (Cargo wrapper). See docs/foundation-setup.md.".to_string())?, false)
    };
    let program = program.into_os_string().into_string().map_err(|_| "Foundation command path is not UTF-8; configure a UTF-8 path.".to_string())?;
    // An empty PATH has a special meaning on Unix: search the working directory.
    // If there are no safe entries, use the absolute executable file as a non-directory
    // entry. This allows explicitly configured executables with absolute dependencies,
    // but no implicit lookup of project tools.
    let path = if paths.is_empty() { OsString::from(&program) }
        else { std::env::join_paths(paths).map_err(|e| format!("Cannot construct a safe Foundation PATH: {e}"))? };
    // --offline is supported by Preview 4 and prevents dependency archive downloads on save
    // or in the CLI. The user can prepare dependencies deliberately in their terminal.
    let command = if via_cargo {
        foundation::command(&root, &program)
    } else {
        Command { program, args: ["prove", "--message-format", "json", "--offline"].map(str::to_string).to_vec(), cwd: root }
    };
    Ok(Toolchain { command, path })
}

fn executable(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else { return false };
    if !meta.is_file() { return false; }
    #[cfg(unix)] {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))] { true }
}

#[cfg(test)]
#[test]
fn windows_command_name_tries_exe_without_pathextextensions() {
    assert_eq!(command_names("cargo", true), ["cargo.exe", "cargo"]);
    assert_eq!(command_names("cargo-rattle.exe", true), ["cargo-rattle.exe"]);
    assert_eq!(command_names("explicit.cmd", true), ["explicit.cmd"]);
    assert_eq!(command_names("cargo", false), ["cargo"]);
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::scratch::Scratch;
    use std::os::unix::fs::{PermissionsExt, symlink};

    fn executable_at(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[test]
    fn direct_command_is_discovered_without_cargo_from_path_or_install_dir() {
        let temp = Scratch::new("foundation-toolchain").unwrap();
        let root = temp.path().join("project");
        std::fs::create_dir(&root).unwrap();
        let home = temp.path().join("home");
        let install = home.join(".rattle/current/cargo-rattle");
        executable_at(&install);
        let path = temp.path().join("bin");
        std::fs::create_dir(&path).unwrap();
        let found = locate(&root, "", "", Some(path.as_os_str()), Some(&home)).unwrap();
        assert_eq!(found.command.program, install.to_str().unwrap());
        assert_eq!(found.command.args, ["prove", "--message-format", "json", "--offline"]);
        let on_path = path.join("cargo-rattle");
        executable_at(&on_path);
        let found = locate(&root, "", "", Some(path.as_os_str()), Some(&home)).unwrap();
        assert_eq!(found.command.program, on_path.to_str().unwrap());
    }

    #[test]
    fn auto_discovery_excludes_relative_workspace_and_workspace_symlink_paths() {
        let temp = Scratch::new("foundation-toolchain-path").unwrap();
        let root = temp.path().join("project");
        let bin = root.join("bin");
        executable_at(&bin.join("cargo-rattle"));
        let alias = temp.path().join("alias");
        symlink(&bin, &alias).unwrap();
        let safe = temp.path().join("safe");
        std::fs::create_dir(&safe).unwrap();
        symlink(bin.join("cargo-rattle"), safe.join("cargo-rattle")).unwrap();
        let paths = std::env::join_paths([Path::new(""), Path::new("bin"), &bin, &alias, &safe]).unwrap();
        assert!(locate(&root, "", "", Some(&paths), None).unwrap_err().contains("not found"));
        std::fs::remove_file(safe.join("cargo-rattle")).unwrap();
        executable_at(&safe.join("cargo-rattle"));
        let found = locate(&root, "", "", Some(&paths), None).unwrap();
        assert_eq!(found.command.program, safe.join("cargo-rattle").to_str().unwrap());
        assert_eq!(found.path, safe.as_os_str());
    }

    #[test]
    fn explicit_choices_override_discovery_and_incompatible_settings_fail() {
        let temp = Scratch::new("foundation-toolchain-explicit").unwrap();
        let root = temp.path().join("project");
        std::fs::create_dir(&root).unwrap();
        let wrapper = temp.path().join("custom-cargo");
        executable_at(&wrapper);
        executable_at(&temp.path().join("cargo-rattle"));
        let path = Some(temp.path().as_os_str());
        let found = locate(&root, wrapper.to_str().unwrap(), "", path, None).unwrap();
        assert_eq!(found.command.program, wrapper.to_str().unwrap());
        assert_eq!(found.command.args, ["rattle", "prove", "--message-format", "json", "--offline"]);
        let found = locate(&root, "", "custom-cargo", path, None).unwrap();
        assert_eq!(found.command.program, wrapper.to_str().unwrap());
        assert_eq!(found.command.args[0], "prove");
        let found = locate(&root, "", wrapper.to_str().unwrap(), Some(OsStr::new(".")), None).unwrap();
        assert_eq!(found.path, wrapper.as_os_str(), "an entirely unsafe PATH must not turn into a cwd search");
        assert!(locate(&root, "cargo", "cargo-rattle", path, None).unwrap_err().contains("only one"));
        assert!(locate(&root, "", "./cargo-rattle", path, None).is_err());
        assert!(locate(&root, "", "absent", path, None).is_err());
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(locate(&root, wrapper.to_str().unwrap(), "", path, None).is_err());
    }
}
