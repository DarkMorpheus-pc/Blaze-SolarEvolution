# BlazeOS / BlazeFedora Çalışma Alanı Kuralları

## 1. Zorunlu Sanal Makine (QEMU) Doğrulaması
- Uygulama, kabuk (SolarUI / Noctalia / Caelestia / end4-pC / We10X), FireHub veya kurulum sihirbazı (Anaconda / OOBE) değişikliklerini **asla yalnızca host makinede çalıştırarak doğrulama**.
- Üretilen her ISO imajı tamamlandı sayılmadan önce mutlaka QEMU içinde hem **Legacy BIOS** hem **UEFI OVMF** modlarında canlı olarak açılmalı (`LC_ALL=tr_TR.UTF-8 python3 -m tests.e2e.run_e2e --all --firmware both`) ve ekran görüntüleri (Plymouth, SolarUI masaüstü, FireHub, Anaconda WebUI) görsel olarak kontrol edilmelidir.

## 2. Oturum, PAM/SELinux ve Paketleme Değişmezleri
- **Live Oturum (`livesys`):** Canlı ISO SDDM giriş ekranına düşmemeli; `etc/sysconfig/livesys` içinde `livesys_session="solarui"` tanımlı olmalı ve doğrudan SolarUI açılmalıdır.
- **PAM ve SELinux (`sddm-autologin`):** `blazeos_custom_apps/etc/pam.d/sddm-autologin` içinde `pam_selinux.so close` ve `pam_selinux.so open` satırları asla atlanmamalıdır (`liveuser` oturumunun `xdm_t` yerine `unconfined_t` alanına geçmesi `liveinst`/Polkit için zorunludur).
- **Workstation / GNOME Ayrımı:** Stok Fedora Workstation GNOME masaüstü ve gereksiz servisler (`gdm`, `gnome-shell*`, `libreoffice*` vb.) canlı çekirdek imajdan temizlenmeli; GNOME yalnızca Anaconda kurulum seçeneklerinde sunulmalıdır (`default_scheme = BTRFS`).
- **Fedora 45+ RPM & DNF5:** Depo tanımı `/usr/share/dnf5/repos.d/blaze.repo` yolunu kullanmalı; RPM 6.1+ EdDSA imza kontrollerinde `%{OPENPGP:pgpsig}` ve `rpm -K` zorunlu tutulmalıdır (`publish-repo.sh` imzasız pakette `exit 1` vermelidir).

## 3. Gizlilik, Taşınabilirlik ve Dokümantasyon Kuralları
- **Sıfır Geliştirici Yolu:** Rust kaynaklarında (`solarui/crates/`), betiklerde ve `.iso.sha256` dosyalarında asla `/home/<kullanici>` gibi yerel geliştirici yolları bulunmamalıdır (`.iso.sha256` yalnızca göreli dosya adını içermelidir).
- **Sıfır Emoji & Görsel/Link Koruması:** `README.md` güncellemelerinde ve git commit mesajlarında **kesinlikle emoji kullanılmaz**; mevcut tüm görsel etiketleri ve bağlantılar korunur.
- **Sırlar ve Büyük İkililer:** `*.iso`, çalışma rootfs dizinleri (`work_f45*/`) ve `blazeos_custom_apps/opt/FireHub/` `.gitignore` altında tutulur; GitHub'a göndermeden önce API anahtarı / kimlik bilgisi taraması yapılır.

## 4. Niri Dizgici ve Quickshell Kabuk Geliştirme Kuralları
- **Niri IPC Oran Ölçeği (`0.0..=100.0`):** `niri_ipc::SizeChange::SetProportion` ve `PositionChange::SetProportion` kesir (`0.5`) değil yüzdelik değer (`50.0`) bekler; sağ yarı ekran (`RightHalf`) konumlandırmasında `x = 50.0` verilmeli ve tam ekran (`Maximized`) pencere yarı ekrana yaslanmadan önce `MaximizeWindowToEdges` kapatılmalıdır.
- **Quickshell İkon Çözümleme:** Qt6 QML'de `Quickshell.iconPath(ad, true)` çağrısı `(QString, QString)` aşırı yüklemesine düşüp kırık ikon üretebildiğinden her zaman önce `Quickshell.hasThemeIcon(ad)` kontrol edilmeli ve kabuk başlatıcısında `QS_ICON_THEME` açıkça tanımlanmalıdır.
- **Wayland Girdi Maskesi ve Kabuk İzolasyonu:** Tam ekran şeffaf Quickshell `PanelWindow` katmanlarında masaüstü tıklamalarını yutmamak için `mask: Region` zorunludur; özel pencere/GTK kuralları uygulayan kabuklardan (`We10X` vb.) diğer kabuklara geçilirken `"background"` çalışma alanındaki küçültülmüş pencereler geri çağrılmalı ve önceki `niri.kdl`/GTK anlık görüntüsü kalıntısız geri yüklenmelidir.

## 5. Sürümleme Politikası (Blaze SolarEvolution)
- **Mevcut Taban Sürüm:** `Blaze SolarEvolution 5.16.0` (Fedora 45 tabanlı).
- **Hata Düzeltme ve İnce Ayar (`+0.00.1`):** Fix, performans veya kararlılık ince ayarlarında patch basamağı 1 artırılır (ör. `5.05.1` -> `5.05.2`).
- **Yeni İşlevsel Özellik / Gelişmiş Sistem (`+0.01`):** Yeni yetenek veya modül eklendiğinde minor basamağı 0.01 artırılır (ör. `5.05.1` -> `5.06.1`).
- **Ana Taban Yükseltmesi (`+1`):** Yeni ana Fedora sürümüne geçildiğinde (ör. Fedora 46) ana sürüm numarası 1 artırılır (`Blaze SolarEvolution 6`).
- **Modül Sürümleme ve BlazeHouse Gösterimi:** Bağımsız birinci taraf modüller kendi semantik sürümlerini taşırken, çekirdek OS paketleri (`blaze-release`, `solarui`, `solarui-config`) OS sürüm politikasına uyumlu ilerler; BlazeHouse güncelleme görünümü kurulu RPM sürümünü `rpm -q` ile sorgulayıp `eski -> yeni` biçiminde göstermelidir.

## 6. Kullanılabilirlik Korumalı Güvenlik ve İzole VM Sınama Kuralları
- **Kullanılabilirlik Dengesi (Aşırı Sertleştirme Yasağı):** Güvenlik açığı kapatılırken veya OpenSCAP/Lynis/SELinux sertleştirmesi uygulanırken günlük masaüstü kullanılabilirliği (Polkit/Wayland akışları, kabuk ayarları, oyun/uygulama uyumluluğu) düşürülmemelidir. Her sertleştirme değişikliği kullanılabilirlik etkisi ve ölçülebilir benchmark skoru (Lynis/OpenSCAP vb.) ile birlikte değerlendirilir.
- **Hosttan Bağımsız İzole VM & Donanım Profilleri:** Güvenlik denetimleri, yıkıcı kurtarma senaryoları (BERP/BERE), kabuk özellik taramaları ve birinci taraf uygulama testleri ana bilgisayardan bağımsız QEMU sanal makinelerinde, BlazeOS için belirlenmiş **minimum** (`4 GiB RAM`, `2 vCPU`, `32 GiB disk`) ve **önerilen** (`8 GiB RAM`, `4 vCPU`, `64 GiB disk`) donanım profilleri atanarak yürütülür.
- **Karşılaştırma Sonrası Geçici ve VM Dosyalarının Zorunlu Temizliği:** Her OS Arena / karşılaştırma ve izole VM testi tamamlandığında (veya iptal/hata durumunda), raporda kalıcı olarak saklanan özet JSON ve ekran görüntüleri hariç tüm geçici çalışma dizinleri, sanal disk imajları (`*.qcow2`, `*.img`, `OVMF_VARS*`, `cidata.iso`), çekilmiş geçici çekirdek/initrd dosyaları ve soket/kilit kalıntıları (`/var/tmp/os_arena*`, vb.) derhal silinir ve temizlik sonucu doğrulanır.
- **Üçüncü Parti Skill / Plugin Güvenliği:** Harici `SKILL.md`, script veya MCP sunucuları çalışma alanına eklenmeden önce `allowed-tools` kapsamı ve gömülü betikler prompt-injection / yetki aşımı riskine karşı denetlenir ve sürüm/commit sabitlenir.
