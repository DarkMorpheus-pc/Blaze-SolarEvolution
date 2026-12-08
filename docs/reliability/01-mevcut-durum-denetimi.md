# Mevcut Sistem Durum Denetimi (Sprint 0)

Bu belge BlazeOS / Blaze SolarEvolution kod tabanındaki ve kurulu referans makinedeki mevcut disk düzenini, anlık görüntü (snapshot) altyapısını, açılış sayacını, güncelleme akışını, geri alınamayan RPM betiklerini, arka plan süreçlerini ve E2E test altyapısını doğrudan gözlemlenen dosya/satır kanıtlarıyla kayıt altına alır.

---

## 1. Disk, Alt Hacim ve Paket Veritabanı Düzeni

Kurulu sistemde (`findmnt` çıktısı) ve yükleyici yapılandırmasında (`99-blazeos.conf:18-19`) Btrfs düzeni şu şekildedir:

| Bileşen | Gözlemlenen Durum | Kaynak |
| --- | --- | --- |
| Btrfs alt hacimleri | Yalnızca `root` (`/`) ve `home` (`/home`) | Host `findmnt`; [99-blazeos.conf](../../blazeos_custom_apps/etc/anaconda/conf.d/99-blazeos.conf#L18-L19) (`default_scheme = BTRFS`) |
| `/boot` | Ayrı `ext4` bölümü (`/dev/nvme0n1p2`) | Host `findmnt` |
| `/boot/efi` | Ayrı `vfat` bölümü (`/dev/nvme0n1p1`) | Host `findmnt` |
| `/var` ve `/apps` | **Ayrı Btrfs alt hacmi DEĞİLDİR**; `root` alt hacminin içindedir | Host `findmnt` |
| Anlık görüntüler | `/.blaze-snapshots` iç içe alt hacmi (Btrfs, iç içe alt hacimleri özyinelemeli almaz) | [blaze-snapshot](../../blazeos_custom_apps/usr/bin/blaze-snapshot#L4-L7), `:22` |
| RPM & DNF5 durumu | `/usr/lib/sysimage/rpm` ve `/usr/lib/sysimage/libdnf5` (`/var/lib/{rpm,dnf}` bağlarıyla) — **tamamı `root` içinde** | Host `ls -d` |
| Kernel saklama | `installonly_limit = 3`, `protect_running_kernel = 1` | Host `dnf5 --dump-main-config` |

### Mimari Düzeltme ve Sonuçları

Yol haritasındaki ilk varsayımdan farklı olarak `/var` ve `/apps` ayrı subvolume değildir. Bu durum **ters yönde** kritik bir yan etki üretir:

1. `root` alt hacmini geri almak `/var/log`, `/var/lib/blaze`, `/var/lib/flatpak`, `/var/lib/containers` ve `/var/lib/libvirt` dizinlerini de geçmişe döndürür.
2. Başarısız açılış günlükleri (`/var/log/journal`) ve Blaze durum dosyaları (`/var/lib/blaze/snapshot`, `berp-counter`) rollback sırasında silinir veya eski hâline döner; **sistem neden geri alındığının kanıtını kaybedebilir.**
3. `/boot` (`ext4`) ve `/boot/efi` (`vfat`) Btrfs dışında kaldığı için Btrfs snapshot'ı çekirdekleri (`vmlinuz-*`), `initramfs-*` imajlarını ve `/boot/loader/entries/*.conf` dosyalarını kapsamaz. `installonly_limit = 3` birkaç çekirdek güncellemesinden sonra eski bir snapshot'ın ihtiyaç duyduğu çekirdeği `/boot`'tan silebilir.

---

## 2. `blaze-snapshot` Denetimi

Kaynak: [blaze-snapshot](../../blazeos_custom_apps/usr/bin/blaze-snapshot) (`1–346`), [blaze-snapshot.actions](../../blazeos_custom_apps/etc/dnf/libdnf5-plugins/actions.d/blaze-snapshot.actions) (`1–3`).

### Alt Komutlar ve İşleyiş

| Komut | Davranış | Satırlar |
| --- | --- | --- |
| `status` | `btrfs` + kök FSTYPE kontrolü, snapshot sayısını yazar | `137–146` |
| `create [--reason R] [desc]` | `btrfs subvolume snapshot -r / /.blaze-snapshots/<UTC_Z>` alır; `$STATE/<name>.desc` yazar; `write_boot_entry` çağırır (`reason != dnf-pre` ve `BLAZE_UPDATE_GRUB=1` ise arka planda `grub2-mkconfig` çalıştırır) | `148–177` |
| `list` | `/.blaze-snapshots` ve `$STATE/*.desc` listeler | `179–187` |
| `restore <name>` | Üst düzey `subvolid=5`'i `/mnt/.blaze-btrfs-root` altına bağlar, mevcut `root` hacmini `${CURRENT_SUBVOL}_old_${stamp}` olarak taşır, hedef snapshot'tan `ro=false` yazılabilir yeni `root` klonlar ve iç içe `.blaze-snapshots`/`.snapshots` klasörünü yeni köke taşır | `189–259` |
| `delete` / `prune [keep]` | Çalışan anlık görüntü hariç tutularak en yeni `5` (`KEEP_DEFAULT=5`) dışındakileri siler; `$STATE/<name>.desc` ve `blaze-snap-$name.conf` temizler | `261–288` |
| `boot-entries` | `blaze-snap-*.conf` dosyalarını silip yeniden üretir | `290–295` |
| `promote` | Hâlihazırda snapshot altından açılmış kökü (`root.before-rollback-<stamp>` yedeği bırakarak) yeni kalıcı `root` yapar | `297–323` |
| `pre-transaction` | DNF5 `pre_transaction` kancası üzerinden otomatik çağrılır; başarısız olsa bile `||` ve `exit 0` ile paket işlemini durdurmaz | `325–332`; [blaze-snapshot.actions](../../blazeos_custom_apps/etc/dnf/libdnf5-plugins/actions.d/blaze-snapshot.actions#L3) |

### Tespit Edilen Hata ve Eksik Modları

1. **Çekirdek sürüklenmesi (`kernel_of_snapshot`, `:73-80`):** Snapshot içindeki `/usr/lib/modules` sürümlerini `/boot/vmlinuz-$v` ile eşleştirir. Eski çekirdek `installonly_limit = 3` ile silindiğinde `no matching kernel in /boot` verip boot girdisi yazamaz; mevcut BLS girdisi de kırılır.
2. **Manifest ve durum bütünlüğü yok:** Yalnızca tek satırlık `.desc` metni ve zaman damgası tutulur; çekirdek sürümü/SHA-256, paket listesi hash'i, üst nesil kimliği (`parent`) veya "işlem devam ediyor" (`PENDING_TXN`) bayrağı yoktur.
3. **`post_transaction` kancası ve boş alan ön kontrolü yok:** [blaze-snapshot.actions](../../blazeos_custom_apps/etc/dnf/libdnf5-plugins/actions.d/blaze-snapshot.actions#L3) yalnızca `pre_transaction` tetikler. Disk doluyken güncelleme durdurulmaz; `pre-transaction` hata verse de `dnf5` devam eder (`:330`).
4. **Artık alt hacim birikimi:** `restore` (`root_old_<stamp>`, `:231`) ve `promote` (`root.before-rollback-<stamp>`, `:311`) eski kök alt hacimlerini bırakır; depo genelinde (`blaze-snapshot`, `blazeos-postinstall`, `blaze-recovery`) bunları otomatik temizleyen hiçbir mekanizma bulunmamaktadır.
5. **Boot entry şablon kırılganlığı (`:103-118`):** GRUB alt menüsünü `/etc/grub.d/41_blaze_snapshots` (`:82-97`) üzerinden `/boot/grub2/blaze-snapshots.cfg` dosyasına bağlar; ayrıca BLS `.conf` içinde `linux`/`initrd` yollarını mevcut host girdisinden kopyalar.

---

## 3. Açılış Başarı Bildirimi ve Sayacı

Kaynaklar:
- [blaze-boot-success.service](../../blazeos_custom_apps/etc/systemd/system/blaze-boot-success.service) (`1–12`)
- [09_berp](../../blazeos_custom_apps/etc/grub.d/09_berp) (`1–27`)
- [99_berp](../../blazeos_custom_apps/etc/grub.d/99_berp) (`1–160`)
- [blaze-recovery main.rs](../../solarui/crates/blaze-recovery/src/main.rs#L2424-L2458), [`L2624-L2628`](../../solarui/crates/blaze-recovery/src/main.rs#L2624-L2628)

Mevcut akış:
1. GRUB açılışta [09_berp](../../blazeos_custom_apps/etc/grub.d/09_berp#L9-L26) üzerinden `grubenv` içindeki `boot_counter` değişkenini okur (`0 -> 1 -> 2 -> 3` artırıp `save_env boot_counter` yazar).
2. `boot_counter >= 3` olduğunda GRUB varsayılan olarak **"BlazeOS Recovery Environment (BERE - Powered by BERP)"** girdisini seçer (`09_berp:13-15`).
3. Sistem `graphical.target` ve `multi-user.target` aşamasına ulaştığında [blaze-boot-success.service](../../blazeos_custom_apps/etc/systemd/system/blaze-boot-success.service#L3-L8) çalışır: `blaze-recovery --clear-trigger` çağrısı (`blaze-recovery/src/main.rs:2424-2458`) ile `/boot/grub2/grubenv` üzerinde `boot_counter=0 boot_success=1` yazar ve tetik dosyalarını (`/var/lib/blaze/berp-counter` dahil) sıfırlar.

### Kritik Boşluklar

- **Erken başarı ilanı:** `blaze-boot-success.service` yalnızca systemd'nin `graphical.target` hedefine ulaşmasını bekler (`After=graphical.target multi-user.target`). Görüntü yöneticisinin (`sddm`), kritik servislerin (`akmods`, `niri`, `akrepd`) veya kullanıcı oturumunun gerçekten ayakta olup olmadığını denetlemez. 7 Aralık 2026 siyah ekran olayında olduğu gibi ekran siyah kalsa bile sayaç `0`'a sıfırlanabilir.
- **Snapshot yerine doğrudan BERE'ye yönlendirme:** 3 başarısız açılış sonrasında otomatik olarak son çalışan Btrfs sistem nesline geçmek yerine doğrudan kurtarma ortamına (BERE) düşer.
- **Bootloader bağımlılığı:** `save_env` komutu yalnızca GRUB + yazılabilir `ext4` `/boot` düzeninde çalışır (GRUB Btrfs üzerine `save_env` yazamaz); Limine için bu sayaç mekanizması yoktur.

---

## 4. Çekirdek, Çevrimdışı Güncelleme ve `akmods` Akışı

Kaynaklar:
- Çekirdek kancaları: [05-blaze-identity.install](../../blazeos_custom_apps/etc/kernel/install.d/05-blaze-identity.install), [95-blaze-bere-vault.install](../../blazeos_custom_apps/etc/kernel/install.d/95-blaze-bere-vault.install), [99-zz-blaze-identity.install](../../blazeos_custom_apps/etc/kernel/install.d/99-zz-blaze-identity.install)
- Çevrimdışı güncelleme: [blazeos-update](../../blazeos_custom_apps/usr/libexec/blazeos-update#L131-L177), [blazeos-offline-update](../../blazeos_custom_apps/usr/libexec/blazeos-offline-update#L58-L95), [10-blazeos-ui.conf](../../blazeos_custom_apps/etc/systemd/system/dnf5-offline-transaction.service.d/10-blazeos-ui.conf)
- Plymouth / `akmods` koruması: [10-blaze-akmods.conf (quit)](../../blazeos_custom_apps/etc/systemd/system/plymouth-quit.service.d/10-blaze-akmods.conf), [10-blaze-akmods.conf (quit-wait)](../../blazeos_custom_apps/etc/systemd/system/plymouth-quit-wait.service.d/10-blaze-akmods.conf), [10-blaze-plymouth-message.conf](../../blazeos_custom_apps/etc/systemd/system/akmods.service.d/10-blaze-plymouth-message.conf), [blazeos-plymouth-failsafe](../../blazeos_custom_apps/usr/libexec/blazeos-plymouth-failsafe)

Gözlemlenen mevcut durum:
1. Çevrimdışı güncelleme sırasında `blazeos-offline-update:59-61` `blaze-snapshot pre-transaction` alır, `dnf5 offline _execute` çalıştırır (`:64`) ve başarılıysa `kernel-install` sonrası işaretlenen BERE kasasını günceller (`:82-85`). Ancak yeni kurulan çekirdek için **`akmods` çekirdek modülü güncelleme sırasında değil, bir sonraki açılışta (`akmods.service`) derlenmektedir**.
2. **2026-12-07 NVIDIA Olay Zaman Çizelgesi:** Referans sistemde `7.3.8-300.fc45.x86_64` çekirdeği `10:35` civarında kuruldu; `10:36:20` açılışında `akmods.service` (`Before=display-manager.service`) `kmod-nvidia-7.3.8` derlerken Plymouth erken kapandığı için ekran `~40 sn` siyah kaldı ve kullanıcı restart etti (derleme `SIGTERM` ile kesildi). İkinci açılışta (`10:37:24`) derleme `10:38:11`'de bitti ve `10:38:18`'de `kmod-nvidia` kuruldu; şu anda `solarui-config -26` ile Plymouth'un `akmods.service` bitene kadar beklemesi sağlandı, ancak başarısız bir `akmods` derlemesinde eski çekirdeğe dönen gerçek bir **Kernel/Driver Gate** henüz yoktur.
3. Host üzerinde `vboxdrv.service` (`VirtualBox-kmodsrc-7.2.22`) biriminin `7.3.8` çekirdeğinde başarısız (`failed`) durumda kaldığı gözlemlendi (`modinfo vboxdrv`: bulunamadı). Sürücü kapısının yalnızca NVIDIA'yı değil diğer `akmods` tüketicilerini de kapsaması gerekmektedir.

---

## 5. Geri Alınamayan RPM Scriptlet Mutasyon Envanteri

Tüm `packaging/specs/*.spec` (`13` spec dosyası) tarandı. Scriptlet içeren **7 spec** içinde kendi paket payload'ı dışındaki dosyaları veya durumları değiştiren işlemler aşağıdadır:

| Spec Dosyası | Satırlar | Mutasyon / İşlem | Geri Alınabilir mi? | Önerilen Düzeltme (Sprint 2) |
| --- | --- | --- | --- | --- |
| [solarui-config.spec](../../packaging/specs/solarui-config.spec#L179-L181) | `179–181` | `/etc/xdg/mimeapps.list` içine `sed -i` ile `inode/directory` satırı ekler | Hayır | Drop-in `mimeapps` veya bildirimsel overlay |
| [solarui-config.spec](../../packaging/specs/solarui-config.spec#L183-L191) | `183–191` | `fc-cache`, `blazeos-apply-logos`, `glib-compile-schemas` | Evet (türetilmiş önbellek) | Standart RPM filetrigger'a bırakılabilir |
| [solarui-config.spec](../../packaging/specs/solarui-config.spec#L193-L202) | `193–202` | `/etc/sddm.conf` ve `/etc/sddm.conf.d/10-blaze-theme.conf` üzerinde `sed -i` | Hayır | Tek seferlik numaralı migrasyon + drop-in |
| [solarui-config.spec](../../packaging/specs/solarui-config.spec#L205-L214) | `205–214` | `/var/lib/blaze` ve `/var/lib/blaze/sddm` için `chmod 0755`, `/var/lib/blaze/sddm/background.*` için `chmod 0644`, ve `/var/lib/blaze/sddm` için `restorecon -FR` | Kısmen | `tmpfiles.d` bildirimi |
| [solarui-config.spec](../../packaging/specs/solarui-config.spec#L220-L256) | `220–256` | `/etc/plymouth/plymouthd.conf` üzerinde `sed -i`; **`dracut --force` ile `/boot/initramfs-*.img` tüm çekirdekler için koşulsuz yeniden üretilir** | Hayır (`/boot` ve `plymouthd.conf`) | Plymouth drop-in + hash kontrolü: yalnızca Plymouth teması/`conf` değiştiğinde `dracut` çalıştır |
| [solarui.spec](../../packaging/specs/solarui.spec#L48-L57) | `48–57` | `/usr/share/quickshell/end4-pC/.../Background.qml` üzerine `cp -f` ile yazar | Hayır | `end4-pC` paketinde yerel yama veya çalışma zamanı QML override |
| [blaze-release.spec](../../packaging/specs/blaze-release.spec#L36-L44) | `36–44` | `ln -sf` servis etkinleştirme; `/etc/dnf/protected.d/fedora-workstation.conf` dosyasını `rm -f` ile siler | Hayır | Paket payload symlink + ayrı alt paket çakışması |
| [blaze-release.spec](../../packaging/specs/blaze-release.spec#L50-L72) | `50–72`, `77–89` | `fusermount*` için `chmod 4755`, `new{uid,gid}map` için `setcap`, `/etc/dconf/db/local.d/00-blaze-theme` `sed -i` | Hayır (`sed`), İdempotent (`setcap`) | `dconf` yerine GSettings şema override'ı kullan |
| [blaze-release.spec](../../packaging/specs/blaze-release.spec#L45-L47) | `45–47`, `73–75`, `91–103` | `blazeos-sync-identity` ile `/etc/*-release`, `/boot/loader/entries/` üzerine yazar | Kısmen | Bildirimsel kimlik doğrulaması |
| [blaze-recovery.spec](../../packaging/specs/blaze-recovery.spec#L28-L41) | `28–41` | `BLAZE_REC` bölümlü diskte kasa yenileme servisi tetikler | Evet (harici kurtarma bölümü) | QoS sınırları (`Nice=19`, `IOSchedulingClass=idle`) mevcut; hata toleranslı tut |
| [blaze-akrep.spec](../../packaging/specs/blaze-akrep.spec#L57-L74) | `57–74` | `akrep` sistem kullanıcısı, `tmpfiles`, `%systemd_post/preun/postun` | Standart RPM makroları | Değişiklik gerekmez |
| [blaze-icon-theme.spec](../../packaging/specs/blaze-icon-theme.spec#L59-L64) | `59–64` | `gtk-update-icon-cache` | Evet (önbellek) | Değişiklik gerekmez |
| [blaze-scap-compat.spec](../../packaging/specs/blaze-scap-compat.spec#L33-L41) | `33–41` | `blazeos-scap-adapt --quiet` | Bilinmiyor / incelenmeli | Sprint 2 deterministik `blaze-doctor` denetimine ekle |

*(Diğer 6 spec — `blaze-tools`, `blaze-house`, `blaze-firehub`, `blaze-oobe`, `blaze-sentinel`, `blaze-continuum` — post-install scriptlet içermez.)*

---

## 6. Arka Plan Süreçleri ve Kaynak Envanteri

### Sistem & Kullanıcı Servisleri

- **Sistem birimleri (`blaze-sentinel`, `blaze-recovery`, `solarui-config`, `blaze-akrep`, `blaze-release`):** [packages.json](../../packaging/packages.json#L10), [`L49-L56`](../../packaging/packages.json#L49-L56), [`L167-L185`](../../packaging/packages.json#L167-L185), [`L342-L343`](../../packaging/packages.json#L342-L343), [`L374`](../../packaging/packages.json#L374) — `blaze-sentinel.service`, `blaze-recovery.service`, `blazeos-bere-vault-refresh.service`, `akrepd.service`, `akrep-privd.service` (D-Bus), `blaze-boot-success.service`, `blaze-optimization.service`, `blazeos-apply-install-choices.service`, `blazeos-desktop-provision.service`, `blazeos-nvidia-firstboot.service`, `blazeos-oobe-hygiene.service`, `blazeos-plymouth-failsafe.service`, `blazeos-postinstall.service`, `blazeos-identity-guard.service`.
- **Kullanıcı birimleri:** [blazeos-update-notifier.service](../../blazeos_custom_apps/usr/lib/systemd/user/blazeos-update-notifier.service) (`Nice=19`, `IOSchedulingClass=idle`, `NoNewPrivileges=yes`), [blazeos-update-notifier.timer](../../blazeos_custom_apps/usr/lib/systemd/user/blazeos-update-notifier.timer) (`OnStartupSec=90s`, `OnUnitActiveSec=6h`).

### Oturum İçi Başlatılan Arka Plan Süreçleri

- [blazeos-wayland-session-ready](../../blazeos_custom_apps/usr/libexec/blazeos-wayland-session-ready#L28-L44): `polkit-mate-authentication-agent-1`, `solar-shell sync-wallpaper`, `solar-shell play-startup-chime`, `solar-shell solar-wallpaper session-start`, `solar-shell magic-pointer-daemon` (`L41-42`).
- [solar-shell main.rs `autostart`](../../solarui/crates/solar-shell/src/main.rs#L272-L339):
  - `supervisor.reconcile()` ile kabuk (ör. `noctalia`) + `start_watchdog_loop()` (`L309`)
  - `wl-paste --watch cliphist store` (`L282-284` — **`.wait()` edilmeden doğurulur**)
  - `spawn_gsettings_wallpaper_watcher()` (`L288`)
  - `solar-shell welcome` (`L323-325` — **`.wait()` edilmeden başlatıldığı için hostta 16 saatlik `[solar-shell] <defunct>` zombi süreci olarak gözlemlendi**)
- **Hareketli duvar kâğıdı (`loop-daemon`):** [solar_wallpaper.rs](../../solarui/crates/solar-shell/src/solar_wallpaper.rs#L827-L849) WebM videoyu CPU üzerinde `ffmpeg` ile çözüp her kareyi MJPEG'e yeniden kodlamakta ve `quickshell-fedora`'ya aktarmaktadır. Hostta boşta `ffmpeg` **~2.2 çekirdek (`224%` CPU, `438 MB` RSS)** ve `quickshell-fedora` **~0.8 çekirdek (`78.8%` CPU, `169 MB` RSS)** tüketimi gözlemlenmiştir.

---

## 7. Test Altyapısı Envanteri

| Bileşen | Kapsam | Yükseltme Testi İçin Eksik Olanlar |
| --- | --- | --- |
| [qemu_vm.py](../../tests/e2e/harness/qemu_vm.py#L47-L106) | Canlı ISO (`-cdrom`, `-boot d`) + boş `disk.qcow2` boot | Mevcut sistem yükseltme akışı için ayrı "installed boot" modu |
| [test_tier4_qemu_e2e.py](../../tests/e2e/test_tier4_qemu_e2e.py#L1198-L1206) | Yalnızca taze Live ISO UEFI + BIOS kontrolleri | Eski sürümden yeni sürüme yükseltme testi yok |
| [gate_akrep_v1.py](../../tests/e2e/gate_akrep_v1.py#L301-L398) & [test_bere_benchmark.py](../../tests/e2e/test_bere_benchmark.py#L214-L470) | Otomatik `anaconda --cmdline --kickstart` kurulumu (`disk.qcow2` + CoW overlay + F1–F7 hata enjeksiyonu) **zaten mevcut** | Yalnızca o anki `RC` ISO'yu kuruyor; saklanan eski sürüm (`N-1`) golden `qcow2` imajları, yerel HTTP repo sunucusu ile canlı DNF5 offline yükseltme ve Sprint 1 hata enjeksiyonu eklenmeli |
| `scratch/verify_*.py` | Live Companion, Boot Anim, OTA ve BERE hedefli VM doğrulamaları | Birleşik deterministik Sprint 1/2 kabul suite'ine bağlanmalı |

### Özet Değerlendirme: En Yüksek 5 Risk

1. **Tek `root` alt hacmi içinde `/var` saklanması:** Geri alma sırasında günlükler (`/var/log`) ve durum defterleri (`/var/lib/blaze`) de geçmişe dönüyor; `/apps` diye ayrı bir alt hacim yok.
2. **Çekirdek + `/boot` korumasızlığı:** `installonly_limit = 3` eski snapshot'ların çekirdeklerini silebiliyor; çekirdekler Btrfs snapshot dışında kalıyor.
3. **Erken başarı ilanı ve rollback bağlantısızlığı:** `blaze-boot-success.service` greeter/oturum/servis sağlığını doğrulamadan `boot_counter=0` yapıyor; 3 hatada önceki sistem nesli yerine BERE'ye atıyor.
4. **Sürücü derleme kapısı yok:** Çekirdek yükseltmelerinde `kmod-nvidia`/`vboxdrv` ilk açılışa bırakılıyor ve derleme başarısız olsa da yeni çekirdek varsayılan kalıyor.
5. **Ölçülen performans bütçesi ve scriptlet hijyeni eksikliği:** Boşta ~3 çekirdek yiyen `ffmpeg` MJPEG döngüsü, zombi süreç bırakan `autostart` ve her güncellemede tüm çekirdekler için koşulsuz `dracut --force` çalıştıran `%posttrans` betikleri zamanla kullanıcı deneyimini ağırlaştırıyor.
