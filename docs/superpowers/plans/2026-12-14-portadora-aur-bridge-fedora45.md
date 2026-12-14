# Portadora AUR Bridge & Rootless CIL (Fedora 45) — Implementation Plan

> **For agentic workers:** Execute task-by-task using TDD (RED -> GREEN) inside the offline Rust container (`localhost/blaze-f45-rust:latest`). ZERO unvendored Cargo dependencies; ZERO raw host `bash`/`tar -xf` on untrusted AUR archives; ZERO `.blz` scope.

**Goal:** Deliver `blaze-portadora` (crate + `/usr/bin/portadora` CLI + `--json` API + native GTK4 GUI `solar-shell portadora`) and fix `/etc/subuid` rename in `blazeos-postinstall`.

**Tech Stack:** Rust 2021 (offline `Cargo.lock`: `serde`, `serde_json`, `toml`, `anyhow`, `thiserror`, `chrono`, `libc`, `regex`, `shlex`, `version-compare`, `walkdir`, `tempfile`, `tracing`, `tracing-subscriber`), GTK4 (`solar-shell`), Fedora 45 OS tools (`/usr/bin/curl`, `/usr/bin/gzip`, `/usr/bin/bwrap`, `/usr/bin/podman`, `/usr/bin/dnf5`, `/usr/bin/readelf`, `/sbin/ldconfig`, `/usr/bin/sha512sum`, `/usr/bin/b2sum`).

---

### Task 1: Shared Streaming SHA-256 & Non-GTK KVKK AI Consent in `solar-common`
- Add `solarui/crates/solar-common/src/sha256.rs` (streaming FIPS 180-4 `Sha256`, `sha256_bytes`, `sha256_file` with bounded/streaming 64 KiB buffer, KAT tests).
- Add pure non-GTK KVKK AI consent helper (`check_local_ai_consent(&OmnibarConfig)` + `is_loopback_http_url(&str)`) in `solarui/crates/solar-common/src/config.rs` (exported cleanly from `solar-common`).
- Test: `cargo test --offline -p solar-common sha256 consent`.

### Task 2: `blaze-portadora` Core IR, Safe USTAR Reader, `.SRCINFO` + Static `PKGBUILD` Parser
- Create `solarui/crates/blaze-portadora/{Cargo.toml,src/lib.rs,src/ir.rs,src/tar_safe.rs,src/parser.rs}` and register in `solarui/Cargo.toml`.
- `ir.rs`: `PackageIr`, `SourceEntry`, `ChecksumKind`, `BuildSystem`, `InstallStrategy`, `AuditVerdict`, `PortabilityBreakdown`, `PortadoraRecord`, strict `validate_pkg_name` (`^[a-z0-9@._+-]{1,128}$`).
- `tar_safe.rs`: pure-Rust USTAR/PAX tar reader over bounded byte stream (16 MiB cap for snapshots), rejecting leading `/`, `..`, hardlinks, symlinks, device/FIFO nodes.
- `parser.rs`: pure-Rust `.SRCINFO` parser + static `PKGBUILD`/`.install` analyzer (uses `shlex` + `regex`, detects `_x86_64` arrays, build system detection, and exact `.SRCINFO` <-> `PKGBUILD` drift).
- Tests: valid declarative packages, split packages, `.SRCINFO` drift, malicious tar slip/symlink/hardlink/FIFO rejection.

### Task 3: Deterministic Security Engine, Portability Score & Arch -> Fedora 45 Dependency DB
- `src/security.rs`: URL scheme allowlist, checksum/`SKIP`/weak-hash checks, static Bash obfuscation & exfil detectors (`curl|sh`, `wget|bash`, `eval`, `$(...)`, backticks, `$'...'`, `/dev/tcp`, `base64|sh`, `python -c`/`perl -e`/`nc`/`socat`, `sudo`/`su`/`pkexec`, `/etc`/`/boot`/`/usr/lib/systemd`/`~/.ssh`/`~/.gnupg`/`.blaze-signing`, `.install` hooks), `PortabilityScore` (0–100), hard `Critical` -> `Rejected` veto.
- `src/deps.rs`: embedded ~120-entry Arch -> Fedora 45 runtime + `-devel` dependency mapping table + optional live `dnf5 repoquery --whatprovides` resolver.
- Tests: every malicious pattern forces `Rejected` even with high metadata score; dependency mapping & `-devel` split verified.

### Task 4: Pure-Rust ELF64 Runtime Discovery & Fedora 45 RPM `.spec` Generator
- `src/elf.rs`: bounded pure-Rust ELF64 parser (`e_machine`, `PT_INTERP`, `PT_LOAD`, `PT_DYNAMIC`, `DT_NEEDED`, `DT_RPATH`, `DT_RUNPATH`), `ldconfig -p` parser, `readelf -V` `GLIBC_*` vs host `ldd --version` compatibility verdict.
- `src/rpm_spec.rs`: clean Fedora 45 `.spec` generator (`%prep`, `%build`, `%install`, `%files`, sanitized headers, zero shell injection).
- Tests: synthetic ELF64 binary with `PT_INTERP`, `DT_NEEDED`, `DT_RUNPATH`, corrupt/truncated ELF bounds checks, `.spec` generation & injection sanitization.

### Task 5: AUR RPC v5 Client, Rootless CIL (`~/.local/share/portadora/`), AI Advisor & CLI
- `src/aur.rs`: `/usr/bin/curl --proto =https --tlsv1.2` AUR RPC v5 search/info + snapshot fetcher with Rust byte cap, atomic cache, polite rate limit, and `tar_safe` extraction.
- `src/cil.rs`: Rootless CIL under `$XDG_DATA_HOME/portadora/` (`apps/<pkg>/{versions,current,data}`, `sandboxes/<pkg>`, atomic `flock`-locked `registry.json`, `O_NOFOLLOW`), Strategy A (checksum verification + `--network=none` rootless `podman` build/extract + ELF discovery + hardened `bwrap` wrapper `~/.local/bin/portadora-<cmd>` + sanitized `.desktop`), Strategy B (`docker.io/library/archlinux:latest` rootless `podman` fallback with Live-ISO RAM guard + safe SELinux labeling), `doctor` probe (subuid/subgid/bwrap/podman/userns/RAM), `remove`.
- `src/ai_advisor.rs`: opt-in local Ollama loopback-only advisor (`off` | `assisted` | `advanced`), strictly gated by `solar_common::check_local_ai_consent`, ZERO authority over `SecurityAudit`/`AuditVerdict`.
- `src/main.rs`: `portadora search|inspect|audit|install|list|run|remove|emit-spec|doctor [--json] [--ai ...] [--strategy ...] [--allow-live-ram] [--local-snapshot <dir>]`.
- Fix `/etc/subuid` + `/etc/subgid` rename in `blazeos_custom_apps/usr/libexec/blazeos-postinstall` (or wherever located).
- Tests: CIL layout, `bwrap` wrapper + `.desktop` isolation & sanitization, `registry.json` atomic round-trip, Strategy A local-snapshot end-to-end test, AI advisor KVKK/veto tests.

### Task 6: Native GTK4 GUI (`solar-shell portadora`), Omnibar & Desktop Integration
- Add `blaze-portadora = { workspace = true }` to `solarui/crates/solar-shell/Cargo.toml`.
- Create `solarui/crates/solar-shell/src/portadora_gui.rs`: Material 3 glass GTK4 window with live AUR search, Installed tab, Portability Score progress bar & itemized breakdown, Security Audit findings list, Arch -> Fedora dependency table, Strategy selector (`Auto` / `Native İzole` / `Arch OCI`), AI Advisor selector (`Kapalı` / `AI Destekli` / `Gelişmiş`, wired to `ai_privacy.rs` KVKK consent gate), real Install / Run / Export RPM Spec / Remove / Doctor controls (ZERO stubs!).
- Wire `"portadora"` in `solar-shell/src/main.rs`, `omnibar.rs`, `blazeai.rs`; add `blazeos_custom_apps/usr/share/applications/blaze-portadora.desktop` & `blaze-portadora.svg`.
- Verify: full offline `cargo test --offline -p solar-common -p blaze-portadora -p solar-shell`.
