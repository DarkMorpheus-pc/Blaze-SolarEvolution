# BlazeOS Güvenilirlik ve Sistem Zekası Mimarisi (Sprint 0)

Bu dizin, BlazeOS / Blaze SolarEvolution için onaylanmış kararlılık, otomatik kurtarma, performans bütçesi ve Yapay Zekâ işlem güvenliği mimarisinin Sprint 0 tasarım belgelerini içerir.

## Belgeler

1. [00-ilkeler.md](./00-ilkeler.md) — Sabit mimari ilkeler, Sprint 0–4 geliştirme sırası ve 7 zorunlu başarı senaryosu.
2. [01-mevcut-durum-denetimi.md](./01-mevcut-durum-denetimi.md) — Mevcut Btrfs düzeni, `blaze-snapshot`, `09_berp`, `akmods`, RPM scriptlet mutasyonları, arka plan süreçleri ve QEMU E2E test altyapısı denetimi.
3. [02-nesil-ve-snapshot-tasarimi.md](./02-nesil-ve-snapshot-tasarimi.md) — Sistem Nesli (`Generation`) manifest JSON şeması, rollback dışı defter/günlük alt hacimleri, çekirdek koruma (`pinning`) ve ön kontroller.
4. [03-acilis-durum-makinesi.md](./03-acilis-durum-makinesi.md) — Bootloader bağımsız durum makinesi (`STAGED`, `PENDING_TXN`, `TRIAL`, `GOOD`, `BAD`, `ROLLED_BACK`), elektrik kesintisi koruması, çift seviyeli (`System` vs `Session`) sağlık kontrolü ve GRUB/Limine/`systemd-boot` adaptörleri.
5. [04-kernel-surucu-kapisi.md](./04-kernel-surucu-kapisi.md) — Sürücü (`akmods`) hazır olmadan yeni çekirdeği varsayılan yapmayan Kernel/Driver Gate tasarımı ve Secure Boot/MOK kısıtları.
6. [05-test-matrisi.md](./05-test-matrisi.md) — QEMU hata enjeksiyonu test matrisi (elektrik kesintisi, sahte başarısız `akmod`, disk doluluğu, bozuk `niri.kdl`, ikinci rollback döngüsü).
7. [06-performans-butcesi.md](./06-performans-butcesi.md) — Ölçülen referans değerler ve sürüm regresyon kapısı için önerilen CPU/RAM/PSI eşikleri.
8. [07-acik-kararlar.md](./07-acik-kararlar.md) — Sprint 1 kodlamasına başlamadan önce onaylanması gereken 7 açık mimari karar.
