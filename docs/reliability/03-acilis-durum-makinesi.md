# Bootloader Bağımsız Açılış Durum Makinesi ve Çift Seviyeli Sağlık Kontrolü

Bu belge, başarısız güncellemeleri veya güncelleme ortasındaki elektrik kesintilerini otomatik tespit edip çalışan önceki sistem nesline dönebilen açılış durum makinesini tanımlar.

---

## 1. Durum Makinesi (`Boot State Machine`)

Mevcut [09_berp](../../blazeos_custom_apps/etc/grub.d/09_berp) + [blaze-boot-success.service](../../blazeos_custom_apps/etc/systemd/system/blaze-boot-success.service) yapısı yerine tüm bootloader adaptörlerinin uyması gereken soyut durum makinesi:

```mermaid
stateDiagram-v2
    [*] --> STAGED : "Guncelleme / AI degisikligi hazir"
    STAGED --> PENDING_TXN : "Islem baslamadan grubenv/bayrak yazilir"
    PENDING_TXN --> TRIAL : "Islem 0 ile bitti, deneme hakki N=2..3"
    PENDING_TXN --> BAD : "Elektrik kesintisi: yeniden acilista PENDING_TXN goruldu -> onceki GOOD acilir"
    TRIAL --> TRIAL : "Acilis denemesi (tries > 0), tries = tries - 1"
    TRIAL --> GOOD : "Sistem saglik kapisi gecti (greeter + required.d)"
    TRIAL --> BAD : "Deneme hakki 0 oldu veya kritik kapi basarisiz"
    GOOD --> ROLLED_BACK : "Bilincli veya otomatik rollback ile terk edildi"
    BAD --> [*] : "Onceki GOOD nesil secilir (bulunamazsa BERE kurtarma ortami)"
```

### Durum Tanımları

| Durum | Anlamı | Bootloader ve Kayıt Defteri Davranışı |
| --- | --- | --- |
| `STAGED` | Ön anlık görüntü ve manifest hazır, henüz değişiklik başlamadı | Normal nesil açılır |
| `PENDING_TXN` | Çevrimdışı RPM / AI işlemi **devam ediyor** | Açılış sırasında hâlâ `PENDING_TXN` görülürse yarım kalmış nesil `BAD` sayılır → **doğrudan önceki `GOOD` nesle dönülür** (`rollback` olayı `from`/`to` kaydeder) |
| `TRIAL(n)` | Yeni sistem nesli için `n` (önerilen: `2` veya `3`) deneme hakkı var | Her açılışta `n` bir azaltılır; `n == 0` olursa `BAD` ilan edilir |
| `GOOD` | Sistem sağlık kapısından geçti (`System Health`: greeter + `required.d`) | Normal varsayılan açılış nesli olarak mühürlenir (autologin olsa bile oturum beklenmez) |
| `BAD` | Yeni nesil açılmadı, işlem yarım kaldı veya kritik sağlık kapısından geçemedi | Bootloader bu nesli atlar; asla geri dönüş adayı olmaz |
| `ROLLED_BACK` | Daha önce çalışan bir `GOOD` nesil, manuel geri alma veya yeni bir rollback olayıyla **bilinçli olarak terk edildi** | Olay defterinde (`events.jsonl`) `rollback` kaydı `from` ve `to` kimliklerini taşır; sistem önceki çalışan `GOOD` nesilde devam eder, tekrarlayan hata durumunda BERE korumasına düşer |

---

## 2. Güncelleme Ortasında Elektrik Kesintisi Koruması

Elektrik kesintisi veya `dnf5` çökmesi sırasında Btrfs `root` alt hacmi yarım kalmış paket yazımları içerebilir; dolayısıyla "işlem yarıda kaldı" işareti **root içine değil, GRUB'ın `root`'u bağlamadan okuyabileceği `/boot/grub2/grubenv` (`ext4`) üzerine yazılmalıdır:**

1. `blazeos-offline-update` başlamadan **önce** temiz ön-nesil (`GOOD` ebeveyn) ve Btrfs snapshot alınır, ardından `grubenv` içine `blaze_txn=pending` ve `blaze_fallback_entry=<prev_good_id>` yazılır.
2. Paket işlemi (`dnf5 offline _execute`) başarıyla biterse, yeni nesil `TRIAL(2)` olarak işaretlenir ve `blaze_txn=done` yazılır.
3. İşlem ortasında elektrik giderse bir sonraki açılışta GRUB `blaze_txn == "pending"` görür; yarım kalmış `root` yerine doğrudan `blaze_fallback_entry` (`root` snapshot alt hacmi veya BERE) üzerinden boot eder.

---

## 3. Çift Seviyeli Sağlık Modeli (System Health vs. Session Health)

Önceki sistemde `niri.kdl` bozuk olduğunda `root` rollback yapmak sorunu çözemezdi çünkü kullanıcı ayarları `/home` içindedir ve rollback kapsamı dışındadır. Bu yüzden sağlık kontrolü kesin olarak iki katmana ayrılır:

| Seviye | Tetikleyici Zaman | Sorumlu Alan | Başarısızlık Durumu | Eylem |
| --- | --- | --- | --- | --- |
| **Seviye 1: Sistem Sağlığı (`System Health`)** | `display-manager.service` (SDDM) aktif ve tüm `required.d` kontrolleri geçtiğinde *(kullanıcının giriş yapmasını BEKLEMEZ)* | Kök sistem (`root`), çekirdek, sürücü, systemd çekirdek servisleri | Kernel panic, `sddm` çökmesi, kritik birim fail, bozuk `/etc/solarui/niri.kdl` | **`boot_counter` sıfırlanmaz → sonraki denemede veya `BAD` olduğunda önceki sistem nesline geri al (Root Rollback)** |
| **Seviye 2: Oturum Sağlığı (`Session Health`)** | Kullanıcı girişi / autologin sonrası kullanıcı oturumu başladığında | `/home` içindeki kullanıcı yapılandırması (`~/.config/solarui/niri.kdl`, `~/.config/solarui/config.toml`) | `niri validate -c ~/.config/solarui/niri.kdl` hatası veya kompozitör 3 sn içinde çökerse | **Root rollback YAPILMAZ!** `~/.local/state/blazeos/last_good_config/` yedeği ([07-acik-kararlar.md](./07-acik-kararlar.md) Karar 6) veya güvenli sistem varsayılanıyla oturum açılır ve kullanıcıya tek tık geri yükleme sunulur |

### Takılabilir Sağlık Denetimleri (`required.d` / `wanted.d`)

Greenboot modeline paralel, deterministik kabuk/ikili eklenti klasörleri:

- `/usr/lib/blaze/health-check/required.d/` (sistem paketleriyle gelir, başarısızlığı sistem neslini `BAD` yapar):
  1. `10-systemd-critical-units`: `sddm.service` (veya etkin display-manager) aktif, `dbus-broker`, `systemd-logind`, `polkit`, `akrepd` failed değil.
  2. `20-niri-system-config`: `/usr/bin/niri validate -c /etc/solarui/niri.kdl` başarılı (`0`).
  3. `30-gpu-akmods-gate`: Sistemde NVIDIA PCI aygıtı varsa `akmods.service` failed değil ve çalışan çekirdekte `nvidia` modülü yüklenebilir durumda (`modinfo -k $(uname -r) nvidia` veya `/sys/module/nvidia`).
  4. `40-rootfs-rw`: `/` beklenen Btrfs alt hacmi olarak yazılabilir (veya bilinçli snapshot modu kayıtlı).
- `/usr/lib/blaze/health-check/wanted.d/` (bilgilendirici, rollback tetiklemez; `blaze-doctor` raporuna girer):
  - Örnek: `10-vboxdrv-check`, `20-network-online`, `30-pipewire-user`.

---

## 4. Bootloader Adaptör Mimarisi

Durum makinesinin mantığı tek bir çekirdekte (Rust/Python ortak kütüphane) tutulur; bootloader yazma/okuma işlemleri ince adaptörlere ayrılır:

| Adaptör | Sayaç ve Durum Saklama | Otomatik Rollback Yeteneği | Notlar / Kısıtlar |
| --- | --- | --- | --- |
| **GRUB Adaptörü** *(Varsayılan)* | `/boot/grub2/grubenv` (`ext4` bölümünde, GRUB açılışta doğrudan okuyup `save_env` ile yazabilir) | **Tam:** `boot_tries`, `blaze_txn`, `blaze_active_gen`, `blaze_fallback_gen` değerlerini pre-boot günceller; `TRIAL(n)` bitince otomatik fallback neslini başlatır ve döngüde BERE'ye düşer | Mevcut [09_berp](../../blazeos_custom_apps/etc/grub.d/09_berp) `boot_counter` mekanizmasıyla uyumlu olacak şekilde evriltilir; GRUB `btrfs` üzerine `save_env` yazamadığı için ayrı `ext4` `/boot` varsayımını doğrular |
| **Limine Adaptörü** *(İkincil / Kısıtlı - Degraded)* | Limine v12.x üzerinde UAPI `boot_tries` sayacı veya pre-boot dosya yazma desteği yok (`grubenv` eşdeğeri yok) | **Kısıtlı / Kullanıcı Alanı Güdümlü (Degraded):** Güncelleme sırasında varsayılan girişi yeni nesle çevirmeden önce Linux erken kullanıcı alanında (`initrd` veya erken `systemd` servisi) deneme sayacını düşürür; erken kernel panik dışındaki servis/greeter çökmelerinde otomatik bir önceki girişe çevirir. Gerçek erken kernel paniklerinde ön-önyükleyici düzeyi otomatik sayım garanti edilmez; kullanıcı Limine menüsünden önceki nesli seçer | [07-acik-kararlar.md](./07-acik-kararlar.md) Karar 3 ile **RESOLVED**: kısıtlı/degraded destek sınıfı olarak kabul edilmiştir; kurulumda açıkça belirtilir |
| **`systemd-boot` Adaptörü** *(Gelecek)* | Yerleşik BLS `+tries` dosya adı uzantısı ve EFI `LoaderBootCountPath` değişkeni; `systemd-bless-boot.service` ile mühürleme | **Tam / Standart:** `systemd-boot` çekirdek/UKI giriş sayacını yerleşik yönetir | Sprint 4 / UEFI-only geçiş değerlendirmesinde kullanılmak üzere arayüzü şimdiden uyumlu tasarlanır |
