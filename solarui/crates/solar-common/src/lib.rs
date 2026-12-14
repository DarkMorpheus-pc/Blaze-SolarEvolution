pub mod commands;
pub mod config;
pub mod events;
pub mod freeze_guard;
pub mod hardware;
pub mod i18n;
pub mod ipc;
pub mod layered;
pub mod lock_clock;
pub mod minimized;
pub mod paths;
pub mod persistence;
pub mod quickshell;
pub mod session_health;
pub mod sha256;
pub mod theme;

pub use commands::*;
pub use config::*;
pub use events::*;
pub use hardware::*;
pub use i18n::*;
pub use layered::*;
pub use minimized::*;
pub use paths::*;
pub use quickshell::*;
pub use theme::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_serialization() {
        let event = SolarEvent::Network(NetworkStatus {
            is_connected: true,
            is_wifi: true,
            ssid: Some("BlazeNet_5G".to_string()),
            signal_strength: 85,
            ip_address: Some("192.168.1.50".to_string()),
        });

        let json = serde_json::to_string(&event).expect("Serialization failed");
        let deserialized: SolarEvent = serde_json::from_str(&json).expect("Deserialization failed");
        assert_eq!(event, deserialized);
    }
}
