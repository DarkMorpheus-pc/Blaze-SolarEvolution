# Aşama 2: Kalıcı Durum Düzeni Göçü (`v1 -> v2`, `/etc/blazeos/layout_version`)

Bu belge Sprint 1 **Aşama 2**'nin mühendislik sözleşmesidir ([07-acik-kararlar.md](./07-acik-kararlar.md) Karar 1 ve 2). Amaç, sistem geri alınsa dahi günlüklerin, nesil defterinin ve kullanıcı konteyner/Flatpak/VM verilerinin korunmasını sağlamaktır.

---

## 1. Hedef Alt Hacim Düzeni (`layout_version = 2`)

| Alt Hacim Adı | Bağlama Noktası | Rollback Kapsamında mı? | Açıklama |
| --- | --- | --- | --- |
| `var-log` | `/var/log` | **Hayır** | `journald`, `dnf5.log` ve açılış teşhis günlükleri |
| `var-lib-blaze` | `/var/lib/blaze` | **Hayır** | `generations/`, `ai-audit.jsonl` ve düzen durumu |
| `var-lib-flatpak` | `/var/lib/flatpak` | **Hayır** | Flatpak uygulama ve runtime depoları |
| `var-lib-containers` | `/var/lib/containers` | **Hayır** | Podman/OCI imajları ve kalıcı birimler |
| `var-lib-libvirt` | `/var/lib/libvirt` | **Hayır** | Sanal makine disk imajları ve tanımları |

> **Sınır Kuralı:** Sistem yapılandırma dizinleri (`/etc/flatpak`, `/etc/containers`, `/etc/libvirt`) `root` alt hacminin içinde kalır ve sistem nesliyle birlikte geri döner. Yalnızca kalıcı veri dizinleri ayrılır.

---

## 2. Tek Göç Motoru (`blaze-layout`): İki Çalışma Bağlamı

Fedora WebUI Anaconda `99-blazeos.conf` üzerinden özel Btrfs alt hacim listesi tanımına izin vermediğinden **hem mevcut kurulu sistemler hem yeni kurulumlar aynı tek aracı (`blaze-layout migrate`) çalıştırır:**

1. **Mevcut Kurulu Sistemler:** `blazeos-offline-update` içinde, `dnf5 offline _execute` çalışmadan **önce** (diğer kullanıcı/uygulama servisleri kapalıyken) yürütülür.
2. **Yeni Kurulumlar:** İlk açılışta `blazeos-postinstall.service` içinde, `Before=display-manager.service` sıralamasıyla yürütülür (çoğu hedef dizin boş veya minimum düzeydedir).

---

## 3. Ön Kontroller (Preflight) ve Desteklenmeyen Dosya Sistemleri

Göç başlamadan önce:

1. **`/` Dosya Sistemi Kontrolü:** `statfs`/`/proc/mounts` ile kök dosya sisteminin `btrfs` olduğu doğrulanır. Btrfs değilse göç yapılmaz, `/etc/blazeos/layout_version` yazılmaz (veya `0` kalır) ve otomatik rollback **kapalı** tutulur.
2. **Zaten `layout_version == 2` Kontrolü:** Tüm 5 alt hacim Btrfs bağlama noktasıysa ve `/etc/blazeos/layout_version` `2` ise işlem kimliksiz (idempotent) biçimde `0` ile çıkar.
3. **Btrfs Data + Metadata Boş Alan Kontrolü:**
   - Taşınacak mevcut dizinlerin toplam boyutu + **`5 GiB`** güvenlik payı kadar serbest alan gereklidir.
   - Hem `statvfs` hem `/sys/fs/btrfs/<FSUUID>/allocation/{data,metadata}/{total_bytes,bytes_used}` üzerinden metadata baskısı kontrol edilir; metadata tükenme sınırındaysa reddedilir.
4. **Tek-Örnek Kilidi:** `flock` ile eşzamanlı çalışma engellenir.

---

## 4. Elektrik Kesintisine Dayanıklı 6 İdempotent Göç Adımı

1. **Durum Kilitleme ve Günlük Duraklatma:**
   - İşlem durumu geçici/kalıcı belirtece yazılır.
   - `/var/log/journal` için `journalctl --relinquish-var` çağrılarak systemd günlüğü geçici olarak RAM (`/run/log/journal`) üzerine alınır.
   - Mümkün olan container/libvirt/flatpak servisleri durdurulur (`Requires` yok; yalnızca çalışıyorsa).
2. **Geçici Alt Hacimlerin Oluşturulması:**
   - Üst Btrfs havuzu (`subvolid=5`) bağlanır ve her hedef için `<subvol>.migrating` alt hacmi oluşturulur.
3. **Kopyalama ve Doğrulama:**
   - Her kaynak dizin içeriği `cp -a --reflink=auto` (veya öznitelik koruyarak kopya) ile `<subvol>.migrating` içine aktarılır.
   - Dosya sayısı, toplam bayt ve kritik metadata/örneklem (küçük hacimler için tam) SHA-256 sağlama toplamları kaynaktan hedefe doğrulanır. Doğrulama geçmeden kaynak dizine dokunulmaz.
4. **Atomik Terfi ve Eski Verinin Saklanması:**
   - `<subvol>.migrating` alt hacmi nihai adına (`var-log`, `var-lib-blaze` vb.) yeniden adlandırılır.
   - `@root` üzerindeki eski dizinler silinmez; `<dizin>.pre-migration` olarak korunur (geri alma güvencesi; hedef `GOOD` olduktan sonra GC tarafından temizlenebilir), boş bağlama noktaları oluşturulur ve yeni alt hacimler bağlanır.
5. **`/etc/fstab` ve `journalctl --flush`:**
   - 5 alt hacim `/etc/fstab` dosyasına **`nofail` OLMADAN** eklenir (kritik defter ve günlük alt hacimleri bağlanamazsa sistemin sessizce yanlış köke yazması yerine açılış erken hata vermelidir).
   - `systemctl daemon-reload`, bağlama doğrulaması ve `journalctl --flush` çalıştırılır.
6. **`layout_version = 2` Mühürleme ve Nesil Uyumluluğu:**
   - `/etc/blazeos/layout_version` dosyasına atomik olarak `2` yazılır (`chattr +i` koruması uygulanacaksa yalnızca açık `blaze-layout` kilidi altında değiştirilir).
   - `blaze-gen` aracılığıyla `registry.json` üzerindeki `layout_version` değeri `2` olarak güncellenir; böylece önceki `layout_version = 1` nesilleri (`layout_version < registry.layout_version` kuralı gereği) otomatik rollback adayı olmaktan çıkarılır, manuel kurtarma için geçici saklanır ve `events.jsonl` içine `layout_change` olayı eklenir.

---

## 5. Geri Alma (`blaze-layout revert`) ve Kalıcı Veri Uyumluluğu

- **Hata / İptal Durumu:** Göç sırasında elektrik giderse 2–4. adımlardaki `.migrating` ve `.pre-migration` belirteçleri sayesinde yeniden başlatmada güvenli kurtarma veya **`blaze-layout revert`** (BERE kurtarma menüsü dahil) çalıştırılabilir; `revert` işlemi alt hacim bağlamalarını kaldırıp `.pre-migration` dizinlerini yerine alır ve `/etc/fstab` ile `layout_version` kaydını geri çeker.
- **Flatpak / Containers / Libvirt Şema Uyumluluğu:** Büyük sistem yükseltmelerinde bu üç katmanın kalıcı veri formatı sürüm geçişleri denetlenir ve kullanıcı arayüzünde hangi dizinlerin geri alma kapsamı **dışında** kaldığı açıkça gösterilir.
