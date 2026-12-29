//! Capability checking (SPEC-11 SEC-001 … SEC-005, SPEC-05 EFF-040 … EFF-042).
//!
//! Capabilities are permissions required by effects. When `sandbox` mode is
//! enabled, an effectful call is rejected unless the matching capability has
//! been granted. Grants come from a `lopm.toml` `[capabilities]` section
//! and/or explicit names (e.g. CLI `--capabilities io,database`). Sandbox is
//! **opt-in**; without it the checker is permissive, matching spec-0.1
//! behavior for trusted code.
//!
//! Capability names: `io`, `database`, `network`, `filesystem`, `quantum`.

use std::collections::HashSet;

/// All predefined capabilities in spec-0.1.
pub const KNOWN_CAPABILITIES: &[&str] = &[
    "io",
    "database",
    "network",
    "filesystem",
    "quantum",
];

/// Capability required by an effect.
pub fn capability_for_effect_name(effect: &str) -> Option<&'static str> {
    match effect {
        "io" | "Io" | "KW_IO" => Some("io"),
        "database" | "Database" | "KW_DATABASE" => Some("database"),
        "network" | "Network" | "KW_NETWORK" => Some("network"),
        "filesystem" | "Filesystem" | "KW_FILESYSTEM" => Some("filesystem"),
        "quantum" | "Quantum" | "KW_QUANTUM" => Some("quantum"),
        _ => None,
    }
}

/// Capability profile for a checked program.
#[derive(Clone, Debug, Default)]
pub struct Capabilities {
    /// When false, no capability restrictions are enforced.
    pub sandbox: bool,
    granted: HashSet<String>,
}

impl Capabilities {
    /// Permissive (trusted) profile — no checks.
    pub fn permissive() -> Self {
        Capabilities {
            sandbox: false,
            granted: HashSet::new(),
        }
    }

    /// Sandboxed profile with the given granted capability names.
    pub fn sandboxed<I, S>(granted: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Capabilities {
            sandbox: true,
            granted: granted.into_iter().map(|s| s.into()).collect(),
        }
    }

    /// Grant a capability. Returns an error if the name is unknown
    /// (a typo in `--capabilities` will now surface instead of being silent).
    pub fn grant(&mut self, name: &str) -> Result<(), String> {
        if KNOWN_CAPABILITIES.contains(&name) {
            self.granted.insert(name.to_string());
            Ok(())
        } else {
            Err(format!("unknown capability: {}", name))
        }
    }

    /// Revoke a capability.
    pub fn revoke(&mut self, name: &str) {
        self.granted.remove(name);
    }

    /// Is `capability` allowed? Always true when sandbox is off.
    pub fn check(&self, capability: &str) -> bool {
        if !self.sandbox {
            return true;
        }
        // Unknown capabilities are denied in sandbox (default-deny).
        self.granted.contains(capability)
    }

    /// `Ok(())` if allowed, `Err(capability)` if denied.
    pub fn require(&self, capability: &str) -> Result<(), String> {
        if self.check(capability) {
            Ok(())
        } else {
            Err(format!("Missing capability: {}", capability))
        }
    }

    /// Parse grants from a `lopm.toml` `[capabilities]` section.
    /// `name = true` grants; `name = false` leaves it denied.
    /// Returns the list of unknown capability names found in the manifest.
    pub fn read_manifest_grants(manifest: &str, granted: &mut HashSet<String>) -> Vec<String> {
        let mut unknown: Vec<String> = Vec::new();
        let mut in_caps = false;
        for line in manifest.lines() {
            let line = line.trim();
            if line.starts_with("[capabilities]") {
                in_caps = true;
                continue;
            }
            if line.starts_with('[') {
                in_caps = false;
                continue;
            }
            if !in_caps || line.starts_with('#') || line.is_empty() {
                continue;
            }
            if let Some((key, val)) = line.split_once('=') {
                let key = key.trim();
                let val = val.trim().trim_matches('"').trim_matches('\'');
                if val == "true" {
                    if KNOWN_CAPABILITIES.contains(&key) {
                        granted.insert(key.to_string());
                    } else {
                        unknown.push(key.to_string());
                    }
                }
            }
        }
        unknown
    }

    /// Build a sandboxed profile from a `lopm.toml` manifest + extra names.
    /// Returns `Err(unknown_names)` if any unknown capability names were
    /// encountered (typo in `--capabilities` or `lopm.toml`).
    pub fn from_manifest_sandboxed(manifest: &str, extra: &[String]) -> Result<Self, Vec<String>> {
        let mut granted: HashSet<String> = HashSet::new();
        let mut unknown = Self::read_manifest_grants(manifest, &mut granted);
        for name in extra {
            let name = name.trim();
            if KNOWN_CAPABILITIES.contains(&name) {
                granted.insert(name.to_string());
            } else {
                unknown.push(name.to_string());
            }
        }
        if unknown.is_empty() {
            Ok(Capabilities {
                sandbox: true,
                granted,
            })
        } else {
            Err(unknown)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissive_allows_all() {
        let c = Capabilities::permissive();
        assert!(c.check("io"));
        assert!(c.check("quantum"));
    }

    #[test]
    fn sandbox_denies_by_default() {
        let c = Capabilities::sandboxed(Vec::<String>::new());
        assert!(!c.check("io"));
        assert!(!c.check("database"));
    }

    #[test]
    fn sandbox_allows_granted() {
        let c = Capabilities::sandboxed(vec!["io"]);
        assert!(c.check("io"));
        assert!(!c.check("network"));
    }

    #[test]
    fn manifest_parsing() {
        let manifest = "[capabilities]\nio = true\nnetwork = false\nquantum = true\n";
        let c = Capabilities::from_manifest_sandboxed(manifest, &[]).unwrap();
        assert!(c.check("io"));
        assert!(!c.check("network"));
        assert!(c.check("quantum"));
    }

    #[test]
    fn manifest_unknown_capability_is_rejected() {
        let manifest = "[capabilities]\nio = true\nflying = true\n";
        let result = Capabilities::from_manifest_sandboxed(manifest, &[]);
        assert!(result.is_err());
        let unknown = result.unwrap_err();
        assert!(unknown.contains(&"flying".to_string()));
    }

    #[test]
    fn grant_unknown_capability_errors() {
        let mut c = Capabilities::sandboxed(Vec::<String>::new());
        assert!(c.grant("io").is_ok());
        assert!(c.grant("nonexistent").is_err());
    }
}
