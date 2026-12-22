# Lingua Omnibus Playground (WASM)

A compile-only browser playground: the real `loc` front-end compiled to
WebAssembly. It has no WASI imports, no server, and no telemetry. Design and
rationale: [RFC-0005](../rfcs/0005-wasm-playground.md).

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
```

The parity harness compares the WASM module with the native `loc` CLI on every
example (`check`, canonical AST, LIR) and every negative test (failure parity).
It expects `impl/target/release/loc.exe` (or `loc`); override with `LOC_BIN`.
