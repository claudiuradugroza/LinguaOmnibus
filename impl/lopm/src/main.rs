use std::env;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use std::io::Cursor;
use tar::{Archive, EntryType, Header, Builder as TarBuilder};

use ring::digest::{digest, SHA256};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair, UnparsedPublicKey, ED25519};

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: lopm <command> [args...]");
        eprintln!("Commands: install, publish, keygen, verify, version, list, init, check");
        std::process::exit(1);
    }
    let result = match args[1].as_str() {
        "version" => cmd_version(),
        "install" => cmd_install(&args[2..]),
        "publish" => cmd_publish(&args[2..]),
        "keygen" => cmd_keygen(&args[2..]),
        "verify" => cmd_verify(&args[2..]),
        "list" => cmd_list(&args[2..]),
        "init" => cmd_init(&args[2..]),
        "check" => cmd_check(&args[2..]),
        "test" => cmd_test(&args[2..]),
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
    let mut registry: Option<String> = None;
    let mut pubkey_path: Option<PathBuf> = None;
    let mut positional: Vec<&String> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a.starts_with("--registry=") {
            registry = Some(a.splitn(2, '=').nth(1).unwrap().to_string());
        } else if a == "--registry" && i + 1 < args.len() {
            i += 1;
            registry = Some(args[i].clone());
        } else if a == "--pubkey" && i + 1 < args.len() {
            i += 1;
            pubkey_path = Some(PathBuf::from(&args[i]));
        } else if !a.starts_with("--") {
            positional.push(a);
        }
        i += 1;
    }

    // Remote registry install: `lopm install --registry <url> <pkg>`
    if let Some(reg_url) = &registry {
        if let Some(pkg_name) = positional.first() {
            return cmd_install_remote(reg_url, pkg_name, pubkey_path.as_deref());
        }
        return Err("remote registry install requires a package name: \
            lopm install --registry <url> <pkg>".to_string());
    }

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
        // Verify checksums and signature (when present) before installing.
        verify_package_dir(&src_dir, pubkey_path.as_deref())?;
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
        // No positional arg, no --vendor/--offline, no --registry.
        let registries = load_registries();
        println!("Registries configured: {:?}", registries);
        Err(
            "no package source specified; \
             use `lopm install <local-dir>`, \
             `lopm install --registry <url> <pkg>`, \
             `lopm install --vendor`, or `lopm install --offline`. \
             Remote registry install is not implemented; \
             no network fetch or package signature verification is performed."
                .to_string(),
        )
    }
}

/// Install a package from a remote HTTP registry.
/// Protocol: GET {registry}/packages/{name}/{version} → tar.gz
/// When the response carries an `X-LOPM-Signature` header, the tar.gz body
/// MUST verify against the public key before extraction.
fn cmd_install_remote(
    registry: &str,
    pkg_spec: &str,
    pubkey_path: Option<&Path>,
) -> Result<(), String> {
    // Parse "name" or "name@version"
    let (name, version) = if let Some((n, v)) = pkg_spec.split_once('@') {
        (n.to_string(), Some(v.to_string()))
    } else {
        (pkg_spec.to_string(), None)
    };

    let version = version.unwrap_or_else(|| "latest".to_string());
    let url = format!("{}/packages/{}/{}", registry.trim_end_matches('/'), name, version);

    println!("Downloading {}@{} from {}", name, version, registry);

    let resp = ureq::get(&url)
        .call()
        .map_err(|e| format!("failed to fetch from registry: {}", e))?;

    if resp.status() != 200 {
        return Err(format!(
            "registry returned HTTP {} for {}@{}",
            resp.status(), name, version
        ));
    }

    // Capture the signature header before consuming the response.
    let signature_hex = resp.header("X-LOPM-Signature").map(|s| s.to_string());

    let mut body = Vec::new();
    resp.into_reader()
        .read_to_end(&mut body)
        .map_err(|e| format!("failed to read response body: {}", e))?;

    // A signature, when offered, MUST verify: never install unverified bytes.
    if let Some(sig_hex) = signature_hex {
        let pk_path = pubkey_path
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from(PUB_KEY_FILE));
        let pk = read_clean_utf8(&pk_path).map_err(|_| {
            format!(
                "registry provided a signature but public key {} is missing (use --pubkey)",
                pk_path.display()
            )
        })?;
        let sig = hex_decode(&sig_hex)?;
        verify_bytes(&pk, &body, &sig)?;
        println!("Signature verified ({})", pk_path.display());
    } else {
        println!("warning: registry response is unsigned (no X-LOPM-Signature header)");
    }

    // Extract tar.gz into vendor/
    let vendor_dir = PathBuf::from("vendor");
    fs::create_dir_all(&vendor_dir).map_err(|e| e.to_string())?;

    let tar_gz = GzDecoder::new(&body[..]);
    let mut archive = Archive::new(tar_gz);
    archive
        .unpack(&vendor_dir)
        .map_err(|e| format!("failed to extract package: {}", e))?;

    println!("Installed {}@{} into vendor/", name, version);
    Ok(())
}

fn cmd_publish(args: &[String]) -> Result<(), String> {
    let mut registry: Option<String> = None;
    let mut token: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a.starts_with("--registry=") {
            registry = Some(a.splitn(2, '=').nth(1).unwrap().to_string());
        } else if a == "--registry" && i + 1 < args.len() {
            i += 1;
            registry = Some(args[i].clone());
        } else if a.starts_with("--token=") {
            token = Some(a.splitn(2, '=').nth(1).unwrap().to_string());
        } else if a == "--token" && i + 1 < args.len() {
            i += 1;
            token = Some(args[i].clone());
        }
        i += 1;
    }

    // Verify the current package checks out, then stage a distributable
    // package directory.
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

    if let Some(reg_url) = &registry {
        return cmd_publish_remote(reg_url, &name, &version, token.as_deref());
    }

    // Local stage: .lopm-packages/name-version/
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

    // Integrity + signature: CHECKSUMS.sha256 (+ .sig when a key exists).
    let checksums = write_checksums(&dest)?;
    let key_path = PathBuf::from(PRIV_KEY_FILE);
    if key_path.exists() {
        let data = fs::read(&checksums).map_err(|e| e.to_string())?;
        let sig = sign_bytes(&data, &key_path)?;
        fs::write(dest.join(SIGNATURE_FILE), hex_encode(&sig) + "\n").map_err(|e| e.to_string())?;
        println!("Package signed with {} -> {}", PRIV_KEY_FILE, SIGNATURE_FILE);
    } else {
        println!(
            "warning: no {} found; package is unsigned (run 'lopm keygen' first)",
            PRIV_KEY_FILE
        );
    }

    println!("Package staged locally: {}", dest.display());
    println!("Package checks passed.");
    Ok(())
}

/// Publish a package to a remote HTTP registry.
/// Protocol: PUT {registry}/packages/{name}/{version} with tar.gz body
fn cmd_publish_remote(
    registry: &str,
    name: &str,
    version: &str,
    token: Option<&str>,
) -> Result<(), String> {
    let manifest_path = PathBuf::from("loc.toml");
    let manifest = read_clean_utf8(&manifest_path)?;

    // Build tar.gz in memory from src/ + tests/ + loc.toml
    let tar_bytes = create_package_tar(&manifest_path)?;

    let url = format!(
        "{}/packages/{}/{}",
        registry.trim_end_matches('/'),
        name,
        version
    );

    println!("Publishing {}@{} to {}", name, version, registry);

    let mut req = ureq::put(&url).set("Content-Type", "application/tar+gzip");
    if let Some(token) = token {
        req = req.set("Authorization", &format!("Bearer {token}"));
    }
    // Sign the exact bytes that are uploaded; the registry echoes the header
    // and installers verify it against the publisher's public key.
    let key_path = PathBuf::from(PRIV_KEY_FILE);
    if key_path.exists() {
        let sig = sign_bytes(&tar_bytes, &key_path)?;
        req = req.set("X-LOPM-Signature", &hex_encode(&sig));
        println!("Signed with {} (X-LOPM-Signature)", PRIV_KEY_FILE);
    } else {
        println!(
            "warning: no {} found; publish is unsigned (run 'lopm keygen' first)",
            PRIV_KEY_FILE
        );
    }

    let resp = req
        .send_bytes(&tar_bytes)
        .map_err(|e| format!("failed to publish to registry: {}", e))?;

    if resp.status() != 200 && resp.status() != 201 {
        return Err(format!(
            "registry returned HTTP {} for {}@{}",
            resp.status(), name, version
        ));
    }

    println!("Published {}@{} to {}", name, version, registry);
    Ok(())
}

/// Create a tar.gz package from loc.toml, src/, and tests/.
fn create_package_tar(manifest_path: &Path) -> Result<Vec<u8>, String> {
    let manifest = read_clean_utf8(manifest_path)?;
    let name = manifest_field(&manifest, "name").ok_or("package name missing in loc.toml")?;
    let version = manifest_field(&manifest, "version").unwrap_or_else(|| "0.1.0".to_string());
    let pkg_dir = format!("{}-{}/", name, version);

    let mut buf = Vec::new();
    let encoder = GzEncoder::new(&mut buf, Compression::new(6));
    let mut tar = TarBuilder::new(encoder);

    // Add loc.toml
    let manifest_bytes = manifest.as_bytes();
    let mut header = Header::new_gnu();
    header.set_path(format!("{}loc.toml", pkg_dir))
        .map_err(|e| format!("failed to set header path: {}", e))?;
    header.set_size(manifest_bytes.len() as u64);
    header.set_mode(0o644);
    header.set_entry_type(EntryType::Regular);
    tar.append_data(&mut header, format!("{}loc.toml", pkg_dir), Cursor::new(manifest_bytes))
        .map_err(|e| format!("failed to tar loc.toml: {}", e))?;

    // Add src/
    let src = PathBuf::from("src");
    if src.exists() {
        add_dir_to_tar(&mut tar, &src, &format!("{}src/", pkg_dir))?;
    }

    // Add tests/
    let tests = PathBuf::from("tests");
    if tests.exists() {
        add_dir_to_tar(&mut tar, &tests, &format!("{}tests/", pkg_dir))?;
    }

    tar.into_inner()
        .map_err(|e| format!("failed to finalize tar: {}", e))?;
    Ok(buf)
}

fn add_dir_to_tar(
    tar: &mut TarBuilder<GzEncoder<&mut Vec<u8>>>,
    dir: &Path,
    prefix: &str,
) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|e| format!("cannot read {}: {}", dir.display(), e))? {
        let entry = entry.map_err(|e| format!("cannot read dir entry: {}", e))?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name == "target" || name == "vendor" {
            continue;
        }
        let dest_path = format!("{}{}", prefix, name);
        if path.is_dir() {
            add_dir_to_tar(tar, &path, &format!("{}/", dest_path))?;
        } else {
            let data = fs::read(&path).map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
            let mut header = Header::new_gnu();
            header.set_path(&dest_path)
                .map_err(|e| format!("failed to set header path: {}", e))?;
            header.set_size(data.len() as u64);
            header.set_mode(0o644);
            header.set_entry_type(EntryType::Regular);
            tar.append_data(&mut header, &dest_path, Cursor::new(data))
                .map_err(|e| format!("failed to tar {}: {}", path.display(), e))?;
        }
    }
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

/// Run a package's test suite: `loc check` + `loc run` on every .lo file in
/// the `tests/` directory (relative to the package root, i.e. where loc.toml
/// lives). Returns an error if any test fails.
fn cmd_test(args: &[String]) -> Result<(), String> {
    let manifest_path = PathBuf::from("loc.toml");
    if !manifest_path.exists() {
        return Err("loc.toml not found. Run 'lopm init' first.".to_string());
    }
    let tests_dir = PathBuf::from("tests");
    if !tests_dir.is_dir() {
        return Err("tests/ directory not found".to_string());
    }

    // Locate the loc binary: first try the same directory as this lopm
    // binary (they are built together), then workspace build output when
    // run from inside the repo, then per-crate target, then unix name,
    // then `loc.exe`/`loc` on PATH.
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("loc.exe"));
            candidates.push(dir.join("loc"));
        }
    }
    let repo_root = find_repo_root();
    if repo_root.join("langpacks").exists() && repo_root.join("spec").exists() {
        candidates.extend([
            repo_root.join("impl/target/release/loc.exe"),
            repo_root.join("impl/loc/target/release/loc.exe"),
            repo_root.join("impl/target/release/loc"),
            repo_root.join("impl/loc/target/release/loc"),
        ]);
    }
    candidates.push(PathBuf::from("loc.exe"));
    candidates.push(PathBuf::from("loc"));
    let loc_bin = candidates.iter().find(|p| p.exists()).cloned().ok_or_else(|| {
        "loc binary not found; build with `cargo build --release -p loc` or ensure `loc` is on PATH".to_string()
    })?;

    // Collect all .lo test files recursively under tests/.
    let mut test_files: Vec<PathBuf> = Vec::new();
    collect_lo_files(&tests_dir, &mut test_files);
    test_files.sort();

    if test_files.is_empty() {
        println!("No .lo test files found in tests/");
        return Ok(());
    }

    let mut total = 0u64;
    let mut passed = 0u64;
    let mut failed = 0u64;

    for test_file in &test_files {
        total += 1;
        let relative = test_file
            .strip_prefix(&repo_root)
            .unwrap_or(test_file)
            .to_string_lossy()
            .to_string();

        // 1) `loc check` — the file must type-check.
        let check = std::process::Command::new(&loc_bin)
            .arg("check")
            .arg(test_file)
            .output()
            .map_err(|e| format!("failed to run loc check: {}", e))?;
        if !check.status.success() {
            failed += 1;
            let stderr = String::from_utf8_lossy(&check.stderr);
            println!("FAIL (check): {relative}\n{stderr}");
            continue;
        }

        // 2) `loc run` — the file must execute and exit 0.
        let run = std::process::Command::new(&loc_bin)
            .arg("run")
            .arg(test_file)
            .output()
            .map_err(|e| format!("failed to run loc run: {}", e))?;
        if !run.status.success() {
            failed += 1;
            let stderr = String::from_utf8_lossy(&run.stderr);
            println!("FAIL (run): {relative}\n{stderr}");
            continue;
        }

        passed += 1;
        println!("PASS: {relative}");
    }

    println!("\n==============================");
    println!("Total: {total}, Passed: {passed}, Failed: {failed}");
    if failed > 0 {
        std::process::exit(1);
    }
    Ok(())
}

/// Recursively collect all .lo files under `dir`.
fn collect_lo_files(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_lo_files(&path, out);
            } else if path.extension().map_or(false, |e| e == "lo") {
                out.push(path);
            }
        }
    }
}

/// Find the repository root by walking up from CWD until we find both
/// `langpacks/` and `spec/` directories.
fn find_repo_root() -> PathBuf {
    let mut dir = std::env::current_dir().unwrap_or_default();
    loop {
        if dir.join("langpacks").exists() && dir.join("spec").exists() {
            return dir;
        }
        if !dir.pop() {
            break;
        }
    }
    std::env::current_dir().unwrap_or_default()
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

// ───────────────────── package signing (PKG-029 extension) ─────────────────────
//
// SPEC-04 PKG-029 defers package signing to a later version. This
// implementation adds it as an opt-in extension: `lopm publish` writes
// CHECKSUMS.sha256 for the package contents and, when `lopm-key.pk8` exists,
// signs the checksum file (Ed25519) into CHECKSUMS.sha256.sig. `lopm install`
// verifies the checksums and REQUIRES any present signature to verify against
// `lopm-key.pub` (or --pubkey). Unsigned packages install with a warning;
// a bad signature is always rejected.

const PRIV_KEY_FILE: &str = "lopm-key.pk8";
const PUB_KEY_FILE: &str = "lopm-key.pub";
const CHECKSUMS_FILE: &str = "CHECKSUMS.sha256";
const SIGNATURE_FILE: &str = "CHECKSUMS.sha256.sig";

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

fn hex_decode(s: &str) -> Result<Vec<u8>, String> {
    let s = s.trim();
    if s.len() % 2 != 0 {
        return Err("odd-length hex string".to_string());
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| e.to_string()))
        .collect()
}

fn sha256_hex(data: &[u8]) -> String {
    hex_encode(digest(&SHA256, data).as_ref())
}

/// `lopm keygen`: Ed25519 key pair (PKCS#8 private + hex public key).
fn cmd_keygen(_args: &[String]) -> Result<(), String> {
    if Path::new(PRIV_KEY_FILE).exists() {
        return Err(format!("{} already exists; remove it first", PRIV_KEY_FILE));
    }
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng)
        .map_err(|_| "failed to generate key".to_string())?;
    fs::write(PRIV_KEY_FILE, pkcs8.as_ref()).map_err(|e| e.to_string())?;
    let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref())
        .map_err(|_| "failed to load generated key".to_string())?;
    let pubkey = hex_encode(pair.public_key().as_ref());
    fs::write(PUB_KEY_FILE, &pubkey).map_err(|e| e.to_string())?;
    println!("Generated {} (private) and {} (public)", PRIV_KEY_FILE, PUB_KEY_FILE);
    println!("Public key: {}", pubkey);
    Ok(())
}

/// `lopm verify <dir> [--pubkey <file>]`: check checksums and signature.
fn cmd_verify(args: &[String]) -> Result<(), String> {
    let mut dir: Option<PathBuf> = None;
    let mut pubkey_path: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--pubkey" && i + 1 < args.len() {
            i += 1;
            pubkey_path = Some(PathBuf::from(&args[i]));
        } else if !a.starts_with("--") {
            dir = Some(PathBuf::from(a));
        }
        i += 1;
    }
    let dir = dir.ok_or("usage: lopm verify <package-dir> [--pubkey <file>]")?;
    verify_package_dir(&dir, pubkey_path.as_deref())?;
    println!("Package verified: {}", dir.display());
    Ok(())
}

fn sign_bytes(data: &[u8], key_path: &Path) -> Result<Vec<u8>, String> {
    let pkcs8 = fs::read(key_path)
        .map_err(|e| format!("cannot read {}: {}", key_path.display(), e))?;
    let pair = Ed25519KeyPair::from_pkcs8(&pkcs8)
        .map_err(|_| "invalid Ed25519 private key".to_string())?;
    Ok(pair.sign(data).as_ref().to_vec())
}

fn verify_bytes(public_key_hex: &str, data: &[u8], sig: &[u8]) -> Result<(), String> {
    let pk = hex_decode(public_key_hex)?;
    UnparsedPublicKey::new(&ED25519, pk)
        .verify(data, sig)
        .map_err(|_| "signature verification failed".to_string())
}

/// Write CHECKSUMS.sha256 for every file under `dir` (sorted, sha256sum format).
fn write_checksums(dir: &Path) -> Result<PathBuf, String> {
    let mut entries: Vec<(String, String)> = Vec::new();
    collect_checksums(dir, dir, &mut entries)?;
    entries.sort();
    let mut text = String::new();
    for (rel, hash) in &entries {
        text.push_str(&format!("{}  {}\n", hash, rel));
    }
    let path = dir.join(CHECKSUMS_FILE);
    fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(path)
}

fn collect_checksums(
    root: &Path,
    dir: &Path,
    out: &mut Vec<(String, String)>,
) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| e.to_string())?;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name == CHECKSUMS_FILE || name == SIGNATURE_FILE {
            continue;
        }
        if path.is_dir() {
            collect_checksums(root, &path, out)?;
        } else {
            let data = fs::read(&path).map_err(|e| e.to_string())?;
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, sha256_hex(&data)));
        }
    }
    Ok(())
}

/// Verify CHECKSUMS.sha256 and, when present, its Ed25519 signature.
fn verify_package_dir(dir: &Path, pubkey_path: Option<&Path>) -> Result<(), String> {
    let checksums_path = dir.join(CHECKSUMS_FILE);
    if !checksums_path.exists() {
        println!("warning: unsigned package (no {})", CHECKSUMS_FILE);
        return Ok(());
    }
    let text = read_clean_utf8(&checksums_path)?;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (hash, rel) = line
            .split_once("  ")
            .ok_or_else(|| format!("malformed checksum line: {}", line))?;
        let data = fs::read(dir.join(rel)).map_err(|e| format!("missing file {}: {}", rel, e))?;
        let actual = sha256_hex(&data);
        if actual != hash {
            return Err(format!(
                "checksum mismatch for {}: expected {}, got {}",
                rel, hash, actual
            ));
        }
    }
    println!("Checksums verified ({})", CHECKSUMS_FILE);

    let sig_path = dir.join(SIGNATURE_FILE);
    if sig_path.exists() {
        let pk_path = pubkey_path
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from(PUB_KEY_FILE));
        let pk = read_clean_utf8(&pk_path).map_err(|_| {
            format!(
                "package is signed but public key {} is missing (use --pubkey)",
                pk_path.display()
            )
        })?;
        let sig = hex_decode(&read_clean_utf8(&sig_path)?)?;
        let data = fs::read(&checksums_path).map_err(|e| e.to_string())?;
        verify_bytes(&pk, &data, &sig)?;
        println!("Signature verified ({})", pk_path.display());
    } else {
        println!(
            "warning: package has checksums but no signature ({})",
            SIGNATURE_FILE
        );
    }
    Ok(())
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

    #[test]
    fn hex_roundtrip() {
        let bytes = [0u8, 1, 15, 16, 200, 255];
        assert_eq!(hex_decode(&hex_encode(&bytes)).unwrap(), bytes);
        assert!(hex_decode("abc").is_err());
        assert!(hex_decode("zz").is_err());
    }

    #[test]
    fn sha256_known_vectors() {
        // FIPS 180-2 test vectors.
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn sign_and_verify_roundtrip() {
        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let pubkey = hex_encode(pair.public_key().as_ref());

        let data = b"lopm package payload";
        let sig = pair.sign(data).as_ref().to_vec();
        assert!(verify_bytes(&pubkey, data, &sig).is_ok());

        // Tampered data or signature must fail.
        assert!(verify_bytes(&pubkey, b"tampered", &sig).is_err());
        let mut bad_sig = sig.clone();
        bad_sig[0] ^= 0xFF;
        assert!(verify_bytes(&pubkey, data, &bad_sig).is_err());
    }
}
