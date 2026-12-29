// Runs compiled Lingua Omnibus programs off the main thread.
import { runWasm } from "./wasi-shim.js";

self.onmessage = async (event) => {
  const { id, wasm } = event.data;
  try {
    const result = await runWasm(wasm, {
      onOutput: (stream, text) => self.postMessage({ id, kind: "output", stream, text }),
    });
    self.postMessage({ id, kind: "done", ...result });
  } catch (error) {
    self.postMessage({
      id,
      kind: "error",
      message: error instanceof Error ? error.message : String(error),
    });
  }
};
