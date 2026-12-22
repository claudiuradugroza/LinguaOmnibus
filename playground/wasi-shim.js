// Minimal WASI preview1 shim for modules produced by the Lingua Omnibus
// WebAssembly backend. The backend currently imports only `fd_write`, but a
// few common calls are provided so small programs keep working.

export class WasmExit extends Error {
  constructor(code) {
    super(`wasm exited with code ${code}`);
    this.code = code;
  }
}

/**
 * Run a wasm32-wasi program.
 * @param {Uint8Array|ArrayBuffer} bytes
 * @param {{ onOutput?: (stream: "stdout"|"stderr", text: string) => void }} options
 * @returns {Promise<{ exitCode: number, stdout: string, stderr: string }>}
 */
export async function runWasm(bytes, { onOutput = () => {} } = {}) {
  const stdout = [];
  const stderr = [];
  const decoder = new TextDecoder();
  let memory = null;
  let exitCode = 0;

  const write = (fd, text) => {
    const stream = fd === 2 ? "stderr" : "stdout";
    (stream === "stderr" ? stderr : stdout).push(text);
    onOutput(stream, text);
  };

  const imports = {
    wasi_snapshot_preview1: {
      fd_write: (fd, iovsPtr, iovsLen, nwrittenPtr) => {
        const view = new DataView(memory.buffer);
        let written = 0;
        for (let i = 0; i < iovsLen; i++) {
          const ptr = view.getUint32(iovsPtr + i * 8, true);
          const len = view.getUint32(iovsPtr + i * 8 + 4, true);
          if (fd === 1 || fd === 2) {
            write(fd, decoder.decode(new Uint8Array(memory.buffer, ptr, len)));
          }
          written += len;
        }
        view.setUint32(nwrittenPtr, written, true);
        return 0;
      },
      proc_exit: (code) => {
        exitCode = code;
        throw new WasmExit(code);
      },
      args_sizes_get: (argcPtr, sizePtr) => {
        const view = new DataView(memory.buffer);
        view.setUint32(argcPtr, 0, true);
        view.setUint32(sizePtr, 0, true);
        return 0;
      },
      args_get: () => 0,
      environ_sizes_get: (countPtr, sizePtr) => {
        const view = new DataView(memory.buffer);
        view.setUint32(countPtr, 0, true);
        view.setUint32(sizePtr, 0, true);
        return 0;
      },
      environ_get: () => 0,
      random_get: (ptr, len) => {
        crypto.getRandomValues(new Uint8Array(memory.buffer, ptr, len));
        return 0;
      },
      clock_time_get: (_id, _precision, outPtr) => {
        const view = new DataView(memory.buffer);
        view.setBigUint64(outPtr, BigInt(Date.now()) * 1_000_000n, true);
        return 0;
      },
    },
  };

  try {
    const { instance } = await WebAssembly.instantiate(bytes, imports);
    memory = instance.exports.memory;
    instance.exports._start();
  } catch (error) {
    if (!(error instanceof WasmExit)) throw error;
  }
  return { exitCode, stdout: stdout.join(""), stderr: stderr.join("") };
}
