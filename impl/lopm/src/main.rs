use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: lopm <command> [args...]");
        eprintln!("Commands: install, publish, version, list, init, check");
        std::process::exit(1);
    }
    let result = match args[1].as_str() {
        "version" => cmd_version(),
        "install" => cmd_install(&args[2..]),
        "publish" => cmd_publish(&args[2..]),
        "list" => cmd_list(&args[2..]),
        "init" => cmd_init(&args[2..]),
        "check" => cmd_check(&args[2..]),
        _ => {
            eprintln!("Unknown command: {}", args[1]);
            std::process::exit(1);
        }
    };
    if let Err(e) = result {
        eprintln!("error: {}", e);
        std::process::exit(1);
    }
}

fn cmd_version() -> Result<(), String> {
    println!("lopm 0.1.0");
    println!("spec_compatibility: 0.1");
    println!("lir_version: 1.2.0");
    Ok(())
}

fn cmd_install(args: &[String]) -> Result<(), String> {
    let vendor = args.iter().any(|a| a == "--vendor");
    let offline = args.iter().any(|a| a == "--offline");
    let positional: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();

    // Local directory install: `lopm install <path-to-package>`
    if let Some(path_str) = positional.first() {
        let src_dir = PathBuf::from(path_str);
        if !src_dir.is_dir() {
            return Err(format!("not a directory: {}", src_dir.display()));
        }
        let manifest_path = src_dir.join("loc.toml");
        if !manifest_path.exists() {
            return Err(format!("loc.toml not found in {}", src_dir.display()));
        }
        let manifest = read_clean_utf8(&manifest_path)?;
        let name = manifest_field(&manifest, "name")
            .ok_or("package name missing in loc.toml")?;
        let vendor_dir = PathBuf::from("vendor");
        fs::create_dir_all(&vendor_dir).map_err(|e| e.to_string())?;
        let dest = vendor_dir.join(&name);
        if dest.exists() {
            return Err(format!(
                "already installed at {}; remove it first or choose another directory",
                dest.display()
            ));
        }
        copy_dir_all(&src_dir, &dest).map_err(|e| e.to_string())?;
        println!("Installed {} from {}", name, src_dir.display());
        println!("  -> {}", dest.display());
        return Ok(());
    }

    if vendor || offline {
        // Local mode: install from vendor/ directory (CONV-080)
        let vendor_dir = PathBuf::from("vendor");
        if !vendor_dir.exists() {
            return Err("vendor/ directory not found. Run 'lopm init' first.".to_string());
        }
        println!("Installing from vendor/ directory (offline mode, CONV-080)");
        let cache_dir = PathBuf::from(".lopm/cache");
        fs::create_dir_all(&cache_dir).map_err(|e| e.to_string())?;
        let mut count = 0;
        if let Ok(entries) = fs::read_dir(&vendor_dir) {
            for entry in entries.flatten() {
                if entry.path().is_dir() {
                    let loc_toml = entry.path().join("loc.toml");
                    if loc_toml.exists() {
                        let name = entry.file_name().to_string_lossy().to_string();
                        let dest = cache_dir.join(&name);
                        if dest.exists() {
                            println!("  - {} (already in cache)", name);
                        } else {
                            copy_dir_all(&entry.path(), &dest).map_err(|e| e.to_string())?;
                            println!("  ✓ Installed: {}", name);
                        }
                        count += 1;
                    }
                }
            }
        }
        println!("Installed {} package(s) from vendor/", count);
        Ok(())
    } else {
        // Remote registry install is not implemented in spec-0.1.
        // Supported: local directory, `lopm install --vendor`, `--offline`.
        let registries = load_registries();
        println!("Registries configured: {:?}", registries);
        Err(
            "remote registry install not implemented in spec-0.1; \
             use `lopm install <local-dir>`, `lopm install --vendor`, or `lopm install --offline`. \
             No network fetch or package signature verification is performed."
                .to_string(),
        )
    }
}

fn cmd_publish(_args: &[String]) -> Result<(), String> {
    // Verify the current package checks out, then stage a distributable
    // package directory. No network registry upload or signature in spec-0.1.
    let manifest_path = PathBuf::from("loc.toml");
    if !manifest_path.exists() {
        return Err("loc.toml not found. Run 'lopm init' first.".to_string());
    }
    // Reuse checks (raises Err on invalid package).
    run_checks()?;

    let manifest = read_clean_utf8(&manifest_path)?;
    let name = manifest_field(&manifest, "name").ok_or("package name missing in loc.toml")?;
    let version = manifest_field(&manifest, "version").unwrap_or_else(|| "0.1.0".to_string());
    let pkg_name = format!("{}-{}", name, version);
    let dest_root = PathBuf::from(".lopm-packages");
    let dest = dest_root.join(&pkg_name);
    if dest.exists() {
        return Err(format!(
            "package directory already exists: {}; remove it first",
            dest.display()
        ));
    }
    fs::create_dir_all(&dest).map_err(|e| e.to_string())?;

    // Copy manifest + sources + tests.
    copy_file(&manifest_path, &dest.join("loc.toml"))?;
    let src = PathBuf::from("src");
    if src.exists() {
        copy_dir_all(&src, &dest.join("src")).map_err(|e| e.to_string())?;
    }
    let tests = PathBuf::from("tests");
    if tests.exists() {
        copy_dir_all(&tests, &dest.join("tests")).map_err(|e| e.to_string())?;
    }

    println!("Package staged locally: {}", dest.display());
    println!("Package checks passed.");
    println!(
        "No remote registry upload, archive compression, or signature; publish is a verified local package directory in spec-0.1."
    );
    Ok(())
}

fn cmd_list(args: &[String]) -> Result<(), String> {
    let vendor = args.iter().any(|a| a == "--vendor");
    if vendor {
        let vendor_dir = PathBuf::from("vendor");
        if vendor_dir.exists() {
            println!("Vendor packages:");
            if let Ok(entries) = fs::read_dir(&vendor_dir) {
                for entry in entries.flatten() {
                    if entry.path().is_dir() && entry.path().join("loc.toml").exists() {
                        println!("  - {}", entry.file_name().to_string_lossy());
                    }
                }
            }
        } else {
            println!("No vendor/ directory found.");
        }
    } else {
        println!("Installed packages:");
        // List from .lopm/ cache or vendor/
        let cache_dir = PathBuf::from(".lopm/cache");
        if cache_dir.exists() {
            if let Ok(entries) = fs::read_dir(&cache_dir) {
                for entry in entries.flatten() {
                    println!("  - {}", entry.file_name().to_string_lossy());
                }
            }
        } else {
            println!("  (none)");
        }
    }
    Ok(())
}

fn cmd_init(args: &[String]) -> Result<(), String> {
    let name = args.first().map(|s| s.as_str()).unwrap_or("my-package");
    let dir = PathBuf::from(name);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    fs::create_dir_all(dir.join("src")).map_err(|e| e.to_string())?;
    fs::create_dir_all(dir.join("tests")).map_err(|e| e.to_string())?;

    let manifest = format!(r#"[package]
name = "{}"
version = "0.1.0"
description = "A Lingua Omnibus package"
license = "Apache-2.0"
authors = []

[dependencies]

[pons]
default_lang = "en"
languages = ["en"]
"#, name);
    fs::write(dir.join("loc.toml"), manifest).map_err(|e| e.to_string())?;

    let main_lo = r#"#lingua: EN
// main.lo — entry point

function main() returns Unit:
    print("Hello from PACKAGE_NAME!")
    return ()
"#.replace("PACKAGE_NAME", name);
    fs::write(dir.join("src/main.lo"), main_lo).map_err(|e| e.to_string())?;

    println!("Created package: {}", name);
    println!("  loc.toml");
    println!("  src/main.lo");
    println!("  tests/");
    Ok(())
}

fn cmd_check(_args: &[String]) -> Result<(), String> {
    run_checks()
}

fn run_checks() -> Result<(), String> {
    let manifest_path = PathBuf::from("loc.toml");
    if !manifest_path.exists() {
        return Err("loc.toml not found".to_string());
    }
    let content = read_clean_utf8(&manifest_path)?;
    if !content.contains("[package]") {
        return Err("Invalid loc.toml: missing [package] section".to_string());
    }
    let name = manifest_field(&content, "name").ok_or("Invalid loc.toml: missing name")?;
    if name.trim().is_empty() {
        return Err("Invalid loc.toml: empty name".to_string());
    }
    let version = manifest_field(&content, "version");
    match version {
        None => return Err("Invalid loc.toml: missing version".to_string()),
        Some(v) if !is_valid_semver(&v) => {
            return Err(format!("Invalid loc.toml: version '{}' is not semver", v));
        }
        _ => {}
    }
    println!("loc.toml: OK ({} {})", name, version.unwrap_or_default());

    // Check .lo files: first line `#lingua`, BOM-free UTF-8.
    let mut count = 0;
    let mut invalid: Vec<String> = Vec::new();
    check_lo_files(Path::new("."), &mut count, &mut invalid);
    if !invalid.is_empty() {
        return Err(format!(
            "invalid .lo file(s):\n  {}",
            invalid.join("\n  ")
        ));
    }
    println!("Found {} .lo files with #lingua: directive", count);
    Ok(())
}

fn check_lo_files(dir: &Path, count: &mut usize, invalid: &mut Vec<String>) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
            // Skip hidden + generated dirs.
            if name.starts_with('.') || name == "vendor" || name == "target" {
                continue;
            }
            if path.is_dir() {
                check_lo_files(&path, count, invalid);
            } else if path.extension().map_or(false, |e| e == "lo") {
                match read_clean_utf8(&path) {
                    Ok(content) => {
                        if content.lines().next().map_or(false, |l| l.trim().starts_with("#lingua:")) {
                            *count += 1;
                        } else {
                            invalid.push(format!("{}: missing `#lingua:` first-line directive", path.display()));
                        }
                    }
                    Err(e) => invalid.push(format!("{}: {}", path.display(), e)),
                }
            }
        }
    }
}

fn read_clean_utf8(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
    if bytes.starts_with(b"\xEF\xBB\xBF") {
        return Err(format!("{}: UTF-8 BOM forbidden", path.display()));
    }
    String::from_utf8(bytes).map_err(|e| format!("{}: invalid UTF-8 ({})", path.display(), e))
}

fn copy_file(src: &Path, dst: &Path) -> Result<(), String> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::copy(src, dst).map_err(|e| format!("copy {} -> {}: {}", src.display(), dst.display(), e))?;
    Ok(())
}

fn copy_dir_all(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        // skip generated artifacts + nested installed packages
        if name.starts_with('.')
            || name == "target"
            || name == "vendor"
            || name == ".lopm-packages"
        {
            continue;
        }
        let dest_path = dst.join(entry.file_name());
        if path.is_dir() {
            copy_dir_all(&path, &dest_path)?;
        } else {
            fs::copy(&path, &dest_path)?;
        }
    }
    Ok(())
}

/// Read `key = value` under `[package]` (simple TOML scan).
fn manifest_field(manifest: &str, key: &str) -> Option<String> {
    let mut in_package = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with("[package]") {
            in_package = true;
            continue;
        }
        if line.starts_with('[') {
            in_package = false;
            continue;
        }
        if !in_package {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            if k.trim() == key {
                let v = v.trim().trim_matches('"').trim_matches('\'');
                return Some(v.to_string());
            }
        }
    }
    None
}

fn is_valid_semver(v: &str) -> bool {
    let v = v.trim();
    let core = v.split(['-', '+']).next().unwrap_or("");
    let parts: Vec<&str> = core.split('.').collect();
    if parts.len() != 3 {
        return false;
    }
    parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

fn load_registries() -> Vec<String> {
    // Read lopm.toml if exists (registries, mirrors)
    let mut registries = Vec::new();
    if let Ok(content) = fs::read_to_string("lopm.toml") {
        for line in content.lines() {
            let line = line.trim();
            if line.contains("default") || line.contains("mirror") || line.contains("registry") {
                if let Some(val) = line.split('=').nth(1) {
                    registries.push(val.trim().trim_matches('"').to_string());
                }
            }
        }
    }
    if registries.is_empty() {
        registries.push("https://registry.lingua-omnibus.org/lopm".to_string());
    }
    registries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_check() {
        assert!(is_valid_semver("0.1.0"));
        assert!(is_valid_semver("1.2.3"));
        assert!(!is_valid_semver("1.2"));
        assert!(!is_valid_semver("1.2.x"));
        assert!(!is_valid_semver("a.b.c"));
    }

    #[test]
    fn manifest_field_reads_package() {
        let m = "[package]\nname = \"x\"\nversion=\"0.1.0\"\n\n[other]\nname=\"y\"\n";
        assert_eq!(manifest_field(m, "name"), Some("x".to_string()));
        assert_eq!(manifest_field(m, "version"), Some("0.1.0".to_string()));
        assert_eq!(manifest_field(m, "license"), None);
    }
}
