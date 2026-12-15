# ADR & Teknik Tasarım Belgesi: Portadora 5.10.2 Güvenlik Sertleştirmesi ve Uyumluluk Mimarisi

- **Sürüm Hedefi:** `Blaze SolarEvolution 5.10.2` (Fedora 45 tabanlı, `+0.00.1` kararlılık ve güvenlik sertleştirmesi)
- **Tarih:** 2026-12-15
- **Durum:** Onaylandı (Uygulama Aşaması)
- **Kapsam Sınırı:** Yalnızca **Blaze SolarEvolution (Fedora 45)**. Blaze Universe / `.blz` arka ucu bu belge ve sürüm kapsamı dışındadır. Gerçek Fedora 45 `rpmbuild` + `Mock` + `rpmlint` yaşam döngüsü doğrulaması `5.10.3` sürümüne ayrılmıştır.

---

## 1. Sekiz Temel Portadora İlkesi (Değişmezler)

Aşağıdaki sekiz ilke Portadora çekirdeğinin (`blaze-portadora`) zorunlu mimari sözleşmesidir ve hiçbir alt modül veya kullanıcı arayüzü tarafından delinemez:

1. **No Silent Fallback:** Güvenlik veya uyumluluk problemi olduğunda Portadora kullanıcıdan habersiz daha zayıf bir stratejiye veya daha gevşek bir güvenlik politikasına geçemez.
2. **No Host Pollution:** Normal kurulum ana sistem paket veritabanına (`rpm`/`dnf5`) ve sistem dizinlerine (`/usr`, `/etc`, `/var/lib/rpm`, `/var/lib/flatpak`) dokunamaz; yalnızca rootless kullanıcı alanında (`~/.local/share/portadora/`) yaşar.
3. **No Secret Inheritance:** Kullanıcı ortam sırları (`GITHUB_TOKEN`, `AWS_*`, `SSH_AUTH_SOCK`, `LD_PRELOAD`, `LD_LIBRARY_PATH`, `DBUS_SESSION_BUS_ADDRESS`) varsayılan olarak hiçbir uygulamaya aktarılamaz (`bwrap --clearenv`).
4. **Source Provenance:** Her kurulu paket hangi `PKGBUILD` SHA-256, `.SRCINFO` SHA-256, AUR commit/kaynak checksum'ları, uyumluluk modu ve OCI imaj özeti (digest) üzerinden oluşturulduğunu kayıt defterinde taşır.
5. **Immutable Versions:** Yeni sürüm tamamen indirildikten, doğrulandıktan ve açıldıktan sonra atomik `current` sembolik bağ değişimi yapılır; doğrulama başarısız olursa mevcut çalışan sürüm değiştirilmez.
6. **Deterministic Security:** Blaze AI Motion öneri katmanının kararı hiçbir deterministik güvenlik bulgusunu veya `Rejected` kararını geçersiz kılamaz.
7. **Honest Verification:** Çalıştırılmamış bir doğrulama aşaması başarılı olarak raporlanamaz (`SpecGenerated != RpmBuilt != RpmVerified != RpmLifecycleTested`; `LaunchSmokeTest != FunctionalTest`).
8. **Explicit Permissions:** Ağ, GPU, Wayland, PipeWire, X11 ve dosya sistemi erişimi uygulama başına `permissions.toml` manifesti ile açıkça kontrol edilir.

---

## 2. İki Modlu AUR Uyumluluk Mimarisi

Portadora tüm AUR paketlerini zorla tek bir kalıba sokmak yerine her paketi en doğru çalışma yoluna ayırır:

| Mod | Enum (`CompatibilityMode`) | Kullanım Alanı | Çalışma Garantisi |
| :--- | :--- | :--- | :--- |
| **Native Port Mode** | `NativePort` | Basit, bildirimsel `-bin` / `AppImage` / `.deb` / temiz kaynak tarifleri | `PKGBUILD` -> `PackageIR` -> Arch->Fedora 45 bağımlılık eşlemesi -> rootless `bwrap` CIL + Host ELF64 ABI doğrulaması (ve opsiyonel Fedora 45 `.spec` üretimi). |
| **Arch Fidelity Mode** | `ArchFidelity` | Karmaşık Bash `prepare()`/`build()` adımları, Arch'a özel yamalar veya Arch ABI bağımlılıkları | Orijinal `PKGBUILD` korunur; rootless Arch OCI kapsayıcısında `makepkg` çalıştırılır; kullanılan taban ve oluşturulan OCI imaj digest'leri (`oci_base_digest`, `oci_image_digest`) kaydedilir; Fedora ana sistem kütüphaneleri değiştirilmez. |

---

## 3. P0 — Güvenlik Sertleştirmesi

### 3.1 Root Çalıştırma Koruması (`ROOT_EXECUTION_BLOCKED`)
- `blaze_portadora::ir::require_non_root()` hem `/usr/bin/portadora` CLI başlangıcında hem de `solar-shell portadora` GTK4 arayüzünde `libc::geteuid() == 0` kontrolü yapar.
- `euid == 0` saptanırsa hiçbir dizin oluşturmadan ve dosya yazmadan şu hata ile çıkar:
  `Portadora: ROOT_EXECUTION_BLOCKED — Portadora is designed to run rootless. Do not use sudo. Run: portadora <command>`

### 3.2 Akışlı (Streaming) Arşiv Motoru ve Çok Boyutlu Bomba Koruması (`tar_safe.rs`)
- Tam arşivi bellekte tutan `Vec<u8>` tamponlaması kaldırılır; sıkıştırma açıcı (`gzip`, `xz`, `zstd`) çıktısı sabit `64 KiB` akış tamponu ile doğrudan `dirfd` tabanlı disk çıkarıcısına beslenir.
- `ArchiveLimits` politikaları:
  - **AUR Metadata Snapshot (`ArchiveLimits::aur_snapshot()`):** En fazla `16 MiB` açılmış veri, `8 MiB` tek dosya, `512` girdi, `256 KiB` PAX/GNU metadata, `64:1` oran koruma, `30 sn` süre sınırı, sembolik/sabit bağ yasak (`allow_safe_internal_symlinks = false`), dosya modu sabit `0o644`.
  - **Doğrulanmış İkili Paket (`ArchiveLimits::verified_payload()`):** En fazla `1 GiB` açılmış veri, `512 MiB` tek dosya, `16.384` girdi, `2 MiB` PAX/GNU metadata, `16 MiB` eşiği üzerinde `64:1` sıkıştırma oranı koruması, `300 sn` açma süre sınırı (QEMU/HDD dostu), `statvfs` ile hedef dosya sisteminde en az `256 MiB` boş alan ön kontrolü + her `write()` çağrısında gerçek yazılan bayt sayacı.
  - **TOCTOU Korumalı `dirfd` Çıkarma:** Hedef kök dizin `O_RDONLY | O_DIRECTORY | O_CLOEXEC` ile bir kez açılır; tüm alt dizinler `mkdirat` + `openat(..., O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)` ve tüm dosyalar `openat(..., O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC)` ile oluşturulur. SUID/SGID/yazma bitleri temizlenir (yalnızca `0o644` veya `0o755`).
  - **İki Aşamalı Güvenli İç Sembolik Bağ (`VerifiedPayload`):** Yalnızca doğrulanan paket kökünün dışına çıkmayan göreli sembolik bağlar tüm normal dosya/dizin yazımları bittikten sonra (Aşama 2) oluşturulur. Mutlak (`/..`), kök dışına taşan (`../..`), sabit bağ (`'1'`), aygıt (`'3'`, `'4'`) ve FIFO (`'6'`) girdileri her iki politikada da koşulsuz reddedilir.
- **Saf-Rust GNU `.deb` (`ar`) Çıkarıcı:** `.deb` paketindeki `!<arch>\n` başlığı ve `data.tar.{gz,xz,zst,tar}` üyesi sabit akış tamponu ile doğrudan `tar_safe` akış borusuna aktarılır.

### 3.3 Yetenek Tabanlı Tehdit Profilleri (`permissions.toml`)
- Her kurulu paket `~/.local/share/portadora/apps/<pkg>/permissions.toml` dosyasında yetenek manifestini saklar:
  - `cli-strict` (saf CLI varsayılanı): `network = false` (`--unshare-net`), `gpu = false`, `wayland = false`, `pipewire = false`, `x11 = false`, `filesystem = "private"`.
  - `cli-net` (ağ gerektiren CLI araçları, örn. `act-bin`, `lazydocker-bin`): `network = true`, GPU/Wayland/PipeWire kapalı.
  - `gui-standard` (GUI/Electron/tarayıcı): `network = true`, `gpu = true` (yalnızca `/dev/dri/renderD*` ve gerekirse `/dev/dri/card*`, tüm `/dev` değil), `wayland = true`, `pipewire = true`, `x11 = false`.
  - `limits`: `memory_mb`, `cpu_quota`, `processes` manifestte saklanır ve `prlimit` / cgroup hazırlığı için doğrulama altında tutulur.
- Not: Bubblewrap ve rootless OCI aynı Linux çekirdeğini paylaşır; güçlü bir kullanıcı alanı savunma sınırıdır ancak bağımsız sanal makine çekirdek izolasyonu değildir.

### 3.4 `--clearenv` ve Kontrollü Sır Enjeksiyonu
- `bwrap` sarmalayıcısı her zaman `--clearenv` ile başlar ve yalnızca izin listesini (`HOME`, sabit `PATH=/usr/local/bin:/usr/bin:/bin`, `LANG`, `LC_ALL`, `TERM` ve profil izni varsa `XDG_RUNTIME_DIR`/`WAYLAND_DISPLAY`/`DISPLAY`) açıkça tanımlar.
- `GITHUB_TOKEN`, `AWS_*`, `SSH_AUTH_SOCK`, `LD_PRELOAD`, `LD_LIBRARY_PATH`, `DBUS_SESSION_BUS_ADDRESS` varsayılan olarak ASLA içeri aktarılmaz.
- Kontrollü tek seferlik sır enjeksiyonu: `portadora run <pkg> --inject-secret KEY [-- <args...>]` yalnızca kullanıcının açıkça belirttiği `KEY` değişkenini tek bir çalıştırmaya (`--setenv KEY <val>`) geçici dosya/argüman kalıntısı bırakmadan ve günlük/hata çıktısında `[REDACTED]` maskelemesi ile aktarır (`LD_*` ve `PATH` gibi tehlikeli enjeksiyon anahtarları reddedilir).

---

## 4. P1 — Uyumluluk ve Live ISO Güvenilirliği

### 4.1 Saf-Rust Sınırlı Bash Küme Açılımı (`parser.rs`)
- `eval` veya `source` kullanmadan yalnızca 1 derinlikli, en fazla 16 öğeli sabit metinli `{a,b}` açılımını (ör. `${pkgbase}-{bin,appimage}`) çözer; her öğeyi `validate_pkg_name` / güvenli belirteç süzgecinden geçirir.
- Desteklenmeyen dinamik Bash ifadeleri `dynamic_notes` (`Warn` / `NeedsReview`) olarak ayrılır; doğrulanmış `.SRCINFO` <-> `PKGBUILD` uyumsuzluğu (`drift_notes`) `Critical` / `Rejected` kalmaya devam eder.
- `PackageIr` artık `checkdepends`, `replaces`, `backup`, `optdepends`, `provides`, `conflicts`, `validpgpkeys` alanlarını eksiksiz taşır (`optdepends` asla zorunlu `depends` yapılmaz).

### 4.2 Genişletilmiş Arch -> Fedora 45 Bağımlılık Eşleyici (`deps.rs`)
- Canlı 11 paket testinde yakalanan eksik eşlemeler eklenir: `libgcc`, `util-linux-libs`, `xdg-user-dirs`, `libayatana-appindicator`, `libayatana-indicator`, `at-spi2-atk`, `libsm`, `dconf`, `imagemagick`, `libnm`, `ocl-icd`, `dbus-glib`, `libxt`, `libxdmcp`, `libxau`, `libxcomposite`, `libxdamage`, `libxinerama`, `libxmu`, `libxpm`, `gconf`, `startup-notification`, `nspr`, `nss`, `alsa-lib`, `gtk3`, `gtk4`, `libadwaita` vb.

### 4.3 Katmanlı Podman Depolama Seçimi (Live ISO VFS Yedeği)
1. **Kurulu Sistem (Btrfs/ext4):** Önce yerel `overlay` sürücüsü kullanılır; **SELinux Enforcing korunur** (varsayılan `label=disable` YOKTUR).
2. **Rootless Native Overlay Başarısızsa:** `/usr/bin/fuse-overlayfs` varsa `fuse-overlayfs` kullanılır (SELinux korunur).
3. **Live ISO Overlay-on-Overlay Engeli:** Yalnızca Live ISO ortamında `/tmp` (`tmpfs`) üzerinde sınırlandırılmış geçici depolama (`TMPDIR=/tmp`, `--root /tmp/portadora-podman-store`, `--runroot /tmp/portadora-podman-run`, `--storage-driver=vfs`) kullanılır; Live ISO için zorunlu olan geçici SELinux istisnası kayıt defterine ve kullanıcı çıktısına açıkça yazılır.

---

## 5. P2 Veri Modeli ve Gelecek Sürüm Hazırlığı (`ir.rs` & `rpm_spec.rs`)

- **Dürüst RPM Doğrulama Durumları (`RpmVerificationStage`):**
  `SpecGenerated` -> `RpmBuilt` -> `RpmVerified` -> `RpmLifecycleTested`.
  `5.10.2` yalnızca `SpecGenerated` aşamasını raporlar; gerçek Fedora 45 `rpmbuild` + `Mock` + `rpmlint` + kurulum/kaldırma yaşam döngüsü `5.10.3`'te uygulanacaktır.
- **`BuildFingerprint` & `OptimizationProfile` (`Generic`, `TargetOptimized`, `LocalNative`):**
  Gelecekteki Build Intelligence Engine (`sccache`/`ccache`, cgroup bellek/CPU bütçesi) ve Reproducible Build Engine (`SOURCE_DATE_EPOCH` çift derleme karşılaştırması) için veri modeli `5.10.2` IR/provenance katmanında hazır tutulur. `-march=native` asla otomatik uygulanmaz.

---

## 6. Üç Katmanlı Regresyon Laboratuvarı

- **Test Suite A — Uyumluluk:** Statik PKGBUILD, dinamik Bash notları, split brace expansion (`obsidian-appimage`), VCS (`fastfetch-git`), `.deb` (`localsend-bin`), `.tar.gz`/`.tar.xz`/`.tar.zst` (`vscodium-bin`, `zen-browser-bin`), Arch özel bağımlılıkları (`yay-bin`).
- **Test Suite B — Güvenlik:** `ROOT_EXECUTION_BLOCKED`, path traversal, TOCTOU `dirfd` symlink yarışı, hardlink/device/FIFO reddi, 64:1 sıkıştırma bombası, girdi sayısı bombası, tek dosya limiti, sahte checksum, `.SRCINFO` drift, `--clearenv` sır sızıntısı engeli + kontrollü `--inject-secret`, `--unshare-net` ağ izolasyonu, `--die-with-parent` süreç temizliği.
- **Test Suite C — Yaşam Döngüsü ve Fonksiyonel Testler:** Kurulum -> ilk çalıştırma (`LaunchSmokeTest`) -> gerçek işlev testi (`FunctionalTest`: `gojq-bin` JSON boru hattı, `act-bin` geçici repo + kontrollü enjekte test belirteci, `lazydocker-bin` host soketinden yalıtılmış kontrol, `vscodium-bin` / `zen-browser-bin` Wayland GUI penceresi, `localsend-bin` `.deb` açılımı, `neofetch` Live ISO VFS OCI) -> güncelleme -> başarısız güncellemeden geri dönme (`current` korunması) -> temiz kaldırma.
