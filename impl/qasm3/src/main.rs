use std::env;
use std::fs;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: qasm3 <input.lir> [--output <file.qasm>]");
        std::process::exit(1);
    }
    let input = &args[1];
    let lir_source = fs::read_to_string(input).expect("cannot read LIR file");
    let qasm = qasm3::emit_qasm3(&lir_source);

    if args.len() >= 4 && args[2] == "--output" {
        let output = &args[3];
        fs::write(output, &qasm).expect("cannot write QASM file");
        println!("Written to: {}", output);
    } else {
        println!("{}", qasm);
    }
}
