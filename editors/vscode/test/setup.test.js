const test = require("node:test");
const assert = require("node:assert");
const { setupFoundation } = require("../src/setup");
const pkg = require("../package.json");

function fake({ trusted = true, found = true, folders = true, choice } = {}) {
  const calls = [];
  const vscode = {
    workspace: {
      isTrusted: trusted,
      workspaceFolders: folders ? [{}] : [],
      findFiles: async (...args) => { calls.push(["find", ...args]); return found ? [{}] : []; },
      getConfiguration: (name) => {
        assert.equal(name, "rattle");
        return { update: async (...args) => calls.push(["update", ...args]) };
      }
    },
    window: {
      showInformationMessage: async (message, ...options) => {
        calls.push(["message", message, ...options]);
        return options.includes(choice) ? choice : undefined;
      }
    },
    env: { openExternal: async (uri) => calls.push(["open", uri]) },
    Uri: { parse: (s) => s },
    ConfigurationTarget: { Workspace: "workspace" },
  };
  return { vscode, calls };
}

test("Foundation setup is opt-in and writes only the current workspace setting", async () => {
  const { vscode, calls } = fake({ choice: "Use Foundation" });
  await setupFoundation(vscode, "linux-x64");
  assert.deepEqual(calls.filter((c) => c[0] === "update"), [["update", "proofMode", "foundation", "workspace"]]);
  assert.equal(pkg.contributes.configuration.properties["rattle.proofMode"].default, "dev");
  assert.equal(pkg.contributes.configuration.properties["rattle.cargo"].default, "");
  const cancelled = fake();
  await setupFoundation(cancelled.vscode, "linux-x64");
  assert.equal(cancelled.calls.some((c) => c[0] === "update"), false);
});

test("restricted workspace does not inspect files, edit settings or open links", async () => {
  const { vscode, calls } = fake({ trusted: false, choice: "Use Foundation" });
  await setupFoundation(vscode, "linux-x64");
  assert.deepEqual(calls, []);
  assert.equal(pkg.capabilities.untrustedWorkspaces.supported, false);
});

test("unsupported hosts and missing manifest offer the guide, not mode switching", async () => {
  for (const [platform, state] of [["darwin-arm64", { choice: "Open setup guide" }], ["win32-x64", { choice: "Open setup guide" }], ["linux-x64", { found: false, choice: "Open setup guide" }]]) {
    const { vscode, calls } = fake(state);
    await setupFoundation(vscode, platform);
    assert.equal(calls.some((c) => c[0] === "update"), false);
    assert.equal(calls.some((c) => c[0] === "open" && c[1].endsWith("/docs/foundation-setup.md")), true);
  }
  const empty = fake({ folders: false, choice: "Use Foundation" });
  await setupFoundation(empty.vscode, "linux-x64");
  assert.equal(empty.calls.some((c) => c[0] === "find" || c[0] === "update"), false);
});
