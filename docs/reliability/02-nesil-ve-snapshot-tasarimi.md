# Sistem Nesli (Generation) ve Btrfs Snapshot Tasarımı

> **Temel Uyarı:** Snapshot bir yedekleme (backup) değildir. Aynı fiziksel diskte yer alan hızlı geri alma noktasıdır; donanım arızası veya disk bozulmasına karşı ayrı bir harici yedeğin yerini tutmaz.

Bu belge, `blaze-snapshot` mekanizmasını tek tek root alt hacmi klonlamak yerine **bütünlüklü bir "Sistem Nesli (System Generation)"** kavramına dönüştürme tasarımını tanımlar.

---

## 1. Sorun: Neden Yalnızca `root` Snapshot Yetmiyor?

1. **Veri ve günlük karışması:** Kurulu sistemde `/var` dizini `root` alt hacminin içindedir (`01-mevcut-durum-denetimi.md` Bölüm 1). `root` geri alındığında `/var/log/journal` ile `/var/lib/blaze` da geri döner ve hatanın kanıtı kaybolur.
2. **`/boot` ayrıklığı:** `/boot` (`ext4`) ve `/boot/efi` (`vfat`) Btrfs dışında olduğundan, snapshot alındığında çekirdek (`vmlinuz-*`) ve `initramfs-*` dondurulmaz; `installonly_limit=3` zamanla eski nesillerin çekirdeğini siler.
3. **Kullanıcı ve konteyner verisi sınırı:** `/home`, `/var/log`, `/var/lib/blaze` ile `/var/lib/{flatpak,containers,libvirt}` kalıcı veri alt hacimleri olarak root rollback **dışında** tutulur ([07-acik-kararlar.md](./07-acik-kararlar.md) Karar 1–2, [09-kalici-durum-gocu.md](./09-kalici-durum-gocu.md)).

---

## 2. Onaylı Alt Hacim ve Defter Düzeni

Mevcut kurulumlar (`offline-update`) ve yeni kurulumlar (`postinstall`) için ortak göç aracıyla uygulanan kesinleştirilmiş Btrfs yerleşimi:

| Alt Hacim / Dizin | Konum | Rollback Kapsamında mı? | Amaç |
| --- | --- | --- | --- |
| `root` (`/`) | Btrfs `@root` | **Evet** | İşletim sistemi, `/usr`, `/etc` (dâhil: `/etc/{flatpak,containers,libvirt}`), RPM/DNF5 veritabanı |
| `home` (`/home`) | Btrfs `@home` | **Hayır** | Kullanıcı dosyaları ve oturum tercihleri (`last_good_config` kullanıcıya izole) |
| `var-log` (`/var/log`) | Btrfs `var-log` | **Hayır** | Hata sonrası sistem geri alınsa bile `journald`, `dnf5.log` ve açılış kanıtları korunur |
| `var-lib-blaze` (`/var/lib/blaze`) | Btrfs `var-lib-blaze` | **Hayır** | **Nesil Defteri (`generations/`)**, düzen durumu ve **AI hash-zincirli işlem defteri (`ai-audit.jsonl`)** |
| `var-lib-flatpak` (`/var/lib/flatpak`) | Btrfs `var-lib-flatpak` | **Hayır** | Flatpak uygulama ve runtime verileri korunur (yükseltmelerde şema uyumu denetlenir) |
| `var-lib-containers` (`/var/lib/containers`) | Btrfs `var-lib-containers` | **Hayır** | Podman konteyner imajları, birimler ve kullanıcı verileri korunur |
| `var-lib-libvirt` (`/var/lib/libvirt`) | Btrfs `var-lib-libvirt` | **Hayır** | Sanal makine disk imajları ve kalıcı VM durumları korunur |

> **Önemli Kural (Btrfs qgroups):** Btrfs kota grupları (`qgroups`) snapshot oluşturma, silme ve DNF5 I/O performansını ciddi biçimde düşürebildiğinden **varsayılan olarak etkinleştirilmeyecektir.** Boş alan kontrolü `statvfs` ve `/sys/fs/btrfs/<UUID>/allocation/{data,metadata}/` üzerinden yapılır.

```mermaid
flowchart LR
    BTRFS["Btrfs Havuzu (layout_version=2)"] --> ROOT["root (Rollback Icinde + /etc)"]
    BTRFS --> SNAPS[".blaze-snapshots (Nesil Kokleri)"]
    BTRFS --> HOME["home (Rollback Disinda)"]
    BTRFS --> VLOG["var-log (Rollback Disinda)"]
    BTRFS --> VBLAZE["var-lib-blaze (Defter ve AI Audit)"]
    BTRFS --> VPERSIST["var-lib-{flatpak,containers,libvirt} (Rollback Disinda)"]
    EXT4["/boot ext4"] --> KERN["vmlinuz + initramfs + /boot/blaze-generations/ + grubenv"]
```

---

## 3. Sistem Nesli (Generation) Manifest Şeması

Her neslin `/var/lib/blaze/generations/<id>/manifest.json` ve genel `registry.json` + hash-zincirli `events.jsonl` sözleşmesi **`08-generation-registry.md`** içinde tam ve bağlayıcı biçimde tanımlanmıştır:

- Tüm şema alanları, geçiş kuralları ve atomik kilit protokolü için bkz. **[08-generation-registry.md](./08-generation-registry.md)**.
- **Durum semantiği özeti:**
  - `staging` -> `pending_txn` -> `trial` -> `good` normal yaşam döngüsünü oluşturur.
  - **`bad`:** Deneme haklarını tüketen, sağlık kapısından geçemeyen veya doğrulaması başarısız olan **arızalı/reddedilmiş nesil** durumudur.
  - **`rolled_back`:** Başarılı çalışmış (`good`) bir neslin kullanıcı talebiyle veya kurtarma akışıyla **bilinçli olarak terk edilip** başka bir nesle dönülmesi durumudur; geri alma işleminin `from` ve `to` kimlikleri hash-zincirli `events.jsonl` içindeki `rollback` olayına yazılır.

---

## 4. Çekirdek Koruma (Kernel Pinning) Tasarımı

Kesinleştirilmiş karar ([07-acik-kararlar.md](./07-acik-kararlar.md) Karar 5) uyarınca `/boot` üzerinde **`/boot/blaze-generations/<gen_id>/` hardlink pinning** mekanizması uygulanır:

1. Güncelleme sırasında `dnf5` eski çekirdek paketlerini kaldırmadan **önce** (`pre_transaction`), korunan tüm nesillerin çekirdek ve `initramfs` dosyaları `/boot/blaze-generations/<id>/` altına hardlinklenir.
2. `dnf5` ve `akmods` tamamlandıktan sonra (`post_transaction`) yeni `TRIAL` neslinin artifaktları arşivlenir ve `artifacts.json` içine SHA-256 + `(dev, ino)` bilgisi işlenir.
3. Hardlink paylaşımının bozulmaması için `solarui-config.spec` içindeki koşulsuz `dracut --force` yenilemesi **Sprint 1 Aşama 3** içinde hash-kapılı hâle getirilir.
4. Ayrıntılı dosya yerleşimi, in-place değiştirme koruması ve kopya fallback kuralları için bkz. **[10-kernel-artifact-pinning.md](./10-kernel-artifact-pinning.md)**.

---

## 5. Ön Kontrol (Preflight), Saklama (Retention) ve Temizlik

- **Boş Alan Ön Kontrolü (`Preflight Space Check`):**
  - Btrfs havuzu üzerinde en az **`5 GiB` + tahmini işlem yazma boyutu** kadar boş alan yoksa (hem **data** hem **metadata** tahsis uzayı denetlenir) işlem başlamadan reddedilir.
  - `/boot` (`ext4`) üzerinde yeni kurulacak **çekirdek + initramfs boyutu + `250 MiB`** güvenlik payı yoksa güncelleme başlamaz.
- **Saklama Politikası (`Retention`):**
  - `KEEP_GENERATIONS = 4` yalnızca `GOOD` durumundaki nesilleri sayar ve **aktif çalışan `GOOD` nesil bu 4 kotasına dahildir**.
  - `staging`, `pending_txn` ve `trial` nesilleri `4` kotasına **dahil edilmez** ve silinmez (`pinned` ve şu an boot edilmiş nesil de asla silinmez).
  - Göç öncesi (`layout_version < 2`) nesiller otomatik rollback adayı yapılmaz; geçici kurtarma penceresi dışında temizlenebilir.
- **Artık Alt Hacim Temizliği (`_old_` / `before-rollback`):**
  - `blaze-snapshot restore` ve `promote` işlemlerinin bıraktığı `${CURRENT_SUBVOL}_old_<stamp>` ve `root.before-rollback-<stamp>` alt hacimleri `generations` defterine kaydedilir; hedef nesil `GOOD` olarak işaretlendikten sonraki bakım zamanlayıcısında (veya alan baskısı altında) yalnızca defter onayıyla temizlenir.

---

## 6. Yapay Zekâ İşlemleri ile Ortak Motor

İlke 3 uyarınca BlazeAI'nin gerçekleştirdiği sistem değişiklikleri ayrı bir mekanizma icat etmez; **aynı sistem nesli & manifest motorunu** (`reason: "ai-action"`, `ai_transaction_id`) kullanır:

1. Polkit yetki kapısından geçen bir BlazeAI sistem eylemi önce bir `pre-ai` nesli ve geri alma planı oluşturur.
2. Eylem kaydı geri alınmayan `/var/lib/blaze/ai-audit.jsonl` dosyasına bir önceki kaydın SHA-256 özetini içeren hash-zinciri (`prev_hash`, `entry_hash`) ile eklenir.
3. Hata hâlinde kullanıcı veya `blaze-doctor` tek komutla hem AI işlemini geri alır hem tutarlı sistem nesline döner.
