// Compile example programs with the WASM front-end and execute them with the
// WASI shim. Mirrors the RUN_CASES in ci/verify-wasm.py.
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { runWasm } from "./wasi-shim.js";

const here = dirname(fileURLToPath(import.meta.url));
const root = dirname(here);
const packs = JSON.parse(readFileSync(join(here, "packs.json"), "utf8")).packs;
const module = await WebAssembly.compile(readFileSync(join(here, "loc_wasm.wasm")));
const instance = await WebAssembly.instantiate(module, {});
const exports = instance.exports;

const MODE_RUN = 3;

function encode(text) {
  const bytes = new TextEncoder().encode(text);
  if (bytes.length === 0) return { ptr: 0, len: 0 };
  const ptr = exports.lo_alloc(bytes.length);
  new Uint8Array(exports.memory.buffer, ptr, bytes.length).set(bytes);
  return { ptr, len: bytes.length };
}

function decode(ptr) {
  const view = new DataView(exports.memory.buffer);
  const length = view.getUint32(ptr, true);
  const text = new TextDecoder().decode(new Uint8Array(exports.memory.buffer, ptr + 4, length));
  exports.lo_free(ptr, 4 + length);
  return JSON.parse(text);
}

function compileRun(source, pack) {
  const src = encode(source);
  const keywords = encode(pack.keywords);
  const grammar = pack.grammar ? encode(pack.grammar) : { ptr: 0, len: 0 };
  const messages = pack.errors ? encode(pack.errors) : { ptr: 0, len: 0 };
  try {
    const ptr = exports.lo_analyze(
      MODE_RUN,
      src.ptr,
      src.len,
      keywords.ptr,
      keywords.len,
      grammar.ptr,
      grammar.len,
      messages.ptr,
      messages.len,
    );
    return decode(ptr);
  } finally {
    if (src.len) exports.lo_free(src.ptr, src.len);
    if (keywords.len) exports.lo_free(keywords.ptr, keywords.len);
    if (grammar.len) exports.lo_free(grammar.ptr, grammar.len);
    if (messages.len) exports.lo_free(messages.ptr, messages.len);
  }
}

function packCode(source) {
  for (const line of source.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (trimmed.startsWith("#lingua:")) return trimmed.slice("#lingua:".length).trim().toLowerCase();
    if (trimmed && !trimmed.startsWith("//") && !trimmed.startsWith("#")) return null;
  }
  return null;
}

function base64ToBytes(text) {
  return Uint8Array.from(atob(text), (char) => char.charCodeAt(0));
}

const CASES = [
  ["hello-world", "hello-en.lo", "Hello, world!"],
  ["fibonacci", "fibonacci-en.lo", "55"],
  ["fibonacci", "fibonacci-ro.lo", "55"],
  ["fibonacci", "fibonacci-ja.lo", "55"],
  ["fibonacci", "fibonacci-de.lo", "55"],
  ["fibonacci", "fibonacci-es.lo", "55"],
  ["fibonacci", "fibonacci-ru.lo", "55"],
  ["while-loop", "while-en.lo", "55"],
  ["functions", "functions-en.lo", "8"],
  ["if-else", "if-else-en.lo", "B"],
  ["match", "match-en.lo", "two"],
  ["option-result", "option-try-en.lo", "7"],
  ["option-result", "result-try-en.lo", "5"],
  ["arrays", "arrays-en.lo", "1"],
  ["strings", "strings-utf8-en.lo", "5\n6"],
];

let failures = 0;
for (const [group, name, expected] of CASES) {
  const source = readFileSync(join(root, "examples", group, name), "utf8");
  const pack = packs[packCode(source) ?? "en"];
  const compiled = compileRun(source, pack);
  if (!compiled.ok) {
    failures++;
    console.log(`FAIL ${name}: compile: ${compiled.error.code} ${compiled.error.message}`);
    continue;
  }
  const result = await runWasm(base64ToBytes(compiled.wasm));
  if (result.exitCode !== 0) {
    failures++;
    console.log(`FAIL ${name}: exit ${result.exitCode} (${result.stderr.trim()})`);
  } else if (result.stdout.trim() !== expected) {
    failures++;
    console.log(`FAIL ${name}: expected ${JSON.stringify(expected)}, got ${JSON.stringify(result.stdout.trim())}`);
  } else {
    console.log(`OK ${name}: ${JSON.stringify(result.stdout.trim())}`);
  }
}

console.log(`${CASES.length} programs executed, ${failures} failure(s)`);
process.exit(failures === 0 ? 0 : 1);
