"use strict";

const vscode = require("vscode");
const { spawn } = require("child_process");
const path = require("path");

let client = null;
let diagnosticCollection = null;
let outputChannel = null;

class StdioLspClient {
  constructor(command, args, cwd, diagnostics, output) {
    this.command = command;
    this.args = args;
    this.cwd = cwd;
    this.diagnostics = diagnostics;
    this.output = output;
    this.proc = null;
    this.nextId = 1;
    this.pending = new Map();
    this.buffer = Buffer.alloc(0);
    this.initialized = false;
  }

  start() {
    this.proc = spawn(this.command, this.args, {
      cwd: this.cwd || undefined,
      stdio: ["pipe", "pipe", "pipe"],
    });

    this.proc.stdout.on("data", (chunk) => this._onData(chunk));
    this.proc.stderr.on("data", (chunk) => {
      this.output.appendLine(`[cork lsp stderr] ${chunk.toString("utf8").trimEnd()}`);
    });
    this.proc.on("error", (err) => {
      this.output.appendLine(`[cork lsp error] ${err.message}`);
      this._rejectAll(err);
    });
    this.proc.on("exit", (code) => {
      this.output.appendLine(`[cork lsp exited] code=${code}`);
      this._rejectAll(new Error(`LSP exited with code ${code}`));
      this.proc = null;
      this.initialized = false;
    });

    const rootUri = this.cwd ? vscode.Uri.file(this.cwd).toString() : null;
    return this.request("initialize", {
      processId: process.pid,
      rootUri,
      capabilities: {
        textDocument: {
          hover: { contentFormat: ["markdown", "plaintext"] },
          completion: { completionItem: { snippetSupport: false } },
          publishDiagnostics: {},
        },
      },
    }).then((res) => {
      this.notify("initialized", {});
      this.initialized = true;
      return res;
    });
  }

  _rejectAll(err) {
    for (const entry of this.pending.values()) {
      entry.reject(err);
    }
    this.pending.clear();
  }

  _send(payload) {
    if (!this.proc || !this.proc.stdin.writable) {
      return;
    }
    const json = JSON.stringify(payload);
    const bytes = Buffer.from(json, "utf8");
    const header = Buffer.from(`Content-Length: ${bytes.length}\r\n\r\n`, "ascii");
    this.proc.stdin.write(Buffer.concat([header, bytes]));
  }

  request(method, params) {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this._send({ jsonrpc: "2.0", id, method, params });
    });
  }

  notify(method, params) {
    this._send({ jsonrpc: "2.0", method, params });
  }

  _onData(chunk) {
    this.buffer = Buffer.concat([this.buffer, chunk]);
    while (true) {
      const sep = this.buffer.indexOf("\r\n\r\n");
      if (sep < 0) {
        return;
      }
      const headerStr = this.buffer.slice(0, sep).toString("ascii");
      const match = /content-length:\s*(\d+)/i.exec(headerStr);
      if (!match) {
        this.buffer = this.buffer.slice(sep + 4);
        continue;
      }
      const length = parseInt(match[1], 10);
      const total = sep + 4 + length;
      if (this.buffer.length < total) {
        return;
      }
      const bodyStr = this.buffer.slice(sep + 4, total).toString("utf8");
      this.buffer = this.buffer.slice(total);

      let msg;
      try {
        msg = JSON.parse(bodyStr);
      } catch (err) {
        this.output.appendLine(`[cork lsp parse error] ${err.message}`);
        continue;
      }

      if (Object.prototype.hasOwnProperty.call(msg, "id") && msg.id !== null) {
        const pending = this.pending.get(msg.id);
        if (pending) {
          this.pending.delete(msg.id);
          if (msg.error) {
            pending.reject(new Error(msg.error.message || "LSP error"));
          } else {
            pending.resolve(msg.result);
          }
        }
      } else if (msg.method === "textDocument/publishDiagnostics" && msg.params) {
        this._applyDiagnostics(msg.params);
      }
    }
  }

  _applyDiagnostics(params) {
    if (!params.uri) {
      return;
    }
    const uri = vscode.Uri.parse(params.uri);
    const items = (params.diagnostics || []).map((d) => {
      const range = toVscodeRange(d.range);
      const sev =
        d.severity === 2
          ? vscode.DiagnosticSeverity.Warning
          : d.severity === 3
          ? vscode.DiagnosticSeverity.Information
          : vscode.DiagnosticSeverity.Error;
      const diag = new vscode.Diagnostic(range, d.message || "", sev);
      if (d.code !== undefined && d.code !== null) {
        diag.code = String(d.code);
      }
      diag.source = d.source || "obselete";
      return diag;
    });
    this.diagnostics.set(uri, items);
  }

  async stop() {
    if (!this.proc) {
      return;
    }
    try {
      await Promise.race([
        this.request("shutdown", null),
        new Promise((resolve) => setTimeout(resolve, 1000)),
      ]);
      this.notify("exit", null);
    } catch (_) {
      // Ignore shutdown errors on teardown
    }
    if (this.proc) {
      this.proc.kill();
      this.proc = null;
    }
  }
}

function toVscodeRange(r) {
  const start = r && r.start ? r.start : { line: 0, character: 0 };
  const end = r && r.end ? r.end : start;
  return new vscode.Range(
    new vscode.Position(start.line || 0, start.character || 0),
    new vscode.Position(end.line || 0, end.character || 0)
  );
}

function toLspPosition(pos) {
  return { line: pos.line, character: pos.character };
}

function resolveCorkPath() {
  const cfg = vscode.workspace.getConfiguration("obselete");
  return cfg.get("lsp.path", "cork") || "cork";
}

function syncOpenDocuments(lsp) {
  for (const doc of vscode.workspace.textDocuments) {
    if (doc.languageId === "obselete") {
      lsp.notify("textDocument/didOpen", {
        textDocument: {
          uri: doc.uri.toString(),
          languageId: "obselete",
          version: doc.version,
          text: doc.getText(),
        },
      });
    }
  }
}

async function startClient() {
  const cfg = vscode.workspace.getConfiguration("obselete");
  if (!cfg.get("lsp.enabled", true)) {
    return;
  }
  if (client) {
    await client.stop();
    client = null;
  }
  const folders = vscode.workspace.workspaceFolders;
  const cwd = folders && folders.length > 0 ? folders[0].uri.fsPath : path.dirname(".");
  const lsp = new StdioLspClient(resolveCorkPath(), ["lsp"], cwd, diagnosticCollection, outputChannel);
  client = lsp;
  try {
    await lsp.start();
    syncOpenDocuments(lsp);
  } catch (err) {
    outputChannel.appendLine(`[obselete] failed to start cork lsp: ${err.message}`);
  }
}

function activate(context) {
  outputChannel = vscode.window.createOutputChannel("OBSELETE");
  diagnosticCollection = vscode.languages.createDiagnosticCollection("obselete");
  context.subscriptions.push(outputChannel, diagnosticCollection);

  startClient();

  context.subscriptions.push(
    vscode.workspace.onDidOpenTextDocument((doc) => {
      if (client && client.initialized && doc.languageId === "obselete") {
        client.notify("textDocument/didOpen", {
          textDocument: {
            uri: doc.uri.toString(),
            languageId: "obselete",
            version: doc.version,
            text: doc.getText(),
          },
        });
      }
    }),
    vscode.workspace.onDidChangeTextDocument((ev) => {
      const doc = ev.document;
      if (client && client.initialized && doc.languageId === "obselete") {
        client.notify("textDocument/didChange", {
          textDocument: { uri: doc.uri.toString(), version: doc.version },
          contentChanges: [{ text: doc.getText() }],
        });
      }
    }),
    vscode.workspace.onDidSaveTextDocument((doc) => {
      if (client && client.initialized && doc.languageId === "obselete") {
        client.notify("textDocument/didSave", {
          textDocument: { uri: doc.uri.toString() },
          text: doc.getText(),
        });
      }
    }),
    vscode.workspace.onDidCloseTextDocument((doc) => {
      if (client && client.initialized && doc.languageId === "obselete") {
        client.notify("textDocument/didClose", {
          textDocument: { uri: doc.uri.toString() },
        });
      }
      diagnosticCollection.delete(doc.uri);
    })
  );

  const selector = { language: "obselete", scheme: "file" };

  context.subscriptions.push(
    vscode.languages.registerHoverProvider(selector, {
      async provideHover(doc, pos) {
        if (!client || !client.initialized) return null;
        const res = await client.request("textDocument/hover", {
          textDocument: { uri: doc.uri.toString() },
          position: toLspPosition(pos),
        });
        if (!res || !res.contents) return null;
        const md = typeof res.contents === "string" ? res.contents : res.contents.value || "";
        return new vscode.Hover(new vscode.MarkdownString(md));
      },
    }),
    vscode.languages.registerDefinitionProvider(selector, {
      async provideDefinition(doc, pos) {
        if (!client || !client.initialized) return null;
        const res = await client.request("textDocument/definition", {
          textDocument: { uri: doc.uri.toString() },
          position: toLspPosition(pos),
        });
        if (!res || !res.uri) return null;
        return new vscode.Location(vscode.Uri.parse(res.uri), toVscodeRange(res.range));
      },
    }),
    vscode.languages.registerDocumentSymbolProvider(selector, {
      async provideDocumentSymbols(doc) {
        if (!client || !client.initialized) return [];
        const res = await client.request("textDocument/documentSymbol", {
          textDocument: { uri: doc.uri.toString() },
        });
        if (!Array.isArray(res)) return [];
        const mapSym = (s) => {
          const sym = new vscode.DocumentSymbol(
            s.name || "",
            s.detail || "",
            typeof s.kind === "number" ? Math.max(0, s.kind - 1) : vscode.SymbolKind.Function,
            toVscodeRange(s.range),
            toVscodeRange(s.selectionRange || s.range)
          );
          if (Array.isArray(s.children)) {
            sym.children = s.children.map(mapSym);
          }
          return sym;
        };
        return res.map(mapSym);
      },
    }),
    vscode.languages.registerCompletionItemProvider(
      selector,
      {
        async provideCompletionItems(doc, pos) {
          if (!client || !client.initialized) return [];
          const res = await client.request("textDocument/completion", {
            textDocument: { uri: doc.uri.toString() },
            position: toLspPosition(pos),
          });
          if (!Array.isArray(res)) return [];
          return res.map((item) => {
            const ci = new vscode.CompletionItem(item.label, typeof item.kind === "number" ? Math.max(0, item.kind - 1) : vscode.CompletionItemKind.Text);
            if (item.detail) ci.detail = item.detail;
            return ci;
          });
        },
      },
      ".",
      ":",
      "@"
    ),
    vscode.languages.registerDocumentFormattingEditProvider(selector, {
      async provideDocumentFormattingEdits(doc) {
        if (!client || !client.initialized) return [];
        const res = await client.request("textDocument/formatting", {
          textDocument: { uri: doc.uri.toString() },
          options: { tabSize: 4, insertSpaces: true },
        });
        if (!Array.isArray(res)) return [];
        return res.map((e) => new vscode.TextEdit(toVscodeRange(e.range), e.newText));
      },
    }),
    vscode.commands.registerCommand("obselete.lsp.restart", async () => {
      await startClient();
      vscode.window.showInformationMessage("OBSELETE Language Server restarted.");
    }),
    vscode.commands.registerCommand("obselete.fmt.file", async () => {
      await vscode.commands.executeCommand("editor.action.formatDocument");
    })
  );
}

async function deactivate() {
  if (client) {
    await client.stop();
    client = null;
  }
}

module.exports = { activate, deactivate };
