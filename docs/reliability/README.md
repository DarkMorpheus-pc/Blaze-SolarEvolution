# BlazeOS Güvenilirlik ve Sistem Zekası Mimarisi (Sprint 0–2)

Bu dizin, BlazeOS / Blaze SolarEvolution için onaylanmış kararlılık, otomatik kurtarma, bakım hijyeni, performans bütçesi ve Yapay Zekâ işlem güvenliği mimarisinin Sprint 0 denetim belgelerini, Sprint 1 mühendislik spesifikasyonlarını ve Sprint 2 sistem bakımı planını içerir.

## Belgeler

1. [00-ilkeler.md](./00-ilkeler.md) — Sabit mimari ilkeler (1–11), Sprint 1'in 8 aşamalı uygulama planı, Sprint 0–4 yol haritası ve 7 zorunlu başarı senaryosu.
2. [01-mevcut-durum-denetimi.md](./01-mevcut-durum-denetimi.md) — Mevcut Btrfs düzeni, `blaze-snapshot`, `09_berp`, `akmods`, RPM scriptlet mutasyonları, arka plan süreçleri ve QEMU E2E test altyapısı denetimi.
3. [02-nesil-ve-snapshot-tasarimi.md](./02-nesil-ve-snapshot-tasarimi.md) — Sistem Nesli (`Generation`) ve onaylı alt hacim düzenine genel bakış (`08` ve `09` özet çerçevesi).
4. [03-acilis-durum-makinesi.md](./03-acilis-durum-makinesi.md) — Bootloader bağımsız durum makinesi (`STAGED`, `PENDING_TXN`, `TRIAL`, `GOOD`, `BAD`, `ROLLED_BACK`), elektrik kesintisi koruması, çift seviyeli (`System` vs `Session`) sağlık kontrolü ve GRUB/Limine/`systemd-boot` adaptörleri.
5. [04-kernel-surucu-kapisi.md](./04-kernel-surucu-kapisi.md) — Sürücü (`akmods`) hazır olmadan yeni çekirdeği varsayılan yapmayan Kernel/Driver Gate tasarımı ve Secure Boot/MOK kısıtları.
6. [05-test-matrisi.md](./05-test-matrisi.md) — QEMU hata enjeksiyonu test matrisi (elektrik kesintisi, sahte başarısız `akmod`, disk doluluğu, bozuk `niri.kdl`, ikinci rollback döngüsü) ve [verify_stage8_upgrade_fault_kvm.py](../../tests/reliability/verify_stage8_upgrade_fault_kvm.py) çift-donanım (`BIOS` + `UEFI`) süiti.
7. [06-performans-butcesi.md](./06-performans-butcesi.md) — Ölçülen referans değerler, [profile_live_installer.py](../../tests/e2e/profile_live_installer.py) + [performance_budget.py](../../tests/reliability/performance_budget.py) bütçe kapısı ve sürüm regresyon eşikleri.
8. [07-acik-kararlar.md](./07-acik-kararlar.md) — 8 Aralık 2026 tarihinde kesinleştirilen 7 nihai mimari karar (`RESOLVED`).
9. [08-generation-registry.md](./08-generation-registry.md) — **Sprint 1 Aşama 1 Sözleşmesi:** `blaze-generations` Rust kütüphanesi ve `blaze-gen` CLI tasarımı, şema v1, durum geçişleri, dosya kilitleme, bozuk dosya karantinası, SHA-256 hash-zincirli `events.jsonl` ve saf `gc_plan` mantığı.
10. [09-kalici-durum-gocu.md](./09-kalici-durum-gocu.md) — **Sprint 1 Aşama 2 Sözleşmesi:** Kalıcı durum düzeni `v1 -> v2` tek seferlik Btrfs alt hacim göçü (`var-log`, `var-lib-blaze`, `var-lib-{flatpak,containers,libvirt}`), elektrik kesintisine dayanıklı adımlar ve geri alma prosedürü.
11. [10-kernel-artifact-pinning.md](./10-kernel-artifact-pinning.md) — **Sprint 1 Aşama 3 Sözleşmesi:** `/boot/blaze-generations/<gen>/` hardlink çekirdek koruma, DNF öncesi/sonrası sıralama, in-place değişim koruması, `/boot` kapasite bütçesi ve hash-kapılı `dracut` önkoşulu.
12. [11-sprint2-sistem-bakimi.md](./11-sprint2-sistem-bakimi.md) — **Sprint 2 Spesifikasyonu (5 Aşama):** Katmanlı yapılandırma ve numaralı göç motoru, deterministik `blaze-doctor` CLI + ortak `blaze-diag`, arka plan servis QoS + seçmeli MGLRU, GPU/sıfır-boşta-atık hareketli duvar kâğıdı + donanım sağlığı izleyicisi, Canlı ISO bellek optimizasyonu + çift bellenimli QEMU E2E + imzalı RPM güncelleme yayını.
