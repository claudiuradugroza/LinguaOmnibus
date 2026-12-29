use std::env;

use backends::{arm64, powerpc, riscv64};

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("Usage: backends <target> <input.lir>");
        eprintln!("Targets: x86_64, arm64, riscv64, powerpc64, wasm32, qasm3");
        std::process::exit(1);
    }
    let target = &args[1];
    let input = &args[2];

    match target.as_str() {
        "x86_64" => {
            println!("// Backend: x86_64 (System V AMD64 ABI)");
            println!("// Input: {}", input);
            println!("// Status: stub — full codegen deferred to spec-1.0");
        }
        "arm64" | "aarch64" => {
            // Read LIR source file and emit ARM64 / AArch64 scalar assembly.
            let lir = std::fs::read_to_string(input).unwrap_or_else(|e| {
                eprintln!("cannot read LIR file {}: {}", input, e);
                std::process::exit(1);
            });
            match arm64::emit_arm64(&lir) {
                Ok(asm) => println!("{}", asm),
                Err(e) => {
                    eprintln!("ARM64 backend error: {}", e);
                    std::process::exit(1);
                }
            }
        }
        "riscv64" => {
            // Read LIR source file and emit RV64 scalar assembly.
            let lir = std::fs::read_to_string(input).unwrap_or_else(|e| {
                eprintln!("cannot read LIR file {}: {}", input, e);
                std::process::exit(1);
            });
            match riscv64::emit_riscv64(&lir) {
                Ok(asm) => println!("{}", asm),
                Err(e) => {
                    eprintln!("RISC-V backend error: {}", e);
                    std::process::exit(1);
                }
            }
        }
        "powerpc64" | "powerpc" | "ppc64" => {
            // Read LIR source file and emit PowerPC64 ELFv2 scalar assembly.
            let lir = std::fs::read_to_string(input).unwrap_or_else(|e| {
                eprintln!("cannot read LIR file {}: {}", input, e);
                std::process::exit(1);
            });
            match powerpc::emit_powerpc(&lir) {
                Ok(asm) => println!("{}", asm),
                Err(e) => {
                    eprintln!("PowerPC backend error: {}", e);
                    std::process::exit(1);
                }
            }
        }
        "wasm32" => {
            println!("// Backend: WebAssembly (wasm32)");
            println!("// Input: {}", input);
            println!("// Status: stub — full codegen deferred to spec-1.0");
        }
        "qasm3" => {
            println!("// Backend: OpenQASM 3.0 (quantum)");
            println!("// Input: {}", input);
            println!("// Status: stub — quantum {{ }} → OpenQASM 3.0");
            println!("qubit[1] q;");
            println!("bit[1] c;");
            println!("c[0] = measure q[0];");
        }
        _ => {
            eprintln!("Unknown target: {}", target);
            std::process::exit(1);
        }
    }
}
