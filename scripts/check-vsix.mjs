#!/usr/bin/env node
// Offline checks that a .vsix meets what the VS Code Marketplace and Open VSX require of its
// manifest, without a token: name, publisher (the namespace), semver version, engines.vscode,
// a license field and LICENSE file, a repository URL, a README, an icon, and the bundled server,
// which has to be a program for the package's platform that needs nothing but the system.
// Usage: node scripts/check-vsix.mjs FILE.vsix [--python PYTHON]
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { EXPECTED, inspect } from "./binaries.mjs";

const [vsix, flag, python, ...extra] = process.argv.slice(2);
if (!vsix || extra.length || (flag !== undefined && (flag !== "--python" || !python))) {
  throw new Error("usage: check-vsix.mjs FILE.vsix [--python PYTHON]");
}
// Keep the existing Info-ZIP reader on Unix; Windows packaging passes the
// exact Python interpreter already running the packaging script. Both readers
// feed the same validation below and preserve raw bytes for binary inspection.
const zipReader = `
import json
import sys
import zipfile

archive, operation, *args = sys.argv[1:]
with zipfile.ZipFile(archive) as z:
    if operation == "list":
        sys.stdout.buffer.write(json.dumps([
            {"name": info.filename, "mode": info.external_attr >> 16,
             "unix": info.create_system == 3} for info in z.infolist()
        ], ensure_ascii=True).encode("ascii"))
    elif operation == "read":
        info = z.getinfo(args[0])
        if info.file_size > 64 << 20:
            raise ValueError("VSIX entry exceeds 64 MiB")
        sys.stdout.buffer.write(z.read(info))
    else:
        raise ValueError("unsupported operation")
`;
const py = (args, opts = {}) => execFileSync(python, ["-c", zipReader, vsix, ...args], opts);
const inventory = python ? JSON.parse(py(["list"], { encoding: "utf8" })) : null;
const files = inventory ? inventory.map((f) => f.name) :
  execFileSync("unzip", ["-Z1", vsix], { encoding: "utf8" }).split(/\r?\n/).filter(Boolean);
if (new Set(files).size !== files.length) throw new Error("VSIX contains duplicate entries");
const read = (file, opts = {}) => python ? py(["read", file], opts) :
  execFileSync("unzip", ["-p", vsix, file], opts);
const pkg = JSON.parse(read("extension/package.json", { encoding: "utf8" }));
const problems = [];
const need = (ok, msg) => ok || problems.push(msg);

need(/^[a-z0-9][a-z0-9-]*$/.test(pkg.name), "name must be lowercase letters, digits and dashes");
need(/^[a-zA-Z0-9][a-zA-Z0-9-]*$/.test(pkg.publisher || ""), "publisher (Open VSX namespace) is missing or invalid");
need(/^\d+\.\d+\.\d+(-[\w.]+)?$/.test(pkg.version), "version must be semver");
need(pkg.engines && pkg.engines.vscode, "engines.vscode is required");
need(typeof pkg.license === "string" && pkg.license.length > 0, "license field is required by Open VSX");
need(files.some((f) => /^extension\/LICENSE(\.txt|\.md)?$/i.test(f)), "a LICENSE file must be in the package");
const repo = typeof pkg.repository === "string" ? pkg.repository : pkg.repository?.url;
need(repo && /^https:\/\//.test(repo), "repository URL is required");
need(files.some((f) => /^extension\/readme\.md$/i.test(f)), "README.md must be in the package");
need(pkg.icon && files.includes(`extension/${pkg.icon}`), "icon must be in the package");
need(pkg.displayName && pkg.displayName.includes("unofficial"), "the display name must say it is unofficial");
need(files.includes("extension/NOTICE"), "NOTICE must be in the package");
// MIT, ISC and Unicode-3.0 all ask for their text to go with the software.
const licenses = files.includes("extension/THIRD_PARTY_LICENSES.txt") ? read("extension/THIRD_PARTY_LICENSES.txt", { encoding: "utf8" }) : "";
for (const name of ["vscode-languageclient", "vscode-jsonrpc", "minimatch", "semver", "tokio", "tower-lsp", "icu_properties", "musl", "Rust's standard library"]) {
  need(licenses.includes(`\n${name} `), `THIRD_PARTY_LICENSES.txt must have the license of ${name}`);
}
need(!/anthropic/i.test(pkg.publisher), "publisher must not suggest Anthropic");

// The package is the one the sources describe.
const source = JSON.parse(fs.readFileSync(path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "editors", "vscode", "package.json"), "utf8"));
need(pkg.version === source.version, `version ${pkg.version} differs from editors/vscode/package.json (${source.version})`);
need(pkg.name === source.name && pkg.publisher === source.publisher, "name or publisher differs from editors/vscode/package.json");
const manifest = read("extension.vsixmanifest", { encoding: "utf8" });
const target = (manifest.match(/TargetPlatform="([^"]+)"/) || [])[1];
need(target in EXPECTED, `target platform is ${target || "none"}; expected one of ${Object.keys(EXPECTED).join(", ")}`);

// The server: a program for this platform, with the mode that lets it run once VS Code unpacks it.
const server = target?.startsWith("win32-") ? "extension/server/rattle-ls.exe" : "extension/server/rattle-ls";
need(files.filter((f) => f.startsWith("extension/server/")).join() === server, `the package must have ${server}, and no other server`);
let about = "";
if (files.includes(server) && target in EXPECTED) {
  const program = inspect(read(server, { maxBuffer: 64 << 20 }));
  const [format, arch] = EXPECTED[target];
  need(program.format === format && program.arch === arch, `${server} is ${program.format} for ${program.arch}, not ${format} for ${arch}`);
  for (const p of program.problems) problems.push(`${server}: ${p}`);
  about = [program.format, program.arch, program.minimum && `macOS ${program.minimum}+`, program.libraries.length ? program.libraries.map((l) => path.basename(l)).join(" ") : "static"].filter(Boolean).join(", ");
  if (format !== "pe") {
    if (inventory) {
      const entry = inventory.find((f) => f.name === server);
      need(entry?.unix && (entry.mode & 0o170000) === 0o100000 && (entry.mode & 0o700) === 0o700,
        `${server} has no mode to run`);
    } else {
      const mode = execFileSync("unzip", ["-Z", "-s", vsix, server], { encoding: "utf8" }).split(/\r?\n/).find((l) => l.endsWith(server)) ?? "";
      need(/^-rwx/.test(mode), `${server} has no mode to run`);
    }
  }
}

console.log(`${pkg.publisher}.${pkg.name}@${pkg.version} for ${target}: ${files.length} files; server: ${about}`);
if (problems.length) {
  for (const p of problems) console.log("  FAIL", p);
  process.exit(1);
}
console.log("  ok: Marketplace and Open VSX manifest requirements met");
