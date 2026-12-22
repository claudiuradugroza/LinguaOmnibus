// Compare the WASM front-end with the native loc CLI on every example and
// negative test. Run after building the wasm module:
//
//   cargo build --release -p loc-wasm --target wasm32-unknown-unknown
//   node playground/build-packs.mjs
//   node playground/test-parity.mjs
import { readFileSync, readdirSync, statSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = dirname(here);
const wasmPath = join(here, "loc_wasm.wasm");
const packs = JSON.parse(readFileSync(join(here, "packs.json"), "utf8")).packs;
const loc =
  process.env.LOC_BIN ??
  join(root, "impl", "target", "release", process.platform === "win32" ? "loc.exe" : "loc");

const { instance } = await WebAssembly.instantiate(readFileSync(wasmPath), {});
const exports = instance.exports;

function encode(text) {
  const bytes = new TextEncoder().encode(text);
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

function analyze(mode, source, pack) {
  const src = encode(source);
  const keywords = encode(pack.keywords);
  const grammar = pack.grammar ? encode(pack.grammar) : { ptr: 0, len: 0 };
  try {
    const ptr = exports.lo_analyze(
      mode,
      src.ptr,
      src.len,
      keywords.ptr,
      keywords.len,
      grammar.ptr,
      grammar.len,
    );
    return decode(ptr);
  } finally {
    exports.lo_free(src.ptr, src.len);
    exports.lo_free(keywords.ptr, keywords.len);
    if (grammar.len) exports.lo_free(grammar.ptr, grammar.len);
  }
}

function collect(dir, out = []) {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) collect(path, out);
    else if (name.endsWith(".lo")) out.push(path);
  }
  return out;
}

function packCode(source) {
  for (const line of source.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (trimmed.startsWith("#lingua:")) return trimmed.slice("#lingua:".length).trim().toLowerCase();
    if (trimmed && !trimmed.startsWith("//") && !trimmed.startsWith("#")) return null;
  }
  return null;
}

function normalizeAst(text) {
  const doc = JSON.parse(text);
  const names = {};
  const alpha = (name) => (names[name] ??= `v${Object.keys(names).length}`);
  const walk = (node) => {
    if (Array.isArray(node)) return node.forEach(walk);
    if (!node || typeof node !== "object") return;
    if (node.lit_kind === "string") node.value = "<str>";
    if (node.lingua_meta && typeof node.lingua_meta === "object") node.lingua_meta.pack = "<pack>";
    for (const key of ["name", "path", "target"]) {
      if (typeof node[key] === "string") node[key] = alpha(node[key]);
    }
    Object.values(node).forEach(walk);
  };
  walk(doc);
  return JSON.stringify(doc);
}

function normalizeLir(text) {
  return text.replace(/const\.str "(?:\\.|[^"\\])*"/g, 'const.str "<str>"').trim();
}

function native(args, file) {
  return spawnSync(loc, [...args, file], { cwd: root, encoding: "utf8" });
}

let failures = 0;
let compared = 0;

for (const file of collect(join(root, "examples"))) {
  const source = readFileSync(file, "utf8");
  const pack = packs[packCode(source) ?? "en"];
  if (!pack) continue;
  compared++;
  const name = relative(root, file);

  const check = analyze(0, source, pack);
  const nativeCheck = native(["check"], file);
  if (check.ok !== (nativeCheck.status === 0)) {
    failures++;
    console.log(`CHECK ${name}: wasm=${check.ok} native=${nativeCheck.status === 0}`);
  }

  const ast = analyze(1, source, pack);
  const nativeAst = native(["dump-ast", "--canonical"], file);
  if (!ast.ok || nativeAst.status !== 0) {
    failures++;
    console.log(`AST ${name}: wasm=${ast.ok} native=${nativeAst.status}`);
  } else if (normalizeAst(ast.output) !== normalizeAst(nativeAst.stdout)) {
    failures++;
    console.log(`AST ${name}: differs`);
  }

  const lir = analyze(2, source, pack);
  const nativeLir = native(["emit-lir"], file);
  if (!lir.ok || nativeLir.status !== 0) {
    failures++;
    console.log(`LIR ${name}: wasm=${lir.ok} native=${nativeLir.status}`);
  } else if (normalizeLir(lir.output) !== normalizeLir(nativeLir.stdout)) {
    failures++;
    console.log(`LIR ${name}: differs`);
  }
}

let negatives = 0;
for (const file of collect(join(root, "tests", "negative"))) {
  const source = readFileSync(file, "utf8");
  const pack = packs[packCode(source) ?? "en"];
  if (!pack) continue;
  negatives++;
  const check = analyze(0, source, pack);
  const nativeCheck = native(["check"], file);
  if (check.ok !== (nativeCheck.status === 0)) {
    failures++;
    console.log(`NEGATIVE ${relative(root, file)}: wasm=${check.ok} native=${nativeCheck.status === 0}`);
  }
}

console.log(
  `${compared} examples + ${negatives} negative tests compared with native loc, ${failures} failure(s)`,
);
process.exit(failures === 0 ? 0 : 1);
