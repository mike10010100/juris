"use strict";

const vscode = require("vscode");

let client = null;

function createLanguageClient(outputChannel) {
  let lc;
  try {
    lc = require("vscode-languageclient/node");
  } catch (err) {
    outputChannel.appendLine(
      `[juris] vscode-languageclient is not installed (${err.message}). ` +
        `Syntax highlighting remains active; run 'npm install' in editors/vscode to enable LSP.`
    );
    return null;
  }

  const config = vscode.workspace.getConfiguration("juris");
  if (!config.get("enableLsp", true)) {
    outputChannel.appendLine("[juris] LSP disabled via juris.enableLsp.");
    return null;
  }

  const serverPath = config.get("serverPath", "juris");
  const serverOptions = {
    command: serverPath,
    args: ["lsp"],
    transport: lc.TransportKind.stdio,
  };

  const clientOptions = {
    documentSelector: [
      { scheme: "file", language: "juris" },
      { scheme: "untitled", language: "juris" },
      { scheme: "file", pattern: "**/*.law.md" },
    ],
    outputChannel,
    synchronize: {
      fileEvents: [
        vscode.workspace.createFileSystemWatcher("**/*.law"),
        vscode.workspace.createFileSystemWatcher("**/*.law.md"),
        vscode.workspace.createFileSystemWatcher("**/juris.toml"),
      ],
    },
  };

  return new lc.LanguageClient(
    "jurisLanguageServer",
    "Juris Language Server",
    serverOptions,
    clientOptions
  );
}

async function startClient(outputChannel) {
  if (client) {
    await client.stop();
    client = null;
  }
  client = createLanguageClient(outputChannel);
  if (client) {
    await client.start();
    outputChannel.appendLine("[juris] Language server started.");
  }
}

function activate(context) {
  const outputChannel = vscode.window.createOutputChannel("Juris Language Server");
  context.subscriptions.push(outputChannel);

  const restartCmd = vscode.commands.registerCommand("juris.restartServer", async () => {
    try {
      await startClient(outputChannel);
      vscode.window.showInformationMessage("Juris Language Server restarted.");
    } catch (err) {
      outputChannel.appendLine(`[juris] Failed to restart LSP: ${err}`);
      vscode.window.showErrorMessage(`Failed to restart Juris LSP: ${err.message || err}`);
    }
  });
  context.subscriptions.push(restartCmd);

  startClient(outputChannel).catch((err) => {
    outputChannel.appendLine(`[juris] Failed to start LSP: ${err}`);
  });
}

async function deactivate() {
  if (client) {
    const active = client;
    client = null;
    await active.stop();
  }
}

module.exports = {
  activate,
  deactivate,
};
