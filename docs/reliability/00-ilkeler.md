# BlazeOS Güvenilirlik ve Sistem Zekası Mimarisi: Temel İlkeler

Bu belge dizisi, BlazeOS / Blaze SolarEvolution için onaylanmış güvenilirlik, kurtarma, bakım ve sistem zekası yol haritasının Sprint 0–2 mimari denetim ve uygulama spesifikasyonudur.

## 1. Değiştirilemez Mimari İlkeler

1. **Güvenilirlik, performanstan önce gelir.**
2. **Geri alınamayan sistem değişikliği varsayılan olarak yapılmaz.**
3. BlazeAI tarafından sistemde gerçekleştirilen tüm işlemler **Polkit yetkilendirmesi**, **eklemeli ve hash-zincirli işlem kaydı (append-only, hash-chained audit log)** ve **sistem güncellemeleriyle aynı geri alınabilir işlem (transaction) motoru** üzerinden yürütülür.
4. **Adlandırma ayrımı:** `blaze-doctor` yapay zekâdan bağımsız, deterministik ve kurallara dayalı denetim/onarım aracıdır. **Blaze System Doctor** ise ortak teşhis arka ucunu (`Diagnostic Backend`) kullanan, yapay zekâ destekli açıklama ve kontrollü onarım arayüzüdür.
5. **MGLRU `min_ttl_ms` ve `sched_ext`:** İlk sürümün zorunlu bileşeni değildir; yalnızca donanım ve bellek profiline göre seçmeli uygulanır (`sched_ext` BPF arayüzünün ABI kararlılığı garanti değildir; korunan çalışma kümesi RAM'i aşarsa `min_ttl_ms` OOM Killer tetikleyebilir).
6. **Arka plan servis kaynak kontrolü:** Varsayılan olarak `CPUWeight`, `MemoryHigh`, `IOWeight` ve yaşam döngüsü kontrolleri (`socket`/D-Bus aktivasyonu, boşta çıkış) tercih edilir; katı `CPUQuota` ve `MemoryMax` sınırları yalnızca uygun görülen, kritik olmayan servislere uygulanır.
7. **BlazeOS Atomic (2027 araştırma hattı):** `bootc` / `composefs` tabanlı salt-okunur mimari ayrı bir 2027 araştırma projesidir. Mevcut sınırlamalar nedeniyle erken üretime alınmaz: `composefs` arka ucunda henüz boot counting bulunmaması, `bootc-boot-complete.service` olmaması, GRUB/UKI rollback davranışının tam iki deployment varsayması ve salt-okunur `/` yapısının tek başına `/etc` ve `/var` içindeki yapılandırma sapmasını (configuration drift) ortadan kaldırmaması.
8. **Tek kaynaklı durum defteri:** Tüm sistem nesli, durum bayrağı ve yaşam döngüsü geçişleri tek bir çekirdek kayıt motoru (`blaze-generations` / `/var/lib/blaze/generations/`) tarafından dosya kilidi (`flock`), atomik yazma ve SHA-256 hash-zincirli olay günlüğü (`events.jsonl`) ile yönetilir; kabuk betikleri defteri doğrudan elle düzenlemez.
9. **Düzen sürümü uyumluluğu (`layout_version`):** Depolama düzeni sürümlendirilir (`/etc/blazeos/layout_version`); göç öncesi nesiller otomatik rollback adayı yapılmaz ve Btrfs olmayan kurulumlarda otomatik rollback devre dışıdır.
10. **Kalıcı veri vs. sistem sınırı:** `/home`, `/var/log`, `/var/lib/blaze` ve `/var/lib/{flatpak,containers,libvirt}` root rollback dışındadır; buna karşılık `/etc/{flatpak,containers,libvirt}` yapılandırmaları root ile geri döner ve yükseltmelerde veri şeması uyumluluğu doğrulanır.
11. **Donanım sınırlaması dürüstlüğü ve `/boot` bütçesi:** Limine gibi önyükleyicilerde erken kernel panik sayacı garanti edilmez (kısıtlı/degraded fallback); `/boot` hardlink korumasının disk alanını tüketmemesi için hash-kapılı `dracut` yenilemesi Sprint 1 çekirdek koruma aşamasının zorunlu önkoşuludur.

---

## 2. Onaylı Geliştirme Sırası

| Faz | Ad | Odak ve Bileşenler |
| --- | --- | --- |
| **P0 · Tamamlandı** | **Sprint 0 – Architecture Audit** | `blaze-snapshot` ve `blaze-boot-success.service` denetimi, 7 nihai mimari karar ([07-acik-kararlar.md](./07-acik-kararlar.md)), nesil defteri (`08`), kalıcı durum göçü (`09`) ve çekirdek koruma (`10`) spesifikasyonları. |
| **P0 · Tamamlandı** | **Sprint 1 – System Reliability** | 8 aşamalı sırayla tamamlanıp Legacy BIOS + UEFI OVMF QEMU doğrulamalarından geçirilmiş ve imzalı RPM güncellemesi yayınlanmıştır. |
| **P1 · Planlandı** | **Sprint 2 – System Maintenance** | Katmanlı Yapılandırma + numaralı Göç Motoru, deterministik `blaze-doctor` + ortak `blaze-diag`, Arka Plan Servis Yönetimi (`Weight`/`MemoryHigh`/MGLRU), GPU/sıfır-boşta-atık hareketli duvar kâğıdı + Donanım Sağlığı İzleyicisi, Canlı ISO bellek bütçesi (`<= 600 MB` Firefox PSS / `>= 1400 MB` `MemAvailable`) + ISO + Çift Bellenimli QEMU E2E + imzalı RPM yayını ([11-sprint2-sistem-bakimi.md](./11-sprint2-sistem-bakimi.md)). *(Not: Hash-kapılı `dracut` Sprint 1 Aşama 3'e, `welcome` ve `wl-paste` zombi süreç düzeltmesi Sprint 1 Aşama 8'e çekilmiştir.)* |
| **P2 · Akıllı İşletim Sistemi** | **Sprint 3 – Blaze Intelligence** | Blaze System Doctor (AI açıklamalı katman), AI Action Transactions (Polkit + snapshot/geri alma), Blaze Intents (D-Bus eylem arayüzü), AI Transparency Log, Per-App Time Machine, AI Virtual Display (izole Niri sanal ekranı) araştırması. |
| **2027 · Uzun Vadeli** | **Sprint 4 – BlazeOS Atomic** | `bootc` / OSTree / `composefs` değerlendirmesi, kriptografik imzalı sistem imajları, salt-okunur sistem mimarisi, imaj tabanlı güncelleme ve rollback prototipi, GRUB / Limine uyumluluk araştırması. |

### Sprint 1 Aşamalı Uygulama Planı (8 Aşama)

| Aşama | Bileşen | Kapsam ve Teslimat | Spesifikasyon |
| --- | --- | --- | --- |
| **Aşama 1** | **Generation Registry (`blaze-generations`)** | Bağımsız Rust kütüphanesi + `blaze-gen` CLI (`registry.json`, atomik/kilitli `manifest.json`, SHA-256 hash-zincirli `events.jsonl`, saf `gc_plan`, bozuk JSON `.corrupt-*` karantinası). | [08-generation-registry.md](./08-generation-registry.md) |
| **Aşama 2** | **Persistent State Layout (`v1 -> v2`)** | Tek göç aracı (`blaze-layout`): `var-log`, `var-lib-blaze`, `var-lib-flatpak`, `var-lib-containers`, `var-lib-libvirt` alt hacim göçü (offline-update + yeni kurulum `postinstall`), `layout_version`, Btrfs/data+metadata ön kontrolü. | [09-kalici-durum-gocu.md](./09-kalici-durum-gocu.md) |
| **Aşama 3** | **Kernel Artifact Pinning & Gate** | `/boot/blaze-generations/<gen>/` hardlink koruma, pre-DNF pinning + post-DNF arşivleme, `akmods` kritik/opsiyonel sürücü kapısı, Secure Boot/MOK kontrolü ve **hash-kapılı `dracut` yenilemesi** (`solarui-config.spec`). | [10-kernel-artifact-pinning.md](./10-kernel-artifact-pinning.md) |
| **Aşama 4** | **Boot State Machine & Transaction Integration** | `blazeos-offline-update` ve `blaze-snapshot` içine `STAGED -> PENDING_TXN -> TRIAL(N) -> GOOD/BAD/ROLLED_BACK` akışının ve elektrik kesintisi bayraklarının entegrasyonu. | [03-acilis-durum-makinesi.md](./03-acilis-durum-makinesi.md) |
| **Aşama 5** | **GRUB Rollback Adapter** | `/boot/grub2/grubenv` (`blaze_txn`, `boot_tries`, `blaze_active_gen`, `blaze_fallback_gen`) ile `09_berp` entegrasyonu ve BLS giriş bağlama. | [03-acilis-durum-makinesi.md](./03-acilis-durum-makinesi.md) |
| **Aşama 6** | **Limine Adapter (Degraded)** | Erken kullanıcı alanı deneme sayacı ve Limine menüsü nesil seçimi (erken kernel panik sınırı belgeli). | [07-acik-kararlar.md](./07-acik-kararlar.md) |
| **Aşama 7** | **Two-Tier Health (`System` & `Session`)** | `/usr/lib/blaze/health-check/{required.d,wanted.d}` ve `~/.local/state/blazeos/last_good_config/` tabanlı oturum kurtarma. | [03-acilis-durum-makinesi.md](./03-acilis-durum-makinesi.md) |
| **Aşama 8** | **QEMU Upgrade & Fault Injection Suite** | Eski (`N-1`) sürümden gerçek HTTP/DNF5 çevrimdışı yükseltme + `T1a`/`T1b`/`T1c` elektrik kesintisi, `T2` bozuk çekirdek, `T3` sahte başarısız kritik `akmod-failtest`, `T4` oturum kurtarma, `T5` servis çökmesi, `T8` disk doluluğu, `T9` BERE eskalasyonu (`verify_stage8_upgrade_fault_kvm.py`) ve `profile_live_installer.py` + `performance_budget.py` performans bütçesi kapısı. | [05-test-matrisi.md](./05-test-matrisi.md) |

> **Sprint 1 Bitirme Kriteri:** Tüm 8 aşama tamamlanıp [05-test-matrisi.md](./05-test-matrisi.md) ve [06-performans-butcesi.md](./06-performans-butcesi.md) içindeki QEMU yükseltme + hata enjeksiyonu testleri hem Legacy BIOS hem UEFI OVMF üzerinde sıfır insan müdahalesiyle geçmeden Sprint 1 tamamlanmış sayılmaz.

### Sprint 2 Aşamalı Uygulama Planı (5 Aşama)

| Aşama | Bileşen | Kapsam ve Teslimat | Spesifikasyon |
| --- | --- | --- | --- |
| **Aşama 1** | **Katmanlı Yapılandırma & Göç Motoru** | `/usr/share` varsayılan + `/etc` sistem + `$XDG_CONFIG_HOME` kullanıcı farkı katmanı; numaralı geri alınabilir göç motoru (`blaze-config-migrate`); `%posttrans` tek yönlü `sed`/`cp` mutasyonlarının temizlenmesi. | [11-sprint2-sistem-bakimi.md](./11-sprint2-sistem-bakimi.md) |
| **Aşama 2** | **Ortak Teşhis Arka Ucu (`blaze-diag`) & `blaze-doctor`** | Yapay zekâdan bağımsız, deterministik `check` / `explain` kuralları; Polkit yetkili, geri alınabilir ve hash-zincirli (`/var/lib/blaze/doctor/events.jsonl`) `fix` / `undo`. | [11-sprint2-sistem-bakimi.md](./11-sprint2-sistem-bakimi.md) |
| **Aşama 3** | **Arka Plan Servis Yönetimi & Seçmeli MGLRU** | Birinci taraf birimlerde `CPUWeight` / `IOWeight` / `MemoryHigh`, socket/D-Bus/boşta yaşam döngüsü, donanım/RAM/PSI eşikli seçmeli MGLRU (`sched_ext` kapalı). | [11-sprint2-sistem-bakimi.md](./11-sprint2-sistem-bakimi.md) |
| **Aşama 4** | **GPU Hareketli Duvar Kâğıdı & Donanım Sağlığı** | `ffmpeg` MJPEG CPU döngüsünün yerine GPU hızlandırmalı ve örtülü masaüstünde `%0.0` CPU duraklatmalı oynatıcı; `btrfs device stats`, SMART, termal ve ZRAM/PSI izleme. | [11-sprint2-sistem-bakimi.md](./11-sprint2-sistem-bakimi.md) |
| **Aşama 5** | **Canlı ISO Bellek Bütçesi, ISO Derlemesi, QEMU E2E & RPM Yayını** | `Firefox PSS <= 600 MB`, `MemAvailable >= 1400 MB` bütçe kapısı (`--enforce-budget`), `build_f45_final.sh` ISO, çift bellenimli QEMU E2E + imzalı DNF5 RPM yayını. | [11-sprint2-sistem-bakimi.md](./11-sprint2-sistem-bakimi.md) |

---

## 3. Başarı Kriteri: Zorunlu Geçiş Senaryoları

Bu mimari özellik sayısıyla değil, aşağıdaki senaryoları otomatik QEMU/entegrasyon testlerinde insan müdahalesi olmadan geçebilmesiyle ölçülür (ayrıntılı hata enjeksiyonu ve beklenen durum geçişleri için bkz. [05-test-matrisi.md](./05-test-matrisi.md)):

| No | Test Senaryosu | Beklenen Sonuç |
| --- | --- | --- |
| 1 | Güncelleme sırasında elektrik kesilmesi | Önceki tutarlı sistem nesli açılmalı |
| 2 | Yeni kernel açılmıyor | Önceki çalışan kernel / sistem nesli kullanılmalı |
| 3 | NVIDIA / kmod sürücüsü derlenemiyor | Çalışan önceki kernel ve sürücü korunmalı |
| 4 | Kullanıcı `niri.kdl` yapılandırması bozuk | Kök sistem rollback tetiklenmeden oturum kurtarma / son çalışan kullanıcı ayarı devreye girmeli |
| 5 | Güncelleme sonrası kritik servis çökmüş | Başarılı açılış ilan edilmemeli; otomatik geri alma tetiklenmeli |
| 6 | Eski sürümden yükseltme | Kullanıcı ayarları ve verileri korunmalı, sürüklenme olmamalı |
| 7 | Yapay zekâ hatalı sistem değişikliği yaptı | Polkit + işlem kaydına bağlı tek adımlı geri alma ile değişiklik geri alınabilmeli |
