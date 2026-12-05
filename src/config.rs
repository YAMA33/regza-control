use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_PORT: u16 = 4430;
pub const DEFAULT_CREDS_FILENAME: &str = "regza_creds.yaml";
pub const DEFAULT_CONFIG_FILENAME: &str = "regza_config.yaml";
pub const EMBEDDED_CONFIG_YAML: &str = include_str!("../regza_config.yaml");

#[derive(Debug, Deserialize)]
struct ConfigFile {
    key_map: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Creds {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ip: Option<String>,
    pub port: u16,
    pub user_id: String,
    pub password: String,
}

impl Creds {
    pub fn target_host(&self) -> Option<&str> {
        self.host
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| self.ip.as_deref().filter(|s| !s.is_empty()))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CredsFile {
    pub creds: Creds,
}

pub fn normalize_host(raw_host: &str) -> String {
    let mut host = raw_host.trim();
    for prefix in ["https://", "http://"] {
        if host.len() >= prefix.len() && host[..prefix.len()].eq_ignore_ascii_case(prefix) {
            host = &host[prefix.len()..];
            break;
        }
    }
    host.trim_end_matches('/').to_string()
}

pub fn format_url_host(host: &str) -> String {
    if host.contains(':') && !(host.starts_with('[') && host.ends_with(']')) {
        format!("[{host}]")
    } else {
        host.to_string()
    }
}

pub fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|dir| dir.to_path_buf()))
}

/// Resolve an input file path when the user did not specify one explicitly:
/// 1. Current working directory
/// 2. Executable's directory
pub fn resolve_input_path(explicit: Option<&Path>, default_filename: &str) -> PathBuf {
    if let Some(p) = explicit {
        return p.to_path_buf();
    }
    let cwd_candidate = PathBuf::from(default_filename);
    if cwd_candidate.exists() {
        return cwd_candidate;
    }
    if let Some(dir) = exe_dir() {
        let exe_candidate = dir.join(default_filename);
        if exe_candidate.exists() {
            return exe_candidate;
        }
    }
    cwd_candidate
}

/// Resolve an output file path when the user did not specify one explicitly.
pub fn resolve_output_path(explicit: Option<&Path>, default_filename: &str) -> PathBuf {
    match explicit {
        Some(p) => p.to_path_buf(),
        None => PathBuf::from(default_filename),
    }
}

pub fn parse_key_map(content: &str, source_label: &str) -> Result<HashMap<String, String>> {
    let parsed: ConfigFile = serde_yaml::from_str(content).with_context(|| {
        format!("Invalid config format (expected a 'key_map' mapping): {source_label}")
    })?;
    Ok(parsed
        .key_map
        .into_iter()
        .map(|(k, v)| (k.to_lowercase(), v.to_uppercase()))
        .collect())
}

pub fn load_key_map(config_path: &Path) -> Result<HashMap<String, String>> {
    if !config_path.exists() {
        bail!("Config file not found: {}", config_path.display());
    }
    let content = fs::read_to_string(config_path)
        .with_context(|| format!("Failed to read config file: {}", config_path.display()))?;
    parse_key_map(&content, &config_path.display().to_string())
}

pub fn load_key_map_or_embedded(explicit: Option<&Path>) -> Result<HashMap<String, String>> {
    let config_path = resolve_input_path(explicit, DEFAULT_CONFIG_FILENAME);
    if explicit.is_some() || config_path.exists() {
        load_key_map(&config_path)
    } else {
        parse_key_map(EMBEDDED_CONFIG_YAML, "<embedded regza_config.yaml>")
    }
}

pub fn load_creds(creds_path: &Path, is_default: bool) -> Result<Creds> {
    if !creds_path.exists() {
        let hint = if is_default {
            "Run `regza_control pair` first to pair the TV.".to_string()
        } else {
            format!(
                "Run `regza_control pair -c {}` first to pair the TV.",
                creds_path.display()
            )
        };
        bail!(
            "Credentials file not found: {}\n{}",
            creds_path.display(),
            hint
        );
    }
    let content = fs::read_to_string(creds_path)
        .with_context(|| format!("Failed to read credentials file: {}", creds_path.display()))?;
    let parsed: CredsFile = serde_yaml::from_str(&content).with_context(|| {
        format!(
            "Invalid credentials format (expected a 'creds' mapping): {}",
            creds_path.display()
        )
    })?;
    Ok(parsed.creds)
}

pub fn save_creds(creds_path: &Path, creds: &Creds) -> Result<()> {
    if let Some(parent) = creds_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).with_context(|| {
                format!("Failed to create directory: {}", parent.display())
            })?;
        }
    }
    let wrapper = CredsFile {
        creds: creds.clone(),
    };
    let yaml = serde_yaml::to_string(&wrapper).context("Failed to serialize credentials YAML")?;
    fs::write(creds_path, yaml)
        .with_context(|| format!("Failed to write credentials file: {}", creds_path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_host() {
        assert_eq!(normalize_host("https://192.168.1.10/"), "192.168.1.10");
        assert_eq!(normalize_host("HTTP://regza.local///"), "regza.local");
        assert_eq!(normalize_host("  192.168.0.5  "), "192.168.0.5");
    }

    #[test]
    fn test_format_url_host() {
        assert_eq!(format_url_host("192.168.1.10"), "192.168.1.10");
        assert_eq!(format_url_host("fe80::1"), "[fe80::1]");
        assert_eq!(format_url_host("[fe80::1]"), "[fe80::1]");
    }

    #[test]
    fn test_load_existing_config_yaml() {
        let path = Path::new("regza_config.yaml");
        if path.exists() {
            let map = load_key_map(path).expect("should parse regza_config.yaml");
            assert_eq!(map.get("power").map(String::as_str), Some("40BF12"));
            assert_eq!(map.get("hdmi1").map(String::as_str), Some("40BE37"));
            assert_eq!(map.get("1").map(String::as_str), Some("40BF01"));
        }
    }

    #[test]
    fn test_creds_yaml_roundtrip_and_ip_fallback() {
        let yaml = "creds:\n  ip: 192.168.1.20\n  port: 4430\n  user_id: AA-BB-CC-DD-EE-01\n  password: secret\n";
        let parsed: CredsFile = serde_yaml::from_str(yaml).unwrap();
        assert_eq!(parsed.creds.target_host(), Some("192.168.1.20"));
        assert_eq!(parsed.creds.port, 4430);
    }
}
