pub use solar_common::config::{
    PerformanceConfig, PerformanceProfile, ShellEngine, SolarShellConfig, SurfaceProvider,
};

pub trait ShellEngineExt {
    fn display_title(&self) -> &'static str;
}

impl ShellEngineExt for ShellEngine {
    fn display_title(&self) -> &'static str {
        match self {
            ShellEngine::Noctalia => "Noctalia v5 (C++23 Native Wayland)",
            ShellEngine::Caelestia => "Caelestia (Quickshell QML)",
            ShellEngine::End4Pc => "end4-pC (Material 3 Expressive Quickshell)",
            ShellEngine::IiP3drovfx => "ii-p3drovfx (Material 3 Expressive + Dynamic Island)",
            ShellEngine::We10x => "We10X (Tanıdık Klasik Düzen)",
            ShellEngine::SolarNative => "SolarUI Native (Beta — Rust/wgpu + Win10X)",
        }
    }
}
