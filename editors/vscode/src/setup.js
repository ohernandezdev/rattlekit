// Explicit workspace setup; no tool installation or downloads.
/** Explicit opt-in; discovery itself never switches a user's existing Bazel workflow. */
async function setupFoundation(vscode, platform = process.env.RATTLE_LS_PLATFORM ?? `${process.platform}-${process.arch}`) {
  if (!vscode.workspace.isTrusted) return;
  if (!/^linux-(x64|x86_64)$/.test(platform)) {
    const pick = await vscode.window.showInformationMessage(
      "Foundation Preview 4 proofs run on x86-64 Linux. Open your project there through WSL, Remote SSH or an x86-64 dev container.",
      "Open setup guide");
    if (pick) await vscode.env.openExternal(vscode.Uri.parse("https://github.com/ohernandezdev/rattlekit/blob/main/docs/foundation-setup.md"));
    return;
  }
  if (!vscode.workspace.workspaceFolders?.length) {
    await vscode.window.showInformationMessage("Open a trusted folder containing Rattle.json first.");
    return;
  }
  const manifest = await vscode.workspace.findFiles("**/Rattle.json", "**/{target,vendor,node_modules,.git}/**", 1);
  const message = manifest.length
    ? "Use Foundation project proofs instead of Bazel in this workspace? The installed cargo-rattle is discovered automatically; proofs run offline."
    : "No Rattle.json project was found. To use Foundation, create or open a project with an installed cargo-rattle.";
  const options = manifest.length ? ["Use Foundation", "Open setup guide"] : ["Open setup guide"];
  const pick = await vscode.window.showInformationMessage(message, ...options);
  if (pick === "Open setup guide") {
    await vscode.env.openExternal(vscode.Uri.parse("https://github.com/ohernandezdev/rattlekit/blob/main/docs/foundation-setup.md"));
  } else if (pick === "Use Foundation") {
    await vscode.workspace.getConfiguration("rattle").update("proofMode", "foundation", vscode.ConfigurationTarget.Workspace);
    await vscode.window.showInformationMessage("Foundation proofs enabled here. Save a .rt file or choose Rattle: Prove this crate now. The Rattle output shows the selected command or installation problem.");
  }
}

module.exports = { setupFoundation };
