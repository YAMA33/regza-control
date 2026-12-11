use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_PORT: u16 = 4430;
pub const DEFAULT_CREDS_FILENAME: &str = "regza_creds.yaml";
pub const DEFAULT_CONFIG_FILENAME: &str = "regza_config.yaml";
pub const DEFAULT_TARGET_NAME: &str = "default";
pub const EMBEDDED_CONFIG_YAML: &str = include_str!("../regza_config.yaml");

#[derive(Debug, Deserialize)]
struct ConfigFile {
    key_map: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Creds {
    pub host: String,
    pub port: u16,
    pub user_id: String,
    pub password: String,
}

impl Creds {
    pub fn target_host(&self) -> Option<&str> {
        let trimmed = self.host.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CredsFile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    pub targets: BTreeMap<String, Creds>,
}

impl CredsFile {
    pub fn effective_default_name(&self) -> Option<&str> {
        if let Some(def) = self
            .default
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && self.targets.contains_key(def)
        {
            return Some(def);
        }
        if self.targets.len() == 1 {
            return self.targets.keys().next().map(String::as_str);
        }
        None
    }

    pub fn select_target(&self, requested: Option<&str>) -> Result<(&str, &Creds)> {
        if self.targets.is_empty() {
            bail!(
                "No paired TV targets found in credentials file. Run `regza_control pair` first."
            );
        }

        if let Some(raw) = requested.map(str::trim).filter(|s| !s.is_empty()) {
            if let Some((name, creds)) = self.targets.get_key_value(raw) {
                return Ok((name.as_str(), creds));
            }
            let available: Vec<&str> = self.targets.keys().map(String::as_str).collect();
            bail!(
                "Unknown target '{}'. Available targets: {}",
                raw,
                available.join(", ")
            );
        }

        if let Some(def) = self
            .default
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if let Some((name, creds)) = self.targets.get_key_value(def) {
                return Ok((name.as_str(), creds));
            }
            let available: Vec<&str> = self.targets.keys().map(String::as_str).collect();
            bail!(
                "Default target '{}' was not found in credentials file. Set a valid default with `regza_control target default <TARGET>` or specify `-t <TARGET>`. Available targets: {}",
                def,
                available.join(", ")
            );
        }

        if self.targets.len() == 1 {
            let (name, creds) = self.targets.iter().next().unwrap();
            return Ok((name.as_str(), creds));
        }

        let available: Vec<&str> = self.targets.keys().map(String::as_str).collect();
        bail!(
            "Multiple targets exist and no default target is configured. Specify `-t <TARGET>` or run `regza_control target default <TARGET>`. Available targets: {}",
            available.join(", ")
        );
    }

    pub fn upsert_target(&mut self, target_name: String, creds: Creds, set_default: bool) {
        let should_set_default = set_default
            || self
                .default
                .as_deref()
                .map(|d| !self.targets.contains_key(d))
                .unwrap_or(true);

        self.targets.insert(target_name.clone(), creds);
        if should_set_default {
            self.default = Some(target_name);
        }
    }

    pub fn set_default_target(&mut self, target_name: &str) -> Result<()> {
        if !self.targets.contains_key(target_name) {
            let available: Vec<&str> = self.targets.keys().map(String::as_str).collect();
            if available.is_empty() {
                bail!("Unknown target '{target_name}'. No targets are registered.");
            }
            bail!(
                "Unknown target '{target_name}'. Available targets: {}",
                available.join(", ")
            );
        }
        self.default = Some(target_name.to_string());
        Ok(())
    }

    /// Removes the specified target. Returns the removed Creds and, if the default
    /// target changed as a result, the new default target (`Some(Some(new))` or `Some(None)`).
    pub fn remove_target(&mut self, target_name: &str) -> Result<(Creds, Option<Option<String>>)> {
        let Some(removed) = self.targets.remove(target_name) else {
            let available: Vec<&str> = self.targets.keys().map(String::as_str).collect();
            if available.is_empty() {
                bail!("Unknown target '{target_name}'. No targets are registered.");
            }
            bail!(
                "Unknown target '{target_name}'. Available targets: {}",
                available.join(", ")
            );
        };

        let default_changed = if self.default.as_deref() == Some(target_name) {
            let next_default = self.targets.keys().next().cloned();
            self.default = next_default.clone();
            Some(next_default)
        } else {
            None
        };

        Ok((removed, default_changed))
    }
}

pub fn validate_target_name(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("Target name must not be empty.");
    }
    if trimmed.chars().any(|c| c.is_control()) {
        bail!("Target name must not contain control characters.");
    }
    Ok(trimmed.to_string())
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

pub fn load_creds_file(creds_path: &Path, is_default: bool) -> Result<CredsFile> {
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
    let parsed: CredsFile = serde_yaml::from_str(content.trim_start_matches('\u{feff}'))
        .with_context(|| {
            format!(
                "Invalid credentials format (expected a 'targets' mapping): {}",
                creds_path.display()
            )
        })?;
    Ok(parsed)
}

pub fn load_creds_file_optional(creds_path: &Path) -> Result<CredsFile> {
    if !creds_path.exists() {
        return Ok(CredsFile::default());
    }
    load_creds_file(creds_path, false)
}

pub fn save_creds_file(creds_path: &Path, creds_file: &CredsFile) -> Result<()> {
    if let Some(parent) = creds_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create directory: {}", parent.display()))?;
    }
    let yaml = serde_yaml::to_string(creds_file).context("Failed to serialize credentials YAML")?;
    fs::write(creds_path, yaml)
        .with_context(|| format!("Failed to write credentials file: {}", creds_path.display()))?;
    Ok(())
}

pub fn upsert_target_in_file(
    creds_path: &Path,
    target_name: &str,
    creds: Creds,
    set_default: bool,
) -> Result<CredsFile> {
    let name = validate_target_name(target_name)?;
    let mut file = load_creds_file_optional(creds_path)?;
    file.upsert_target(name, creds, set_default);
    save_creds_file(creds_path, &file)?;
    Ok(file)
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
    fn test_creds_file_multi_target_roundtrip_and_selection() {
        let yaml = "\
default: living
targets:
  living:
    host: 192.168.1.10
    port: 4430
    user_id: AA-BB-CC-DD-EE-01
    password: secret1
  bedroom:
    host: 192.168.1.11
    port: 4430
    user_id: AA-BB-CC-DD-EE-02
    password: secret2
";
        let mut parsed: CredsFile = serde_yaml::from_str(yaml).unwrap();

        let (name, creds) = parsed.select_target(None).unwrap();
        assert_eq!(name, "living");
        assert_eq!(creds.target_host(), Some("192.168.1.10"));

        let (name, creds) = parsed.select_target(Some("bedroom")).unwrap();
        assert_eq!(name, "bedroom");
        assert_eq!(creds.target_host(), Some("192.168.1.11"));

        assert!(parsed.select_target(Some("unknown")).is_err());

        // Switch default
        parsed.set_default_target("bedroom").unwrap();
        assert_eq!(parsed.select_target(None).unwrap().0, "bedroom");
        assert!(parsed.set_default_target("missing").is_err());

        // Remove default target -> reassigns default to remaining target
        let (_, default_changed) = parsed.remove_target("bedroom").unwrap();
        assert_eq!(default_changed, Some(Some("living".to_string())));
        assert_eq!(parsed.default.as_deref(), Some("living"));

        // Remove last target -> default becomes None
        let (_, default_changed) = parsed.remove_target("living").unwrap();
        assert_eq!(default_changed, Some(None));
        assert_eq!(parsed.default, None);
        assert!(parsed.targets.is_empty());
    }

    #[test]
    fn test_creds_file_upsert_and_single_target_default() {
        let mut file = CredsFile::default();
        file.upsert_target(
            "living".to_string(),
            Creds {
                host: "192.168.1.10".to_string(),
                port: 4430,
                user_id: "AA-BB-CC-DD-EE-01".to_string(),
                password: "pw1".to_string(),
            },
            false,
        );
        assert_eq!(file.default.as_deref(), Some("living"));

        file.upsert_target(
            "bedroom".to_string(),
            Creds {
                host: "192.168.1.11".to_string(),
                port: 4430,
                user_id: "AA-BB-CC-DD-EE-02".to_string(),
                password: "pw2".to_string(),
            },
            false,
        );
        // Existing valid default is preserved unless set_default = true
        assert_eq!(file.default.as_deref(), Some("living"));

        file.upsert_target(
            "office".to_string(),
            Creds {
                host: "192.168.1.12".to_string(),
                port: 4430,
                user_id: "AA-BB-CC-DD-EE-03".to_string(),
                password: "pw3".to_string(),
            },
            true,
        );
        assert_eq!(file.default.as_deref(), Some("office"));
    }

    #[test]
    fn test_creds_file_rejects_old_single_creds_format() {
        let legacy_yaml = "\
creds:
  host: 192.168.1.20
  port: 4430
  user_id: AA-BB-CC-DD-EE-01
  password: secret
";
        assert!(serde_yaml::from_str::<CredsFile>(legacy_yaml).is_err());
    }

    #[test]
    fn test_validate_target_name() {
        assert_eq!(validate_target_name("  living  ").unwrap(), "living");
        assert_eq!(validate_target_name("リビング").unwrap(), "リビング");
        assert!(validate_target_name("").is_err());
        assert!(validate_target_name("   ").is_err());
        assert!(validate_target_name("a\nb").is_err());
    }
}
