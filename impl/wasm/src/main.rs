//! CLI for the Lingua Omnibus WebAssembly backend.
use std::env;
use std::fs;

use wasm_backend::{emit_wasm, emit_wat};

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: wasm <input.lir> [--output <file.wasm>] [--wat]");
        std::process::exit(1);
    }
    let input = &args[1];
    let lir_source = match fs::read_to_string(input) {
        Ok(source) => source,
        Err(error) => {
            eprintln!("cannot read LIR file {}: {}", input, error);
            std::process::exit(1);
        }
    };

    let wat_only = args.iter().any(|arg| arg == "--wat");
    let output = if args.len() >= 4 && args[2] == "--output" {
        Some(&args[3])
    } else {
        None
    };

    match (output, wat_only) {
        (Some(output), true) => match emit_wat(&lir_source) {
            Ok(wat) => {
                fs::write(output, wat).expect("cannot write WAT file");
                println!("Written WAT to: {}", output);
            }
            Err(error) => {
                eprintln!("WASM backend error: {}", error);
                std::process::exit(1);
            }
        },
        (Some(output), false) => match emit_wasm(&lir_source) {
            Ok(binary) => {
                fs::write(output, &binary).expect("cannot write WASM file");
                println!("Written WASM binary to: {} ({} bytes)", output, binary.len());
            }
            Err(error) => {
                eprintln!("WASM backend error: {}", error);
                std::process::exit(1);
            }
        },
        (None, _) => match emit_wat(&lir_source) {
            Ok(wat) => print!("{}", wat),
            Err(error) => {
                eprintln!("WASM backend error: {}", error);
                std::process::exit(1);
            }
        },
    }
}
