# BlazeOS Güvenilirlik ve Sistem Zekası Mimarisi: Temel İlkeler

Bu belge dizisi, BlazeOS / Blaze SolarEvolution için onaylanmış güvenilirlik, kurtarma, bakım ve sistem zekası yol haritasının Sprint 0 mimari denetim ve tasarım spesifikasyonudur.

## 1. Değiştirilemez Mimari İlkeler

1. **Güvenilirlik, performanstan önce gelir.**
2. **Geri alınamayan sistem değişikliği varsayılan olarak yapılmaz.**
3. BlazeAI tarafından sistemde gerçekleştirilen tüm işlemler **Polkit yetkilendirmesi**, **eklemeli ve hash-zincirli işlem kaydı (append-only, hash-chained audit log)** ve **sistem güncellemeleriyle aynı geri alınabilir işlem (transaction) motoru** üzerinden yürütülür.
4. **Adlandırma ayrımı:** `blaze-doctor` yapay zekâdan bağımsız, deterministik ve kurallara dayalı denetim/onarım aracıdır. **Blaze System Doctor** ise ortak teşhis arka ucunu (`Diagnostic Backend`) kullanan, yapay zekâ destekli açıklama ve kontrollü onarım arayüzüdür.
5. **MGLRU `min_ttl_ms` ve `sched_ext`:** İlk sürümün zorunlu bileşeni değildir; yalnızca donanım ve bellek profiline göre seçmeli uygulanır (`sched_ext` BPF arayüzünün ABI kararlılığı garanti değildir; korunan çalışma kümesi RAM'i aşarsa `min_ttl_ms` OOM Killer tetikleyebilir).
6. **Arka plan servis kaynak kontrolü:** Varsayılan olarak `CPUWeight`, `MemoryHigh`, `IOWeight` ve yaşam döngüsü kontrolleri (`socket`/D-Bus aktivasyonu, boşta çıkış) tercih edilir; katı `CPUQuota` ve `MemoryMax` sınırları yalnızca uygun görülen, kritik olmayan servislere uygulanır.
7. **BlazeOS Atomic (2027 araştırma hattı):** `bootc` / `composefs` tabanlı salt-okunur mimari ayrı bir 2027 araştırma projesidir. Mevcut sınırlamalar nedeniyle erken üretime alınmaz: `composefs` arka ucunda henüz boot counting bulunmaması, `bootc-boot-complete.service` olmaması, GRUB/UKI rollback davranışının tam iki deployment varsayması ve salt-okunur `/` yapısının tek başına `/etc` ve `/var` içindeki yapılandırma sapmasını (configuration drift) ortadan kaldırmaması.

---

## 2. Onaylı Geliştirme Sırası

| Faz | Ad | Odak ve Bileşenler |
| --- | --- | --- |
| **P0 · Öncelikli** | **Sprint 0 – Architecture Audit** | `blaze-snapshot` ve `blaze-boot-success.service` denetimi, Btrfs nesil/manifest tasarımı, bootloader bağımsız açılış durum makinesi, kernel/sürücü kapısı tasarımı, performans bütçesi ve test matrisi. *(Bu belge seti)* |
| **P0 · Kritik Güvenlik** | **Sprint 1 – System Reliability** | Smart Automatic Rollback, iki seviyeli Boot Failure Detection, Kernel / Driver Gate (`akmods` kapısı), koordineli Btrfs sistem nesli & `/boot` koruması, QEMU Upgrade Testing (`golden` disk yükseltme + hata enjeksiyonu), Performance Regression Gate. |
| **P1 · Kararlılık** | **Sprint 2 – System Maintenance** | Layered Settings (sistem varsayılanları + kullanıcı katmanı), numaralı Configuration Migration Engine, deterministik `blaze-doctor`, Background Service Management (`Weight`/`MemoryHigh`/zombie düzeltmesi), koşulsuz `dracut` yenilemesinin giderilmesi (checksum kontrolü), GPU duvar kâğıdı + Hardware Health Monitor. |
| **P2 · Akıllı İşletim Sistemi** | **Sprint 3 – Blaze Intelligence** | Blaze System Doctor (AI açıklamalı katman), AI Action Transactions (Polkit + snapshot/geri alma), Blaze Intents (D-Bus eylem arayüzü), AI Transparency Log, Per-App Time Machine, AI Virtual Display (izole Niri sanal ekranı) araştırması. |
| **2027 · Uzun Vadeli** | **Sprint 4 – BlazeOS Atomic** | `bootc` / OSTree / `composefs` değerlendirmesi, kriptografik imzalı sistem imajları, salt-okunur sistem mimarisi, imaj tabanlı güncelleme ve rollback prototipi, GRUB / Limine uyumluluk araştırması. |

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
