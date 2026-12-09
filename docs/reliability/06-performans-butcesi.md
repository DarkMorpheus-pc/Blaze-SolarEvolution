# Performans Bütçesi ve Regresyon Kapısı (Performance Budgets)

Bu belge, üst üste gelen güncellemelerin ve yeni arka plan özelliklerinin BlazeOS'u zamanla ağırlaştırmasını engellemek için ölçülecek metrikleri, ölçüm yöntemini ve onaylı sürüm engelleme (regression gate) eşiklerini tanımlar.

---

## 1. Ölçüm Yöntemi

- **Canlı ISO Kurulum Ölçümü:** `2 vCPU / 4 GB RAM`, hızlandırmasız (`-virgl`) BIOS/UEFI QEMU içinde çalıştırılan [profile_live_installer.py](../../tests/e2e/profile_live_installer.py) + [performance_budget.py](../../tests/reliability/performance_budget.py) yöntemi kullanılır (`/proc/pressure/cpu`, `/proc/meminfo MemAvailable`, süreç grupları bazında `/proc/<pid>/smaps_rollup` PSS toplamları, zombi süreç denetimi ve görsel ekran görüntüsü doğrulaması). Aşağıdaki çalışma zamanı sayıları bu VM ölçümlerinden ve referans makine teşhislerinden alınmıştır.
- **Kurulu Sistem Ölçümü (Sprint 1):** [verify_stage8_upgrade_fault_kvm.py](../../tests/reliability/verify_stage8_upgrade_fault_kvm.py) içindeki gerçek `N-1 -> N` yükseltilmiş Legacy BIOS / UEFI OVMF diskleri ile [gate_akrep_v1.py](../../tests/e2e/gate_akrep_v1.py) / [test_bere_benchmark.py](../../tests/e2e/test_bere_benchmark.py) kurulu QCOW2 ortamlarında `performance_budget.py` üzerinden örneklenir.

---

## 2. Mevcut Ölçülen Taban Değerler

### A. Canlı ISO İlk Açılış ve Kurulum (`2 vCPU / 4 GB`, `-virgl` VM)

| Metrik | Önce (`-36` ISO) | Sprint 1 `-37` Profili (`BIOS / UEFI`) | Sprint 2 Aşama 5 Altın ISO (`-41` / `BIOS / UEFI`) | Durum |
| --- | --- | --- | --- | --- |
| Tepe Firefox PSS (Anaconda WebUI) | `739 MB` (`13–15` süreç) | `705.73 MB` / `764.96 MB` | **`435.93 MB` / `457.60 MB`** (`5` süreç; yerleşik `339.46` / `371.21 MB`) | **GEÇTİ** (`<= 600 MB`, `-270/-307 MB` düşüş) |
| En düşük `MemAvailable` | `1300 MB` | `1326.23 MB` / `1220.74 MB` | **`1470.68 MB` / `1455.30 MB`** (yerleşik `1757.78` / `1665.49 MB`) | **GEÇTİ** (`>= 1400 MB`, `+144/+235 MB` artış) |
| Tepe CPU PSI (`some avg10`) | `66.45` (`t=41 sn`) | `61.39` / `62.99` | **`60.80` / `59.83`** (yerleşik `2.14` / `5.06`) | **GEÇTİ** (`<= 62.0`, 0 ihlal) |
| Zombi süreçler (sızan / tepe) | — | `0` / `0` | **`0` / `0`** (`BIOS & UEFI`) | **GEÇTİ** (`== 0`) |
| ZRAM Yapılandırması | Varsayılan (`lzo-rle`) | Varsayılan | `zram-size = min(ram, 8192)`, `compression-algorithm = zstd` (`10-blazeos.conf`) | Etkin (`~3.9x` sıkıştırma) |

*(Altın ISO SHA-256: `6613e4c52e8069de58fea42b8db5b9a59b87ca0db31b50946e4edc9b7c2945dd`; `solarui-5.05.1-41`, `blaze-tools-5.05.1-16`, `solarui-config-5.05.1-30`. Önceki `-37` profilinde bütçe eşikleri gevşetilmeden Firefox 158 yardımcı süreçlerinin kapatılması, VM yazılım WebRender, ertelenmiş cgroup v2 `MemoryHigh` + `memory.reclaim` kapsamları ve `zstd` ZRAM ile hem BIOS hem UEFI `0` ihlalle geçmiştir.)*

### B. Kurulu Sistem (Host Referans Gözlemi)

| Gözlem | Değer | Kaynak / Durum |
| --- | --- | --- |
| Hareketli duvar kâğıdı (`loop-daemon`) | `ffmpeg` `~2.2` çekirdek (`224%` CPU, `438 MB` RSS) + `quickshell-fedora` `~0.8` çekirdek (`78.8%` CPU, `169 MB` RSS) | [solar_wallpaper.rs](../../solarui/crates/solar-shell/src/solar_wallpaper.rs#L827-L849) (CPU VP9 decode -> MJPEG pipe) |
| Zombi süreç | `solar-shell autostart` altında 16 saatlik `[solar-shell] <defunct>` | [main.rs](../../solarui/crates/solar-shell/src/main.rs#L320-L326) (`welcome` `.wait()` edilmiyor) |
| Aktif sistem servisleri | `34` çalışan systemd servisi, `/var/lib/dnf` `119M`, journal `425M` | Sağlıklı sınırlar |

---

## 3. Onaylı Sürüm Bütçeleri

Aşağıdaki eşikler Sprint 1 taban çizgisi olarak onaylanmıştır; kurulu golden QCOW2 imajı ölçümleri tamamlandığında kesin kalibrasyonu yapılır ve herhangi bir sürümde eşik aşılırsa yayın kapısı (`Release Gate`) uyarı/engel üretecektir.

### Kurulu Masaüstü (Varsayılan Statik Duvar Kâğıdı, Boşta 60. sn)

| Metrik | Eşik | Açıklama |
| --- | --- | --- |
| Blaze süreçleri toplam boşta CPU% | `<= %5` (tek çekirdek eşdeğeri) | `niri`, `noctalia`, `solar-shell`, `akrepd` toplamı *(not: mevcut `ffmpeg` canlı duvar kâğıdı kapalı/GPU modundayken)* |
| Blaze süreçleri toplam PSS | `<= 550 MB` | Oturum kabuğu + arka plan yardımcıları toplam bellek ayak izi |
| Blaze arka plan süreç sayısı | `<= 10` süreç + **`0` zombi süreç** | `ps -eo stat` içinde `Z` durumu kesin hata sayılır |
| Greeter (SDDM) açılış süresi | `<= 12 sn` | Kernel boot -> `sddm` aktif (NVIDIA akmods derlemesi hariç) |
| Masaüstü hazır süresi (Autologin -> Niri + Kabuk) | `<= 8 sn` | Oturum yöneticisinden kabuğun ilk çizimine |
| İlk 120 sn Tepe CPU PSI (`some avg10`) | `<= 35.0` | Açılış sonrası arka plan servislerinin masaüstünü boğmaması |

### Canlı ISO İlk Açılış (`2 vCPU / 4 GB` VM)

| Metrik | Eşik | Sprint 2 Aşama 5 Altın ISO (`BIOS / UEFI`) |
| --- | --- | --- |
| Tepe Firefox PSS (WebUI açıkken) | `<= 600 MB` | **`435.93 MB` / `457.60 MB`** (`PASS`, 0 ihlal — eşikler gevşetilmedi) |
| En düşük `MemAvailable` | `>= 1400 MB` | **`1470.68 MB` / `1455.30 MB`** (`PASS`, yerleşik `1757.78` / `1665.49 MB`) |
| Tepe CPU PSI (`some avg10`) | `<= 62.0` | **`60.80` / `59.83`** (`PASS`, yerleşik `2.14` / `5.06`) |
| Zombi süreç sayısı (`Z`) | `0` | **`0` / `0`** (`PASS`) |

---

> **Disk Bütçesi ve `dracut` Önkoşulu:** Her çekirdek + initramfs çifti `/boot` üzerinde yaklaşık `203 MiB` yer tutar (`initramfs ~184 MiB`). Eski nesillerle hardlink paylaşımını korumak ve gereksiz `/boot` şişmesini önlemek için `solarui-config.spec` içindeki koşulsuz `dracut --force` yenilemesinin **hash-kapılı hâle getirilmesi Sprint 1 Aşama 3'e** çekilmiştir ([10-kernel-artifact-pinning.md](./10-kernel-artifact-pinning.md)).

## 4. Arka Plan Servis Kaynak Kuralları (İlke 6)

- Varsayılan olarak tüm birinci taraf arka plan birimlerinde `CPUWeight`, `MemoryHigh`, `IOWeight` ve yaşam döngüsü (`D-Bus`/`socket`/boşta çıkış) uygulanır.
- Örnek öncelik dağılımı:
  - Kompozitör & Aktif Masaüstü (`niri`, kabuk): Yüksek `CPUWeight` (`150–200`), katı `MemoryMax` **yok**.
  - Arka Plan Yardımcıları (`blazeos-bere-vault-refresh`, `akmods` build, `ollama`, `update-notifier`): `CPUWeight=20`, `IOWeight=20`, `Nice=19`, yalnızca uygun olanlara `MemoryHigh`.
- `loop-daemon` hareketli duvar kâğıdı Sprint 2'de GPU donanım çözmeye (`VA-API`/`NVDEC` veya doğrudan Qt Multimedia) geçirilip pencere kapandığında / pil modunda otomatik duraklatılacaktır.
