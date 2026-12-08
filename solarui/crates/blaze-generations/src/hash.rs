//! SHA-256 digest computation backed by `/usr/bin/sha256sum`.
//!
//! The workspace builds offline with locked dependencies (`--locked --offline`)
//! and without an external `sha2` crate, so digests are computed via direct
//! argv execution of `/usr/bin/sha256sum` (no shell invocation).

use std::io::Write;
use std::process::{Command, Stdio};

use crate::error::RegistryError;

const SHA256SUM_BIN: &str = "/usr/bin/sha256sum";

/// Computes the lowercase hex SHA-256 digest of `bytes` using `/usr/bin/sha256sum`.
pub fn sha256_bytes(bytes: &[u8]) -> Result<String, RegistryError> {
    let mut child = Command::new(SHA256SUM_BIN)
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| RegistryError::HashToolFailure(format!("spawn {SHA256SUM_BIN}: {err}")))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(bytes)
            .map_err(|err| RegistryError::HashToolFailure(format!("write stdin: {err}")))?;
        // Dropping `stdin` closes the pipe so sha256sum receives EOF before waiting.
    }

    let output = child
        .wait_with_output()
        .map_err(|err| RegistryError::HashToolFailure(format!("wait {SHA256SUM_BIN}: {err}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(RegistryError::HashToolFailure(format!(
            "{SHA256SUM_BIN} exited with {}: {}",
            output.status,
            stderr.trim()
        )));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let digest = stdout
        .split_whitespace()
        .next()
        .ok_or_else(|| RegistryError::HashToolFailure("empty stdout from sha256sum".into()))?;

    if digest.len() != 64 || !digest.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')) {
        return Err(RegistryError::HashToolFailure(format!(
            "unexpected digest output: {digest}"
        )));
    }

    Ok(digest.to_owned())
}
