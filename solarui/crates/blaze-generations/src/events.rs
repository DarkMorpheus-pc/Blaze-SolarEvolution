//! Append-only, SHA-256 hash-chained audit event log (`events.jsonl`).

use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::error::RegistryError;
use crate::hash::sha256_bytes;
use crate::manifest::GenerationStatus;

/// Genesis `prev_hash` for `seq == 1` (64 lowercase hex zeroes).
pub const GENESIS_HASH: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";

/// Permitted event kinds stored in `events.jsonl`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Create,
    Transition,
    Rollback,
    Pin,
    Unpin,
    LayoutChange,
}

/// Canonical event payload hashed into `entry_hash` (excludes `entry_hash`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonicalEventBody {
    pub seq: u64,
    pub timestamp: String,
    pub kind: EventKind,
    pub generation_id: Option<String>,
    pub from_status: Option<GenerationStatus>,
    pub to_status: Option<GenerationStatus>,
    pub from_generation_id: Option<String>,
    pub to_generation_id: Option<String>,
    pub detail: Option<String>,
    pub prev_hash: String,
}

/// Input arguments for appending a new event record.
#[derive(Debug, Clone)]
pub struct NewEvent<'a> {
    pub kind: EventKind,
    pub generation_id: Option<&'a str>,
    pub from_status: Option<GenerationStatus>,
    pub to_status: Option<GenerationStatus>,
    pub from_generation_id: Option<&'a str>,
    pub to_generation_id: Option<&'a str>,
    pub detail: Option<&'a str>,
}

/// Persisted line record in `events.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenerationEvent {
    pub seq: u64,
    pub timestamp: String,
    pub kind: EventKind,
    pub generation_id: Option<String>,
    pub from_status: Option<GenerationStatus>,
    pub to_status: Option<GenerationStatus>,
    pub from_generation_id: Option<String>,
    pub to_generation_id: Option<String>,
    pub detail: Option<String>,
    pub prev_hash: String,
    pub entry_hash: String,
}

impl GenerationEvent {
    /// Extracts the canonical body used for SHA-256 verification.
    pub fn canonical_body(&self) -> CanonicalEventBody {
        CanonicalEventBody {
            seq: self.seq,
            timestamp: self.timestamp.clone(),
            kind: self.kind,
            generation_id: self.generation_id.clone(),
            from_status: self.from_status,
            to_status: self.to_status,
            from_generation_id: self.from_generation_id.clone(),
            to_generation_id: self.to_generation_id.clone(),
            detail: self.detail.clone(),
            prev_hash: self.prev_hash.clone(),
        }
    }
}

/// Verifies every line and hash link in `events.jsonl`, returning `(event_count, last_hash)`.
pub fn verify_events_chain(events_path: &Path) -> Result<(u64, String), RegistryError> {
    if !events_path.exists() {
        return Ok((0, GENESIS_HASH.to_owned()));
    }

    let file = File::open(events_path)?;
    let reader = BufReader::new(file);

    let mut expected_seq: u64 = 1;
    let mut expected_prev = GENESIS_HASH.to_owned();
    let mut count: u64 = 0;

    for (idx, line_res) in reader.lines().enumerate() {
        let line_no = idx + 1;
        let line = line_res?;
        if line.trim().is_empty() {
            return Err(RegistryError::EventChainBroken {
                line: line_no,
                seq: expected_seq,
                reason: "unexpected blank line in events.jsonl".into(),
            });
        }

        let event: GenerationEvent =
            serde_json::from_str(&line).map_err(|err| RegistryError::EventChainBroken {
                line: line_no,
                seq: expected_seq,
                reason: format!("invalid event JSON: {err}"),
            })?;

        if event.seq != expected_seq {
            return Err(RegistryError::EventChainBroken {
                line: line_no,
                seq: event.seq,
                reason: format!("expected seq {expected_seq}, found {}", event.seq),
            });
        }

        if event.prev_hash != expected_prev {
            return Err(RegistryError::EventChainBroken {
                line: line_no,
                seq: event.seq,
                reason: "prev_hash does not match previous entry_hash".into(),
            });
        }

        let canonical_bytes = serde_json::to_vec(&event.canonical_body()).map_err(|err| {
            RegistryError::Validation(format!("serialize canonical event body: {err}"))
        })?;
        let computed = sha256_bytes(&canonical_bytes)?;
        if computed != event.entry_hash {
            return Err(RegistryError::EventChainBroken {
                line: line_no,
                seq: event.seq,
                reason: "entry_hash mismatch (record modified)".into(),
            });
        }

        expected_prev = event.entry_hash;
        expected_seq += 1;
        count += 1;
    }

    Ok((count, expected_prev))
}

/// Pre-verified, pre-hashed event ready to be appended once state files persist.
#[derive(Debug, Clone)]
pub struct PreparedEvent {
    pub event: GenerationEvent,
    encoded_line: String,
}

/// Verifies `events.jsonl`, builds the next hash-chained event, and computes SHA-256
/// before any state files (`manifest.json` / `registry.json`) are mutated.
pub fn prepare_event(
    events_path: &Path,
    input: NewEvent<'_>,
) -> Result<PreparedEvent, RegistryError> {
    let (count, prev_hash) = verify_events_chain(events_path)?;
    let seq = count + 1;
    let timestamp = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);

    let body = CanonicalEventBody {
        seq,
        timestamp: timestamp.clone(),
        kind: input.kind,
        generation_id: input.generation_id.map(str::to_owned),
        from_status: input.from_status,
        to_status: input.to_status,
        from_generation_id: input.from_generation_id.map(str::to_owned),
        to_generation_id: input.to_generation_id.map(str::to_owned),
        detail: input.detail.map(str::to_owned),
        prev_hash: prev_hash.clone(),
    };

    let canonical_bytes = serde_json::to_vec(&body)
        .map_err(|err| RegistryError::Validation(format!("serialize event body: {err}")))?;
    let entry_hash = sha256_bytes(&canonical_bytes)?;

    let event = GenerationEvent {
        seq: body.seq,
        timestamp: body.timestamp,
        kind: body.kind,
        generation_id: body.generation_id,
        from_status: body.from_status,
        to_status: body.to_status,
        from_generation_id: body.from_generation_id,
        to_generation_id: body.to_generation_id,
        detail: body.detail,
        prev_hash: body.prev_hash,
        entry_hash,
    };

    let mut encoded_line = serde_json::to_string(&event)
        .map_err(|err| RegistryError::Validation(format!("serialize event line: {err}")))?;
    encoded_line.push('\n');

    Ok(PreparedEvent {
        event,
        encoded_line,
    })
}

/// Writes a prepared event line to `events.jsonl` and syncs file + parent directory.
pub fn commit_prepared_event(
    events_path: &Path,
    prepared: PreparedEvent,
) -> Result<GenerationEvent, RegistryError> {
    if let Some(parent) = events_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(events_path)?;
    file.write_all(prepared.encoded_line.as_bytes())?;
    file.sync_all()?;

    if let Some(parent) = events_path.parent() {
        let dir = File::open(parent)?;
        dir.sync_all()?;
    }

    Ok(prepared.event)
}

/// Appends a validated, hash-chained event line to `events.jsonl`.
/// Caller must hold the exclusive registry lock.
pub fn append_event(events_path: &Path, input: NewEvent<'_>) -> Result<GenerationEvent, RegistryError> {
    let prepared = prepare_event(events_path, input)?;
    commit_prepared_event(events_path, prepared)
}
