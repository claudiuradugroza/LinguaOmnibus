// Lingua Omnibus playground: runs the compiler front-end (loc-wasm) in the page.
const MODES = { check: 0, ast: 1, lir: 2 };

const state = {
  packs: {},
  examples: {},
  exports: null,
  mode: "ast",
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
  const source = encode($("source").value);
  const pack = state.packs[$("language").value];
  const keywords = encode(pack.keywords);
  const grammar = pack.grammar ? encode(pack.grammar) : { ptr: 0, len: 0 };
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
    );
    result = decode(ptr);
  } finally {
    state.exports.lo_free(source.ptr, source.len);
    state.exports.lo_free(keywords.ptr, keywords.len);
    if (grammar.len) state.exports.lo_free(grammar.ptr, grammar.len);
  }

  const output = $("output");
  const status = $("status");
  if (result.ok) {
    status.textContent = "ok";
    status.className = "status ok";
    try {
      output.textContent =
        state.mode === "ast"
          ? JSON.stringify(JSON.parse(result.output), null, 2)
          : result.output;
    } catch {
      output.textContent = result.output;
    }
  } else {
    status.textContent = `${result.error.code} · ${result.error.message}`;
    status.className = "status error";
    output.textContent = result.error.message;
  }
}

function debounce(fn, ms) {
  let timer;
  return (...args) => {
    clearTimeout(timer);
    timer = setTimeout(() => fn(...args), ms);
  };
}

boot().catch((error) => {
  $("status").textContent = `playground failed to start: ${error.message}`;
  $("status").className = "status error";
});
