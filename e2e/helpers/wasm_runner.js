#!/usr/bin/env node
"use strict";

const fs = require("fs");

function fail(message, extra) {
  const payload = Object.assign({ ok: false, error: message }, extra || {});
  process.stdout.write(JSON.stringify(payload) + "\n");
  process.exit(1);
}

function parseArgs(argv) {
  const opts = {
    wasmPath: null,
    abi: "default",
    fn: "main",
    input: "",
    inputFile: null,
    validateOnly: false,
    readMemUtf8: null,
    readMemCstr: null,
    args: []
  };

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (!opts.wasmPath && !arg.startsWith("--")) {
      opts.wasmPath = arg;
      continue;
    }
    if (arg === "--abi") {
      if (i + 1 >= argv.length) fail("Missing value for --abi");
      opts.abi = argv[++i];
    } else if (arg === "--fn") {
      if (i + 1 >= argv.length) fail("Missing value for --fn");
      opts.fn = argv[++i];
    } else if (arg === "--input") {
      if (i + 1 >= argv.length) fail("Missing value for --input");
      opts.input = argv[++i];
    } else if (arg === "--input-file") {
      if (i + 1 >= argv.length) fail("Missing value for --input-file");
      opts.inputFile = argv[++i];
    } else if (arg === "--validate-only") {
      opts.validateOnly = true;
    } else if (arg === "--read-mem-cstr") {
      if (i + 1 >= argv.length) fail("Missing offset for --read-mem-cstr");
      opts.readMemCstr = Number(argv[++i]);
    } else if (arg === "--read-mem-utf8") {
      if (i + 2 >= argv.length) fail("Missing offset/length for --read-mem-utf8");
      opts.readMemUtf8 = { offset: Number(argv[++i]), length: Number(argv[++i]) };
    } else if (arg === "--arg") {
      if (i + 1 >= argv.length) fail("Missing value for --arg");
      opts.args.push(Number(argv[++i]));
    } else {
      fail("Unknown argument: " + arg);
    }
  }

  if (!opts.wasmPath) {
    fail("Usage: node wasm_runner.js <path.non> [--abi default|pandora] [--fn name] [--input str]");
  }
  if (opts.abi !== "default" && opts.abi !== "pandora") {
    fail("Unsupported --abi value: " + opts.abi);
  }
  return opts;
}

function normalizeWasmValue(val) {
  if (typeof val === "bigint") {
    if (val >= BigInt(Number.MIN_SAFE_INTEGER) && val <= BigInt(Number.MAX_SAFE_INTEGER)) {
      return Number(val);
    }
    return val.toString();
  }
  return val;
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  let bytes;
  try {
    bytes = fs.readFileSync(opts.wasmPath);
  } catch (err) {
    fail("Failed to read Wasm file: " + err.message);
  }

  if (
    bytes.length < 8 ||
    bytes[0] !== 0x00 ||
    bytes[1] !== 0x61 ||
    bytes[2] !== 0x73 ||
    bytes[3] !== 0x6d
  ) {
    fail("Invalid Wasm magic header (expected \\0asm)");
  }

  if (!WebAssembly.validate(bytes)) {
    fail("WebAssembly.validate() rejected binary");
  }

  if (opts.validateOnly) {
    process.stdout.write(JSON.stringify({ ok: true, valid: true, byteLength: bytes.length }) + "\n");
    return;
  }

  let mod;
  try {
    mod = await WebAssembly.compile(bytes);
  } catch (err) {
    fail("WebAssembly.compile failed: " + err.message);
  }

  const imports = WebAssembly.Module.imports(mod);
  const exportsList = WebAssembly.Module.exports(mod).map((e) => e.name);

  if (opts.abi === "pandora") {
    if (imports.length !== 0) {
      fail("Pandora ABI requires 0 imports, found " + imports.length, { imports });
    }

    let instance;
    try {
      instance = await WebAssembly.instantiate(mod, {});
    } catch (err) {
      fail("WebAssembly.instantiate failed: " + err.message);
    }

    const exp = instance.exports;
    if (!(exp.memory instanceof WebAssembly.Memory)) {
      fail("Pandora ABI missing exported 'memory'", { exports: exportsList });
    }
    if (typeof exp.pandora_alloc !== "function") {
      fail("Pandora ABI missing exported 'pandora_alloc'", { exports: exportsList });
    }
    if (typeof exp.pandora_run !== "function") {
      fail("Pandora ABI missing exported 'pandora_run'", { exports: exportsList });
    }

    let inputStr = opts.input;
    if (opts.inputFile) {
      inputStr = fs.readFileSync(opts.inputFile, "utf8");
    }

    const inputBuf = Buffer.from(inputStr, "utf8");
    const inLen = inputBuf.length;
    const inPtr = Number(exp.pandora_alloc(inLen));
    if (!Number.isInteger(inPtr) || inPtr < 0) {
      fail("pandora_alloc returned invalid pointer: " + inPtr);
    }

    const memViewBefore = new Uint8Array(exp.memory.buffer);
    if (inPtr + inLen > memViewBefore.length) {
      fail("pandora_alloc pointer out of memory bounds", { inPtr, inLen, memSize: memViewBefore.length });
    }
    if (inLen > 0) {
      memViewBefore.set(inputBuf, inPtr);
    }

    let packed;
    try {
      packed = exp.pandora_run(inPtr, inLen);
    } catch (err) {
      fail("pandora_run trapped: " + err.message);
    }

    if (typeof packed !== "bigint") {
      fail("pandora_run must return i64 (BigInt), got " + typeof packed);
    }

    const unsignedPacked = BigInt.asUintN(64, packed);
    const outPtr = Number((unsignedPacked >> 32n) & 0xffffffffn);
    const outLen = Number(unsignedPacked & 0xffffffffn);

    const memViewAfter = new Uint8Array(exp.memory.buffer);
    if (outPtr < 0 || outLen < 0 || outPtr + outLen > memViewAfter.length) {
      fail("pandora_run returned out-of-bounds slice", {
        outPtr,
        outLen,
        memSize: memViewAfter.length
      });
    }

    const outputSlice = Buffer.from(memViewAfter.subarray(outPtr, outPtr + outLen));
    const outputText = outputSlice.toString("utf8");

    process.stdout.write(
      JSON.stringify({
        ok: true,
        abi: "pandora",
        imports: imports.length,
        exports: exportsList,
        outPtr,
        outLen,
        output: outputText
      }) + "\n"
    );
    return;
  }

  // Default ABI
  let instance;
  try {
    instance = await WebAssembly.instantiate(mod, {});
  } catch (err) {
    fail("WebAssembly.instantiate failed (default ABI): " + err.message, { imports });
  }

  const exp = instance.exports;
  const targetFn = exp[opts.fn];
  if (typeof targetFn !== "function") {
    fail("Exported function '" + opts.fn + "' not found", { exports: exportsList });
  }

  let rawResult;
  try {
    rawResult = targetFn(...opts.args);
  } catch (err) {
    fail("Wasm execution trapped in '" + opts.fn + "': " + err.message);
  }

  const payload = {
    ok: true,
    abi: "default",
    fn: opts.fn,
    imports: imports.length,
    exports: exportsList,
    value: normalizeWasmValue(rawResult)
  };

  if (exp.memory instanceof WebAssembly.Memory) {
    const memBytes = new Uint8Array(exp.memory.buffer);
    if (opts.readMemUtf8) {
      const { offset, length } = opts.readMemUtf8;
      if (offset >= 0 && length >= 0 && offset + length <= memBytes.length) {
        payload.memory_slice = Buffer.from(memBytes.subarray(offset, offset + length)).toString("utf8");
      }
    } else if (opts.readMemCstr !== null) {
      const start = opts.readMemCstr;
      let end = start;
      while (end < memBytes.length && memBytes[end] !== 0) {
        end++;
      }
      payload.memory_slice = Buffer.from(memBytes.subarray(start, end)).toString("utf8");
    } else {
      // Extract printable ASCII/UTF-8 text summary from linear memory for opaque-box data segment checks
      const printable = Buffer.from(memBytes)
        .toString("latin1")
        .replace(/[^\x20-\x7e]+/g, "\n")
        .trim();
      payload.memory_strings = printable ? printable.split("\n").filter(Boolean) : [];
    }
  }

  process.stdout.write(JSON.stringify(payload) + "\n");
}

main().catch((err) => fail("Unhandled error: " + (err && err.stack ? err.stack : String(err))));
