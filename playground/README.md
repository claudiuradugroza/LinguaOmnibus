# Lingua Omnibus Playground (WASM)

A compile-only browser playground: the real `loc` front-end compiled to
WebAssembly. It has no WASI imports, no server, and no telemetry. Design and
rationale: [RFC-0005](../rfcs/0005-wasm-playground.md).

**Live:** <https://huggingface.co/spaces/vemeth/lingua-omnibus-playground>

## Build

```sh
rustup target add wasm32-unknown-unknown
cargo build --release --manifest-path impl/Cargo.toml -p loc-wasm --target wasm32-unknown-unknown
node playground/build-packs.mjs
```

Then copy the module next to the page:

```sh
# Windows
Copy-Item impl/target/wasm32-unknown-unknown/release/loc_wasm.wasm playground/
# Unix
cp impl/target/wasm32-unknown-unknown/release/loc_wasm.wasm playground/
```

`packs.json` and `loc_wasm.wasm` are generated and git-ignored.

## Run

Serve the repository root over HTTP (the module cannot be fetched from
`file://`):

```sh
python -m http.server 8088
```

Open <http://127.0.0.1:8088/playground/>.

## Test

With the module and packs built:

```sh
node playground/test-parity.mjs
node playground/test-execution.mjs
```

The parity harness compares the WASM module with the native `loc` CLI on every
`.lo` file in the repository (check, canonical AST, LIR and error codes),
synthesizes a program for all 30 language packs, and checks the memory ABI.
The execution harness compiles 15 example programs and runs them through the
same WASI shim the page uses.

The page's **Run** button executes the compiled program in a Web Worker
(`worker.js` + `wasi-shim.js`), so an infinite loop cannot freeze the UI (it is
stopped after 30 seconds).
