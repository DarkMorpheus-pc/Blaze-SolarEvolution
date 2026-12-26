# SolarUI

Modular Wayland Desktop Environment and Multi-Shell Supervisor for Linux.

SolarUI is a modular Wayland desktop environment written in Rust that pairs a patched, hybrid floating-first **Niri 26.04** compositor configuration with five live-switchable desktop shell backends (`Noctalia`, `We10X`, `Caelestia`, `end4-pC`, and `ii-p3drovfx`). A unified Rust supervisor (`solar-shell` / `solar-core`) enforces single-shell ownership, Wayland input-mask hygiene, health checks, and automatic crash rollback without terminating active user applications.

---

## Architecture Overview

SolarUI operates on a multi-layer decoupled architecture:

1. Compositor Layer (Hybrid Floating-First Niri 26.04):
   - Unlike stock scrollable-tiling-only configurations, SolarUI opens standard windows **free-floating by default** (`open-floating true`) with server-side titlebars, Aero Snap, Snap Layouts (`Super+Z`), and minimize (`Super+Y`).
   - Pressing `Super+F` (or `Super+T`) toggles any focused window between free-floating mode and Niri's horizontal scrollable-tiling strip on demand.
2. Core Supervisor Layer (Rust):
   - `solar-core`: Manages window registration, session tracking, IPC dispatching, and state caching.
   - `solar-shell`: Desktop shell runtime supervisor controlling live hot-swapping across all five shell backends with single-shell ownership, `niri.kdl` / GTK snapshot restoration, health checks, and crash rollback. Also hosts Solar Omnibar and Blaze AI Motion (`Super+Space`).
   - `solar-session`: Wayland session bootstrap executable preparing runtime environment variables (`XDG_CURRENT_DESKTOP=SolarUI`, `QS_ICON_THEME`) and launching Niri with SolarUI configurations.
   - `solar-niri`: Asynchronous client implementation of the Niri IPC protocol (`0.0..=100.0` proportion scale).
   - `solar-common`: Shared data structures, configuration parsing, IPC event definitions, and hardware profiling utilities.
   - `solar-adapter`: Distribution and runtime detection utilities.
3. Live-Switchable Shell Engine Backends (5 Engines):
   - `noctalia`: Native C++ Wayland desktop shell providing floating top bar, application launcher, OSDs, and system tray integration.
   - `we10x`: Event-driven classic taskbar, desktop icons, and Start menu layout for users transitioning from traditional desktops, with one-click return to modern shells.
   - `caelestia`: Qt6/QML desktop shell with collapsible sidebars, media drawers, system monitors, and full Turkish (`CaelestiaQTranslator`) + English localization.
   - `end4-pc`: Material 3 Quickshell desktop shell with central search capsule, quick control center, calendar drawer, and analog/vector clock widgets.
   - `ii-p3drovfx`: Quickshell Material You desktop shell with dynamic icon theming (`ii-icon-pack`) and shared `BlazeClockFace.qml` lock screen integration.
4. Branding and Interception:
   - `libsolar_brand.so`: Optional lightweight `LD_PRELOAD` helper that harmonizes desktop identity labels inside SolarUI sessions.

---

## Target Operating Systems

SolarUI is built for Linux platforms supporting modern Wayland display servers:

- Fedora Linux: Fedora 40, 41, 42+ (Primary distribution platform for BlazeOS)
- Arch Linux / CachyOS: Full rolling-release support
- openSUSE: Tumbleweed / Slowroll
- Ubuntu / Debian: Debian 13 (Trixie)+, Ubuntu 24.04 LTS+ (Wayland session required)

Display Server Requirement: Native Wayland environment. X11 standalone compositor mode is not supported. Legacy X11 applications run seamlessly through XWayland / xwayland-satellite.

---

## System Requirements

### Minimum Hardware Requirements
- Processor: 64-bit dual-core x86_64 or ARM64 processor (1.8 GHz or faster)
- Memory: 2 GB RAM (SolarUI idle footprint is approximately 400 MB to 650 MB depending on shell engine)
- Graphics: GPU with OpenGL ES 3.0 or Vulkan 1.1 support
  - Intel HD Graphics 4000 series or newer
  - AMD GCN 1.0 (HD 7000) or newer
  - NVIDIA Kepler (GTX 600) or newer (open or proprietary driver with Wayland support)
- Storage: 1.5 GB free disk space for binaries, QML plugins, and default assets
- Display: 1024x768 display resolution

### Recommended Hardware Requirements
- Processor: Quad-core modern processor (Intel Core i3/i5/i7/i9 8th Gen+, AMD Ryzen 2000+)
- Memory: 4 GB RAM or more
- Graphics: Dedicated GPU with full Vulkan and Wayland DMA-BUF support
  - Intel UHD 620 / Iris Xe / Arc
  - AMD Radeon RX 400 series or newer
  - NVIDIA GeForce GTX 10 series or newer with driver version 555+
- Storage: 5 GB SSD storage
- Display: 1920x1080 (Full HD) or higher resolution with HiDPI / fractional scaling support

---

## Dependencies

### Build Dependencies
- Rust Toolchain: Rust 1.80+ (cargo, rustc)
- C/C++ Compilers: GCC 13+ or Clang 16+
- Build Systems: CMake 3.25+, Meson 1.2+, Ninja
- Libraries and Development Headers:
  - Wayland: wayland-client, wayland-server, wayland-protocols
  - Compositor and Display: libseat, libxkbcommon, libinput
  - GUI and Rendering: Pango, Cairo, EGL, OpenGL ES, Qt6 (Base, Declarative/QML)
  - Audio and Session: PipeWire, WirePlumber, systemd / elogind

### Distribution Package Installation Commands

#### Fedora / RHEL
```bash
sudo dnf install -y \
    cargo rust gcc gcc-c++ cmake meson ninja-build \
    wayland-devel wayland-protocols-devel libseat-devel \
    libxkbcommon-devel pango-devel cairo-devel \
    qt6-qtbase-devel qt6-qtdeclarative-devel \
    pipewire-devel pulseaudio-libs-devel
```

#### Arch Linux / CachyOS
```bash
sudo pacman -S --needed \
    rust gcc cmake meson ninja \
    wayland wayland-protocols libseat \
    libxkbcommon pango cairo \
    qt6-base qt6-declarative \
    pipewire libpulse
```

---

## Compilation and Installation

### 1. Clone the Repository
```bash
git clone https://github.com/DarkMorpheus-pc/SolarUI.git
cd SolarUI
```

### 2. Build Rust Workspace
Compile the core supervisor and session binaries:
```bash
cargo build --workspace --release
```

Run internal automated verification tests (40 tests):
```bash
cargo test --workspace --release
```

### 3. Build Branding Hook (Optional)
```bash
gcc -shared -fPIC -O2 -o libsolar_brand.so libsolar_brand.c -ldl
```

### 4. Install Binaries and System Data
Install the compiled binaries, configurations, and Wayland session files:

```bash
# Core binaries
sudo install -Dm755 target/release/solar-core /usr/bin/solar-core
sudo install -Dm755 target/release/solar-shell /usr/bin/solar-shell
sudo install -Dm755 target/release/solar-session /usr/bin/solar-session

# Session entry
sudo install -Dm644 data/solarui.desktop /usr/share/wayland-sessions/solarui.desktop

# Default configuration template
sudo mkdir -p /etc/solarui
sudo install -Dm644 data/niri.kdl /etc/solarui/niri.kdl

# Branding hook
sudo mkdir -p /usr/lib/solarui
sudo install -Dm755 libsolar_brand.so /usr/lib/solarui/libsolar_brand.so
```

---

## Usage and Operations

### Starting the Session
1. Display Manager: Select "SolarUI" from your display manager session list (SDDM or GDM).
2. TTY / Direct Execution:
   ```bash
   solar-session
   ```

### Managing Shell Engines
SolarUI features live switching between shell providers without restarting the compositor:

Switch between any of the 5 shell engines (`noctalia`, `we10x`, `caelestia`, `end4-pc`, `ii-p3drovfx`):
```bash
solar-shell switch noctalia
solar-shell switch we10x
solar-shell switch caelestia
solar-shell switch end4-pc
solar-shell switch ii-p3drovfx
```

Inspect Current Supervisor and Engine Status:
```bash
solar-shell status
```

### Shell Action Routing
SolarUI CLI provides unified actions mapped across whichever shell engine is currently running:

- Open Application Launcher:
  ```bash
  solar-shell route launcher
  ```
- Open Control Center:
  ```bash
  solar-shell route control-center
  ```
- Open Settings Panel:
  ```bash
  solar-shell route settings
  ```
- Open System Dashboard:
  ```bash
  solar-shell route dashboard
  ```
- Trigger Screen Lock:
  ```bash
  solar-shell route session
  ```

---

## Default Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| Mod + Space | Open Solar Omnibar / Application Search |
| Mod + G | Open Blaze GameZone (Gaming & Store Shell) |
| Mod + Return | Open Primary Terminal Emulator |
| Mod + Q | Close Focused Window |
| Mod + F | Maximize Focused Column |
| Mod + Shift + F | Toggle Fullscreen Window |
| Mod + S | Open Control Center |
| Mod + D | Toggle Dashboard |
| Mod + I | Open Desktop Settings |
| Mod + L | Lock Screen |
| Mod + Left / Right | Focus Adjacent Column |
| Mod + Up / Down | Focus Window Up / Down |
| Mod + Shift + Left / Right | Move Column Left / Right |
| Mod + 1 ... 5 | Switch to Workspace 1 to 5 |
| Mod + Shift + 1 ... 5 | Move Focused Window to Workspace 1 to 5 |
| Print | Interactive Screenshot Selection |

---

## Configuration Files

- Primary Compositor Configuration:
  - System default: `/etc/solarui/niri.kdl`
  - User override: `~/.config/solarui/niri.kdl` or `~/.config/niri/config.kdl`
- Shell Engine State & Supervisor Config:
  - Configuration: `~/.config/solarui/config.toml`
- Engine Selection: `desired_engine = "caelestia"` or `desired_engine = "noctalia"`
- Noctalia Settings:
  - `~/.local/state/noctalia/settings.toml`
- Caelestia Shell Settings:
  - `~/.config/quickshell/caelestia/`

---

## License

SolarUI is free software licensed under the GNU General Public License v3.0 or later (GPL-3.0-or-later). See the LICENSE file for details.

## Thanks and Contributions

SolarUI builds on and learns from the work of these open-source projects. Their names, licenses and upstream identities are preserved:

- [Noctalia](https://github.com/noctalia-dev/noctalia)
- [Caelestia Shell](https://github.com/caelestia-dots/shell)
- [end4-pC](https://github.com/pctrade/end4-pC)
- [illogical-impulse / dots-hyprland](https://github.com/end-4/dots-hyprland)
- [We10XOS-kde](https://github.com/yeyushengfan258/We10XOS-kde) & [We10X-icon-theme](https://github.com/yeyushengfan258/We10X-icon-theme)

---

## Independent Verification & Known Limitations

- **Workspace Test Verification:** Run `cargo test --workspace` to verify IPC parsing, shell transition snapshots, and supervisor state invariants locally.
- **Wayland-Only Session Scope:** SolarUI requires a Wayland session with Niri (`26.04+`). Standalone X11 window management is not supported; X11 applications run via `xwayland-satellite`.
- **External Shell Binaries & Portals:** Quickshell-based engines (`caelestia`, `end4-pc`, `ii-p3drovfx`, `we10x`) require Qt6 + Quickshell (`0.2.x+`) installed on the host, and WebRTC/Discord Wayland screen sharing on non-GNOME Fedora installations requires `xdg-desktop-portal-gnome` alongside `xdg-desktop-portal-gtk`.
