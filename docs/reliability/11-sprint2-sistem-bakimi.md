# Sprint 2 Spesifikasyonu: Sistem Bakımı, Katmanlı Yapılandırma, Teşhis ve Performans Hijyeni

**Durum:** TAMAMLANDI — 2026-12-09 (Aşama 1–5 tamamlandı, çift bellenimli QEMU + Adversarial QA doğrulandı, imzalı DNF5 RPM deposu `gh-pages` üzerinde yayınlandı)  
**Dayanak İlkeler:** [00-ilkeler.md](./00-ilkeler.md) (İlke 1–6, 8–11), [01-mevcut-durum-denetimi.md](./01-mevcut-durum-denetimi.md) (Bölüm 5–6), [06-performans-butcesi.md](./06-performans-butcesi.md)

---

## 1. Kapsam ve Amaç

Sprint 1 sistemin **hayatta kalma ve kendini kurtarma** katmanını (`blaze-generations`, `blaze-layout`, `blaze-kernel-pin`, `blaze-boot-state`, GRUB/Limine adaptörleri, iki katmanlı `System` / `Session` sağlığı) kurmuştur.

Sprint 2 ise işletim sisteminin uzun ömürlü **bakım, teşhis, yapılandırma hijyeni ve arka plan kaynak verimliliği** katmanını kurar:

1. **RPM scriptlet'lerinin paket dışı dosyalara yaptığı geri alınamayan `sed -i` / `cp -f` mutasyonlarını ortadan kaldırmak** ve tüm sistem/kullanıcı ayarlarını net öncelik kurallarına sahip 3 katmanlı yapıya taşımak.
2. **Yapay zekâdan tamamen bağımsız, deterministik ve çevrimdışı çalışan `blaze-doctor` CLI aracını** ve ileride Sprint 3 (`Blaze System Doctor`) tarafından da paylaşılacak ortak teşhis arka ucunu (`blaze-diag`) oluşturmak.
3. **Arka plan servislerinin kaynak ve yaşam döngüsü kontrolünü** (`CPUWeight`, `IOWeight`, `MemoryHigh`, idle/D-Bus aktivasyonu, donanım profilli MGLRU politikası) standartlaştırmak.
4. **Boşta ~3 CPU çekirdeği tüketen `ffmpeg` MJPEG hareketli duvar kâğıdı döngüsünü** GPU hızlandırmalı / pencere veya ekran örtüldüğünde sıfır-atık otomatik duraklatmalı mimariye geçirmek ve proaktif donanım sağlığı izleyicisi (`Btrfs device stats`, SMART, termal, ZRAM/PSI) eklemek.
5. **Canlı ISO kurulum ortamının `4 GiB` bellek bütçesini (`Firefox PSS <= 600 MB`, `MemAvailable >= 1400 MB`, `0` zombi)** sıkılaştırarak yeni ISO imajını derlemek, çift bellenimli (`BIOS` + `UEFI OVMF`) QEMU E2E + hata enjeksiyonu testlerinden geçirmek ve tüm güncellemeleri **imzalı DNF5 RPM deposu (`gh-pages`)** üzerinden yayınlamak.

---

## 2. Değiştirilemez Tasarım Sınırları

- **Deterministik Teşhis Ayrımı (İlke 4):** `blaze-doctor` kesinlikle herhangi bir LLM / BlazeAI çağrısı yapmaz; tamamen kurallara dayalı, çevrimdışı ve deterministik çalışır. Ortak `blaze-diag` Rust kütüphanesi yapılandırılmış JSON bulguları üretir; `blaze-doctor` bu çıktıyı terminal/JSON olarak sunar ve güvenli onarım uygular (Sprint 3'teki **Blaze System Doctor** ise yalnızca aynı arka ucu yapay zekâ açıklama arayüzüne bağlar).
- **Salt-Okunur Varsayılan ve Geri Alınabilir Onarım (İlke 2 & 3):** `blaze-doctor check` ve `blaze-doctor explain` salt-okunurdur. Sistem durumunu değiştiren `blaze-doctor fix` çağrıları yalnızca Polkit (`tr.com.blazeos.doctor.fix`) veya `root` yetkisiyle, önce kullanıcı onayı/önizleme sunarak, işlem öncesi yedeği ve/veya `blaze-gen` geri alma kaydını alarak çalışır; her mutasyon SHA-256 hash-zincirli `/var/lib/blaze/doctor/events.jsonl` defterine yazılır ve `blaze-doctor undo <op-id>` ile geri alınabilir.
- **Sıfır Yerel Geliştirici Yolu ve Sıfır Sır Sızması:** Paketlenen hiçbir yapılandırma, ikili dosya veya şablonda yerel kullanıcı ev dizini gömülmez; kullanıcı yolları çalışma zamanında `$HOME`, `$XDG_CONFIG_HOME`, `$XDG_STATE_HOME` üzerinden çözülür ve hassas kimlik bilgileri teşhis dışa aktarımlarında maskelenir.
- **Zorunlu İmzalı RPM Güncellemesi ve Çift Bellenimli QEMU E2E:** Sprint 2 sonunda yalnızca kaynak kod değil, mutlaka yeni ISO derlemesi, hem `Legacy BIOS` hem `UEFI OVMF` QEMU doğrulamaları ve `build-rpms.sh` + `verify-repo.sh` + `publish-repo.sh` ile imzalı DNF5 güncelleme yayını tamamlanır.

---

## 3. Aşamalı Uygulama Planı (5 Aşama)

| Sıra | Bileşen | Teslimat ve Tamamlanma Şartı |
| --- | --- | --- |
| **Aşama 1** | **Katmanlı Yapılandırma & Göç Motoru (`Layered Settings` & `blaze-config-migrate`)** | `/usr/share` varsayılan katmanı, `/etc` yönetici katmanı, `$XDG_CONFIG_HOME` kullanıcı farkı katmanı; numaralı/idempotent/geri alınabilir göç motoru; Bölüm 5 `%posttrans` mutasyonlarının tasfiyesi ve temiz `rpm -V`. |
| **Aşama 2** | **Ortak Teşhis Arka Ucu (`blaze-diag`) & Deterministik `blaze-doctor` CLI** | Salt-okunur `check`/`explain` kural motoru, Polkit korumalı geri alınabilir `fix`/`undo`, hash-zincirli `/var/lib/blaze/doctor/events.jsonl` denetim defteri, birim/entegrasyon testleri. |
| **Aşama 3** | **Arka Plan Servis Yönetimi & Seçmeli MGLRU Politikası** | Birinci taraf sistem/kullanıcı birimlerinde `CPUWeight`/`IOWeight`/`MemoryHigh`, socket/D-Bus/boşta yaşam döngüsü, donanım/RAM/PSI eşikli seçmeli MGLRU (`sched_ext` varsayılan kapalı). |
| **Aşama 4** | **GPU Hareketli Duvar Kâğıdı & Donanım Sağlık İzleyicisi** | `ffmpeg` MJPEG döngüsünün yerine GPU hızlandırmalı/örtülünce `0.0%` CPU duraklatmalı `loop-daemon`; `btrfs device stats`, SMART/NVMe, termal ve ZRAM/PSI donanım sağlığı modülü. |
| **Aşama 5** | **Canlı ISO Bellek Optimizasyonu, ISO Derlemesi, Çift Bellenimli QEMU E2E & İmzalı RPM Yayını** | `profile_live_installer.py --firmware both --enforce-budget` geçişi (`Firefox PSS <= 600 MB`, `MemAvailable >= 1400 MB`, `0` zombi), `build_f45_final.sh` ISO, `run_e2e --all --firmware both`, `verify_stage8_upgrade_fault_kvm.py` ve `publish-repo.sh` RPM yayını. |

---

## 4. Aşama Ayrıntıları ve Kabul Kapıları

### Aşama 1: Katmanlı Yapılandırma ve Numaralı Yapılandırma Göç Motoru

**Çözülecek Sorunlar ([01-mevcut-durum-denetimi.md](./01-mevcut-durum-denetimi.md) Bölüm 5):**
- `solarui-config.spec`, `solarui.spec` ve `blaze-release.spec` `%posttrans` betiklerinde paket dışı dosyalara (`mimeapps.list`, `sddm.conf`, `plymouthd.conf`, `end4-pC/Background.qml`, `/etc/dconf/db/local.d/00-blaze-theme`) yapılan tek yönlü `sed -i` / `cp -f` müdahaleleri kaldırılır.
- Kullanıcı özelleştirmeleriyle paket varsayılanlarının birbirini ezmesi (`configuration drift`) önlenir.

**Mimari:**
1. **3 Katmanlı Öncelik Modeli:**
   - **Katman 1 — Dağıtım Varsayılanları (Salt-Okunur):** `/usr/share/blazeos/defaults/` ve `/usr/share/solarui/defaults/` (`rpm -V` tarafından doğrulanır, yalnızca RPM yükseltmeleriyle güncellenir).
   - **Katman 2 — Sistem Yöneticisi Geçersiz Kılmaları:** `/etc/blazeos/` ve `/etc/solarui/conf.d/*.conf` veya `.toml` drop-in'leri (`%config(noreplace)`).
   - **Katman 3 — Kullanıcı Katmanı:** `$XDG_CONFIG_HOME/solarui/` ve `$XDG_CONFIG_HOME/blazeos/` içinde yalnızca varsayılandan farklı (`delta`) veya kullanıcı tarafından açıkça kaydedilmiş anahtarlar; tek adımda **"Varsayılana Sıfırla"** desteği.
2. **Numaralı Yapılandırma Göç Motoru (`blaze-config-migrate`):**
   - İdempotent, sıralı numaralı (`0001-...`, `0002-...`) sistem (`/var/lib/blaze/migrations/state.json`) ve kullanıcı (`$XDG_STATE_HOME/blazeos/migrations/state.json`) göçleri.
   - Her göç adımından önce hedef dosyaların SHA-256 + yedek kopyası saklanır; başarısızlıkta veya `blaze-config-migrate rollback <id>` çağrısında önceki içerik atomik olarak geri yüklenir.
3. **Kapsam Temizliği:**
   - `solarui.spec` `end4-pC` `Background.qml` `%posttrans` `cp -f` kopyası yerine çalışma zamanı / yerel QML katman veya paket çakışmasız drop-in mekanizması kullanılır.
   - `sddm`, `plymouthd.conf`, `mimeapps.list` ve `tmpfiles.d` (/var/lib/blaze/sddm izinleri) bildirimsel drop-in'lere veya numaralı göçlere taşınır; `rpm -V solarui solarui-config blaze-release blaze-tools` temiz geçer.

---

### Aşama 2: Ortak Teşhis Arka Ucu (`blaze-diag`) ve Deterministik `blaze-doctor` CLI

**Mimari:**
- **`solarui/crates/blaze-diag` (Kütüphane) + `blaze-doctor` (CLI ikili dosyası, `blaze-recovery` veya `blaze-tools` uyumlu native RPM yerleşimi):**
  - `blaze-doctor check [--json] [--category <name>]`: Tüm kuralları salt-okunur çalıştırır, şiddet (`OK`, `INFO`, `WARN`, `FAIL`), kök neden ve önerilen eylem kimliği döndürür.
  - `blaze-doctor explain <check-id>`: Belirli bir kuralın neyi ölçtüğünü, eşiklerini ve olası sonuçlarını çevrimdışı açıklar (sıfır ağ, sıfır AI).
  - `blaze-doctor fix [<check-id> | --all-safe] [--dry-run]`: Yalnızca açıkça geri alınabilir ve beyaz listelenmiş (`safe_autofix`) düzeltmeleri uygular. Önce Polkit/root yetkisini doğrular, işlem öncesi yedeği alır, `/var/lib/blaze/doctor/events.jsonl` dosyasına SHA-256 hash-zincirli kayıt ekler ve başarısızlıkta otomatik geri sarar.
  - `blaze-doctor undo <op-id>`: Kaydedilen yedeği/işlemi geri alır ve yeni bir denetim kaydı ekler.
  - `blaze-doctor verify-audit`: `events.jsonl` hash zincirini doğrular.

**Başlangıç Deterministik Kural Kataloğu (`v1`):**
1. **Nesil Defteri ve Hash Zinciri (`blaze-generations`):** `events.jsonl` bütünlüğü, asılı `PENDING_TXN` / `TRIAL` bayrakları, `layout_version` tutarlılığı.
2. **Btrfs Düzeni ve Kapasite Rezervi:** `/var/log`, `/var/lib/blaze`, `/var/lib/{flatpak,containers,libvirt}` alt hacim mount doğrulaması (`nofail` eksikliği kontrolü) + data `>= 5 GiB` ve unallocated/metadata `>= 256 MiB` eşiği.
3. **`/boot` Çekirdek Arşivi & Alan Bütçesi:** `/boot/blaze-generations/<gen>/` SHA-256 ve inode eşleşmesi, BLS girdi geçerliliği, `/boot` `>= 250 MiB` boş alan eşiği.
4. **Sürücü ve Güvenli Önyükleme (`akmods` / MOK):** Çalışan ve kurulu çekirdekler için kritik `akmods` modül varlığı (`modinfo`), başarısız `akmods`/MOK imza uyumsuzluğu.
5. **Önyükleyici Tutarlılığı (GRUB / Limine):** `grubenv` `blaze_txn` / `boot_tries` durumu veya Limine yapılandırma bütünlüğü.
6. **Sistem Servisleri & Sağlık Kapısı:** Başarısız `systemd` birimleri, `/usr/libexec/blazeos-system-health --required-only` kontrolü.
7. **Paket ve Yapılandırma Sapması:** `rpm -V` kritik sistem paketi bütünlüğü, yarım kalmış DNF5 offline işlemleri, katmanlı yapılandırma çakışmaları.
8. **Oturum Sağlığı ve Süreç Hijyeni:** Kullanıcı `last_good_config` izin/checksum bütünlüğü ve uzun ömürlü `<defunct>` zombi süreç taraması.

---

### Aşama 3: Arka Plan Servis Yönetimi ve Seçmeli MGLRU Politikası

**Sistem ve Kullanıcı Servis QoS Standartları (İlke 6):**
- Tüm birinci taraf zamanlanmış ve yardımcı birimlere (`blazeos-bere-vault-refresh.service`, `blazeos-update-notifier.service`, `blaze-optimization.service`, `akrepd.service`, `blaze-sentinel.service`, `blazeos-nvidia-firstboot.service`) açık `CPUWeight`, `IOWeight` ve `MemoryHigh` politikaları uygulanır:
  - Etkileşimli masaüstü ve dizgici (`niri`, `solar-shell`, Ses/PipeWire) kesintisiz kalır; arka plan bakım işleri (`Nice=19`, düşük `CPUWeight=10..20`, düşük `IOWeight=10..20`, uyarılı `MemoryHigh`) masaüstünü boğmaz.
  - Periyodik/olay tabanlı işler kalıcı arka plan süreci olarak beklemek yerine `systemd` timer, socket veya D-Bus aktivasyonu ve boşta çıkış (`exit-on-idle`) modelini kullanır.
  - Zorunlu olmayan servisler dışında ani OOM kill'e yol açacak katı `MemoryMax` veya `CPUQuota` yerine önce yumuşak baskı (`MemoryHigh`) uygulanır.

**Donanım Profilli Seçmeli MGLRU & `sched_ext` Sınırı (İlke 5):**
- `/sys/kernel/mm/lru_gen/min_ttl_ms` ayarı asla körlemesine tek bir sabit değerle açılmaz; toplam RAM, ZRAM boyutu ve son `some`/`full` PSI bellek baskısı profiline göre yalnızca yararlı ve güvenli donanım profillerinde (`>= 16 GiB` RAM vb. açık kurallarla, düşük RAM cihazlarda OOM riskini artırmayacak şekilde `0` korunarak) uygulanır.
- `sched_ext` BPF zamanlayıcısı ABI kararlılık riski nedeniyle Sprint 2'de varsayılan olarak etkinleştirilmez (`disabled`).

---

### Aşama 4: GPU Hızlandırmalı Hareketli Duvar Kâğıdı ve Donanım Sağlık İzleyicisi

**1. Sıfır-Boşta-Atık Hareketli Duvar Kâğıdı (`solar_wallpaper.rs`):**
- Mevcut `ffmpeg` VP9 -> MJPEG CPU çözümleme döngüsünün boşta `~3.0` çekirdek (`224%` `ffmpeg` + `78.8%` `quickshell-fedora`) ve `~600 MB` RAM tüketimi ortadan kaldırılır.
- Yeni tasarım:
  - Mümkün olduğunda donanım/GPU hızlandırmalı Qt6 Multimedia / Wayland doku oynatımı; donanım kod çözücü olmayan ortamlarda (ör. QEMU/llvmpipe) düşük kare hızı ve sınırlı tamponlu uyarlanabilir fallback.
  - **Otomatik Sıfır-CPU Duraklatma Kancaları:** Tam ekran veya ekranı tamamen kaplayan pencereler açıkken, `solar-lock` ekran kilidinde, DPMS/monitör uykusunda, `GameZone` aktifken veya pil tasarrufu profilinde oynatıcı donar ve `0.0%` CPU/GPU tüketir (`niri` IPC pencere/çalışma alanı olayıyla olay güdümlü tetikleme, sık polling olmadan).
  - Bütçe hedefi: Boşta görünür masaüstünde bile düşük donanım/GPU yükü, örtülü masaüstünde **%0.0 CPU** ve sıfır sızan `ffmpeg` / `quickshell` alt süreci.

**2. Donanım Sağlık İzleyicisi (`Hardware Health Monitor`):**
- `blaze-diag` içine entegre salt-okunur donanım telemetrisi ve eşik denetimi:
  - **Btrfs Aygıt Hata Sayaçları:** `btrfs device stats` (`write_io_errs`, `read_io_errs`, `flush_io_errs`, `corruption_errs`, `generation_errs > 0` erken uyarısı).
  - **NVMe / SATA SMART Özeti:** Kullanılabilir yedek blok oranı, sıcaklık, media/veri bütünlüğü hataları, aşınma yüzdesi.
  - **Termal & Güç Kısıtlaması:** CPU/GPU paket sıcaklığı ve throttling sayaçları.
  - **ZRAM & Linux PSI:** Sıkıştırma oranı, takas baskısı ve `/proc/pressure/{cpu,memory,io}` `some`/`full` eşikleri.
- Sonuçlar `blaze-doctor check --category hardware` üzerinden deterministik olarak raporlanır ve BlazeHouse / Ayarlar paneline bağlanmaya hazır JSON şeması sunar.

---

### Aşama 5: Canlı ISO Bellek Optimizasyonu, ISO Derlemesi, Çift Bellenimli QEMU E2E & İmzalı RPM Yayını

**Canlı ISO Bellek Bütçesi İyileştirmesi ([06-performans-butcesi.md](./06-performans-butcesi.md)):**
- Sprint 1 Aşama 8 ölçümünde (`Blaze-SolarEvolution-5-x86_64.iso` `-37`) `4 GiB` QEMU VM üzerinde WebUI açılış zirvesinde görülen `Firefox PSS = 705.73 MB` (BIOS) / `764.96 MB` (UEFI) ve `MemAvailable = 1326.23 MB` (BIOS) / `1220.74 MB` (UEFI) sapmalarını **bütçe eşiklerini gevşetmeden** çözmek için:
  - Canlı oturum + Anaconda WebUI kiosk Firefox profili bellek ayak izi (ZRAM yapılandırması, WebUI kiosk içerik/önbellek/GPU-süreci sınırları, canlı ISO sırasında gereksiz önyüklenen/arka planda oturan bileşenlerin ertelenmesi) optimize edilir.
  - Zorunlu kapı: `python3 -m tests.e2e.profile_live_installer --iso Blaze-SolarEvolution-5-x86_64.iso --firmware both --enforce-budget` komutu hem BIOS hem UEFI üzerinde `Firefox PSS <= 600 MB`, `MemAvailable >= 1400 MB` ve `0` zombi ile **`0` ihlal** vererek geçmelidir.

**Zorunlu Bitirme ve Yayın Kapısı (AGENTS.md + Kullanıcı Onay Şartı):**
1. Birim & entegrasyon testleri (`cargo test --locked --offline` + Python testleri) + `trust-reviewer` (`REVIEW blocker=0`).
2. `./build_f45_final.sh` ile yeni Live ISO imajının derlenmesi.
3. Çift bellenimli (`Legacy BIOS` + `UEFI OVMF`) QEMU doğrulamaları:
   - `LC_ALL=tr_TR.UTF-8 python3 -m tests.e2e.run_e2e --all --firmware both` (Plymouth, SolarUI masaüstü, FireHub, Anaconda WebUI görsel kontrolü)
   - `python3 -m tests.reliability.verify_stage8_upgrade_fault_kvm --firmware both`
   - `python3 -m tests.e2e.profile_live_installer --iso Blaze-SolarEvolution-5-x86_64.iso --firmware both --enforce-budget`
4. **İmzalı DNF5 RPM Güncelleme Yayını:** `packaging/ownership-manifest.yaml`, `packaging/packages.json` ve ilgili `.spec` sürümleri güncellenir; `./packaging/build-rpms.sh` (EdDSA/GPG imza + `rpm -K`), `./packaging/verify-repo.sh` (temiz Fedora 45 konteyner + `rpm -V` + OpenSCAP) ve `./packaging/publish-repo.sh` (`gh-pages` yayını) başarıyla çalıştırılır.

---

## 5. Başarı Ölçütleri ve Aşama 5 Doğrulama Durumu (TAMAMLANDI — 2026-12-09)

- `rpm -V blaze-release solarui solarui-config blaze-tools blaze-recovery` temiz kurulmuş ve yükseltilmiş sistemlerde paket dışı scriptlet sapması üretmez (`packaging/verify-repo.sh` exit `0`).
- `blaze-doctor check --json` sıfır ağ ve sıfır AI ile 8 kural kategorisini deterministik raporlar; `blaze-doctor fix` + `undo` hash-zincirli denetim defteri bozulmadan geri dönüş sağlar.
- Örtülü masaüstünde hareketli duvar kâğıdı `%0.0` CPU kullanır; oturumda sıfır `<defunct>` zombi bulunur.
- **Altın Live ISO (`Blaze-SolarEvolution-5.05.1-RC-x86_64.iso`, SHA-256 `6613e4c52e8069de58fea42b8db5b9a59b87ca0db31b50946e4edc9b7c2945dd`, `checkisomd5: PASS`):**
  - **4 GiB Bütçe Kapısı (eşikler gevşetilmeden):** BIOS `Firefox PSS = 435.93 MB`, `Min MemAvailable = 1470.68 MB`, `CPU PSI = 60.80`, `Zombies = 0` (`PASS`); UEFI `Firefox PSS = 457.60 MB`, `Min MemAvailable = 1455.30 MB`, `CPU PSI = 59.83`, `Zombies = 0` (`PASS`).
  - **Çift Bellenimli QEMU E2E (BIOS + UEFI):** Plymouth, SolarUI masaüstü, We10X, FireHub ve Anaconda WebUI görsel olarak doğrulandı (`0` başarısız systemd birimi).
  - **4 Aşamalı Adversarial QA Kıyaslaması (`SELinux=Enforcing` + `auditd`):** `12/12` çekirdek uygulama + 15x boyutlandırma, `15/15` ardışık kabuk hot-swap (`-172 MB` delta, `0` zombi), FireHub + BlazeHouse + indirme iptali, 80 spam tıklama + 63 hatalı girdi fuzz testi (`0` coredump, `0` BlazeOS SELinux AVC, `FUZZ_PANICS=0`, `FUZZ_INJECTED=0`) -> ayrıntılar [QA_BENCHMARK_REPORT.md](../../QA_BENCHMARK_REPORT.md).
  - **İmzalı DNF5 RPM Yayını:** `solarui-5.05.1-41`, `blaze-tools-5.05.1-16`, `solarui-config-5.05.1-30` ve tüm 13 imzalı paket `gh-pages` deposuna yayınlandı.
