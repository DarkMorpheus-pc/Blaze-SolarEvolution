# Aşama 3: Çekirdek Artifakt Koruma (`Kernel Pinning`) ve Sürücü Kapısı

Bu belge Sprint 1 **Aşama 3**'ün mühendislik sözleşmesidir ([07-acik-kararlar.md](./07-acik-kararlar.md) Karar 5 ve [04-kernel-surucu-kapisi.md](./04-kernel-surucu-kapisi.md)).

---

## 1. `/boot` Gözlemleri ve Mekanik Dayanak

Referans sistem (`/dev/nvme0n1p2`, `ext4`) üzerinde doğrulanan olgular:

- Toplam kapasite `2,040,373,248` B (`~2.04 GB`), kurulu iki çekirdek + kurtarma imajıyla kullanılan `946,049,024` B, boş `970,174,464` B (`~970 MB`).
- Her çekirdek seti `~203 MiB` yer tutar (`vmlinuz ~19.3 MB` + `initramfs ~183.8 MB`); ek olarak rescue çifti `~294 MiB` alan kullanır.
- `/boot/vmlinuz-<kver>` bağımsız bir `ext4` inode'udur (`/lib/modules/<kver>/vmlinuz` ile aynı inode değildir).
- `/usr/bin/dracut` yeniden oluşturma sırasında çıktıyı `${outfile}.tmp` dosyasına yazıp `mv -f "$outfile" "$outfile_final"` ile **yeni bir inode** üzerinden atomik değiştirir (eski inode üzerindeki hardlinkler bozulmaz).
- `/usr/lib/kernel/install.d/50-dracut.install` ve `20-grub.install` çekirdek kaldırırken `rm -f` / `rm -rf` (`unlink`) kullanır; dolayısıyla `/boot/blaze-generations/<gen>/` içindeki hardlinkler çekirdek paketleri `dnf5` tarafından silindikten sonra da veri bloklarını canlı tutar.

---

## 2. Arşiv Yerleşimi (`/boot/blaze-generations/<gen_id>/`)

Her sistem neslinin aktif çekirdek dosyaları `/boot` (`ext4`) üzerinde aynı dosya sisteminde tutulan alt dizine bağlanır:

```text
/boot/blaze-generations/<gen_id>/
  vmlinuz-<kver>         # /boot/vmlinuz-<kver> ile ext4 hardlink
  initramfs-<kver>.img   # /boot/initramfs-<kver>.img ile ext4 hardlink
  boot-entry.conf        # BLS girdisinin duzenlenmis kopyasi (linux/initrd yollari bu dizine ayarli)
  artifacts.json         # SHA-256 ve (st_dev, st_ino) kaydi
```

### `boot-entry.conf` Kopyası

`kernel-install remove` çalıştığında `/boot/loader/entries/<machine-id>-<kver>.conf` dosyası silinir. Bu yüzden BLS girdisinin bir kopyası `boot-entry.conf` olarak saklanır ve `linux` / `initrd` satırları `/blaze-generations/<gen_id>/...` yolunu işaret edecek şekilde yeniden yazılır (ayrıca GRUB nesil seçici bu girdiden okur).

---

## 3. İşlem Sırası ve In-Place Değişim Koruması

### Zorunlu Sıralama

1. **`pre_transaction` (DNF'ten ÖNCE):**
   - `dnf5` eski çekirdeği (`installonly_limit=3` ile) silmeden **önce**, `blaze-generations` içinde saklanan (`good` / `trial`) tüm nesillerin `/boot` artifaktlarının `/boot/blaze-generations/<gen_id>/` altında pinlendiği doğrulanır ve eksik olanlar hardlinklenir.
2. **Paket ve Sürücü Kapısı (`dnf5` + `akmods`):**
   - `dnf5 offline _execute` çalışır.
   - Yeni çekirdek kurulduysa `akmods --kernels <NEW_KVER>` çalışır (kritik NVIDIA kmod + Secure Boot/MOK kontrolü — [04-kernel-surucu-kapisi.md](./04-kernel-surucu-kapisi.md)).
3. **`post_transaction` (`akmods` SONRASI):**
   - Yeni `TRIAL` neslinin aktif çekirdek ve `initramfs` artifaktları arşivlenir, SHA-256 ve `(dev, ino)` değerleri `artifacts.json` dosyasına kaydedilir.

### Bütünlük Denetimi ve Kopya Fallback'i

- Arşiv doğrulaması sırasında `artifacts.json` içindeki `sha256` ve `(st_dev, st_ino)` değerleri diskteki dosyayla karşılaştırılır.
- Bir harici araç veya scriptlet `/boot/blaze-generations/...` yerine doğrudan kaynak artifakt üzerinde yerinde (in-place) değişiklik yaptıysa ve hardlink nedeniyle arşivdeki dosya risk altındaysa (ya da başka FS/EXDEV hatası alınırsa), mevcut sağlıklı kaynaktan bağımsız bir dosya kopyasına düşülür ve `artifacts.json` içine `mode: "copy"` + uyuşmazlık uyarısı işlenir.

---

## 4. `/boot` Bütçesi ve Hash-Kapılı `dracut` Önkoşulu

> **Sprint 2'den Sprint 1 Aşama 3'e Çekilen İş:** `solarui-config.spec` içindeki koşulsuz `dracut --force` yenilemesi her sürüm güncellemesinde `~184 MiB` yeni `initramfs` inode'u üreterek önceki nesillerin hardlink tekilleştirmesini geçersiz kılar (4 nesil x 184 MiB = `736 MiB`, tek `/boot` bütçesini doldurur). Bu nedenle `dracut` yenilemesi Aşama 3'te **girdi karma (input hash) kontrolüne** bağlanır: yalnızca initramfs içine giren BlazeOS konfigürasyonları/modülleri değiştiğinde `dracut` çalıştırılır.

### Ön Kontrol Reddi (Preflight Budget Check)

- Güncelleme başlamadan önce `/boot` serbest alanı `statvfs` ile okunur.
- Gerekli boş alan eşiği: **`250 MiB` + tahmini yeni artifakt boyutu** (`~210 MiB`, yeni çekirdek/initramfs bekleniyorsa toplam `~460 MiB`).
- Yetersiz alanda işlem reddedilir ve kullanıcıya açık mesaj verilir:
  - *"`/boot` bölümünde yeterli boş alan yok (Gerekli: X MiB, Mevcut: Y MiB). Eski nesilleri temizlemek için `blaze-gen gc` veya çekirdek sayısını azaltın."*

---

## 5. Aşama 3 Zorunlu Doğrulama Testleri

Aşama 3 tamamlanmış sayılmadan önce şu 3 test geçilmelidir:
1. Gerçek `dracut` yeniden oluşturma sırasında eski neslin `/boot/blaze-generations/<old>/` SHA-256 ve önyüklenebilirliğinin bozulmadığının doğrulanması.
2. `kernel-install remove` sonrasında eski neslin hardlinkli `vmlinuz` ve `initramfs` dosyalarının erişilebilir kalması.
3. `blaze-gen` çöp toplama (`gc`) ile eski nesil silindiğinde `/boot/blaze-generations/<pruned>/` dizininin kaldırılıp `/boot` serbest alanının geri kazanıldığının ölçülmesi.
