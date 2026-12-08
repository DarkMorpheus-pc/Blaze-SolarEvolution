# Aşama 1: Sistem Nesli Kayıt Defteri (`blaze-generations`) Sözleşmesi

Bu belge Sprint 1 **Aşama 1**'in bağlayıcı mühendislik sözleşmesidir. `solarui/crates/blaze-generations` küfesi (`blaze_generations` kütüphanesi + `blaze-gen` CLI ikilisi) bu spesifikasyonu birebir uygular.

> **Kapsam Sınırı:** Aşama 1 yalnızca bağımsız çekirdek kütüphane, CLI ve birim testlerinden oluşur. Mevcut paketleme betikleri (`packaging/`), `build_f45_final.sh`, `dnf` kancaları ve `blaze-snapshot` bu aşamada değiştirilmez.

---

## 1. Depolama Kökü ve Dizin Düzeni

- **Varsayılan Kök:** `/var/lib/blaze/generations` (`DEFAULT_ROOT`).
- **Kök Geçersiz Kılma Önceliği (Yüksekten Düşüğe):**
  1. CLI `--root <YOL>` bayrağı
  2. `BLAZE_GEN_ROOT` ortam değişkeni
  3. `/var/lib/blaze/generations`
- **Dizin Yapısı:**

```text
<root>/
  .lock                  # Danışma kilit dosyası (libc::flock)
  registry.json          # Küresel nesil indeksi (schema_version = 1)
  events.jsonl           # Eklemeli, SHA-256 hash-zincirli olay defteri
  <gen_id>/
    manifest.json        # İlgili neslin ayrıntılı manifest dosyası (schema_version = 1)
```

---

## 2. Veri Modelleri ve Şema (`schema_version = 1`)

### 2.1 `registry.json` (`RegistryIndex`)

```json
{
  "schema_version": 1,
  "layout_version": 2,
  "active_good_id": "gen-20261208T041000Z",
  "current_boot_id": "gen-20261208T041000Z",
  "last_rollback_at": null,
  "generations": [
    {
      "id": "gen-20261208T041000Z",
      "status": "good",
      "layout_version": 2,
      "created_at": "2026-12-08T04:10:00Z",
      "pinned": false,
      "boot_attempts": 1,
      "max_boot_attempts": 2
    }
  ]
}
```

### 2.2 `<gen_id>/manifest.json` (`Manifest`)

| Alan | Tür | Zorunlu | Kural / Açıklama |
| --- | --- | --- | --- |
| `schema_version` | `u32` | Evet | Tam olarak `1` olmalıdır |
| `id` | `String` | Evet | `1..=128` karakter, yalnızca `[A-Za-z0-9._-]`; `/` veya `..` içeremez |
| `layout_version` | `u32` | Evet | `>= 1`; göç öncesi nesiller (`layout_version < registry.layout_version`) otomatik rollback adayı olmaz |
| `created_at` | `String` | Evet | Geçerli RFC 3339 UTC zaman damgası |
| `parent_id` | `Option<String>` | Hayır | Doluysa geçerli ID biçiminde olmalı ve `id` ile aynı olamaz |
| `reason` | `GenerationReason` | Evet | `dnf-offline-upgrade`, `dnf-upgrade`, `manual`, `ai-action`, `migration`, `initial`, `recovery` |
| `status` | `GenerationStatus` | Evet | `staging`, `pending_txn`, `trial`, `good`, `bad`, `rolled_back` |
| `boot_attempts` | `u32` | Evet | Başlangıçta `0`; `trial` denemelerinde artar |
| `max_boot_attempts` | `u32` | Evet | `>= 1` olmalıdır (varsayılan: `2` veya `3`) |
| `pinned` | `bool` | Evet | `true` ise çöp toplama (`gc`) tarafından asla silinmez |
| `root_snapshot` | `String` | Evet | Boş olamaz; göreli snapshot yolu (ör. `.blaze-snapshots/20261208T041000Z`) |
| `excluded_subvolumes` | `Vec<String>` | Evet | Örn. `["/home", "/var/log", "/var/lib/blaze", "/var/lib/flatpak", "/var/lib/containers", "/var/lib/libvirt"]` |
| `artifacts` | `Vec<KernelArtifact>` | Evet | Çekirdek artifakt listesi (`version`, `vmlinuz_path`, `vmlinuz_sha256`, `initramfs_path`, `initramfs_sha256`, `bls_entry_id`) |
| `active_kernel` | `Option<String>` | Hayır | Doluysa boş olamaz |
| `package_set_sha256` | `Option<String>` | Hayır | `rpm -qa` sıralı özeti |
| `blaze_packages` | `BTreeMap<String, String>` | Evet | Birinci taraf paket sürümleri |
| `ai_transaction_id` | `Option<String>` | Hayır | `ai-action` nedenli nesillerde doldurulur |
| `notes` | `Option<String>` | Hayır | İnsan/araç notları |

---

## 3. Durum Geçiş Makinesi ve Doğrulama Kuralları

### 3.1 İzin Verilen Geçişler

```text
staging      -> pending_txn | bad
pending_txn  -> trial | bad
trial        -> good | bad
good         -> rolled_back
bad          -> (terminal; geçiş yok)
rolled_back  -> (terminal; geçiş yok)
```

### 3.2 Semantik Kurallar

- **`bad` vs. `rolled_back`:**
  - `bad`: Deneme hakkı biten, sağlık kapısından geçemeyen veya işlemi elektrik kesintisiyle yarıda kalan **arızalı nesil**.
  - `rolled_back`: Önceden başarıyla çalışmış (`good`) bir neslin kullanıcı talebi veya kurtarma işlemiyle **bilinçli olarak terk edilmesi**.
- **Rollback (`record_rollback(from_id, to_id, reason)`):**
  - `to_id` mutlaka `good` durumunda ve `layout_version == registry.layout_version` olmalıdır (aksi hâlde reddedilir).
  - `from_id` mevcut durumuna göre geçer: `good` ise `rolled_back`, `staging`/`pending_txn`/`trial` ise `bad` olur; `from_id == to_id` reddedilir.
  - `registry.active_good_id` değeri `Some(to_id)` olur, `last_rollback_at` güncellenir ve `events.jsonl` içine `from_generation_id` + `to_generation_id` içeren `rollback` olayı yazılır.
- **Sağlık Terfisi (`trial -> good`):**
  - Bir nesil `trial` -> `good` geçişini tamamladığında `registry.active_good_id` otomatik olarak `Some(id)` değerine güncellenir (`current_boot_id` de buna paralel güncellenebilir).
- **Kabul Edilmeyen Veri Doğrulamaları:**
  - `schema_version != 1`, geçersiz `id` (`..`, `/`, boş, geçersiz karakter), geçersiz `created_at`, `parent_id == Some(id)`, `max_boot_attempts == 0`, boş `root_snapshot`, `trial` geçişinde `active_kernel` tanımlıyken `artifacts` içinde eşleşen `version` bulunmaması (ya da `artifacts` öğelerinde boş `version`/`vmlinuz_path`/`initramfs_path` alanları), veya izin verilmeyen durum geçişi `RegistryError::Validation` ile reddedilir.

---

## 4. Eşzamanlılık, Atomik Yazma ve Bozuk JSON Koruması

1. **Dosya Kilidi:** Tüm yazma işlemleri `<root>/.lock` üzerinde `libc::flock(..., LOCK_EX)` alır; okuma işlemleri tutarlılık için kilidi kullanır.
2. **Atomik Kaydetme Protokolü:**
   - Hedef dosyanın aynı dizininde geçici dosya (`NamedTempFile::new_in`) oluşturulur.
   - İçerik yazılır ve `file.sync_all()` çağrılır.
   - `persist(target_path)` (`rename(2)`) ile atomik yer değiştirme yapılır.
   - Üst dizin dosya tanımlayıcısı `fsync` ile kalıcılaştırılır.
3. **Bozuk Dosya Karantinası:**
   - `registry.json` veya `<id>/manifest.json` yüklenirken JSON ayrıştırma ya da şema okuma hatası oluşursa bozuk dosya **asla sessizce ezilmez**.
   - Özgün baytlar `<dosya>.corrupt-<YYYYMMDDTHHMMSSffffffZ>` yan dosyasına taşınır (veya karantina kopyası alınır) ve hata olarak raporlanır.

---

## 5. SHA-256 Hash-Zincirli Olay Defteri (`events.jsonl`)

Her mutasyon `events.jsonl` dosyasına tek satırlık JSON kaydı ekler:

```json
{"seq":1,"timestamp":"2026-12-08T04:10:00Z","kind":"create","generation_id":"gen-001","from_status":null,"to_status":"staging","from_generation_id":null,"to_generation_id":null,"detail":"init","prev_hash":"0000000000000000000000000000000000000000000000000000000000000000","entry_hash":"..."}
```

- **İzin Verilen Olay Türleri (`kind`):** `create`, `transition`, `rollback`, `pin`, `unpin`, `layout_change`.
- **Başlangıç (`seq = 1`):** `prev_hash` tam `64` adet sıfır (`0`) karakteridir.
- **Zincirleme (`seq > 1`):** `prev_hash` bir önceki satırın `entry_hash` değerine eşit olmalıdır; `seq` 1'den başlayarak kesin +1 artar.
- **Özet Hesabı (`/usr/bin/sha256sum`):** Çalışma alanı `--locked --offline` derleme kısıtı gereği harici `sha2` küfesi eklemez; SHA-256 özeti doğrudan `/usr/bin/sha256sum` ikilisinin standart girdisine argv ile (kabuk çağırmadan, `Command::new("/usr/bin/sha256sum")`) **`entry_hash` alanını hariç tutan** kanonik JSON yükü (`{seq, timestamp, kind, generation_id, from_status, to_status, from_generation_id, to_generation_id, detail, prev_hash}`) verilerek hesaplanır.
- **Doğrulama (`verify_events`):** Her satırın `seq`, `prev_hash` ve yeniden hesaplanan `entry_hash` değerini denetler; ortadan satır düzenleme, silme veya ekleme yapıldığında kırılan ilk satır numarasıyla hata döner.

---

## 6. Saf Çöp Toplama Planı (`gc_plan`)

`gc_plan(keep_good: usize, keep_failed: usize) -> GcPlan` hiçbir dosya silmeyen saf (pure) planlayıcıdır; varsayılan `keep_good = 4`, `keep_failed = 2`.

1. **`staging`, `pending_txn` ve `trial`** nesilleri `keep_good` kotasına **dahil edilmez** ve **asla silinmez**.
2. **`pinned == true`**, **`active_good_id`** ve **`current_boot_id`** nesilleri **asla silinmez** (`active_good_id` ve `current_boot_id` `good` ise `keep_good = 4` kotası içinde sayılır).
3. Mevcut `layout_version` ile uyumlu `good` nesiller en yeni tarihe göre sıralanır; ilk `keep_good` (`4`) içindekiler ve korunan bayraklılar saklanır, fazlası silinecek listesine eklenir.
4. `bad` ve `rolled_back` nesillerden en yeni `keep_failed` (`2`) tanesi teşhis için korunur; kalan korumasız eski hatalı nesiller temizlik adayına alınır.
5. **Göç Öncesi Nesiller (`layout_version < registry.layout_version`):** Otomatik rollback adayı olarak **asla döndürülmez** (`eligible_rollback`); `gc_plan` içinde `skipped_legacy` veya açık temizlik politikasıyla ayrı raporlanır.

---

## 7. `blaze-gen` CLI Sözleşmesi

- **Genel Bayraklar:** `--root <YOL>`, `--json`
- **Alt Komutlar:**
  - `init [--layout-version <N>]`
  - `list`
  - `show <id>`
  - `create --id <id> --reason <reason> --snapshot <path> [--parent <id>] [--layout-version <N>] [--max-attempts <N>] [--kernel <ver>]`
  - `transition <id> <status>`
  - `rollback --from <id> --to <id> [--reason <str>]`
  - `pin <id>` / `unpin <id>`
  - `gc-plan [--keep-good <N>] [--keep-failed <N>]`
  - `set-layout-version <N>`
  - `verify-events`
  - `eligible-rollback`
- **Yetki Koruması:** Varsayılan sistem kökü (`/var/lib/blaze/generations`) üzerinde yazma işlemi yapan alt komutlar `geteuid() != 0` ise `77` çıkış koduyla reddedilir; özel `--root` veya `BLAZE_GEN_ROOT` ile test ortamında root olmadan çalıştırılabilir.
- **Çıkış Kodları:** `0` başarı, `1` doğrulama/bozulma/I/O hatası, `2` geçersiz CLI argümanı, `77` yetersiz yetki.
