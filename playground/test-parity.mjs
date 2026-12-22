// Thorough parity + ABI check for the WASM playground front-end.
//
//   cargo build --release --manifest-path impl/Cargo.toml -p loc-wasm --target wasm32-unknown-unknown
//   node playground/build-packs.mjs
//   node playground/test-parity.mjs
//
// Compares the WASM module with the native loc CLI on every .lo file in the
// repository (check, canonical AST, LIR and error codes), exercises all 30
// language packs, and checks the memory ABI.
import { mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { tmpdir } from "node:os";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = dirname(here);
const wasmPath = join(here, "loc_wasm.wasm");
const packs = JSON.parse(readFileSync(join(here, "packs.json"), "utf8")).packs;
const loc =
  process.env.LOC_BIN ??
  join(root, "impl", "target", "release", process.platform === "win32" ? "loc.exe" : "loc");

const module = await WebAssembly.compile(readFileSync(wasmPath));
const imports = WebAssembly.Module.imports(module);
if (imports.length !== 0) {
  console.error(`FAIL: wasm module has imports: ${JSON.stringify(imports)}`);
  process.exit(1);
}
const instance = await WebAssembly.instantiate(module, {});
const exports = instance.exports;

const MODE = { check: 0, ast: 1, lir: 2 };
let failures = 0;
let comparisons = 0;

function fail(message) {
  failures++;
  if (failures <= 25) console.log(`FAIL: ${message}`);
}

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

function analyzeRaw(mode, source, keywords, grammar, messages) {
  const src = encode(source);
  const kw = encode(keywords);
  const gr = grammar ? encode(grammar) : { ptr: 0, len: 0 };
  const msg = messages ? encode(messages) : { ptr: 0, len: 0 };
  try {
    const ptr = exports.lo_analyze(
      mode,
      src.ptr,
      src.len,
      kw.ptr,
      kw.len,
      gr.ptr,
      gr.len,
      msg.ptr,
      msg.len,
    );
    return decode(ptr);
  } finally {
    if (src.len) exports.lo_free(src.ptr, src.len);
    if (kw.len) exports.lo_free(kw.ptr, kw.len);
    if (gr.len) exports.lo_free(gr.ptr, gr.len);
    if (msg.len) exports.lo_free(msg.ptr, msg.len);
  }
}

function analyze(mode, source, pack) {
  return analyzeRaw(MODE[mode], source, pack.keywords, pack.grammar, pack.errors);
}

function native(args, file) {
  return spawnSync(loc, [...args, file], { cwd: root, encoding: "utf8" });
}

function collect(dir, out = []) {
  if (!statSync(dir).isDirectory()) return out;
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

function errorCodes(text) {
  return new Set([...(text ?? "").matchAll(/\b([A-Z]\d{4})\b/g)].map((match) => match[1]));
}

function codeMismatch(wasmCode, nativeText) {
  const nativeCodes = errorCodes(nativeText);
  return wasmCode && nativeCodes.size > 0 && !nativeCodes.has(wasmCode)
    ? `wasm=${wasmCode} native=${[...nativeCodes].join("/")}`
    : null;
}

function checkFile(file) {
  const source = readFileSync(file, "utf8");
  const pack = packs[packCode(source) ?? "en"];
  if (!pack) return;
  comparisons++;
  const name = relative(root, file);

  const check = analyze("check", source, pack);
  const nativeCheck = native(["check"], file);
  const nativeOk = nativeCheck.status === 0;
  if (check.ok !== nativeOk) {
    fail(`CHECK ${name}: wasm=${check.ok} native=${nativeOk}`);
  } else if (!check.ok) {
    const mismatch = codeMismatch(check.error?.code ?? null, nativeCheck.stderr);
    if (mismatch) fail(`CHECK ${name}: ${mismatch}`);
  }

  const ast = analyze("ast", source, pack);
  const nativeAst = native(["dump-ast", "--canonical"], file);
  if (ast.ok !== (nativeAst.status === 0)) {
    fail(`AST ${name}: wasm=${ast.ok} native=${nativeAst.status === 0}`);
  } else if (ast.ok) {
    if (normalizeAst(ast.output) !== normalizeAst(nativeAst.stdout)) {
      fail(`AST ${name}: differs`);
    }
  } else {
    const mismatch = codeMismatch(ast.error?.code ?? null, nativeAst.stderr);
    if (mismatch) fail(`AST ${name}: ${mismatch}`);
  }

  const lir = analyze("lir", source, pack);
  const nativeLir = native(["emit-lir"], file);
  if (lir.ok !== (nativeLir.status === 0)) {
    fail(`LIR ${name}: wasm=${lir.ok} native=${nativeLir.status === 0}`);
  } else if (lir.ok && normalizeLir(lir.output) !== normalizeLir(nativeLir.stdout)) {
    fail(`LIR ${name}: differs`);
  }
}

// 1. Every .lo file in the repository.
const dirs = [
  "examples",
  join("tests", "conformance"),
  join("tests", "negative"),
  "langpacks",
  "stdlib",
  "packages",
].map((dir) => join(root, dir));
const files = dirs.flatMap((dir) => collect(dir));
for (const file of files) checkFile(file);

// 2. All 30 language packs with a program synthesized from their own keywords.
const work = mkdtempSync(join(tmpdir(), "lo-playground-"));
try {
  for (const [code, pack] of Object.entries(packs).sort()) {
    const keyword = (slot, fallback) => pack.keywords[slot]?.[0] ?? fallback;
    const source =
      `#lingua: ${code.toUpperCase()}\n` +
      `${keyword("KW_FUNCTION", "function")} main() ${keyword("KW_RETURNS", "returns")} ${keyword("KW_UNIT", "Unit")}:\n` +
      `    print("hi")\n` +
      `    ${keyword("KW_RETURN", "return")} ()\n`;
    const file = join(work, `hello-${code}.lo`);
    writeFileSync(file, source, "utf8");
    const wasmCheck = analyze("check", source, pack);
    const nativeCheck = native(["check"], file);
    comparisons++;
    if (wasmCheck.ok !== (nativeCheck.status === 0)) {
      fail(
        `PACK ${code}: wasm=${wasmCheck.ok} native=${nativeCheck.status === 0}` +
          (wasmCheck.error ? ` (${wasmCheck.error.code}: ${wasmCheck.error.message})` : "") +
          ` ${(nativeCheck.stderr || "").trim().split("\n")[0]}`,
      );
    }
  }
} finally {
  rmSync(work, { recursive: true, force: true });
}

// 3. ABI robustness: invalid pack, unknown mode, determinism and no leak.
const badPack = analyzeRaw(MODE.check, "x", "{not json", null);
if (badPack.ok !== false || badPack.error?.code !== "L0600") {
  fail(`ABI invalid pack: ${JSON.stringify(badPack)}`);
}
const badMode = analyzeRaw(99, "x", packs.en.keywords, packs.en.grammar);
if (badMode.ok !== false || badMode.error?.code !== "E0000") {
  fail(`ABI unknown mode: ${JSON.stringify(badMode)}`);
}
const first = analyze("ast", "#lingua: EN\nfunction main() returns Unit:\n    return ()\n", packs.en);
const second = analyze("ast", "#lingua: EN\nfunction main() returns Unit:\n    return ()\n", packs.en);
if (first.output !== second.output) {
  fail("ABI determinism: two identical runs differ");
}
const roMessages = packs.ro.errors ? JSON.parse(packs.ro.errors).messages : {};
const localized = analyze(
  "check",
  "#lingua: RO\nfuncție main() returnează int32:\n    returnează \"text\"\n",
  packs.ro,
);
if (localized.ok !== false) {
  fail("ABI localization: the bad Romanian program was accepted");
} else {
  const prefix = roMessages[localized.error?.code]?.split("{")[0].trim();
  if (prefix && !localized.error.message.includes(prefix)) {
    fail(`ABI localization: ${localized.error.code} is not Romanian: ${localized.error.message}`);
  }
}
for (let i = 0; i < 50; i++) analyze("lir", "#lingua: EN\nfunction main() returns Unit:\n    return ()\n", packs.en);
const settled = exports.memory.buffer.byteLength;
for (let i = 0; i < 50; i++) analyze("lir", "#lingua: EN\nfunction main() returns Unit:\n    return ()\n", packs.en);
if (exports.memory.buffer.byteLength !== settled) {
  fail(`ABI leak: memory grew from ${settled} to ${exports.memory.buffer.byteLength}`);
}

console.log(
  `${files.length} .lo files + ${Object.keys(packs).length} packs checked (${comparisons} comparisons), ${failures} failure(s)`,
);
process.exit(failures === 0 ? 0 : 1);
