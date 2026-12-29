// Lingua Omnibus playground: runs the compiler front-end (loc-wasm) in the page
// and executes compiled programs in a Web Worker with a minimal WASI shim.
const MODES = { check: 0, ast: 1, lir: 2, run: 3 };
const RUN_TIMEOUT_MS = 30_000;

const state = {
  packs: {},
  examples: {},
  exports: null,
  mode: "ast",
  worker: null,
  pending: new Map(),
  nextId: 0,
  runToken: 0,
};

const $ = (id) => document.getElementById(id);

async function boot() {
  const [response, wasm] = await Promise.all([
    fetch("./packs.json").then((r) => r.json()),
    instantiate("./loc_wasm.wasm"),
  ]);
  state.packs = response.packs;
  state.examples = response.examples;
  state.exports = wasm.instance.exports;

  const select = $("language");
  for (const code of Object.keys(state.packs).sort()) {
    const option = document.createElement("option");
    option.value = code;
    option.textContent = code.toUpperCase();
    select.appendChild(option);
  }
  select.value = "en";
  if (state.examples.en) $("source").value = state.examples.en;

  select.addEventListener("change", () => {
    if (state.examples[select.value]) $("source").value = state.examples[select.value];
    analyze();
  });
  for (const button of document.querySelectorAll("[data-mode]")) {
    button.addEventListener("click", () => {
      state.mode = button.dataset.mode;
      for (const other of document.querySelectorAll("[data-mode]")) {
        other.classList.toggle("active", other === button);
      }
      analyze();
    });
  }
  $("source").addEventListener("input", debounce(analyze, 250));
  $("source").addEventListener("keydown", (event) => {
    if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) analyze();
  });
  document.querySelector('[data-mode="ast"]').classList.add("active");
  analyze();
}

async function instantiate(url) {
  try {
    return await WebAssembly.instantiateStreaming(fetch(url), {});
  } catch {
    const bytes = await (await fetch(url)).arrayBuffer();
    return WebAssembly.instantiate(bytes, {});
  }
}

function encode(text) {
  const bytes = new TextEncoder().encode(text);
  if (bytes.length === 0) return { ptr: 0, len: 0 };
  const ptr = state.exports.lo_alloc(bytes.length);
  new Uint8Array(state.exports.memory.buffer, ptr, bytes.length).set(bytes);
  return { ptr, len: bytes.length };
}

function decode(ptr) {
  const view = new DataView(state.exports.memory.buffer);
  const length = view.getUint32(ptr, true);
  const text = new TextDecoder().decode(
    new Uint8Array(state.exports.memory.buffer, ptr + 4, length),
  );
  state.exports.lo_free(ptr, 4 + length);
  return JSON.parse(text);
}

function analyze() {
  const token = ++state.runToken;
  const source = encode($("source").value);
  const pack = state.packs[$("language").value];
  const keywords = encode(pack.keywords);
  const grammar = pack.grammar ? encode(pack.grammar) : { ptr: 0, len: 0 };
  const messages = pack.errors ? encode(pack.errors) : { ptr: 0, len: 0 };
  let result;
  try {
    const ptr = state.exports.lo_analyze(
      MODES[state.mode],
      source.ptr,
      source.len,
      keywords.ptr,
      keywords.len,
      grammar.ptr,
      grammar.len,
      messages.ptr,
      messages.len,
    );
    result = decode(ptr);
  } finally {
    if (source.len) state.exports.lo_free(source.ptr, source.len);
    if (keywords.len) state.exports.lo_free(keywords.ptr, keywords.len);
    if (grammar.len) state.exports.lo_free(grammar.ptr, grammar.len);
    if (messages.len) state.exports.lo_free(messages.ptr, messages.len);
  }

  const output = $("output");
  if (!result.ok) {
    setStatus(`${result.error.code} · ${result.error.message}`, "error");
    output.textContent = result.error.message;
    return;
  }

  if (state.mode === "run") {
    output.textContent = "";
    setStatus("running…", "");
    execute(result.wasm)
      .then(({ exitCode }) => {
        if (token === state.runToken) {
          setStatus(`exit ${exitCode}`, exitCode === 0 ? "ok" : "error");
        }
      })
      .catch((error) => {
        if (token === state.runToken) setStatus(error.message, "error");
      });
    return;
  }

  setStatus("ok", "ok");
  try {
    output.textContent =
      state.mode === "ast"
        ? JSON.stringify(JSON.parse(result.output), null, 2)
        : result.output;
  } catch {
    output.textContent = result.output;
  }
}

function ensureWorker() {
  if (state.worker) return state.worker;
  const worker = new Worker(new URL("./worker.js", import.meta.url), { type: "module" });
  worker.onmessage = (event) => {
    const { id, kind } = event.data;
    const pending = state.pending.get(id);
    if (!pending) return;
    if (kind === "output") {
      pending.onOutput(event.data.stream, event.data.text);
      return;
    }
    clearTimeout(pending.timer);
    state.pending.delete(id);
    if (kind === "done") pending.resolve(event.data);
    else pending.reject(new Error(event.data.message ?? "worker failed"));
  };
  worker.onerror = (event) => {
    terminateWorker(new Error(event.message || "worker crashed"));
  };
  state.worker = worker;
  return worker;
}

/// Stop the worker and reject everything that was waiting on it.
function terminateWorker(error) {
  const worker = state.worker;
  state.worker = null;
  for (const pending of state.pending.values()) {
    clearTimeout(pending.timer);
    pending.reject(error);
  }
  state.pending.clear();
  worker?.terminate();
}

function execute(wasmBase64) {
  const bytes = base64ToBytes(wasmBase64);
  return new Promise((resolve, reject) => {
    const worker = ensureWorker();
    const id = ++state.nextId;
    const timer = setTimeout(() => {
      terminateWorker(new Error(`program timed out after ${RUN_TIMEOUT_MS / 1000}s`));
    }, RUN_TIMEOUT_MS);
    state.pending.set(id, {
      resolve,
      reject,
      timer,
      onOutput: (stream, text) => {
        const output = $("output");
        output.textContent += stream === "stderr" ? text : text;
        output.scrollTop = output.scrollHeight;
      },
    });
    worker.postMessage({ id, wasm: bytes }, [bytes.buffer]);
  });
}

function base64ToBytes(text) {
  const binary = atob(text);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  return bytes;
}

function setStatus(text, kind = "") {
  const status = $("status");
  status.textContent = text;
  status.className = `status ${kind}`;
}

function debounce(fn, ms) {
  let timer;
  return (...args) => {
    clearTimeout(timer);
    timer = setTimeout(() => fn(...args), ms);
  };
}

boot().catch((error) => {
  setStatus(`playground failed to start: ${error.message}`, "error");
});
