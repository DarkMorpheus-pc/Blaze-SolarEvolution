// ==============================================================================
// Blaze FireBond — FireSync (Encrypted SharePlay) & Screen-Share Signaling
// ==============================================================================
// - Clock-compensated synchronized playback state (play/pause/seek/rate) across
//   paired BlazeOS desktop + phone sessions with deterministic conflict resolution.
// - Encrypted WebRTC/PipeWire screen-share signaling envelopes over Lane::MediaSignaling.
// ==============================================================================

use serde::{Deserialize, Serialize};
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FireSyncState {
    pub session_id: String,
    pub media_id: String,
    pub title: String,
    pub playing: bool,
    pub position_ms: u64,
    pub playback_rate: f64,
    pub author_peer_id: String,
    pub updated_at_ms: i64,
    pub revision: u64,
}

impl FireSyncState {
    /// Estimates the true playback position at `now_ms`, applying RTT/clock offset compensation
    /// so paused/playing peers stay frame-aligned within tens of milliseconds.
    pub fn estimate_position_at(&self, now_ms: i64, peer_clock_offset_ms: i64) -> u64 {
        if !self.playing {
            return self.position_ms;
        }
        let adjusted_now = now_ms.saturating_add(peer_clock_offset_ms);
        let elapsed = adjusted_now.saturating_sub(self.updated_at_ms).max(0) as f64;
        let rate = self.playback_rate.clamp(0.25, 4.0);
        let delta = (elapsed * rate).round() as u64;
        self.position_ms.saturating_add(delta)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ScreenShareSignal {
    Offer {
        stream_id: String,
        sdp: String,
        width: u32,
        height: u32,
        fps: u32,
        codec: String,
    },
    Answer {
        stream_id: String,
        sdp: String,
    },
    IceCandidate {
        stream_id: String,
        candidate: String,
        sdp_mid: String,
    },
    Stop {
        stream_id: String,
        reason: String,
    },
}

/// Deterministic Last-Write-Wins merge ordered by `(revision, updated_at_ms, author_peer_id)`.
pub fn merge_firesync_state(
    current: Option<&FireSyncState>,
    incoming: &FireSyncState,
) -> (FireSyncState, bool) {
    match current {
        None => (incoming.clone(), true),
        Some(cur) => {
            if incoming.session_id != cur.session_id {
                return (incoming.clone(), true);
            }
            let incoming_newer = (
                incoming.revision,
                incoming.updated_at_ms,
                incoming.author_peer_id.as_str(),
            ) > (
                cur.revision,
                cur.updated_at_ms,
                cur.author_peer_id.as_str(),
            );
            if incoming_newer {
                (incoming.clone(), true)
            } else {
                (cur.clone(), false)
            }
        }
    }
}

/// Best-effort MPRIS2 local player sync via `playerctl` when a remote FireSync command arrives.
pub fn apply_mpris_sync(state: &FireSyncState, now_ms: i64, clock_offset_ms: i64) {
    let target_secs = (state.estimate_position_at(now_ms, clock_offset_ms) as f64) / 1000.0;
    let _ = Command::new("playerctl")
        .args(["position", &format!("{:.2}", target_secs)])
        .status();
    let verb = if state.playing { "play" } else { "pause" };
    let _ = Command::new("playerctl").arg(verb).status();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn firesync_estimates_drift_compensated_position_and_merges_deterministically() {
        let s1 = FireSyncState {
            session_id: "watch-1".to_string(),
            media_id: "movie-42".to_string(),
            title: "Blaze Trailer".to_string(),
            playing: true,
            position_ms: 10_000,
            playback_rate: 1.0,
            author_peer_id: "phone-a".to_string(),
            updated_at_ms: 1_000_000,
            revision: 1,
        };
        // 2500ms elapsed with -50ms clock offset -> 12450ms
        assert_eq!(s1.estimate_position_at(1_002_500, -50), 12_450);

        let s_stale = FireSyncState {
            revision: 0,
            position_ms: 500,
            ..s1.clone()
        };
        let (merged_keep, changed_keep) = merge_firesync_state(Some(&s1), &s_stale);
        assert!(!changed_keep);
        assert_eq!(merged_keep.revision, 1);

        let s_pause = FireSyncState {
            playing: false,
            position_ms: 12_500,
            updated_at_ms: 1_002_600,
            revision: 2,
            ..s1.clone()
        };
        let (merged_new, changed_new) = merge_firesync_state(Some(&s1), &s_pause);
        assert!(changed_new);
        assert!(!merged_new.playing);
        assert_eq!(merged_new.estimate_position_at(1_050_000, 0), 12_500);
    }
}
