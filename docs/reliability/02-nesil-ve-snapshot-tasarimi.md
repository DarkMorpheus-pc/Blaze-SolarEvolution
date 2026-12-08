# Sistem Nesli (Generation) ve Btrfs Snapshot Tasarımı

> **Temel Uyarı:** Snapshot bir yedekleme (backup) değildir. Aynı fiziksel diskte yer alan hızlı geri alma noktasıdır; donanım arızası veya disk bozulmasına karşı ayrı bir harici yedeğin yerini tutmaz.

Bu belge, `blaze-snapshot` mekanizmasını tek tek root alt hacmi klonlamak yerine **bütünlüklü bir "Sistem Nesli (System Generation)"** kavramına dönüştürme tasarımını tanımlar.

---

## 1. Sorun: Neden Yalnızca `root` Snapshot Yetmiyor?

1. **Veri ve günlük karışması:** Kurulu sistemde `/var` dizini `root` alt hacminin içindedir (`01-mevcut-durum-denetimi.md` Bölüm 1). `root` geri alındığında `/var/log/journal` ile `/var/lib/blaze` da geri döner ve hatanın kanıtı kaybolur.
2. **`/boot` ayrıklığı:** `/boot` (`ext4`) ve `/boot/efi` (`vfat`) Btrfs dışında olduğundan, snapshot alındığında çekirdek (`vmlinuz-*`) ve `initramfs-*` dondurulmaz; `installonly_limit=3` zamanla eski nesillerin çekirdeğini siler.
3. **Kullanıcı verisi sınırı:** `/home` ayrı Btrfs alt hacmi olduğu için varsayılan rollback dışında tutulmalıdır (`99-blazeos.conf`). Ancak uygulama konteynerleri/Flatpak (`/var/lib/flatpak`, `/var/lib/containers`, `/var/lib/libvirt`) için karar henüz açıktır ([07-acik-kararlar.md](./07-acik-kararlar.md)).

---

## 2. Önerilen Alt Hacim ve Defter Düzeni

Mevcut kurulumlar için tek seferlik güvenli bir göç ve yeni kurulumlar için varsayılan yerleşim:

| Alt Hacim / Dizin | Konum | Rollback Kapsamında mı? | Amaç |
| --- | --- | --- | --- |
| `root` (`/`) | Btrfs `@root` | **Evet** | İşletim sistemi, `/usr`, `/etc`, RPM/DNF5 veritabanı (`/usr/lib/sysimage/{rpm,libdnf5}`) |
| `home` (`/home`) | Btrfs `@home` | **Hayır** | Kullanıcı dosyaları ve uygulama tercihleri (oturum seviyesi yedek ayrı) |
| `var-log` (`/var/log`) | Btrfs alt hacmi (önerilen) | **Hayır** | Hata sonrası sistem geri alınsa bile `journald`, `dnf5.log` ve açılış kanıtları korunur |
| `var-lib-blaze` (`/var/lib/blaze`) | Btrfs alt hacmi (önerilen) | **Hayır** | **Nesil Defteri (`generations/`)**, durum bayrakları ve **AI hash-zincirli işlem defteri (`ai-audit.jsonl`)** |
| `/var/lib/{flatpak,containers,libvirt}` | Açık karar | Tartışmalı | Büyük disk kullanımı vs sistem uyumu ([07-acik-kararlar.md](./07-acik-kararlar.md)) |

> **Önemli Kural (Btrfs qgroups):** Btrfs kota grupları (`qgroups`) snapshot oluşturma, silme ve DNF5 I/O performansını ciddi biçimde düşürebildiğinden **varsayılan olarak etkinleştirilmeyecektir.** Boş alan kontrolü standart `statvfs` / `btrfs filesystem usage` üzerinden yapılır.

```mermaid
flowchart LR
    BTRFS["Btrfs Havuzu"] --> ROOT["root (Rollback Icinde)"]
    BTRFS --> SNAPS[".blaze-snapshots (Nesil Kokleri)"]
    BTRFS --> HOME["home (Rollback Disinda)"]
    BTRFS --> VLOG["var-log (Rollback Disinda)"]
    BTRFS --> VBLAZE["var-lib-blaze (Defter ve AI Audit)"]
    EXT4["/boot ext4"] --> KERN["vmlinuz + initramfs + BLS + grubenv"]
```

---

## 3. Sistem Nesli (Generation) Manifest JSON Şeması

Her nesil `/var/lib/blaze/generations/<id>/manifest.json` dosyası olarak **rollback dışındaki** `var-lib-blaze` alt hacminde saklanır:

```json
{
  "schema_version": 1,
  "id": "gen-20261208T041000Z",
  "created_at": "2026-12-08T04:10:00Z",
  "parent_id": "gen-20261207T153500Z",
  "reason": "dnf-offline-upgrade",
  "status": "good",
  "bootloader_state": "GOOD",
  "boot_attempts": 1,
  "subvolumes": {
    "root_snapshot": ".blaze-snapshots/20261208T041000Z",
    "excluded": ["/home", "/var/log", "/var/lib/blaze"]
  },
  "kernels": [
    {
      "version": "7.3.8-300.fc45.x86_64",
      "vmlinuz_path": "/boot/vmlinuz-7.3.8-300.fc45.x86_64",
      "vmlinuz_sha256": "...",
      "initramfs_path": "/boot/initramfs-7.3.8-300.fc45.img",
      "initramfs_sha256": "...",
      "bls_entry_id": "blaze-gen-20261208T041000Z-7.3.8-300.fc45.x86_64"
    }
  ],
  "active_kernel": "7.3.8-300.fc45.x86_64",
  "package_set_sha256": "<sorted rpm -qa sha256>",
  "blaze_packages": {
    "solarui": "5.05.1-37.blaze",
    "solarui-config": "5.05.1-26.blaze",
    "blaze-tools": "5.05.1-9.blaze"
  },
  "ai_transaction_id": null
}
```

### Nesil Durumları (`status`)

- `staging`: Güncelleme başlamadan hemen önce oluşturulan ön kayıt.
- `pending_txn`: Paket işlemi veya Yapay Zekâ işlemi şu anda yürütülüyor (elektrik kesintisi koruması).
- `trial`: İşlem tamamlandı; bir sonraki açılış denemesi altında doğrulanıyor.
- `good`: İki seviyeli sağlık kontrolleri geçti; güvenli geri dönüş adayı.
- `bad`: Deneme haklarını tüketti veya sağlık kapısından geçemedi; GRUB/Limine tarafından otomatik atlanır.
- `rolled_back`: Kullanıcı veya otomatik kurtarma tarafından bu nesilden geriye dönüldü (inceleme günlükleri saklanır).

---

## 4. Çekirdek Koruma (Kernel Pinning) Tasarımı

`installonly_limit = 3` ayarı korunan tüm sistem nesillerinin ihtiyaç duyduğu eski çekirdekleri `/boot`'tan silebilir. Üç olası mekanizma değerlendirilmektedir ([07-acik-kararlar.md](./07-acik-kararlar.md)):

1. **Seçenek A — `dnf5` Koruma / Hariç Tutma Kancası:** Saklanan `GOOD` nesillerin `kernels[*].version` listesini `/etc/dnf/protected.d/` veya libdnf5 pre-transaction kontrolüne yazarak `dnf5`'in bu çekirdekleri silmesini engellemek (`/boot` boyutu sınırlıdır; 1 GiB `/boot` içinde en fazla 3–5 çekirdek sığar).
2. **Seçenek B — `/boot/blaze-generations/<id>/` Kopyalama:** Her neslin aktif `vmlinuz` + `initramfs` dosyasını kendi alt klasörüne kopyalayıp BLS girdisini buraya bağlamak (`ext4` içinde hardlink veya kopya; çekirdek başına `~200 MiB` ek alan gerektirir, `keep` sayısını 3–4 ile sınırlar).
3. **Seçenek C — Hibrit (Önerilen):** `/boot` üzerinde hardlink kullanılabiliyorsa (`/boot` tek `ext4` bölümüdür) ek disk alanı tüketmeden `/boot/blaze-generations/<id>/vmlinuz-*` ve `initramfs-*` için **hardlink** oluşturmak; `dnf5` eski paketi kaldırsa bile inode korunur, yalnızca nesil `prune` edildiğinde silinir. *(Gerekli açık karar: `/boot` boyut bütçesi ve saklanacak nesil sayısı.)*

---

## 5. Ön Kontrol (Preflight), Saklama (Retention) ve Temizlik

- **Boş Alan Ön Kontrolü (`Preflight Space Check`):**
  - `/` (Btrfs) üzerinde güncelleme boyutu + güvenlik payı (ör. en az `5 GiB` kullanılabilir alan) yoksa **işlem başlamadan** reddedilir.
  - `/boot` (`ext4`) üzerinde yeni çekirdek/initramfs ve BERE payı için en az `250 MiB` boş alan yoksa güncelleme başlamaz.
- **Saklama Politikası (`Retention`):**
  - Mevcut çalışan `GOOD` nesil + en az son `N` (varsayılan öneri: `4` veya `5`) otomatik nesil + kullanıcı tarafından sabitlenmiş (`pinned`) nesiller korunur.
  - Asla şu anda boot edilmiş snapshot veya bir önceki tek `GOOD` geri dönüş adayı silinmez.
- **Artık Alt Hacim Temizliği (`_old_` / `before-rollback`):**
  - `blaze-snapshot restore` ve `promote` işlemlerinin bıraktığı `${CURRENT_SUBVOL}_old_<stamp>` ve `root.before-rollback-<stamp>` alt hacimleri `generations` defterine kaydedilir; hedef nesil `GOOD` olarak işaretlendikten sonraki bakım zamanlayıcısında (veya alan baskısı altında) yalnızca defter onayıyla temizlenir.

---

## 6. Yapay Zekâ İşlemleri ile Ortak Motor

İlke 3 uyarınca BlazeAI'nin gerçekleştirdiği sistem değişiklikleri ayrı bir mekanizma icat etmez; **aynı sistem nesli & manifest motorunu** (`reason: "ai-action"`, `ai_transaction_id`) kullanır:

1. Polkit yetki kapısından geçen bir BlazeAI sistem eylemi önce bir `pre-ai` nesli ve geri alma planı oluşturur.
2. Eylem kaydı geri alınmayan `/var/lib/blaze/ai-audit.jsonl` dosyasına bir önceki kaydın SHA-256 özetini içeren hash-zinciri (`prev_hash`, `entry_hash`) ile eklenir.
3. Hata hâlinde kullanıcı veya `blaze-doctor` tek komutla hem AI işlemini geri alır hem tutarlı sistem nesline döner.
