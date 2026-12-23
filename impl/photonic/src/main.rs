//! CLI for the photonic netlist format (RFC-0009).
use std::env;
use std::fs;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: photonic <file.photonic> [--normalize]");
        std::process::exit(1);
    }
    let source = match fs::read_to_string(&args[1]) {
        Ok(source) => source,
        Err(error) => {
            eprintln!("photonic: cannot read {}: {}", args[1], error);
            std::process::exit(1);
        }
    };
    match photonic::parse_and_validate(&source) {
        Ok(netlist) => {
            if args.iter().any(|arg| arg == "--normalize") {
                print!("{}", netlist);
            } else {
                println!(
                    "OK: photonic {} · {} modes · {} components",
                    netlist.version,
                    netlist.modes,
                    netlist.components.len()
                );
            }
        }
        Err(error) => {
            eprintln!("photonic: {}", error);
            std::process::exit(1);
        }
    }
}
