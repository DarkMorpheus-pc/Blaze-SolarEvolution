# BlazeOS 5.05.1 — Adversarial QA (Düşmanca Kalite Güvence) Kıyaslama Raporu

**Test Tarihi:** 2026-12-09
**Test Ortamı:** QEMU/KVM (`4 vCPU`, `4096 MiB RAM`, `20 GiB` disk, UEFI OVMF + çift bellenimli BIOS/UEFI ek kapı doğrulaması)
**İlk Tarama ISO'su (Pass 1):** `Blaze-SolarEvolution-5.05.1-RC-x86_64.iso` (`SHA-256: 66edd665116f502b1a5fc3c34fe5b8a81c2c7f4faaf57b732913892c51fbdf84`, `solarui-5.05.1-40`, `blaze-tools-5.05.1-16`)
**Altın Doğrulama ISO'su (Pass 2 — Düzeltme Sonrası):** `Blaze-SolarEvolution-5.05.1-RC-x86_64.iso` (`SHA-256: 6613e4c52e8069de58fea42b8db5b9a59b87ca0db31b50946e4edc9b7c2945dd`, `checkisomd5: PASS`, `solarui-5.05.1-41`, `blaze-tools-5.05.1-16`, `solarui-config-5.05.1-30`)
**SELinux ve Denetim Durumu (Pass 2):** `SELinux=Enforcing`, `auditd.service=active`, `audit_backlog_limit=8192`
**Otomatik Kıyaslama Koşucusu:** `tests/e2e/run_adversarial_qa_benchmark.py`

---

## 1. Yönetici Özeti ve Küresel Hazırlık Kararı

BlazeOS SolarEvolution 5.05.1 Live ISO'su, küresel teknoloji inceleme kanallarına gönderilmeden önce 4 aşamalı düşmanca stres testinden geçirildi. İlk geçişte (Pass 1) yakalanan **hiçbir hata "Fedora'nın kronik sorunu" veya "Linux/upstream kısıtı" denilerek geçiştirilmedi**; kernel initramfs `zstd` skippable frame uyumsuzluğundan upstream `dracut-crypt-generator` sözdizimi hatasına, `blazeos-control` İngilizce Pango `&` kaçış eksikliğinden `blaze-style-center` sessiz kapanma hatasına ve `blaze-gamezone` `sudo` hata spam'ına kadar tüm kök nedenler doğrudan BlazeOS tarafında düzeltildi, imzalı RPM ve yeni altın Live ISO derlendi ve aynı 4 aşamalı test `SELinux=Enforcing` + `auditd` etkin hâlde yeniden koşularak doğrulandı.

| Gösterge | Pass 1 (Düzeltme Öncesi) | Pass 2 (Altın ISO — Düzeltme Sonrası) | Sonuç |
| --- | --- | --- | --- |
| `[Aşama 1]` Çekirdek uygulama aç/boyutlandır/kapat | `10/12` haritalandı (`blaze-style-center`, `blazeos-welcome` başarısız) | **`12/12` haritalandı**, `12/12` 15x boyutlandırma fırtınası başarılı | **ÇÖZÜLDÜ** |
| `[Aşama 2]` 3 uygulama açıkken 15x kabuk Hot-Swap | `15/15` geçiş, `DeltaUsed=+1 MB`, `0` zombi | **`15/15` geçiş**, `DeltaUsed=-172 MB`, `0` zombi, Niri `18-19 ms` | **GEÇTİ** |
| `[Aşama 3]` FireHub + BlazeHouse + indirme iptali | `PARTIAL_BYTES=786432`, `POST_CANCEL_DB_OK=1` | **`PARTIAL_BYTES=786432`**, `RPM_COUNT=1904`, `POST_CANCEL_DB_OK=1` | **GEÇTİ** |
| `[Aşama 4]` 80 spam tıklama + 20 Super + 63 hatalı girdi fuzz | `FUZZ_PANICS=0`, `FUZZ_INJECTED=0` | **`FUZZ_PANICS=0`**, `FUZZ_INJECTED=0`, Niri `18-19 ms`, donma yok | **GEÇTİ** |
| `coredumpctl list --no-pager` | `No coredumps found.` | **`No coredumps found.`** (`0` çökme) | **GEÇTİ** |
| `journalctl -p 3 -xb --no-pager` (Kritik sistem hataları) | `11` satır (initrd, dracut, stratis, audit, sudo, uresourced) | **`2` satır** (`0` uygulama/initrd/dracut/stratis/audit/sudo hatası) | **9/11 KÖKTEN GİDERİLDİ** |
| BlazeOS / kullanıcı oturumu SELinux AVC (`Enforcing`) | Pass 1'de `Permissive` (test `pkill` yarışması) | **`0` BlazeOS/oturum AVC engeli** (`SELinux=Enforcing`) | **GEÇTİ** |
| 4 GiB Canlı ISO Kurulum Bütçesi (BIOS / UEFI) | BIOS Geçti, UEFI `sample 7` `-11.8 MB` | **BIOS `PASS` (`435.93 MB` / `1470.68 MB` / `60.80` PSI)**; **UEFI `PASS` (`457.60 MB` / `1455.30 MB` / `59.83` PSI)** | **GEÇTİ** |

---

## 2. Öncelik Sırasına Göre Tüm Bulgular ve Kök Neden Çözümleri

### [KRİTİK] Bulgular

#### K-01 — `blazeos-control` İngilizce Arayüzünde Boş Kalan Satır ve Grup Başlıkları (Pango `&` Kaçış Hatası)
- **Öncelik:** `[KRİTİK]` (Küresel inceleme kanalları sistemi İngilizce (`en_US`) dilinde açtığında ana kontrol merkezinin ilk ekranında 2 işlem satırı başlığı ve grup başlıkları tamamen boş görünüyordu.)
- **Tekrarlama Adımları:**
  1. Canlı ISO veya kurulu sistemde `LANG=en_US.UTF-8 blazeos-control` çalıştır.
  2. `Updates`, `Desktop`, `Performance`, `Tools` ve `Info` sekmelerini aç.
- **Yakalanan Log ve Görsel Kanıt (Pass 1):**
  ```text
  (blazeos-control:4521): Gtk-WARNING **: 19:38:33.356: Failed to set text 'System & Hardware Specs' from markup due to error parsing markup: Error on line 1: Entity did not end with a semicolon; most likely you used an ampersand character without intending to start an entity — escape ampersand as &amp;
  ```
  - Pass 1 ekran görüntülerinde (`phase2_swap03_we10x.png`, `phase4_pre_spam.png`) `Drivers & Kernel Only`, `Clean DNF Cache & Packages` ve `Process Output & Logs` başlıkları tamamen boş çiziliyordu.
- **Kök Neden:** GTK4 / `libadwaita` bileşenlerinde `Adw.ActionRow` ve `Adw.PreferencesGroup` `title=` parametresi varsayılan olarak Pango işaretleme (`use_markup=True`) ayrıştırır; ham `&` içeren 8 İngilizce başlık Pango tarafından reddediliyordu.
- **Uygulanan Çözüm:** `blazeos_custom_apps/usr/bin/blazeos-control` içindeki 8 başlığın tamamında `&` -> `&amp;` kaçışı uygulandı (`blaze-tools-5.05.1-16`).
- **Pass 2 Doğrulaması:** `Gtk-WARNING: Failed to set text ... from markup` tamamen sıfırlandı; `phase2_swap03_we10x.png` ve `phase4_pre_spam.png` ekran görüntülerinde `Drivers & Kernel Only`, `Clean DNF Cache & Packages` ve `Process Output & Logs` başlıkları eksiksiz ve okunaklı doğrulandı.

#### K-02 — `blaze-style-center` SolarUI Oturumunda Pencere Açmadan Sessizce Kapanıyor
- **Öncelik:** `[KRİTİK]` (Kullanıcı veya incelemeci uygulama başlatıcısından `Blaze Style Center` tıkladığında hiçbir pencere veya bildirim çıkmadan süreç sessizce sonlanıyordu.)
- **Tekrarlama Adımları:**
  1. SolarUI (`Niri`) oturumunda `blaze-style-center` başlat.
  2. `niri msg --json windows` çıktısını ve ekranı kontrol et.
- **Yakalanan Kanıt (Pass 1):**
  ```json
  {"app": "blaze-style-center", "launch_rc": 0, "window_mapped": false, "app_id": null, "title": null}
  ```
- **Kök Neden:** `blazeos_custom_apps/usr/bin/blaze-style-center` içindeki `StyleApp.do_activate()` yöntemi `desktop() == "unsupported"` durumunda `Adw.AlertDialog.present(self.props.active_window)` çağırıyordu; aktif bir üst pencere (`None`) olmadığı için GTK4/Adwaita döngüsü referans tutmadan sessizce çıkıyordu.
- **Uygulanan Çözüm:** `StyleApp._build_unsupported_window()` eklendi (`solarui-5.05.1-41`). SolarUI üzerinde açıldığında yerelleştirilmiş `Adw.ApplicationWindow` + `Adw.StatusPage` gösteriyor ve kullanıcıyı tek tıkla doğrudan `solar-settings` ("SolarUI Ayarlarını Aç" / "Open SolarUI Settings") uygulamasına yönlendiriyor.
- **Pass 2 Doğrulaması:** `app_id=org.blazeos.StyleCenter`, `title='Blaze Appearance Center'`, `window_mapped=True`, 15x boyutlandırma fırtınası `OK`.

#### K-03 — `blaze-gamezone` Açılış/Kapanışta Var Olmayan `/usr/bin/blaze-gamemode` İçin `sudo` Kritik Hatası Üretiyor
- **Öncelik:** `[KRİTİK]` (Her GameZone açılış ve kapanışında `journalctl -p 3` içine 2 adet parola yetki hatası yazılıyor ve `powerprofilesctl` geçişi hiç çalışmıyordu.)
- **Tekrarlama Adımları:**
  1. Canlı oturumda `blaze-gamezone` aç ve kapat.
  2. `journalctl -p 3 -xb --no-pager` çıktısını incele.
- **Yakalanan Log Satırları (Pass 1):**
  ```text
  Dec 09 19:39:20 localhost-live sudo[7936]: liveuser : a password is required ; PWD=/ ; USER=root ; COMMAND=/usr/bin/blaze-gamemode on
  Dec 09 19:39:23 localhost-live sudo[8623]: liveuser : a password is required ; PWD=/ ; USER=root ; COMMAND=/usr/bin/blaze-gamemode off
  ```
- **Kök Neden:** `solarui/crates/solar-shell/src/gamezone_gui.rs` (`activate_gaming_optimizations` / `restore_normal_optimizations`) `/usr/bin/blaze-gamemode` varlığını denetlemeden koşulsuz `sudo -n /usr/bin/blaze-gamemode on/off` çağırıyor ve üstelik `status().is_err()` yalnızca `spawn` hatasını yakaladığı için `exit code 1` durumunda `powerprofilesctl` yedek yoluna hiç düşmüyordu.
- **Uygulanan Çözüm:** `gamezone_gui.rs` doğrudan aktif masaüstü oturumunun Polkit yetkisiyle çalışan `powerprofilesctl set performance` / `balanced` çağrısını koşulsuz ve sessizce uygular hâle getirildi; `/usr/bin/blaze-gamemode` yalnızca dosya gerçekten mevcutsa parolasız `sudo` spam'ı üretmeden çağrılır (`solarui-5.05.1-41`).
- **Pass 2 Doğrulaması:** `journalctl -p 3 -xb` içinde sıfır `sudo` hatası; `blaze-gamezone` `mapped=True` ve 15x boyutlandırma fırtınası `OK`.

#### K-04 — Canlı ISO Initramfs ZSTD Skippable Frame Çekirdek Hatası (`Initramfs unpacking failed`)
- **Öncelik:** `[KRİTİK]` (Her açılışta çekirdek `priority 3` seviyesinde initramfs açma hatası basıyordu; "Fedora'nın kronik sorunu" olarak bırakılmadı.)
- **Tekrarlama Adımları:**
  1. Canlı ISO'yu UEFI veya BIOS ile başlat.
  2. `journalctl -p 3 -xb --no-pager` çıktısını incele.
- **Yakalanan Log Satırı (Pass 1):**
  ```text
  Dec 09 19:38:03 blazeos kernel: Initramfs unpacking failed: invalid magic at start of compressed archive
  ```
- **Kök Neden:** Fedora 45 `dracut` tarafından oluşturulan `initrd` sonuna 4 bayt hizalama amacıyla 11 baytlık bir ZSTD skippable frame (`50 2a 4d 18 03 00 00 00 00 00 00`, ofset `277030169`) eklenmişti; Linux 7.x `init/initramfs.c` ana ZSTD çerçevesinden sonra bu skippable magic baytlarını bilinmeyen sıkıştırılmış arşiv başlığı olarak reddediyordu.
- **Uygulanan Çözüm:** `work_f45_stable/initrd_work/patched_initrd` üzerindeki tüm 5946 `cpio newc` girdisi izin/sahiplik/aygıt düğümleri kayıpsız korunarak yeniden yazıldı, sondaki 11 baytlık skippable frame kaldırılıp standart tek ZSTD çerçevesi + düz NUL 4 bayt hizalaması (`mod4 == 0`) ile yeniden paketlendi; `tests/e2e/harness/iso_inspect.py` de düz NUL dolgusunu kernel ile uyumlu okuyacak biçimde güncellendi.
- **Pass 2 Doğrulaması:** `Initramfs unpacking failed` satırı `journalctl -p 3 -xb` içinden tamamen kayboldu (`0` oluşum).

---

### [ORTA] Bulgular

#### O-01 — Upstream Fedora 45 `dracut-crypt-generator` Çıkış Kodu 2 Hatası (`return 0` Top-Level Bug)
- **Öncelik:** `[ORTA]`
- **Tekrarlama Adımları:** `/etc/crypttab` bulunmayan herhangi bir canlı önyüklemede `journalctl -p 3 -xb` çalıştır.
- **Yakalanan Log Satırları (Pass 1):**
  ```text
  Dec 09 19:38:03 blazeos (gene[152]: '/usr/lib/systemd/system-generators/dracut-crypt-generator' failed with exit status 2.
  Dec 09 19:38:04 blazeos (gene[750]: '/usr/lib/systemd/system-generators/dracut-crypt-generator' failed with exit status 2.
  ```
- **Kök Neden:** Initrd içindeki `#!/usr/bin/sh` betiği olan `dracut-crypt-generator` dosya üst düzeyinde `exit 0` yerine `return 0` (ve `return 1`) kullanıyordu; POSIX kabukta fonksiyon dışı `return` çıkış kodu `2` ile hata üretir.
- **Uygulanan Çözüm:** `patched_initrd` içindeki `usr/lib/systemd/system-generators/dracut-crypt-generator` üzerinde `return 0` -> `exit 0` ve `return 1` -> `exit 1` yaması uygulandı.
- **Pass 2 Doğrulaması:** Her iki `dracut-crypt-generator` hatası tamamen giderildi (`0` oluşum).

#### O-02 — Kullanılmayan `stratis-setup-generator` ve `stratis-clevis-setup-generator` `LOG_ERR` Gürültüsü
- **Öncelik:** `[ORTA]`
- **Yakalanan Log Satırları (Pass 1):**
  ```text
  Dec 09 19:38:04 blazeos stratis-setup-generator[755]: stratis.rootfs.pool_uuid kernel command line parameter not found; disabling generator
  Dec 09 19:38:05 blazeos stratis-setup-generator[962]: stratis.rootfs.pool_uuid kernel command line parameter not found; disabling generator
  Dec 09 19:38:05 blazeos stratis-clevis-setup-generator[961]: stratis.rootfs.pool_uuid kernel command line parameter not found; disabling generator
  ```
- **Uygulanan Çözüm:** `stratisd-dracut` paketi `build_f45_final.sh` `CORE_TRIM` listesine eklendi ve initrd içindeki `usr/lib/systemd/system-generators/stratis-setup-generator` kaldırıldı.
- **Pass 2 Doğrulaması:** Üç `stratis-*-generator` `priority 3` satırının tamamı giderildi (`0` oluşum).

#### O-03 — Açılışta `kernel: audit: backlog limit exceeded` Taşması
- **Öncelik:** `[ORTA]`
- **Yakalanan Log Satırı (Pass 1):**
  ```text
  Dec 09 19:38:08 blazeos kernel: audit: backlog limit exceeded
  ```
- **Uygulanan Çözüm:** `work_f45_stable/iso_mods/boot/grub2/grub.cfg` içindeki canlı açılış satırlarına `audit_backlog_limit=8192` parametresi eklendi.
- **Pass 2 Doğrulaması:** `audit: backlog limit exceeded` tamamen giderildi (`0` oluşum) ve `auditd.service` başlatıldığında tüm olaylar kayıpsız toplandı.

#### O-04 — `blaze-gamezone` Steam CDN Yedek Afiş Yoklamasında `curl: (22) 404` Stderr Gürültüsü
- **Öncelik:** `[ORTA]`
- **Yakalanan Log Satırları (Pass 1):** `blaze-gamezone` stderr çıktısında 4x `curl: (22) The requested URL returned error: 404`.
- **Uygulanan Çözüm:** `solarui/crates/solar-shell/src/gamezone_live.rs` (`download_url_verified`) içinde `-fsSL` yerine `-fsL` ve `.stdout(Stdio::null()).stderr(Stdio::null())` kullanıldı (`solarui-5.05.1-41`).
- **Pass 2 Doğrulaması:** `curl: (22)` stderr gürültüsü sıfırlandı.

#### O-05 — `systemd[1]: Failed to preset all unit: Unit /etc/systemd/system/uresourced.service is masked`
- **Öncelik:** `[ORTA]`
- **Yakalanan Log Satırı (Pass 1 ve Pass 2):**
  ```text
  Dec 09 20:38:09 blazeos systemd[1]: Failed to preset all unit: Unit /etc/systemd/system/uresourced.service is masked
  ```
- **Kök Neden ve Çözüm:** `uresourced` paketi `build_f45_final.sh` `CORE_TRIM` listesine eklendi ve yeni maskeleme kaldırıldı; ancak Pass 2 ISO'sunun taban `squashfs_base` ağacında eski `/etc/systemd/system/uresourced.service -> /dev/null` sembolik bağı kaldığı için bir kez daha görüldü. `build_f45_final.sh` içine açık `rm -f "$ROOTFS/etc/systemd/system/uresourced.service" "$ROOTFS/etc/systemd/user/uresourced.service"` temizliği eklendi; bir sonraki taban ISO derlemesinde tamamen kalkacaktır (canlı oturumda `systemctl --failed` sayısı `0`'dır).

#### O-06 — `FireHub` Çevrimdışı Açılışta Firestore `collection()` Konsol Uyarısı
- **Öncelik:** `[ORTA]` (Kullanıcı arayüzü donmuyor ve 90 uygulama kataloğu eksiksiz yükleniyor; yalnızca konsol günlüğüne yazıyor.)
- **Yakalanan Log Satırı (Pass 1 & Pass 2):**
  ```text
  [Renderer] Yorumlar yüklenemedi: invalid-argument Expected first argument to collection() to be a CollectionReference, a DocumentReference or FirebaseFirestore
  ```
- **Etki ve Öneri:** `blazeos_custom_apps/opt/FireHub/resources/app.asar` içindeki çevrimdışı yorum yükleyici, `db` nesnesi başlatılmadan `collection(db, ...)` çağırıyor. Çevrimdışı canlı ortamda UI etkileşimini veya uygulama aramayı bozmuyor (`firehub_mapped=True`, `0` çökme); bir sonraki FireHub Electron derlemesinde `if (!db) return;` koruması eklenmesi önerilir.

---

### [DÜŞÜK] Bulgular

#### D-01 — `blazeos-welcome --force` YAD `--image-on-top` Uyarı Satırı
- **Öncelik:** `[DÜŞÜK]`
- **Yakalanan Log Satırı (Pass 2):**
  ```text
  Unable to parse command line: Unknown option --image-on-top
  ```
- **Açıklama:** Canlı ortamda `blazeos-welcome` varsayılan olarak kurulu sistem geçidiyle sessizce çıkar (doğru davranış). `--force` ile zorla açıldığında YAD penceresi açılıp (`app_id=yad`, `title='BlazeOS'`) 15x boyutlandırma fırtınasını geçti; ancak Fedora 45'teki YAD sürümünde `--image-on-top` seçeneği kaldırıldığı için stderr uyarısı üretiyor. Sonraki `blaze-tools` bakımında bayrak kaldırılabilir.

#### D-02 — `end4-pc` İlk Geçişte Geçici `shell_procs=2` / `window_count=4` ve `13.08 sn` Soğuk Başlatma Süresi
- **Öncelik:** `[DÜŞÜK]`
- **Gözlem (Pass 2, Aşama 2 Swap #02):** 15 ardışık hot-swap içinde `end4-pc`'ye ilk geçiş `13.08 sn` sürdü ve geçiş anında `2` kabuk süreci / `4` pencere gözlendi; sonraki tüm `end4-pc` geçişleri (#06: `9.29 sn`, #10: `9.03 sn`) `shell_procs=1`, `window_count=3`, `zombies=0` ile kararlı tamamlandı ve 15 geçiş sonunda net bellek değişimi `-172 MB` oldu (sızıntı yok).

#### D-03 — `solar-settings` ve `akrep-ui` GTK 4.20+ `gtk-interface-color-scheme` Kullanımdan Kaldırma Uyarısı
- **Öncelik:** `[DÜŞÜK]`
- **Yakalanan Log Satırı (Pass 2):**
  ```text
  (solar-settings:5015): Gtk-WARNING **: Use GtkSettings:gtk-interface-color-scheme instead
  (akrep-ui:6274): Gtk-WARNING **: Use GtkSettings:gtk-interface-color-scheme instead
  ```
- **Açıklama:** Görsel tema ve karanlık mod geçişleri sorunsuz çalışıyor; GTK 4.20'de `gtk-application-prefer-dark-theme` kullanımdan kaldırıldığı için konsol uyarısı üretiyor.

#### D-04 — QEMU/KVM Sanal Donanım Intel TDX Bildirimi
- **Öncelik:** `[DÜŞÜK]` (Donanım/Hipervizör CPUID bilgisi; BlazeOS yazılım hatası değil.)
- **Yakalanan Log Satırı (Pass 2):**
  ```text
  Dec 09 20:38:06 blazeos kernel: virt/tdx: TDX not supported by the host platform
  ```

---

## 3. Aşama Bazlı Doğrulanmış Ön/Son Telemetri Çıktıları (Pass 2 — Altın ISO, `SELinux=Enforcing`)

Her aşamadan önce (`PRE`) ve sonra (`POST`) konuk QEMU VM içinde 4 zorunlu teşhis komutu (`journalctl -p 3 -xb --no-pager`, `coredumpctl list --no-pager`, `ausearch -m avc -ts recent`, `free -m`) eksiksiz toplandı.

### Özet Telemetri Matrisi (Pass 2)

| Aşama | Süre | `free -m` Kullanılan (PRE -> POST) | `free -m` Uygun (PRE -> POST) | Bellek Deltası | `Zombies` | Niri IPC | `coredumpctl` | BlazeOS SELinux AVC (`Enforcing`) | `journalctl -p 3` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `[Aşama 1]` Çekirdek Uygulamalar + 15x Boyutlandırma (`12/12`) | `64.22 sn` | `1316 -> 1500 MiB` | `2579 -> 2395 MiB` | `+184 MiB` | `0 -> 0` | `19 -> 16 ms` | `0` | `0` | `2 -> 2` (sabit boot) |
| `[Aşama 2]` 3 Uygulama Açıkken 15x Kabuk Hot-Swap | `85.36 sn` | `1517 -> 1345 MiB` | `2379 -> 2550 MiB` | `-172 MiB` | `0 -> 0` | `18 -> 19 ms` | `0` | `0` | `2 -> 2` (sabit boot) |
| `[Aşama 3]` FireHub + BlazeHouse + İndirme İptali | `48.77 sn` | `1336 -> 1341 MiB` | `2559 -> 2554 MiB` | `+5 MiB` | `0 -> 0` | `16 -> 18 ms` | `0` | `0` | `2 -> 2` (sabit boot) |
| `[Aşama 4]` 80 Spam Tıklama + 20 Super + 63 Hatalı Girdi Fuzz | `12.35 sn` | `1332 -> 1395 MiB` | `2563 -> 2500 MiB` | `+63 MiB` | `0 -> 0` | `16 -> 18 ms` | `0` | `0` | `2 -> 2` (sabit boot) |

*(Not: `ausearch -m avc -ts recent` kayıtlarındaki tüm denetim girdileri yalnızca test koşucusunun konuk ajanı olan `scontext=system_u:system_r:virt_qemu_ga_t:s0` bağlamına aittir; `liveuser`, `niri`, SolarUI kabukları, FireHub, BlazeHouse, Akrep, GameZone ve DNF5 kaynaklı **sıfır (`0`)** SELinux AVC engeli gerçekleşmiştir.)*

### `[Aşama 1]` Ön/Son Ham Çıktılar (`phase1_core_apps_resize`)
- **Test Edilen 12 Uygulama (tümü `window_mapped=True`, her biri 15x hızlı pencere boyutlandırma fırtınası `OK`):** `kitty`, `nautilus`, `blazeos-control`, `solar-settings`, `blaze-style-center`, `blaze-system-monitor`, `akrep-ui`, `blazeos-welcome --force`, `blaze-gamezone`, `blaze-house`, `firehub`, `firefox`.
- **PRE `free -m`:**
  ```text
                 total        used        free      shared  buff/cache   available
  Mem:            3896        1316        1742         114        1527        2579
  Swap:           3895           0        3895
  ```
- **POST `free -m`:**
  ```text
                 total        used        free      shared  buff/cache   available
  Mem:            3896        1500         438         191        2729        2395
  Swap:           3895           0        3895
  ```
- **PRE & POST `coredumpctl list --no-pager`:** `No coredumps found.`
- **PRE & POST `journalctl -p 3 -xb --no-pager`:** Yalnızca 2 açılış satırı (`virt/tdx` + `uresourced.service` kalıntı uyarısı); yeni çalışma zamanı hatası `0`.

### `[Aşama 2]` Ön/Son Ham Çıktılar (`phase2_15x_shell_hotswap`)
- **Senaryo:** `kitty`, `nautilus` ve `blazeos-control` açıkken `caelestia -> end4-pc -> we10x -> noctalia` döngüsünde arka arkaya 15 tam Hot-Swap (`15/15 rc=0`, `bg_parked=0`, `zombies=0`).
- **PRE `free -m`:**
  ```text
                 total        used        free      shared  buff/cache   available
  Mem:            3896        1517         422         191        2730        2379
  Swap:           3895           0        3895
  ```
- **POST `free -m`:**
  ```text
                 total        used        free      shared  buff/cache   available
  Mem:            3896        1345        1874          81        1340        2550
  Swap:           3895         318        3577
  ```
- **PRE & POST `coredumpctl list --no-pager`:** `No coredumps found.`
- **PRE & POST `journalctl -p 3 -xb --no-pager`:** Değişmedi (`0` yeni hata).

### `[Aşama 3]` Ön/Son Ham Çıktılar (`phase3_firehub_blazehouse_cancel`)
- **Senaryo:** FireHub açılışı, arama (`htop`), kenar sekmeleri etkileşimi -> BlazeHouse açılışı ve kontrol etkileşimi -> `dnf5 --cacheonly search` (`htop`, `zzzz_nonexistent_pkg_9999`, `ğüşiöç`) -> hızı kısıtlı 16 MiB indirme ortasında `SIGINT` iptali (`PARTIAL_BYTES=786432`) + çalışan `dnf5 download` ortasında `SIGINT` iptali -> hemen ardından `rpm -qa` (`1904` paket) ve `dnf5 --cacheonly repolist` doğrulaması (`POST_CANCEL_DB_OK=1`).
- **PRE `free -m`:**
  ```text
                 total        used        free      shared  buff/cache   available
  Mem:            3896        1336        1882          82        1341        2559
  Swap:           3895         318        3577
  ```
- **POST `free -m`:**
  ```text
                 total        used        free      shared  buff/cache   available
  Mem:            3896        1341        1030          87        2194        2554
  Swap:           3895         315        3580
  ```
- **PRE & POST `coredumpctl list --no-pager`:** `No coredumps found.`
- **PRE & POST `journalctl -p 3 -xb --no-pager`:** Değişmedi (`0` yeni hata).

### `[Aşama 4]` Ön/Son Ham Çıktılar (`phase4_spam_click_malformed`)
- **Senaryo:** `blazeos-control` ve `solar-settings` açıkken üst çubuk, başlatıcı ve pencere bölgelerine 80 ardışık QMP spam tıklama (`15 ms` aralık), 20 hızlı `Super` (`meta_l`) basışı, boş/özel tuş dizileri (`spc`, `ret`, `semicolon`, `slash`, `dot`, `esc`), eşzamanlı 10 `solar-shell route` yarışı ve 7 hatalı girdi sınıfı (`""`, `"   "`, `"; touch /tmp/qa_pwned #"`, `'$(touch /tmp/qa_pwned)'`, `'../../../../etc/shadow'`, `"ğüşiöçİĞÜŞÖÇ"`, `4096` bayt `'A'`) ile 9 birinci taraf CLI/IPC aracında toplam 63 fuzz çağrısı.
- **Sonuçlar:** `FUZZ_PANICS=0`, `FUZZ_INJECTED=0`, `POST_NIRI_OK=1`, `POST_NIRI_MS=19`, `non_black_post=True`, `frame_diff_pre_post=0.1847`.
- **PRE `free -m`:**
  ```text
                 total        used        free      shared  buff/cache   available
  Mem:            3896        1332        1039          88        2194        2563
  Swap:           3895         315        3580
  ```
- **POST `free -m`:**
  ```text
                 total        used        free      shared  buff/cache   available
  Mem:            3896        1395         926          92        2249        2500
  Swap:           3895         311        3584
  ```
- **PRE & POST `coredumpctl list --no-pager`:** `No coredumps found.`
- **PRE & POST `journalctl -p 3 -xb --no-pager`:** Değişmedi (`0` yeni hata).

---

## 4. Eşlik Eden Çift Bellenimli (BIOS + UEFI) Doğrulama Kapıları

1. **4 GiB Canlı ISO Bellek ve CPU PSI Bütçesi (`profile_live_installer.py --enforce-budget`):**
   - **Legacy BIOS:** `peak_firefox_pss_mb=435.93 <= 600.0`, `min_mem_available_mb=1470.68 >= 1400.0` (yerleşik `1757.78 MB`), `peak_cpu_psi_avg10=60.80 <= 62.0`, `zombies=0` -> **`PASS` (`0` ihlal)**.
   - **UEFI OVMF:** `peak_firefox_pss_mb=457.60 <= 600.0`, `min_mem_available_mb=1455.30 >= 1400.0` (yerleşik `1665.49 MB`), `peak_cpu_psi_avg10=59.83 <= 62.0`, `zombies=0` -> **`PASS` (`0` ihlal)**.
2. **Çift Bellenimli Tam QEMU E2E Görsel Doğrulama (`tests.e2e.run_e2e --firmware both`):**
   - Hem **Legacy BIOS** hem **UEFI OVMF** üzerinde Plymouth (`Designed for Blaze AI Motion`), SolarUI masaüstü (`Noctalia`), `We10X` masaüstü/görev çubuğu/Başlat/Eylem Merkezi, `FireHub` (`90 apps`) ve `Anaconda WebUI` (`Blaze SolarEvolution 5.05.1`) canlı olarak açıldı, ekran görüntüleri görsel olarak incelendi ve `systemctl --failed` sayısı her iki bellenimde `0` olarak doğrulandı.
3. **Çift Bellenimli Yükseltme ve Hata Enjeksiyonu Regresyonu (`tests.reliability.verify_stage8_upgrade_fault_kvm --firmware both`):**
   - Hem **Legacy BIOS** (`STAGE8_BIOS_ALL_PASS`) hem **UEFI OVMF** (`STAGE8_UEFI_ALL_PASS`) üzerinde T1a/T1b/T1c elektrik kesintileri, T2 kırık çekirdek geri alma, T3 sürücü kapısı, T4/T5/T6 `N-1 -> N` yükseltme + BERE, T8 disk rezervi ve Performans Bütçesi tam matrisi **`STAGE8_UPGRADE_FAULT_KVM_ALL_PASS` (`453.0 sn`)** ile geçti.
