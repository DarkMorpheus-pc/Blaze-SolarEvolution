# Nihai Mimari Kararlar (RESOLVED)

Sprint 1 uygulamasına geçilmeden önce netleştirilen **7 teknik karar** 8 Aralık 2026 tarihinde onaylanarak kesinleştirilmiştir. Tüm alt tasarım belgeleri ([08-generation-registry.md](./08-generation-registry.md), [09-kalici-durum-gocu.md](./09-kalici-durum-gocu.md), [10-kernel-artifact-pinning.md](./10-kernel-artifact-pinning.md)) bu kararlara bağlanmıştır.

---

## 1. Mevcut Kurulu Sistemlerde `/var/log` ve `/var/lib/blaze` Alt Hacim Göçü

- **Durum:** `RESOLVED (2026-12-08)` — **Seçenek A (Tek Seferlik Btrfs Alt Hacim Göçü)**
- **Karar:**
  - Yeni kurulumlarda (`postinstall`) ve mevcut kurulu sistemlerde (`blazeos-offline-update` içinde) aynı tek göç motoru kullanılarak `var-log` (`/var/log`) ve `var-lib-blaze` (`/var/lib/blaze`) ayrı Btrfs alt hacimleri olarak oluşturulur ve `/etc/fstab` içine eklenir.
  - Günlükler ve BlazeOS işlem/olay defterleri asla root rollback ile geçmişe döndürülmez; `/boot` kalıcı log veya veritabanı deposu olarak kullanılmaz.
  - **Zorunlu Ek Kural (`layout_version`):** `/etc/blazeos/layout_version` (`1` → `2`) ve nesil manifestindeki `layout_version` alanı üzerinden düzen sürümü takip edilir. Göç öncesi (`layout_version < 2`) nesiller otomatik rollback adayı olmaktan çıkarılır; yalnızca manuel kurtarma için geçici olarak saklanır.
  - Btrfs olmayan kurulumlarda otomatik rollback, desteklenen disk düzenine geçilene kadar devre dışı bırakılır.
- **Ayrıntılı Tasarım:** [09-kalici-durum-gocu.md](./09-kalici-durum-gocu.md)

---

## 2. `/var/lib/flatpak`, `/var/lib/containers` ve `/var/lib/libvirt` Kapsamı

- **Durum:** `RESOLVED (2026-12-08)` — **Seçenek A (Root Rollback Dışında Tutulacak)**
- **Karar:**
  - `/var/lib/flatpak`, `/var/lib/containers` ve `/var/lib/libvirt` bağımsız kalıcı Btrfs alt hacimleri (`var-lib-flatpak`, `var-lib-containers`, `var-lib-libvirt`) olarak ayrılır ve root rollback dışında tutulur.
  - Flatpak uygulama/runtime verileri, Podman konteyner imajları/birimleri ve Libvirt sanal makine diskleri/durumları kök sistem geri alındığında korunur.
  - **Zorunlu Ek Kurallar:**
    1. Sistem yükseltmelerinde bu katmanların kalıcı veri/şema uyumluluğu kontrol edilir; köklü şema değişikliği bekleniyorsa yükseltme öncesi uyarı/yedekleme kapısı uygulanır.
    2. Kullanıcı arayüzünde hangi verilerin rollback kapsamı dışında olduğu (`home`, `/var/lib/{flatpak,containers,libvirt}`, `/var/log`, `/var/lib/blaze`) açıkça gösterilir.
    3. Sistem tarafındaki `/etc/flatpak`, `/etc/containers` ve `/etc/libvirt` yapılandırmaları `root` alt hacmi içinde kalarak sistem nesliyle birlikte geri döner.
- **Ayrıntılı Tasarım:** [09-kalici-durum-gocu.md](./09-kalici-durum-gocu.md)

---

## 3. Limine Bootloader Destek Düzeyi

- **Durum:** `RESOLVED (2026-12-08)` — **Seçenek A (Kısıtlı / Degraded Limine Desteği)**
- **Karar:**
  - **GRUB** (`/boot/grub2/grubenv` okuma/yazma desteğiyle) tam ön-önyükleme otomatik rollback ve işlem kesintisi kurtarmasını sağlar.
  - **Limine** (v12.x üzerinde UAPI `boot_tries` veya kalıcı dosya yazma yeteneği bulunmadığından) **kısıtlı/degraded** destek sınıfında yer alır: erken kullanıcı alanı (`initrd`/erken systemd sayacı) başarısız açılışlarda sonraki boot için geri alma girişi yazabilir ve Limine menüsünden manuel nesil seçimi sunar; ancak gerçek erken kernel paniklerinde ön-önyükleyici düzeyi otomatik sayaç düşürme garanti edilmez.
  - Kurulum sihirbazı ve `blaze-doctor` belgelerinde GRUB ile Limine arasındaki bu destek farkı açıkça belirtilir.

---

## 4. Sistem Nesli Saklama Sayısı (`Retention`) ve En Az Boş Alan Eşiği

- **Durum:** `RESOLVED (2026-12-08)` — **Sabit Eşik + Dinamik İşlem Payı**
- **Karar:**
  - **`KEEP_GENERATIONS = 4` (`GOOD` nesiller):** Halihazırda çalışan aktif `GOOD` nesil bu `4` sayısına **dahildir** (1 aktif + en fazla 3 geriye dönük `GOOD` nesil).
  - **`PENDING` (`staging`/`pending_txn`) ve `TRIAL` nesiller** bu `4` `GOOD` kotasının **dışında** tutulur ve aktif/korunan durumda iken çöp toplama (`gc`) tarafından asla silinmez.
  - **Btrfs Kök Ön Kontrolü:** Sabit taban **`5 GiB`** + tahmini güncelleme yazma boyutu kadar boş alan yoksa güncelleme başlamadan reddedilir; kontrol hem Btrfs **data** hem de **metadata** tahsis uzayını kapsar (`sysfs` + `statvfs`, `qgroups` kapalı).
  - **`/boot` (`ext4`) Ön Kontrolü:** Sabit taban **`250 MiB`** + yeni kurulacak çekirdek + initramfs boyutu kadar boş alan yoksa işlem reddedilir; küçük `/boot` bölümlerinde mevcut doluluk ve beklenen artifakt boyutu denetlenir.

---

## 5. Çekirdek Koruma (`Kernel Pinning`) Mekanizması

- **Durum:** `RESOLVED (2026-12-08)` — **Seçenek A (`/boot/blaze-generations/<id>/` Hardlink Pinning)**
- **Karar:**
  - Her sistem neslinin aktif çekirdek ve `initramfs` artifaktları `/boot/blaze-generations/<gen_id>/` altında **hardlink** ile korunur (`ext4` içinde aynı dosya sisteminde inode paylaşır, `copy_file_range` veya kopya fallback'i gerekirse kayıtlı olarak kullanılır).
  - **Sıra zorunluluğu:** Yeni güncelleme `dnf5` ile eski çekirdek paketlerini silmeden **önce** (`pre_transaction`) korunan mevcut nesillerin çekirdekleri pinlenir; `dnf5` ve `akmods` sonrası (`post_transaction`) yeni `TRIAL` neslinin çekirdeği arşivlenir.
  - Her artifakt için SHA-256 ve `(dev, ino)` bütünlüğü `artifacts.json` içinde saklanır. Eğer bir araç dosyayı inplace değiştirirse hash/inode uyuşmazlığı yakalanır.
  - **Sprint 1'e Çekilen Önkoşul:** Mevcut `solarui-config.spec` içindeki koşulsuz `dracut --force` yenilemesi her sürümde `~184 MiB` yeni `initramfs` inodu üreterek `/boot` hardlink paylaşımını kıracağından, **hash-kapılı `dracut` yenilemesi Sprint 2'den Sprint 1 Aşama 3'e alınmıştır.**
- **Ayrıntılı Tasarım:** [10-kernel-artifact-pinning.md](./10-kernel-artifact-pinning.md)

---

## 6. Oturum Seviyesi "Son Çalışan Kullanıcı Yapılandırması" (`last_good`) Konumu

- **Durum:** `RESOLVED (2026-12-08)` — **Seçenek A (`~/.local/state/blazeos/last_good_config/`)**
- **Karar:**
  - Kullanıcı oturumu doğrulandığında (`niri validate -c ~/.config/solarui/niri.kdl` başarılı ve oturum çökme penceresini aştığında) kullanıcıya ait yapılandırmalar (`niri.kdl`, `config.toml`) XDG durum dizininde `~/.local/state/blazeos/last_good_config/` (`$XDG_STATE_HOME` veya `$HOME/.local/state` üzerinden çalışma zamanında çözülür) altında saklanır.
  - Kullanıcı başına doğal dosya sahipliği ve `sudo`/Polkit gerektirmeden yalıtım sağlanır.

---

## 7. Başarılı Açılış İlânında Kullanıcı Oturumu (`Autologin` vs SDDM) Şartı

- **Durum:** `RESOLVED (2026-12-08)` — **Seçenek A (`System Health` Tek Başına Yeterlidir)**
- **Karar:**
  - `System Health` (etkin görüntü yöneticisi / `sddm.service` aktif ve `required.d` denetimleri başarılı) sağlandığında, autologin etkin olsa dahi sistem nesli `TRIAL -> GOOD` olarak mühürlenir ve boot sayacı sıfırlanır.
  - Autologin veya kullanıcı girişi sonrasında yalnızca kullanıcı oturumu / kompozitör yapılandırmasından kaynaklanan hatalar `Session Health` tarafından `~/.local/state/blazeos/last_good_config/` veya sistem güvenli varsayılanıyla kurtarılır; **asla gereksiz root rollback tetiklenmez.**
