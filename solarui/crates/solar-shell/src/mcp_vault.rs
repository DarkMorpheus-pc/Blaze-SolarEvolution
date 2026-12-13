// ==============================================================================
// Blaze AI Motion — Secure MCP Credential Vault
// - Primary store: Freedesktop Secret Service (`/usr/bin/secret-tool`, stdin-only,
//   zero secrets ever passed in argv/ps)
// - Fallback store: atomic `0600` `O_NOFOLLOW` JSON at
//   `~/.config/solarui/blazeai_mcp_secrets.json` when no keyring daemon is unlocked
// - Strictly blocked from LLM tools (`workspace_agent.rs`, `agent_tools.rs`),
//   Time-Scrubber (`time_scrubber.rs`), and wiped on privacy purge (`ai_privacy.rs`)
// ==============================================================================

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

const SECRET_TOOL_BIN: &str = "/usr/bin/secret-tool";
const SECRET_SERVICE_ATTR: &str = "blazeai-mcp";
static VAULT_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct McpTokenRecord {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_at_unix: Option<i64>,
    #[serde(default = "default_token_type")]
    pub token_type: String,
    #[serde(default)]
    pub scopes: Vec<String>,
    /// `"oauth2"` or `"bearer"`
    #[serde(default = "default_auth_mode")]
    pub auth_mode: String,
    #[serde(default)]
    pub client_id: Option<String>,
}

fn default_token_type() -> String {
    "Bearer".to_string()
}

fn default_auth_mode() -> String {
    "bearer".to_string()
}

impl McpTokenRecord {
    pub fn bearer(token: impl Into<String>) -> Self {
        Self {
            access_token: token.into(),
            refresh_token: None,
            expires_at_unix: None,
            token_type: "Bearer".to_string(),
            scopes: Vec::new(),
            auth_mode: "bearer".to_string(),
            client_id: None,
        }
    }

    pub fn is_expired_within(&self, margin_secs: i64) -> bool {
        let Some(exp) = self.expires_at_unix else {
            return false;
        };
        let now = chrono::Utc::now().timestamp();
        now + margin_secs >= exp
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct FallbackVaultFile {
    #[serde(default)]
    tokens: BTreeMap<String, McpTokenRecord>,
}

#[derive(Debug, Clone)]
pub struct McpVault {
    fallback_path: PathBuf,
    use_secret_service: bool,
}

impl McpVault {
    pub fn default_fallback_path() -> PathBuf {
        solar_common::get_solar_config_dir().join("blazeai_mcp_secrets.json")
    }

    pub fn open_default() -> Self {
        Self {
            fallback_path: Self::default_fallback_path(),
            use_secret_service: secret_tool_available(),
        }
    }

    /// Deterministic constructor for tests or custom paths.
    pub fn open_in_file(fallback_path: PathBuf, use_secret_service: bool) -> Self {
        Self {
            fallback_path,
            use_secret_service,
        }
    }

    pub fn fallback_path(&self) -> &Path {
        &self.fallback_path
    }

    pub fn active_backend_label(&self) -> &'static str {
        if self.use_secret_service {
            "Freedesktop Secret Service (+ 0600 fallback)"
        } else {
            "Local 0600 O_NOFOLLOW Vault"
        }
    }

    pub fn save_token(&self, server_id: &str, record: &McpTokenRecord) -> Result<(), String> {
        let clean_id = sanitize_server_id(server_id)?;
        if record.access_token.trim().is_empty() {
            return Err("Access token cannot be empty".to_string());
        }
        let payload = serde_json::to_string(record).map_err(|e| format!("vault encode: {e}"))?;

        if self.use_secret_service && secret_tool_store(&clean_id, &payload).is_ok() {
            // Remove any stale fallback copy so credentials stay in Secret Service only
            let _ = self.remove_from_fallback_file(&clean_id);
            return Ok(());
        }

        self.save_to_fallback_file(&clean_id, record)
    }

    pub fn load_token(&self, server_id: &str) -> Result<Option<McpTokenRecord>, String> {
        let clean_id = sanitize_server_id(server_id)?;

        if self.use_secret_service {
            if let Ok(Some(raw)) = secret_tool_lookup(&clean_id) {
                if let Ok(rec) = serde_json::from_str::<McpTokenRecord>(&raw) {
                    if !rec.access_token.trim().is_empty() {
                        return Ok(Some(rec));
                    }
                }
            }
        }

        let file = self.read_fallback_file()?;
        Ok(file.tokens.get(&clean_id).cloned())
    }

    pub fn has_token(&self, server_id: &str) -> bool {
        self.load_token(server_id)
            .ok()
            .flatten()
            .is_some_and(|r| !r.access_token.trim().is_empty())
    }

    pub fn delete_token(&self, server_id: &str) -> Result<(), String> {
        let clean_id = sanitize_server_id(server_id)?;
        if self.use_secret_service {
            let _ = secret_tool_clear(&clean_id);
        }
        self.remove_from_fallback_file(&clean_id)
    }

    /// Clears all stored MCP credentials (used by KVKK privacy data wipe).
    pub fn clear_all(&self, known_server_ids: &[String]) -> Result<(), String> {
        if self.use_secret_service {
            for id in known_server_ids {
                if let Ok(clean) = sanitize_server_id(id) {
                    let _ = secret_tool_clear(&clean);
                }
            }
        }
        if let Ok(meta) = fs::symlink_metadata(&self.fallback_path) {
            if !meta.file_type().is_symlink() {
                let _ = fs::remove_file(&self.fallback_path);
            }
        }
        Ok(())
    }

    /// Wipes every MCP credential (Secret Service for all curated + saved servers, and the
    /// fallback file). Used by the KVKK privacy purge and the "delete saved keys" button.
    pub fn purge_everything_default() {
        let vault = Self::open_default();
        let mut ids: Vec<String> = crate::mcp_client::CURATED_MCP_CATALOG
            .iter()
            .map(|t| t.id.to_string())
            .collect();
        for s in crate::mcp_client::load_mcp_registry_from(&crate::mcp_client::default_mcp_config_path()).servers {
            if !ids.contains(&s.id) {
                ids.push(s.id);
            }
        }
        let _ = vault.clear_all(&ids);
    }

    fn read_fallback_file(&self) -> Result<FallbackVaultFile, String> {
        let meta = match fs::symlink_metadata(&self.fallback_path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(FallbackVaultFile::default());
            }
            Err(e) => return Err(format!("vault stat failed: {e}")),
        };
        if meta.file_type().is_symlink() || !meta.file_type().is_file() {
            return Err("Refusing to read symlinked MCP secret vault".to_string());
        }
        let mut f = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&self.fallback_path)
            .map_err(|e| format!("vault open failed: {e}"))?;
        let mut raw = String::new();
        Read::take(&mut f, 512 * 1024)
            .read_to_string(&mut raw)
            .map_err(|e| format!("vault read failed: {e}"))?;
        if raw.trim().is_empty() {
            return Ok(FallbackVaultFile::default());
        }
        serde_json::from_str(&raw).map_err(|e| format!("vault json parse failed: {e}"))
    }

    fn save_to_fallback_file(&self, clean_id: &str, record: &McpTokenRecord) -> Result<(), String> {
        let mut file = self.read_fallback_file().unwrap_or_default();
        file.tokens.insert(clean_id.to_string(), record.clone());
        self.write_fallback_file_atomic(&file)
    }

    fn remove_from_fallback_file(&self, clean_id: &str) -> Result<(), String> {
        if !self.fallback_path.exists() {
            return Ok(());
        }
        let mut file = self.read_fallback_file()?;
        if file.tokens.remove(clean_id).is_some() {
            self.write_fallback_file_atomic(&file)?;
        }
        Ok(())
    }

    fn write_fallback_file_atomic(&self, data: &FallbackVaultFile) -> Result<(), String> {
        if let Some(parent) = self.fallback_path.parent() {
            if let Ok(meta) = fs::symlink_metadata(parent) {
                if meta.file_type().is_symlink() {
                    return Err("Refusing to write inside symlinked config directory".to_string());
                }
            }
            fs::create_dir_all(parent).map_err(|e| format!("vault mkdir failed: {e}"))?;
            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        }
        if let Ok(meta) = fs::symlink_metadata(&self.fallback_path) {
            if meta.file_type().is_symlink() {
                return Err("Refusing to overwrite symlinked MCP secret vault".to_string());
            }
        }

        let json = serde_json::to_vec_pretty(data).map_err(|e| format!("vault encode: {e}"))?;
        let seq = VAULT_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_name = format!(
            ".blazeai_mcp_secrets.{}.{}.tmp",
            std::process::id(),
            seq
        );
        let tmp_path = self
            .fallback_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(tmp_name);

        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&tmp_path)
            .map_err(|e| format!("vault tmp create failed: {e}"))?;
        f.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("vault chmod failed: {e}"))?;
        if let Err(e) = f.write_all(&json).and_then(|_| f.sync_all()) {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("vault write failed: {e}"));
        }
        drop(f);

        if let Err(e) = fs::rename(&tmp_path, &self.fallback_path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("vault atomic rename failed: {e}"));
        }
        let _ = fs::set_permissions(&self.fallback_path, fs::Permissions::from_mode(0o600));
        Ok(())
    }
}

pub fn sanitize_server_id(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err("MCP server ID must be 1..64 characters".to_string());
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
    {
        return Err(format!(
            "Invalid MCP server ID '{}': only [a-z0-9_-] allowed",
            trimmed
        ));
    }
    Ok(trimmed)
}

fn secret_tool_available() -> bool {
    Path::new(SECRET_TOOL_BIN).is_file()
        && std::env::var("DBUS_SESSION_BUS_ADDRESS")
            .ok()
            .is_some_and(|v| !v.trim().is_empty())
}

fn secret_tool_store(server_id: &str, secret_json: &str) -> Result<(), String> {
    let label = format!("BlazeAI MCP ({})", server_id);
    let mut child = Command::new(SECRET_TOOL_BIN)
        .args([
            "store",
            "--label",
            &label,
            "service",
            SECRET_SERVICE_ATTR,
            "server",
            server_id,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("secret-tool spawn: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(secret_json.as_bytes())
            .map_err(|e| format!("secret-tool stdin: {e}"))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("secret-tool wait: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn secret_tool_lookup(server_id: &str) -> Result<Option<String>, String> {
    let out = Command::new(SECRET_TOOL_BIN)
        .args(["lookup", "service", SECRET_SERVICE_ATTR, "server", server_id])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("secret-tool lookup: {e}"))?;
    if out.status.success() {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if s.is_empty() {
            Ok(None)
        } else {
            Ok(Some(s))
        }
    } else {
        Ok(None)
    }
}

fn secret_tool_clear(server_id: &str) -> Result<(), String> {
    let _ = Command::new(SECRET_TOOL_BIN)
        .args(["clear", "service", SECRET_SERVICE_ATTR, "server", server_id])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    #[test]
    fn fallback_vault_persists_0600_and_rejects_symlinks() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_path = tmp.path().join("solarui").join("blazeai_mcp_secrets.json");
        let vault = McpVault::open_in_file(vault_path.clone(), false);

        assert!(!vault.has_token("github"));
        let rec = McpTokenRecord {
            access_token: "gho_test_token_12345".to_string(),
            refresh_token: Some("ghr_refresh_999".to_string()),
            expires_at_unix: Some(4_102_444_800),
            token_type: "Bearer".to_string(),
            scopes: vec!["repo".to_string()],
            auth_mode: "oauth2".to_string(),
            client_id: Some("blaze-client".to_string()),
        };
        vault.save_token("github", &rec).unwrap();

        let mode = fs::metadata(&vault_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "MCP vault file must be 0600");

        let loaded = vault.load_token("github").unwrap().unwrap();
        assert_eq!(loaded, rec);
        assert!(vault.has_token("github"));
        assert!(!loaded.is_expired_within(60));

        vault.delete_token("github").unwrap();
        assert!(!vault.has_token("github"));

        // Symlink protection: refuse both reading and writing through a symlink
        let evil_target = tmp.path().join("victim.txt");
        fs::write(&evil_target, "keep-me").unwrap();
        let sym_vault = tmp.path().join("sym_secrets.json");
        symlink(&evil_target, &sym_vault).unwrap();
        let v_sym = McpVault::open_in_file(sym_vault, false);
        assert!(v_sym.load_token("github").is_err());
        assert!(v_sym.save_token("github", &rec).is_err());
        assert_eq!(fs::read_to_string(&evil_target).unwrap(), "keep-me");
    }

    #[test]
    fn sanitize_server_id_blocks_path_traversal_and_metachars() {
        assert_eq!(sanitize_server_id("GitHub").unwrap(), "github");
        assert_eq!(sanitize_server_id("my_mcp-1").unwrap(), "my_mcp-1");
        assert!(sanitize_server_id("../evil").is_err());
        assert!(sanitize_server_id("a; rm -rf /").is_err());
        assert!(sanitize_server_id("").is_err());
    }
}
