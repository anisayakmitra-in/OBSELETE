#!/usr/bin/env node
"use strict";

const fs = require("fs");
const path = require("path");
const { spawn } = require("child_process");

function fail(message, details) {
  process.stdout.write(JSON.stringify({ ok: false, error: message, details: details || null }) + "\n");
  process.exit(1);
}

function parseCli(argv) {
  const opts = {
    bin: null,
    workdir: process.cwd(),
    scriptPath: null
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--bin") {
      opts.bin = argv[++i];
    } else if (a === "--workdir") {
      opts.workdir = argv[++i];
    } else if (!a.startsWith("--") && !opts.scriptPath) {
      opts.scriptPath = a;
    } else {
      fail("Unknown argument: " + a);
    }
  }
  if (!opts.bin || !opts.scriptPath) {
    fail("Usage: node lsp_client.js --bin <cork.exe> [--workdir <dir>] <script.json>");
  }
  return opts;
}

function toFileUri(absPath) {
  let normalized = path.resolve(absPath).replace(/\\/g, "/");
  if (!normalized.startsWith("/")) {
    normalized = "/" + normalized;
  }
  // Encode spaces and non-ASCII safely while keeping drive letter colon
  const parts = normalized.split("/");
  const encoded = parts
    .map((seg, idx) => {
      if (idx === 1 && /^[A-Za-z]:$/.test(seg)) {
        return seg;
      }
      return encodeURIComponent(seg);
    })
    .join("/");
  return "file://" + encoded;
}

function resolvePlaceholders(value, ctx) {
  if (typeof value === "string") {
    let out = value;
    out = out.replace(/\{WORKDIR_URI\}/g, toFileUri(ctx.workdir));
    out = out.replace(/\{WORKDIR\}/g, path.resolve(ctx.workdir).replace(/\\/g, "/"));
    out = out.replace(/\{FILE_URI:([^}]+)\}/g, (_, rel) => toFileUri(path.join(ctx.workdir, rel)));
    out = out.replace(/\{FILE_TEXT:([^}]+)\}/g, (_, rel) => fs.readFileSync(path.join(ctx.workdir, rel), "utf8"));
    return out;
  }
  if (Array.isArray(value)) {
    return value.map((item) => resolvePlaceholders(item, ctx));
  }
  if (value && typeof value === "object") {
    const copy = {};
    for (const k of Object.keys(value)) {
      copy[k] = resolvePlaceholders(value[k], ctx);
    }
    return copy;
  }
  return value;
}

function getByPath(obj, dotPath) {
  if (!dotPath) return obj;
  const parts = dotPath.split(".");
  let cur = obj;
  for (const p of parts) {
    if (cur === null || cur === undefined) return undefined;
    if (Array.isArray(cur) && /^\d+$/.test(p)) {
      cur = cur[Number(p)];
    } else {
      cur = cur[p];
    }
  }
  return cur;
}

function encodeFrame(msgObj) {
  const json = JSON.stringify(msgObj);
  const byteLen = Buffer.byteLength(json, "utf8");
  return Buffer.concat([
    Buffer.from("Content-Length: " + byteLen + "\r\n\r\n", "ascii"),
    Buffer.from(json, "utf8")
  ]);
}

class LspConnection {
  constructor(proc) {
    this.proc = proc;
    this.buffer = Buffer.alloc(0);
    this.pendingWaiters = [];
    this.responses = new Map();
    this.notifications = [];
    this.closed = false;
    this.exitCode = null;
    this.stderrChunks = [];

    proc.stdout.on("data", (chunk) => {
      this.buffer = Buffer.concat([this.buffer, chunk]);
      this._drainFrames();
    });

    proc.stderr.on("data", (chunk) => {
      this.stderrChunks.push(chunk.toString("utf8"));
    });

    proc.on("close", (code) => {
      this.closed = true;
      this.exitCode = code;
      this._notifyWaiters();
    });
  }

  _drainFrames() {
    while (true) {
      const headerEnd = this.buffer.indexOf("\r\n\r\n");
      if (headerEnd === -1) break;

      const headerStr = this.buffer.subarray(0, headerEnd).toString("ascii");
      const match = /Content-Length:\s*(\d+)/i.exec(headerStr);
      if (!match) {
        throw new Error("Missing Content-Length header in LSP output: " + headerStr);
      }
      const contentLen = parseInt(match[1], 10);
      const bodyStart = headerEnd + 4;
      const bodyEnd = bodyStart + contentLen;
      if (this.buffer.length < bodyEnd) break;

      const bodyStr = this.buffer.subarray(bodyStart, bodyEnd).toString("utf8");
      this.buffer = this.buffer.subarray(bodyEnd);

      const msg = JSON.parse(bodyStr);
      if (Object.prototype.hasOwnProperty.call(msg, "id") && msg.id !== null) {
        this.responses.set(msg.id, msg);
      } else {
        this.notifications.push(msg);
      }
      this._notifyWaiters();
    }
  }

  _notifyWaiters() {
    const remaining = [];
    for (const waiter of this.pendingWaiters) {
      if (!waiter()) {
        remaining.push(waiter);
      }
    }
    this.pendingWaiters = remaining;
  }

  send(msgObj) {
    this.proc.stdin.write(encodeFrame(msgObj));
  }

  sendRaw(rawText) {
    this.proc.stdin.write(rawText);
  }

  waitForResponse(id, timeoutMs) {
    if (this.responses.has(id)) {
      const r = this.responses.get(id);
      this.responses.delete(id);
      return Promise.resolve(r);
    }
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        reject(new Error("Timed out waiting for LSP response id=" + id + "; stderr=" + this.stderrChunks.join("")));
      }, timeoutMs);

      const check = () => {
        if (this.responses.has(id)) {
          clearTimeout(timer);
          const r = this.responses.get(id);
          this.responses.delete(id);
          resolve(r);
          return true;
        }
        if (this.closed) {
          clearTimeout(timer);
          reject(new Error("LSP process exited early (code=" + this.exitCode + ") while waiting for id=" + id + "; stderr=" + this.stderrChunks.join("")));
          return true;
        }
        return false;
      };
      this.pendingWaiters.push(check);
    });
  }

  waitForNotification(predicate, timeoutMs, label) {
    for (let i = 0; i < this.notifications.length; i++) {
      if (predicate(this.notifications[i])) {
        return Promise.resolve(this.notifications.splice(i, 1)[0]);
      }
    }
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        reject(new Error("Timed out waiting for LSP notification (" + label + "); received=" + JSON.stringify(this.notifications)));
      }, timeoutMs);

      const check = () => {
        for (let i = 0; i < this.notifications.length; i++) {
          if (predicate(this.notifications[i])) {
            clearTimeout(timer);
            resolve(this.notifications.splice(i, 1)[0]);
            return true;
          }
        }
        if (this.closed) {
          clearTimeout(timer);
          reject(new Error("LSP process exited early while waiting for notification (" + label + ")"));
          return true;
        }
        return false;
      };
      this.pendingWaiters.push(check);
    });
  }

  waitForExit(timeoutMs) {
    if (this.closed) {
      return Promise.resolve(this.exitCode);
    }
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.proc.kill();
        reject(new Error("Timed out waiting for LSP exit"));
      }, timeoutMs);

      const check = () => {
        if (this.closed) {
          clearTimeout(timer);
          resolve(this.exitCode);
          return true;
        }
        return false;
      };
      this.pendingWaiters.push(check);
    });
  }
}

function assertResponse(step, resp) {
  const a = step.assert || {};
  if (a.expect_error) {
    if (!resp.error) {
      throw new Error("Expected JSON-RPC error for step " + step.method + ", got result: " + JSON.stringify(resp));
    }
    if (Array.isArray(a.error_codes) && !a.error_codes.includes(resp.error.code)) {
      throw new Error("Unexpected JSON-RPC error code " + resp.error.code + ", expected one of " + JSON.stringify(a.error_codes));
    }
    return;
  }

  if (resp.error) {
    throw new Error("Unexpected JSON-RPC error on " + step.method + ": " + JSON.stringify(resp.error));
  }

  const res = resp.result;
  if (Object.prototype.hasOwnProperty.call(a, "result_is_null")) {
    if (a.result_is_null && res !== null) {
      throw new Error("Expected null result for " + step.method + ", got: " + JSON.stringify(res));
    }
    if (!a.result_is_null && res === null) {
      throw new Error("Expected non-null result for " + step.method);
    }
  }
  if (Array.isArray(a.has_paths)) {
    for (const p of a.has_paths) {
      const val = getByPath(res, p);
      if (val === undefined || val === null || val === false) {
        throw new Error("Expected truthy path '" + p + "' in result: " + JSON.stringify(res));
      }
    }
  }
  if (a.path_contains && typeof a.path_contains === "object") {
    for (const p of Object.keys(a.path_contains)) {
      const expected = a.path_contains[p];
      const val = getByPath(res, p);
      const asStr = typeof val === "string" ? val : JSON.stringify(val);
      if (!asStr || !asStr.includes(expected)) {
        throw new Error("Expected path '" + p + "' to contain '" + expected + "', got: " + asStr);
      }
    }
  }
  if (typeof a.min_array_len === "number") {
    if (!Array.isArray(res) || res.length < a.min_array_len) {
      throw new Error("Expected array len >= " + a.min_array_len + ", got: " + JSON.stringify(res));
    }
  }
  if (a.array_path_min_len && typeof a.array_path_min_len === "object") {
    for (const p of Object.keys(a.array_path_min_len)) {
      const minLen = a.array_path_min_len[p];
      const arr = getByPath(res, p);
      if (!Array.isArray(arr) || arr.length < minLen) {
        throw new Error("Expected array at '" + p + "' len >= " + minLen + ", got: " + JSON.stringify(arr));
      }
    }
  }
  if (a.equals_file) {
    const expectedText = fs.readFileSync(a.equals_file_resolved, "utf8");
    const edits = Array.isArray(res) ? res : [];
    if (edits.length === 0) {
      throw new Error("Formatting returned empty TextEdit array");
    }
    const norm = (s) => s.replace(/\r\n/g, "\n");
    const newText = norm(edits[0].newText);
    if (newText !== norm(expectedText)) {
      throw new Error("Formatting output mismatch.\nExpected:\n" + expectedText + "\nGot:\n" + newText);
    }
  }
}

async function main() {
  const opts = parseCli(process.argv.slice(2));
  const rawScript = JSON.parse(fs.readFileSync(opts.scriptPath, "utf8"));
  const ctx = { workdir: opts.workdir };
  const script = resolvePlaceholders(rawScript, ctx);
  const timeoutMs = script.timeout_ms || 5000;

  const proc = spawn(opts.bin, ["lsp"], {
    cwd: opts.workdir,
    stdio: ["pipe", "pipe", "pipe"]
  });
  const conn = new LspConnection(proc);

  const stepResults = [];
  let sawExit = false;

  try {
    for (let i = 0; i < script.steps.length; i++) {
      const step = script.steps[i];
      if (step.action === "request") {
        if (step.assert && step.assert.equals_file) {
          step.assert.equals_file_resolved = path.resolve(opts.workdir, step.assert.equals_file);
        }
        conn.send({
          jsonrpc: "2.0",
          id: step.id,
          method: step.method,
          params: step.params === undefined ? null : step.params
        });
        const resp = await conn.waitForResponse(step.id, step.timeout_ms || timeoutMs);
        assertResponse(step, resp);
        stepResults.push({ step: i, action: "request", method: step.method, ok: true });
      } else if (step.action === "raw") {
        const frame = step.raw_frame || "";
        conn.sendRaw(frame);
        if (Object.prototype.hasOwnProperty.call(step, "wait_id")) {
          const resp = await conn.waitForResponse(step.wait_id, step.timeout_ms || timeoutMs);
          assertResponse(step, resp);
        }
        stepResults.push({ step: i, action: "raw", ok: true });
      } else if (step.action === "notify") {
        conn.send({
          jsonrpc: "2.0",
          method: step.method,
          params: step.params === undefined ? null : step.params
        });
        if (step.method === "exit") {
          sawExit = true;
        }
        stepResults.push({ step: i, action: "notify", method: step.method, ok: true });
      } else if (step.action === "wait_diagnostics") {
        const targetUri = step.uri;
        const notif = await conn.waitForNotification(
          (n) => {
            if (n.method !== "textDocument/publishDiagnostics") return false;
            if (!n.params || n.params.uri !== targetUri) return false;
            const diags = Array.isArray(n.params.diagnostics) ? n.params.diagnostics : [];
            if (typeof step.exact_count === "number" && diags.length !== step.exact_count) {
              return false;
            }
            if (typeof step.min_count === "number" && diags.length < step.min_count) {
              return false;
            }
            return true;
          },
          step.timeout_ms || timeoutMs,
          "publishDiagnostics for " + targetUri
        );

        const diags = notif.params.diagnostics || [];
        if (typeof step.max_count === "number" && diags.length > step.max_count) {
          throw new Error("Expected diagnostics <= " + step.max_count + ", got " + diags.length);
        }
        if (step.code_regex) {
          const re = new RegExp(step.code_regex);
          const matched = diags.some((d) => re.test(String(d.code || "")));
          if (!matched) {
            throw new Error("No diagnostic matched code regex " + step.code_regex + ": " + JSON.stringify(diags));
          }
        }
        if (step.message_contains) {
          const matched = diags.some((d) => String(d.message || "").includes(step.message_contains));
          if (!matched) {
            throw new Error("No diagnostic message contained '" + step.message_contains + "': " + JSON.stringify(diags));
          }
        }
        stepResults.push({ step: i, action: "wait_diagnostics", count: diags.length, ok: true });
      } else if (step.action === "exit") {
        if (!sawExit) {
          conn.send({ jsonrpc: "2.0", method: "exit", params: null });
          sawExit = true;
        }
        const code = await conn.waitForExit(step.timeout_ms || timeoutMs);
        const expectedExit = typeof step.expect_exit === "number" ? step.expect_exit : 0;
        if (code !== expectedExit) {
          throw new Error("Expected LSP exit code " + expectedExit + ", got " + code);
        }
        stepResults.push({ step: i, action: "exit", code, ok: true });
      } else {
        throw new Error("Unknown LSP script action: " + step.action);
      }
    }

    if (!sawExit) {
      conn.send({ jsonrpc: "2.0", method: "exit", params: null });
      await conn.waitForExit(timeoutMs);
    }

    process.stdout.write(JSON.stringify({ ok: true, steps: stepResults }) + "\n");
  } catch (err) {
    try {
      proc.kill();
    } catch (_) {}
    fail(err.message, { stepsCompleted: stepResults });
  }
}

main().catch((err) => fail("Unhandled LSP client error: " + (err && err.stack ? err.stack : String(err))));
