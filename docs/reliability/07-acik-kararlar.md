# Açık Mimari Kararlar (Sprint 1 Öncesi Onay Bekleyenler)

Sprint 1 uygulamasına geçilmeden önce netleştirilmesi gereken **7 teknik karar** aşağıdadır. Her madde için artılar/eksiler ve öneri sunulmuştur.

---

## 1. Mevcut Kurulu Sistemlerde `/var/log` ve `/var/lib/blaze` Alt Hacim Göçü

- **Bağlam:** Şu an `/var` dizini `root` alt hacminin içindedir (`01-mevcut-durum-denetimi.md` Bölüm 1).
- **Seçenekler:**
  - **A (Önerilen):** Yeni kurulumlarda (Anaconda `99-blazeos.conf` veya `postinstall`) `var-log` ve `var-lib-blaze` alt hacimlerini ayrı oluşturmak; mevcut kurulumlar için tek seferlik, güvenli ve çevrimdışı/bakım adımlı göç aracı sunmak (veya göç yoksa `blaze-snapshot` içine log kopyalama yedek köprüsü eklemek).
  - **B:** Yalnızca yeni kurulumları ayırmak, mevcut sistemlerde ise rollback öncesi son boot journald + nesil defterini `/boot/blaze-state/` (ext4) veya özel bir yedek konuma senkronize etmek.
- **Karar Bekleyen:** Mevcut kurulumlara tek seferlik Btrfs alt hacim bölme göçü uygulayalım mı, yoksa yeni kurulumlarda ayrı alt hacim + mevcut kurulumlarda harici defter senkronizasyonu mu tercih edilsin?

---

## 2. `/var/lib/flatpak`, `/var/lib/containers` ve `/var/lib/libvirt` Kapsamı

- **Bağlam:** Bu üç dizin de şu anda `root` içindedir.
- **Seçenekler:**
  - **A (`home` gibi rollback dışında tut — Önerilen):** Bir sistem güncellemesi geri alındığında kullanıcının kurduğu Flatpak uygulamaları, Podman konteyner imajları veya sanal makineleri kaybolmaz ve snapshot şişmez. *(Not: `/var/lib/flatpak` sistem kütüphanesi uyumu nadiren etkilenebilir ama Flatpak kendi runtime'larını taşır.)*
  - **B (`root` içinde bırak):** Flatpak/konteyner durumu da sistem nesliyle birlikte geri alınır ama her snapshot ciddi miktarda ikili/imaj bloğunu kilitleyip disk tüketimini hızla artırır.

---

## 3. Limine Bootloader Destek Düzeyi

- **Bağlam:** GRUB `ext4` `/boot` üzerine `grubenv` okuyup yazarak otomatik rollback ve deneme sayacını (`boot_tries`, `blaze_txn`) tam destekler (`03-acilis-durum-makinesi.md`). Limine ise boot sırasında dosya sistemine sayaç yazamaz.
- **Seçenekler:**
  - **A (Kısıtlı/Degraded Limine desteği — Önerilen):** GRUB tam otomatik rollback sunar; Limine kullanan sistemlerde kullanıcı alanı tabanlı kısıtlı fallback (`initrd`/erken systemd sayacı + menüden manuel nesil seçimi) sunulur ve kurulumda bu fark açıkça belirtilir.
  - **B:** Otomatik rollback yalnızca GRUB'da desteklenir; Limine "yalnızca manuel snapshot seçimi" olarak işaretlenir.

---

## 4. Sistem Nesli Saklama Sayısı (`Retention`) ve En Az Boş Alan Eşiği

- **Öneri Değerler:**
  - `KEEP_GENERATIONS = 4` (mevcut çalışan + geriye dönük 3–4 nesil).
  - Btrfs kök min boş alan ön kontrolü: **`5 GiB`** (güncelleme başlamadan önce).
  - `/boot` (`ext4`) min boş alan ön kontrolü: **`250 MiB`**.
- **Karar Bekleyen:** Bu varsayılan sayısal sınırlar BlazeOS hedef donanımları için uygun mu?

---

## 5. Çekirdek Koruma (`Kernel Pinning`) Mekanizması

- **Seçenekler:**
  - **A — `/boot` içinde `hardlink` (`/boot/blaze-generations/<id>/`, Önerilen):** Ek disk alanı yakmaz (aynı `ext4` içinde inode paylaşır), `dnf5` `installonly_limit=3` ile `/boot/vmlinuz-*` bağını silse bile neslin çekirdeği yaşamaya devam eder, nesil `prune` edilince otomatik serbest kalır.
  - **B — `dnf5` koruma kancası (`installonly` kaldırmasını engelle):** `/etc/dnf/protected.d` veya libdnf5 eklentisiyle çekirdeğin silinmesini engeller, ancak `/boot` ana dizininde çok sayıda eski çekirdek birikmesine yol açar.

---

## 6. Oturum Seviyesi "Son Çalışan Kullanıcı Yapılandırması" (`last_good`) Konumu

- **Seçenekler:**
  - **A — `~/.local/state/blazeos/last_good_config/` (Önerilen):** Kullanıcı başına izole, yazma izni sorunu yok (`sudo`/Polkit gerektirmez), yalnızca `~/.config/solarui/{niri.kdl,config.toml}` doğrulandıktan sonra anlık kopyalanır.
  - **B — `/var/lib/blaze/sessions/<uid>/`:** Merkezi ama çok kullanıcılı senaryolarda izin/sahiplik yönetimi gerektirir.

---

## 7. Başarılı Açılış İlânında Kullanıcı Oturumu (`Autologin` vs SDDM) Şartı

- **Bağlam:** Bugün SDDM açıldığı anda kullanıcı giriş yapmadan sistem sağlıklı sayılmalıdır (`System Health`). Ancak **autologin** açık sistemlerde (ör. OOBE veya tek kullanıcılı otomatik oturum) masaüstünün görsel olarak yüklenip yüklenmediğini de doğrulamak istenebilir.
- **Karar Bekleyen:**
  - **A (Önerilen):** `System Health` (SDDM aktif + `required.d` geçer) tek başına sistemi `GOOD` yapıp rollback sayacını sıfırlar; kullanıcı girişi sonrası compositor/config çökmesi `Session Health` tarafından `last_good` ile kurtarılır (asla gereksiz root rollback yapmaz).
  - **B:** Autologin açıksa oturumun açılması da `boot_counter=0` için şart koşulsun (uyarı: kullanıcının özel `.config/solarui/niri.kdl` dosyasına yaptığı tek bir yazım hatası tüm sistemi geri alma riskine sokar).
