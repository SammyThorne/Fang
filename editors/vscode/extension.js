// Starts `fang lsp` for the files of this language.
const { workspace } = require("vscode");
const { LanguageClient } = require("vscode-languageclient/node");

let client;

exports.activate = () => {
  const command = workspace.getConfiguration("fang").get("path");
  client = new LanguageClient("fang", "Fang", { command, args: ["lsp"] }, { documentSelector: [{ language: "fang" }] });
  return client.start();
};

exports.deactivate = () => client?.stop();
