//! rattle-lint: lints Rattle crates.
//!
//! Static rules read the `.rt` files, BUILD files and scripts under the given paths. With
//! `--proofs dev` or `--proofs build` it also runs each crate's proof check through Bazel and
//! reports every goal that isn't proved; `--proofs foundation` checks a cargo-rattle project.
//! The two saved-log options let readers inspect previous results.

use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use rattlekit_core::compiler::{self, Severity};
use rattlekit_core::{foundation, foundation_toolchain};
use rattlekit_core::diagnostics::{self, FileDiagnostic};
use rattlekit_core::lint::{self, CrateFacts, RULES};
use rattlekit_core::outline;
use rattlekit_core::bazel::{self, Events};
use rattlekit_core::project::{self, Crate, Package};
use rattlekit_core::scratch::Scratch;
use serde_json::json;
use rattlekit_core::couplet::{Operation as CoupletOperation, Policy as ContractPolicy};
mod couplet_import;

const USAGE: &str = "usage: rattle-lint [OPTIONS] [PATH]...

Lints the .rt files, BUILD files and scripts under each PATH (default: .).

options:
  --format human|json|sarif   output format (default: human)
  --output FILE               write the report there instead of standard output
  --proofs none|dev|build|foundation
                              also run each crate's proof check and report every
                              goal that isn't proved: dev = `bazel run //pkg:name.dev`,
                              build = `bazel build //pkg:name` (default: none)
  --from-foundation-json FILE  read a complete Foundation JSONL proof stream
  --from-couplet-json FILE     import a saved Couplet check --json report (no source checks)
  --from-couplet-compare-json FILE  import a saved Couplet compare --json report
  --contract-policy advisory|strict|regressions
                              Couplet import only: advisory (default) does not gate;
                              strict gates check concerns/ledger acceptance; regressions gates compare.
                              Either gate exits 2 on incomplete reports; --fail-on does not bypass it.
  --cargo CMD                 explicit Cargo-compatible command for Foundation
  --cargo-rattle CMD          explicit direct cargo-rattle command for Foundation
                              (default: discover an installed cargo-rattle)
  --from-log FILE             read unproved goals from a saved compiler or Bazel log
  --module-root DIR           where the log's relative paths start (default: the module above PATH)
  --bazel CMD                 the Bazel command (default: bazel)
  --root DIR                  paths in the report are relative to this (default: .)
  --rule ID[,ID]              run only these rules
  --disable ID[,ID]           skip these rules
  --fail-on error|warning|note|never
                              exit with 1 if a finding is at least this severe (default: error).
                              A proof check with no answer exits with 2, also with `never`
  --color auto|always|never   color the human output (default: auto, which is off when NO_COLOR is
                              set or the output isn't a terminal)
  --no-help                   leave each rule's help out of the human output
  --list-rules                print the rules and exit
  --version";

struct Options {
    paths: Vec<PathBuf>,
    format: String,
    output: Option<PathBuf>,
    proofs: String,
    from_log: Option<PathBuf>,
    from_foundation: Option<PathBuf>,
    from_couplet: Option<(CoupletOperation, PathBuf)>,
    contract_policy: Option<ContractPolicy>,
    cargo: String,
    cargo_rattle: String,
    module_root: Option<PathBuf>,
    bazel: String,
    root: PathBuf,
    only: Vec<String>,
    disable: Vec<String>,
    fail_on: String,
    color: String,
    help: bool,
}

fn parse_args() -> Result<Options, String> {
    let mut o = Options {
        paths: Vec::new(),
        format: "human".into(),
        output: None,
        proofs: "none".into(),
        from_log: None,
        from_foundation: None,
        from_couplet: None,
        contract_policy: None,
        cargo: String::new(),
        cargo_rattle: String::new(),
        module_root: None,
        bazel: "bazel".into(),
        root: PathBuf::from("."),
        only: Vec::new(),
        disable: Vec::new(),
        fail_on: "error".into(),
        color: "auto".into(),
        help: true,
    };
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value"));
        match a.as_str() {
            "--format" => o.format = value("--format")?,
            "--output" | "-o" => o.output = Some(value("--output")?.into()),
            "--proofs" => o.proofs = value("--proofs")?,
            "--from-foundation-json" => o.from_foundation = Some(value("--from-foundation-json")?.into()),
            "--from-couplet-json" | "--from-couplet-compare-json" => {
                if o.from_couplet.is_some() { return Err("select exactly one saved Couplet check or compare report".into()); }
                let op = if a == "--from-couplet-json" { CoupletOperation::Check } else { CoupletOperation::Compare };
                o.from_couplet = Some((op, value(&a)?.into()));
            }
            "--contract-policy" => {
                if o.contract_policy.is_some() { return Err("select only one contract policy".into()); }
                o.contract_policy = Some(match value("--contract-policy")?.as_str() {
                    "advisory" => ContractPolicy::Advisory, "strict" => ContractPolicy::Strict,
                    "regressions" => ContractPolicy::Regressions,
                    _ => return Err("--contract-policy must be advisory, strict or regressions".into()),
                });
            }
            "--cargo" => o.cargo = value("--cargo")?,
            "--cargo-rattle" => o.cargo_rattle = value("--cargo-rattle")?,
            "--from-log" => o.from_log = Some(value("--from-log")?.into()),
            "--module-root" => o.module_root = Some(value("--module-root")?.into()),
            "--bazel" => o.bazel = value("--bazel")?,
            "--root" => o.root = value("--root")?.into(),
            "--rule" | "--rules" => o.only.extend(value("--rule")?.split(',').map(String::from)),
            "--disable" => o.disable.extend(value("--disable")?.split(',').map(String::from)),
            "--fail-on" => o.fail_on = value("--fail-on")?,
            "--color" => o.color = value("--color")?,
            "--no-help" => o.help = false,
            "--list-rules" => {
                for r in RULES {
                    println!("{:<20} {:<8} {}", r.id, severity_name(r.severity), r.summary);
                }
                std::process::exit(0);
            }
            "--version" | "-V" => {
                println!("rattle-lint {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            s if s.starts_with('-') => return Err(format!("unknown option {s}")),
            _ => o.paths.push(a.into()),
        }
    }
    if let Some((op, _)) = &o.from_couplet {
        if !o.paths.is_empty() || o.proofs != "none" || o.from_log.is_some() || o.from_foundation.is_some()
            || !o.only.is_empty() || !o.disable.is_empty() || o.module_root.is_some()
            || !o.cargo.is_empty() || !o.cargo_rattle.is_empty() || o.bazel != "bazel" || o.root != Path::new(".") {
            return Err("Couplet import is report-only; do not combine it with source paths, proof execution, or source lint options".into());
        }
        if !o.contract_policy.unwrap_or(ContractPolicy::Advisory).applies(*op) {
            return Err("strict policy is for check reports; regressions policy is for compare reports".into());
        }
    } else {
        if o.contract_policy.is_some() { return Err("--contract-policy requires a saved Couplet report".into()); }
        if o.paths.is_empty() { o.paths.push(".".into()); }
    }
    if !["human", "json", "sarif"].contains(&o.format.as_str()) {
        return Err(format!("unknown format {}", o.format));
    }
    if !["auto", "always", "never"].contains(&o.color.as_str()) {
        return Err(format!("--color must be auto, always or never, not {}", o.color));
    }
    if !["none", "dev", "build", "foundation"].contains(&o.proofs.as_str()) {
        return Err(format!("--proofs must be none, dev, build or foundation, not {}", o.proofs));
    }
    if o.from_foundation.is_some() && (o.from_log.is_some() || o.proofs != "none") { return Err("--from-foundation-json cannot be combined with --from-log or --proofs".into()); }
    if !o.cargo.trim().is_empty() && !o.cargo_rattle.trim().is_empty() { return Err("--cargo and --cargo-rattle cannot be combined".into()); }
    if o.from_log.is_some() && o.proofs == "foundation" { return Err("--from-log cannot be combined with --proofs foundation".into()); }
    for id in o.only.iter().chain(&o.disable) {
        if lint::rule(id).is_none() {
            return Err(format!("unknown rule {id}; see --list-rules"));
        }
    }
    Ok(o)
}

fn severity_name(s: Severity) -> &'static str {
    match s {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Note => "note",
    }
}

fn rank(s: Severity) -> u8 {
    match s {
        Severity::Error => 3,
        Severity::Warning => 2,
        Severity::Note => 1,
    }
}

const SKIP_DIRS: [&str; 6] = [".git", "target", "node_modules", "bazel-out", "bazel-bin", "bazel-testlogs"];

fn collect(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_file() {
        out.push(path.to_path_buf());
        return;
    }
    let Ok(entries) = std::fs::read_dir(path) else { return };
    let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        // Bazel's convenience links (bazel-NAME) point into the output base.
        if p.is_symlink() && name.starts_with("bazel-") {
            continue;
        }
        if p.is_dir() {
            if !SKIP_DIRS.contains(&name.as_str()) {
                collect(&p, out);
            }
        } else {
            out.push(p);
        }
    }
}

enum Kind {
    Source,
    Build,
    Config,
}

fn kind_of(p: &Path) -> Option<Kind> {
    let name = p.file_name()?.to_string_lossy();
    let ext = p.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    if ext == "rt" || (ext == "rs" && p.components().any(|c| c.as_os_str() == "src")) {
        return Some(Kind::Source);
    }
    if name == "BUILD.bazel" || name == "BUILD" {
        return Some(Kind::Build);
    }
    let in_ci = p.components().any(|c| c.as_os_str() == "workflows");
    if name == ".bazelrc" || name == "Makefile" || ext == "sh" || (in_ci && (ext == "yml" || ext == "yaml")) {
        return Some(Kind::Config);
    }
    None
}

fn main() -> ExitCode {
    let opts = match parse_args() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("rattle-lint: {e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    // Import does not discover crates, read source files or launch any subprocess.
    if let Some((op, path)) = &opts.from_couplet {
        return couplet_import::execute(path, *op, opts.contract_policy.unwrap_or(ContractPolicy::Advisory), &opts.format, opts.output.as_deref());
    }
    let root = project::canonical(&opts.root);
    let mut files = Vec::new();
    for p in &opts.paths {
        if !p.exists() {
            eprintln!("rattle-lint: {} does not exist", p.display());
            return ExitCode::from(2);
        }
        collect(p, &mut files);
    }

    let mut findings: Vec<FileDiagnostic> = Vec::new();
    let mut packages: BTreeMap<PathBuf, Package> = BTreeMap::new();
    let mut facts_cache: HashMap<PathBuf, CrateFacts> = HashMap::new();
    let mut crate_cache: HashMap<PathBuf, Option<Crate>> = HashMap::new();
    let mut lines_read = 0usize;

    // Links can lead out of the given paths (Rattle links AnTT's folders in); lint only what is inside.
    let roots: Vec<PathBuf> = opts.paths.iter().map(|p| project::canonical(p)).collect();
    let mut seen = std::collections::HashSet::new();
    for file in &files {
        let Some(kind) = kind_of(file) else { continue };
        let file = project::canonical(file);
        if !roots.iter().any(|r| file.starts_with(r)) || !seen.insert(file.clone()) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        lines_read += text.lines().count();
        match kind {
            Kind::Source => {
                let dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
                let krate = crate_cache.entry(dir).or_insert_with(|| Crate::locate(&file)).clone();
                let facts = match &krate {
                    Some(k) => {
                        if let Some(p) = Package::of(&file) {
                            packages.entry(p.dir.clone()).or_insert(p);
                        }
                        facts_cache
                            .entry(k.root_file.clone())
                            .or_insert_with(|| std::fs::read_to_string(&k.root_file).map(|t| CrateFacts::of_root(&outline::parse(&t))).unwrap_or_default())
                            .clone()
                    }
                    // A .rs file outside a Rattle crate is plain Rust.
                    None if file.extension().is_some_and(|e| e == "rs") => continue,
                    None => CrateFacts::default(),
                };
                findings.extend(lint::lint_source(&file, &text, &facts));
            }
            Kind::Build => findings.extend(lint::lint_build(&file, &text)),
            Kind::Config => findings.extend(lint::lint_config(&file, &text)),
        }
    }

    // Unproved goals: from a log, or by running the checks. A check with no answer is no pass.
    let mut unanswered: Vec<String> = Vec::new();
    if let Some(log) = &opts.from_foundation {
        let folder = opts.module_root.as_ref().map(|p| project::canonical(p)).or_else(|| opts.paths.first().and_then(|p| foundation::root(&project::canonical(p))));
        match (folder, std::fs::read_to_string(log)) {
            (Some(folder), Ok(text)) => consume_foundation(&text, &folder, None, &mut findings, &mut unanswered),
            (None, _) => unanswered.push("no Rattle.json found; supply --module-root for the saved Foundation stream".into()),
            (_, Err(e)) => unanswered.push(format!("can't read {}: {e}", log.display())),
        }
    } else if opts.proofs == "foundation" {
        let folders: std::collections::BTreeSet<_> = opts.paths.iter().chain(&files).map(|p| project::canonical(p)).filter(|p| roots.iter().any(|r| p.starts_with(r))).filter_map(|p| foundation::root(&p)).collect();
        if folders.is_empty() { unanswered.push("no Rattle.json project under these paths".into()); }
        for folder in folders {
            if opts.cargo.trim().is_empty() && opts.cargo_rattle.trim().is_empty() {
                if let Some(why) = project::no_proofs_here(std::env::consts::OS, std::env::consts::ARCH) {
                    unanswered.push(why);
                    break;
                }
            }
            let toolchain = match foundation_toolchain::discover(&folder, &opts.cargo, &opts.cargo_rattle) {
                Ok(found) => found,
                Err(why) => { unanswered.push(why); continue; }
            };
            let cmd = toolchain.command;
            eprintln!("rattle-lint: {} (in {})", cmd.display(), folder.display());
            match std::process::Command::new(&cmd.program).args(&cmd.args).current_dir(&cmd.cwd).env("PATH", toolchain.path).output() {
                Ok(o) => {
                    if !o.stderr.is_empty() { eprintln!("{}", String::from_utf8_lossy(&o.stderr)); }
                    match std::str::from_utf8(&o.stdout) {
                        Ok(stream) => consume_foundation(stream, &folder, Some(o.status.code()), &mut findings, &mut unanswered),
                        Err(e) => unanswered.push(format!("Foundation output is not UTF-8: {e}")),
                    }
                }
                Err(e) => unanswered.push(format!("can't run {}: {e}", cmd.program)),
            }
        }
    } else if let Some(log) = &opts.from_log {
        let Ok(text) = std::fs::read_to_string(log) else {
            eprintln!("rattle-lint: can't read {}", log.display());
            return ExitCode::from(2);
        };
        let module_root = opts
            .module_root
            .as_ref()
            .map(|p| project::canonical(p))
            .or_else(|| opts.paths.first().and_then(|p| project::module_root(&project::canonical(p))))
            .unwrap_or_else(|| project::canonical(Path::new(".")));
        let report = compiler::parse(&text);
        // Bazel's own errors, and nothing from the compiler that would explain them.
        if report.messages.is_empty() && (!report.other_errors.is_empty() || text.contains("Build did NOT complete successfully")) {
            unanswered.push(format!("{} is of a run that failed, for a reason that rattle-lint doesn't know:\n{}", log.display(), last_lines(&text)));
        }
        findings.extend(proof_findings(&report, &module_root));
    } else if opts.proofs != "none" {
        if let Some(why) = project::no_proofs_here(std::env::consts::OS, std::env::consts::ARCH) {
            eprintln!("rattle-lint: --proofs {}: {why} The static rules need no `--proofs`.", opts.proofs);
            return ExitCode::from(2);
        }
        if packages.is_empty() {
            unanswered.push("there is no crate under these paths whose proofs could be checked".into());
        }
        for package in packages.values() {
            let (found, trouble) = prove(package, opts.proofs == "build", &opts.bazel);
            findings.extend(found);
            unanswered.extend(trouble);
        }
    }

    findings.retain(|f| (opts.only.is_empty() || opts.only.contains(&f.code)) && !opts.disable.contains(&f.code));
    findings.sort_by(|a, b| (&a.path, a.range.start_line, a.range.start_col, &a.code).cmp(&(&b.path, b.range.start_line, b.range.start_col, &b.code)));
    findings.dedup_by(|a, b| a.path == b.path && a.range == b.range && a.code == b.code && a.message == b.message);

    let report = match opts.format.as_str() {
        "json" => serde_json::to_string_pretty(&json_report(&findings, &root)).unwrap() + "\n",
        "sarif" => serde_json::to_string_pretty(&sarif(&findings, &root)).unwrap() + "\n",
        _ => {
            use std::io::IsTerminal;
            let color = match opts.color.as_str() {
                "always" => true,
                "never" => false,
                _ => opts.output.is_none() && std::env::var_os("NO_COLOR").is_none() && std::io::stdout().is_terminal(),
            };
            human(&findings, &root, files.len(), lines_read, color, opts.help)
        }
    };
    let written = match &opts.output {
        Some(p) => std::fs::write(p, report),
        None => std::io::stdout().write_all(report.as_bytes()),
    };
    if let Err(e) = written {
        eprintln!("rattle-lint: {e}");
        return ExitCode::from(2);
    }

    // Whatever `--fail-on` says: a report that lacks an answer must not read as a pass.
    if !unanswered.is_empty() {
        for what in &unanswered {
            eprintln!("rattle-lint: {what}");
        }
        eprintln!("rattle-lint: {} without an answer, so this says nothing of its proofs", if unanswered.len() == 1 { "a check ended".into() } else { format!("{} checks ended", unanswered.len()) });
        return ExitCode::from(2);
    }

    let threshold = match opts.fail_on.as_str() {
        "warning" => 2,
        "note" => 1,
        "never" => 9,
        _ => 3,
    };
    if findings.iter().any(|f| rank(f.severity) >= threshold) {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn last_lines(text: &str) -> String {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(10)..].join("\n")
}

/// Checks every crate of a package that its rules say is proved, as Bazel has them. Gives what the
/// compiler found, and for each check that neither passed nor found anything, what happened.
fn prove(package: &Package, build: bool, bazel: &str) -> (Vec<FileDiagnostic>, Vec<String>) {
    let run = |cmd: &project::Command| {
        std::process::Command::new(&cmd.program).args(&cmd.args).current_dir(&cmd.cwd).output().map_err(|e| format!("can't run {}: {e}", cmd.program))
    };
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let asked = run(&bazel::targets_command(package, bazel, &[])).and_then(|o| {
        if o.status.success() {
            bazel::parse_targets(package, &text(&o.stdout))
        } else {
            Err(format!("Bazel can't read //{}:\n{}", package.label, last_lines(&text(&o.stderr))))
        }
    });
    let targets = match asked {
        Ok(t) => t,
        Err(why) => return (Vec::new(), vec![why]),
    };
    let folder = match Scratch::new("rattle-lint") {
        Ok(f) => f,
        Err(e) => return (Vec::new(), vec![format!("can't make a temporary folder: {e}")]),
    };
    let events = folder.path().join("events.json");
    let (mut findings, mut unanswered) = (Vec::new(), Vec::new());
    for target in &targets {
        if !target.proved {
            eprintln!("rattle-lint: {} has `proved = False`, so there is nothing to check", target.label);
            continue;
        }
        let build = build && target.proves_on_build;
        let cmd = bazel::check_command(package, target, build, &[], bazel, &[], &events);
        eprintln!("rattle-lint: {}", cmd.display());
        let done = run(&cmd);
        let built = Events::parse(&std::fs::read_to_string(&events).unwrap_or_default());
        let _ = std::fs::remove_file(&events);
        match done {
            Ok(o) => {
                let (out, err) = (text(&o.stdout), text(&o.stderr));
                let report = compiler::parse(&format!("{out}\n{err}"));
                let passed = o.status.success() && if build { built.has_verdict(target) } else { bazel::passed_trial(&out, target, &[]) };
                let found = proof_findings(&report, &package.module_root);
                if passed {
                    eprintln!("rattle-lint: {} {}", target.label, if build { "is proved" } else { "passes its trial" });
                } else if !found.iter().any(|f| f.severity == Severity::Error) {
                    unanswered.push(format!("{} neither passed nor said what is wrong ({}):\n{}", cmd.display(), o.status, last_lines(&format!("{out}\n{err}"))));
                }
                findings.extend(found);
            }
            Err(why) => unanswered.push(why),
        }
    }
    (findings, unanswered)
}

fn consume_foundation(stream: &str, folder: &Path, exit: Option<Option<i32>>, findings: &mut Vec<FileDiagnostic>, unanswered: &mut Vec<String>) {
    let answer = foundation::parse(stream).and_then(|run| {
        if let Some(status) = exit { run.check_exit(status)?; }
        Ok(run)
    });
    let mut run = match answer {
        Ok(r) => r,
        Err(why) => { unanswered.push(why); return; }
    };
    foundation::resolve(&mut run, folder);
    findings.extend(proof_findings(&run.report, folder));
    if let Some(why) = run.trouble() { unanswered.push(why); }
    for limitation in &run.limitations { eprintln!("rattle-lint: Foundation: {limitation}"); }
    if run.verdict == foundation::Verdict::Proved {
        eprintln!("rattle-lint: Foundation reported a successful project proof run (no per-function verdicts)");
    }
}

fn proof_findings(report: &compiler::Report, module_root: &Path) -> Vec<FileDiagnostic> {
    let map = diagnostics::path_mapper(module_root.to_path_buf(), None);
    // Keep compiler paths in the same form as static findings and the report root.
    // In particular, Windows logs and TEMP can use an 8.3 alias of the same file.
    let canonical_map = |printed: &str| project::canonical(&map(printed));
    diagnostics::from_report(report, &canonical_map, &diagnostics::Disk)
        .into_iter()
        .map(|mut d| {
            if d.code == "compiler" {
                d.code = "compile-error".into();
            }
            d
        })
        .collect()
}

fn rel(path: &Path, root: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

struct Paint(bool);

impl Paint {
    fn wrap(&self, code: &str, text: &str) -> String {
        if self.0 {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }
    fn severity(&self, s: Severity) -> &'static str {
        match s {
            Severity::Error => "1;31",
            Severity::Warning => "1;33",
            Severity::Note => "1;36",
        }
    }
}

fn human(findings: &[FileDiagnostic], root: &Path, files: usize, lines: usize, color: bool, help: bool) -> String {
    let p = Paint(color);
    let mut out = String::new();
    let mut cache: HashMap<PathBuf, Vec<String>> = HashMap::new();
    for f in findings {
        let lines = cache.entry(f.path.clone()).or_insert_with(|| std::fs::read_to_string(&f.path).map(|t| t.lines().map(String::from).collect()).unwrap_or_default());
        let mut msg = f.message.lines();
        let sev = p.severity(f.severity);
        out.push_str(&format!(
            "{}{}\n",
            p.wrap(sev, &format!("{}[{}]", severity_name(f.severity), f.code)),
            p.wrap("1", &format!(": {}", msg.next().unwrap_or("")))
        ));
        let num = (f.range.start_line + 1).to_string();
        let pad = " ".repeat(num.len());
        let bar = p.wrap("1;34", "|");
        out.push_str(&format!("{pad}{} {}:{}:{}\n", p.wrap("1;34", "-->"), rel(&f.path, root), f.range.start_line + 1, f.range.start_col + 1));
        if let Some(src) = lines.get(f.range.start_line as usize) {
            let width = if f.range.end_line == f.range.start_line { (f.range.end_col.saturating_sub(f.range.start_col)).max(1) } else { (src.chars().count() as u32).saturating_sub(f.range.start_col).max(1) };
            out.push_str(&format!(
                "{pad} {bar}\n{} {bar} {src}\n{pad} {bar} {}{}\n",
                p.wrap("1;34", &num),
                " ".repeat(f.range.start_col as usize),
                p.wrap(sev, &"^".repeat(width as usize))
            ));
        }
        for extra in msg {
            out.push_str(&format!("{pad} {} {extra}\n", p.wrap("1;34", "=")));
        }
        if help {
            if let Some(r) = lint::rule(&f.code) {
                out.push_str(&format!("{pad} {} {} {}\n", p.wrap("1;34", "="), p.wrap("1", "help:"), r.help));
            }
        }
        out.push('\n');
    }
    let count = |s: Severity| findings.iter().filter(|f| f.severity == s).count();
    out.push_str(&format!(
        "rattle-lint: {}, {}, {} in {files} file(s), {lines} line(s)\n",
        p.wrap("1;31", &format!("{} error(s)", count(Severity::Error))),
        p.wrap("1;33", &format!("{} warning(s)", count(Severity::Warning))),
        p.wrap("1;36", &format!("{} note(s)", count(Severity::Note)))
    ));
    out
}

fn json_report(findings: &[FileDiagnostic], root: &Path) -> serde_json::Value {
    json!({
        "tool": "rattle-lint",
        "version": env!("CARGO_PKG_VERSION"),
        "findings": findings.iter().map(|f| json!({
            "rule": f.code,
            "severity": severity_name(f.severity),
            "path": rel(&f.path, root),
            // 1-based, columns in characters.
            "start": { "line": f.range.start_line + 1, "column": f.range.start_col + 1 },
            "end": { "line": f.range.end_line + 1, "column": f.range.end_col + 1 },
            "message": f.message,
            "function": f.function,
            "goal": f.goal,
        })).collect::<Vec<_>>(),
    })
}

fn sarif(findings: &[FileDiagnostic], root: &Path) -> serde_json::Value {
    let level = |s: Severity| match s {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Note => "note",
    };
    let rules: Vec<_> = RULES
        .iter()
        .map(|r| {
            json!({
                "id": r.id,
                "name": r.id.split('-').map(|w| { let mut c = w.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() }).collect::<String>(),
                "shortDescription": { "text": r.summary },
                "fullDescription": { "text": r.help },
                "help": { "text": r.help },
                "helpUri": format!("https://github.com/ohernandezdev/rattlekit#{}", r.id),
                "defaultConfiguration": { "level": level(r.severity) },
            })
        })
        .collect();
    let results: Vec<_> = findings
        .iter()
        .map(|f| {
            let index = RULES.iter().position(|r| r.id == f.code);
            let mut result = json!({
                "ruleId": f.code,
                "level": level(f.severity),
                "message": { "text": f.message },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": rel(&f.path, root), "uriBaseId": "%SRCROOT%" },
                        "region": {
                            "startLine": f.range.start_line + 1,
                            "startColumn": f.range.start_col + 1,
                            "endLine": f.range.end_line + 1,
                            "endColumn": f.range.end_col + 1,
                        }
                    }
                }],
                "relatedLocations": f.related.iter().enumerate().map(|(i, r)| json!({
                    "id": i,
                    "message": { "text": r.message },
                    "physicalLocation": {
                        "artifactLocation": { "uri": rel(&r.path, root), "uriBaseId": "%SRCROOT%" },
                        "region": { "startLine": r.range.start_line + 1, "startColumn": r.range.start_col + 1, "endLine": r.range.end_line + 1, "endColumn": r.range.end_col + 1 }
                    }
                })).collect::<Vec<_>>(),
            });
            if let Some(i) = index {
                result["ruleIndex"] = json!(i);
            }
            if let Some(g) = &f.goal {
                result["properties"] = json!({ "goal": g.name, "statement": g.text, "function": f.function });
            }
            result
        })
        .collect();
    let mut root_uri = format!("file://{}", root.display());
    if !root_uri.ends_with('/') {
        root_uri.push('/');
    }
    json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": { "driver": {
                "name": "rattle-lint",
                "version": env!("CARGO_PKG_VERSION"),
                "informationUri": "https://github.com/ohernandezdev/rattlekit",
                "rules": rules,
            }},
            "columnKind": "unicodeCodePoints",
            "originalUriBaseIds": { "%SRCROOT%": { "uri": root_uri } },
            "results": results,
        }]
    })
}
