//! CLI for the reference Lingua Omnibus package registry.

use std::path::PathBuf;

use loregistry::{Registry, RegistryConfig};

const USAGE: &str = "\
loregistry - reference Lingua Omnibus package registry

USAGE:
    loregistry serve [--root <DIR>] [--addr <HOST:PORT>] [--token <TOKEN>]
    loregistry index [--root <DIR>]

OPTIONS:
    --root <DIR>     Storage directory (default: ./registry)
    --addr <ADDR>    Listen address (default: 127.0.0.1:8422)
    --token <TOKEN>  Require 'Authorization: Bearer <TOKEN>' for publishes

NOTE: loregistry speaks plain HTTP; put it behind a TLS reverse proxy for
public deployments.
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("serve") => serve(&args[1..]),
        Some("index") => index(&args[1..]),
        Some("-h" | "--help" | "help") | None => {
            print!("{USAGE}");
            Ok(())
        }
        Some(other) => Err(format!("unknown command '{other}' (try --help)")),
    };
    if let Err(error) = result {
        eprintln!("loregistry: {error}");
        std::process::exit(1);
    }
}

fn serve(args: &[String]) -> Result<(), String> {
    let mut root = PathBuf::from("registry");
    let mut addr = "127.0.0.1:8422".to_string();
    let mut token: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--root" => {
                i += 1;
                root = PathBuf::from(args.get(i).ok_or("--root needs a value")?);
            }
            "--addr" => {
                i += 1;
                addr = args.get(i).ok_or("--addr needs a value")?.clone();
            }
            "--token" => {
                i += 1;
                token = Some(args.get(i).ok_or("--token needs a value")?.clone());
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }
    std::fs::create_dir_all(&root).map_err(|e| format!("cannot create {root:?}: {e}"))?;
    let mut config = RegistryConfig::new(&root);
    if let Some(token) = token {
        config = config.with_token(token);
    }
    let registry = Registry::bind(&addr, config).map_err(|e| format!("cannot bind {addr}: {e}"))?;
    println!("loregistry listening on http://{addr} (root: {})", root.display());
    registry.run().map_err(|e| format!("server error: {e}"))
}

fn index(args: &[String]) -> Result<(), String> {
    let mut root = PathBuf::from("registry");
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--root" => {
                i += 1;
                root = PathBuf::from(args.get(i).ok_or("--root needs a value")?);
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }
    print!("{}", loregistry::index_json(&root));
    Ok(())
}
