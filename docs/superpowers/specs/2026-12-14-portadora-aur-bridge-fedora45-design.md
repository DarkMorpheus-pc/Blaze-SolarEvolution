# Portadora AUR Bridge & Compatibility Isolation Layer (Fedora 45 Edition) — Design Document

**Date:** 2026-12-14  
**Target Release:** Blaze SolarEvolution 5.10.1 (Fedora 45 + DNF5/RPM)  
**Status:** Approved architecture (`.blz` excluded — scoped strictly to Blaze SolarEvolution Fedora 45)

---

## 1. Intent & Why

Bring safe, curated access to the Arch User Repository (AUR) onto **Blaze SolarEvolution (Fedora 45)** without polluting the host RPM database, triggering SELinux denials, or risking host compromise from arbitrary `PKGBUILD` Bash scripts.

Portadora is built as a **standalone, cross-distro-clean Rust crate + CLI (`portadora`) + machine-readable `--json` API + native GTK4 GUI (`solar-shell portadora`)** so:
- Users get a fast, native desktop experience inside BlazeOS 5.10.1 immediately.
- FireHub (Electron) and Blaze AI Motion can invoke `portadora --json ...` with zero coupling.
- The Universal IR layer stays cleanly decoupled from Fedora RPM so Blaze Universe (`.blz`, in its own repository) can add a separate backend later without rewriting the core.

---

## 2. Goals, Non-Goals, and Anti-Goals

### Goals
- **AUR RPC v5 + Snapshot Client:** Cached, rate-limited search/info via `https://aur.archlinux.org/rpc/v5/...` plus Git snapshot tarball fetch (`https://aur.archlinux.org/cgit/aur.git/snapshot/<pkgbase>.tar.gz`) to inspect real `.SRCINFO`, `PKGBUILD`, and `.install` files.
- **Zero Host Bash Execution of Raw `PKGBUILD`s:** Parse `.SRCINFO` declaratively and statically analyze `PKGBUILD` + `.install` purely in Rust — NEVER `source` or execute an AUR `PKGBUILD` on the host.
- **Deterministic Security & Audit Engine (AI has ZERO security authority):**
  - Source Integrity: URL scheme allowlist (`https://`, `git+https://`), checksum presence (`sha256sums`/`sha512sums`/`b2sums`), `SKIP` detection, `.SRCINFO` ↔ `PKGBUILD` drift check (`pkgname`, `pkgver`, `source`, `depends` mismatch).
  - Static Analysis: Flag `curl|sh`, `wget|bash`, `eval`, `base64 -d | sh`, `sudo`/`su`/`pkexec`, writes to `/etc`, `/boot`, `/usr/lib/systemd`, `~/.ssh`, `~/.gnupg`, `.blaze-signing`, hidden background daemons, and privileged `.install` scriptlets.
  - Critical Security Veto: Any `Critical` security finding forces verdict **`Rejected`** regardless of Portability Score (`0–100`).
- **Arch → Fedora 45 Dependency Translation DB:** Curated embedded TOML mapping table (Arch package -> Fedora 45 runtime/devel RPM provides, e.g., `openssl` -> `openssl-libs`/`openssl-devel`, `gtk3` -> `gtk3`/`gtk3-devel`, `libx11` -> `libX11`, `qt6-base` -> `qt6-qtbase`, etc.) + live `dnf5 repoquery --whatprovides` resolution.
- **Pure-Rust ELF Runtime Discovery Engine:** Bounded binary ELF64 inspector reading `e_machine`, `PT_INTERP`, `DT_NEEDED`, `DT_RPATH`, `DT_RUNPATH` directly in Rust (no fragile external dependencies; optional `readelf -V` check for `GLIBC_*` symbol floors against host `ldd --version`) to detect missing shared libraries and ABI mismatches before launch.
- **Portability Score (`0–100`) + Honest 3-Tier Verdict:** `Portable` | `Needs Review` | `Rejected`, with itemized per-stage evidence (`Metadata`, `Dependencies`, `Build Instructions`, `Security Audit`, `ELF/ABI Discovery`).
- **Hybrid Dual-Strategy Compatibility Isolation Layer (CIL) under `~/.local/share/portadora/` (Rootless, SELinux-Clean, Btrfs Rollback-Safe):**
  - Directory layout (zero root, zero `/apps`, zero SELinux `default_t` violations, automatically excluded from Btrfs root rollback because it resides in `$HOME`):
    - `~/.local/share/portadora/apps/<pkg>/{versions/<ver>,current,data/{config,share,cache}}`
    - `~/.local/share/portadora/sandboxes/<pkg>/` (isolated per-app `HOME`/XDG data for Arch OCI strategy)
    - `~/.local/share/portadora/registry.json` (atomic installed-package manifest + provenance + SHA-256)
    - `~/.local/share/portadora/cache/` (RPC + snapshot cache)
    - `~/.local/bin/portadora-<cmd>` (generated `bwrap` / `podman` launcher wrappers)
    - `~/.local/share/applications/portadora-<pkg>.desktop` (desktop integration with isolated `XDG_DATA_HOME`/`XDG_CONFIG_HOME` so Portadora apps NEVER collide with Flatpak or native RPM apps like Steam/Discord)
  - **Strategy A — Native Isolated Install (+ optional `--emit-rpm-spec`):** For declarative `-bin`, AppImage, archive, Cargo/Go/CMake/Meson packages with compatible host ELF ABI: fetches verified sources, verifies SHA-256/SHA-512 checksums, extracts or builds inside a throwaway **rootless `podman` container with `--network=none` during build**, inspects resulting ELF binaries with Runtime Discovery, installs into `versions/<ver>` + atomic `current` symlink, and creates a `bwrap` launcher with private `XDG_CONFIG_HOME` / `XDG_DATA_HOME`. Also supports `portadora emit-spec <pkg>` to export a clean Fedora 45 RPM `.spec` file.
  - **Strategy B — Managed Rootless Arch OCI Fallback (`podman` + `bwrap`):** For complex Bash `PKGBUILD`s or Arch-ABI binaries where ELF discovery detects incompatible `glibc`/SONAME requirements: builds and runs cleanly inside a Portadora-managed rootless `podman` Arch container (`ghcr.io/archlinux/archlinux` / `docker.io/library/archlinux:latest`, dedicated per-app sandbox home under `~/.local/share/portadora/sandboxes/<pkg>`, Wayland/PipeWire/DRI passthrough, zero host pollution).
- **Optional Blaze AI Motion Advisor (`off` | `assisted` | `advanced`):**
  - Strictly opt-in and gated by BlazeOS KVKK AI consent (`ai_privacy.rs`).
  - Queries existing local Ollama models (`qwen3.5:4b`, `deepseek-coder`/`deepseek-r1`, `mimo`, `gemma4`) only when requested, returning structured Turkish/English explanations, dependency suggestions, and build-failure hints.
  - **Hard invariant:** AI output is stored as an advisory note; it can NEVER downgrade a `Critical` finding or flip `Rejected` -> `Portable`.
- **Native GTK4 GUI (`solar-shell portadora` + Omnibar & Desktop Entry):**
  - Search AUR live, inspect package details with animated Portability Score bar, Security Audit checklist, Arch→Fedora dependency table, Strategy badge (`Native İzole` vs `Arch OCI Sandbox`), AI mode selector (`Kapalı` / `AI Destekli` / `Gelişmiş`), and real Install / Run / Audit / Export RPM Spec / Remove controls (zero stubs).

### Non-Goals
- `.blz` package format or Blaze Universe backend (belongs to the separate Blaze Universe workspace).
- Replacing DNF5, RPM, or Flatpak for core system packages.
- Running arbitrary `makepkg` directly on the Fedora host.
- Bypassing or weakening Fedora SELinux policies.

### Anti-Goals
- Executing `bash` on untrusted `PKGBUILD`s outside an isolated rootless container.
- Allowing AI models to override the deterministic Security Gate.
- Embedding hardcoded `/home/<user>` paths or touching root-owned `/usr` or `/apps`.
- Shipping fake progress bars or stubbed install buttons in the GUI.

---

## 3. Crate & Module Structure

New workspace member crate: `solarui/crates/blaze-portadora/` (binary `/usr/bin/portadora` + library `blaze_portadora` consumed directly by `solar-shell`):
- `src/ir.rs` — Universal Package IR (`PackageIr`, `SourceEntry`, `ChecksumKind`, `BuildSystem`, `InstallStrategy`, `PortadoraRecord`).
- `src/aur.rs` — AUR RPC v5 client (`search`, `info`) with local JSON cache + polite rate throttling + snapshot tarball downloader (`curl --proto =https --tlsv1.2 --max-filesize ...`) + safe tar extraction (rejecting path traversal `..`, absolute paths, symlinks escaping extract root).
- `src/parser.rs` — Pure-Rust `.SRCINFO` parser + static `PKGBUILD` & `.install` tokenizer/extractor (zero shell execution; extracts variables, functions, `source`/`sha256sums`, build system hints, and detects `.SRCINFO` ↔ `PKGBUILD` drift).
- `src/security.rs` — Deterministic Security Engine (`SecurityAudit`, `SecurityFinding`, `Severity::{Info,Warn,High,Critical}`) + `PortabilityScore` (`0–100`) + 3-tier verdict (`Portable`, `NeedsReview`, `Rejected`) with hard `Critical` veto.
- `src/deps.rs` — Curated Arch → Fedora 45 dependency mapping table (embedded TOML/Rust table of ~120 common Arch libraries/toolchains + live `dnf5 repoquery --whatprovides` lookup + `-devel` split awareness).
- `src/elf.rs` — Pure-Rust bounded ELF64 inspector (`ElfReport`: `arch`, `interp`, `needed_libs`, `rpath`, `runpath`, `min_glibc`, `missing_host_libs`, `abi_compatible`) checked against host `ldconfig -p` and host `glibc` version.
- `src/rpm_spec.rs` — Fedora 45 RPM `.spec` generator (`%prep`, `%build`, `%install`, `%files`, `BuildRequires`, `Requires`) for clean declarative packages.
- `src/cil.rs` — Rootless Compatibility Isolation Layer (`~/.local/share/portadora/`): Strategy A native isolated installer (`podman` `--network=none` build + checksum verify + ELF check + `bwrap` launcher + `.desktop` generator), Strategy B managed rootless Arch OCI (`podman`) builder/runner, atomic `registry.json` with `flock` lock, and clean `remove`/`gc`.
- `src/ai_advisor.rs` — Optional Blaze AI Motion local Ollama advisor (`AiMode::{Off,Assisted,Advanced}`, strictly gated by KVKK consent + loopback Ollama only, zero authority over `SecurityAudit`).
- `src/main.rs` — Standalone CLI (`portadora search|inspect|audit|install|list|run|remove|emit-spec|doctor [--json] [--ai off|assisted|advanced] [--strategy auto|native|arch-oci]`).

UI integration in `solarui/crates/solar-shell/`:
- `src/portadora_gui.rs` — Native GTK4 Material 3 glass window (`solar-shell portadora` / `portadora-gui`) wired directly to `blaze_portadora` library functions (real search, real audit/score display, real install/run/remove/export-spec with streaming status updates).
- Omnibar command + `.desktop` entry (`blaze-portadora.desktop`) + RPM packaging in `solarui.spec`, `ownership-manifest.yaml`, `packages.json`.

---

## 4. Verification Strategy
- Pure-Rust unit tests (zero network needed in CI/offline container): `.SRCINFO` + `PKGBUILD` parsing, split packages, `.SRCINFO`↔`PKGBUILD` drift detection, all malicious `PKGBUILD` patterns (`curl|sh`, `eval`, `base64|bash`, `/etc/` write, `~/.ssh` exfil, `SKIP` checksums) -> `Rejected` veto, Arch→Fedora dependency translation, synthetic ELF64 binary parsing (`DT_NEEDED`, `RPATH`, `PT_INTERP`), Fedora RPM `.spec` generation, rootless CIL directory layout + `bwrap` wrapper generation + `.desktop` isolation + atomic `registry.json` persistence, AI advisor KVKK/veto invariants.
- Live container/host integration tests: `portadora doctor --json`, synthetic local snapshot `audit` + `emit-spec` + `install` (Strategy A) + `remove` round-trip.
- Fresh read-only `trust-reviewer` audit (`blocker=0`).

---

## 5. Settled Builder-Check Rulings (2026-12-14)
1. **Zero unvendored Cargo dependencies (`--locked --offline`):** Use only crates already present in `solarui/Cargo.lock` (`serde`, `serde_json`, `toml`, `anyhow`, `thiserror`, `chrono`, `libc`, `regex`, `shlex`, `semver`, `version-compare`, `walkdir`, `tempfile`, `tracing`, `tracing-subscriber`). Share pure-Rust streaming `Sha256` and non-GTK KVKK AI consent check in `solar-common` so `blaze-portadora` never depends on `solar-shell`.
2. **Untrusted archive extraction:** Never run raw `tar -xf` on untrusted AUR snapshots on host. Decompress via `/usr/bin/gzip -dc` with a hard 16 MiB Rust byte cap and parse 512-byte USTAR/PAX headers in pure Rust, rejecting absolute paths, `..`, symlinks, hardlinks, and device/FIFO nodes.
3. **Static obfuscation & `.SRCINFO` parity:** Flag `$(...)`, backticks, `$'...'`, `/dev/tcp`, `base64 | sh`, `eval`, inline `python/perl/ruby/nc/socat`, sensitive path touches, and `.install` scriptlets; enforce exact `.SRCINFO` <-> `PKGBUILD` parity (including `_x86_64` arrays).
4. **Rootless `podman` & SELinux Enforcing:** Always use FQIN `docker.io/library/archlinux:latest` (`short-name-mode="enforcing"`), rely on default `passt` networking (never `--network=slirp4netns`), NEVER pass `:Z` on shared host bind mounts (`$HOME`, `$XDG_RUNTIME_DIR`, Wayland/PipeWire sockets — only on `~/.local/share/portadora/sandboxes/<pkg>`), gate Strategy B on Live ISO if `MemAvailable < 8 GiB` unless `--allow-live-ram`, and fix `/etc/subuid`+`/etc/subgid` rename in `blazeos-postinstall`.
5. **CLI / Omnibar / BlazeAI integration:** Standardize desktop launch via `/usr/bin/solar-shell portadora` (and `/usr/bin/portadora` CLI); update `omnibar.rs` and `blazeai.rs` so `"portadora"` / `"aur"` opens `solar-shell portadora` instead of hijacking to FireHub.
