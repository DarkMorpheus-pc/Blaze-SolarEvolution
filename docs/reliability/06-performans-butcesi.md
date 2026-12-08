# Performans Bütçesi ve Regresyon Kapısı (Performance Budgets)

Bu belge, üst üste gelen güncellemelerin ve yeni arka plan özelliklerinin BlazeOS'u zamanla ağırlaştırmasını engellemek için ölçülecek metrikleri, ölçüm yöntemini ve onaylı sürüm engelleme (regression gate) eşiklerini tanımlar.

---

## 1. Ölçüm Yöntemi

- **Canlı ISO Kurulum Ölçümü:** `2 vCPU / 4 GB RAM`, hızlandırmasız (`-virgl`) UEFI QEMU içinde çalıştırılan oturum profilleme betiği (`scratch/profile_live_installer.py` — repo dışında, oturum çalışma artifaktı olarak tutulur; Sprint 1'de `tests/e2e/` altına alınacaktır) yöntemi kullanılır (`/proc/pressure/cpu`, `/proc/meminfo MemAvailable`, süreç grupları bazında `/proc/<pid>/smaps_rollup` PSS toplamları ve `t≈95 sn` ekran görüntüsü doğrulaması). Aşağıdaki çalışma zamanı sayıları bu VM ölçümlerinden ve referans makine teşhislerinden alınmıştır.
- **Kurulu Sistem Ölçümü (Sprint 1):** Mevcut [gate_akrep_v1.py](../../tests/e2e/gate_akrep_v1.py) ve [test_bere_benchmark.py](../../tests/e2e/test_bere_benchmark.py) içindeki otomatik `kickstart` kurulumlu UEFI QCOW2 diski üzerinden login/masaya oturma sonrası ilk 120 saniye ve boştaki durum örneklenir.

---

## 2. Mevcut Ölçülen Taban Değerler

### A. Canlı ISO İlk Açılış ve Kurulum (`2 vCPU / 4 GB`, `-virgl` VM)

| Metrik | Önce (`-36` ISO) | Sonra (`-37` / `-26` / `-9` ISO) | Not |
| --- | --- | --- | --- |
| Tepe Firefox PSS (Anaconda WebUI) | `739 MB` (`13–15` süreç) | `578 MB` (`9–10` süreç) | Tek-süreç + düşük telemetri (`zz-blaze-live-installer.js`) |
| En düşük `MemAvailable` | `1300 MB` | `1444 MB` | `+144 MB` rahatlama |
| Tepe CPU PSI (`some avg10`) | `66.45` (`t=41 sn`) | `60.42` (`t=42 sn`) | Masaüstü yerleşme beklemesi + `CPUWeight=40` |
| Tepe Anaconda modül PSS | `637 MB` | `634 MB` | Python arka plan modülleri sabit |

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

| Metrik | Eşik | Mevcut `-37` |
| --- | --- | --- |
| Tepe Firefox PSS (WebUI açıkken) | `<= 600 MB` | `578 MB` (Geçiyor) |
| En düşük `MemAvailable` | `>= 1400 MB` | `1444 MB` (Geçiyor) |
| Tepe CPU PSI (`some avg10`) | `<= 62.0` *(mevcut WebUI ile; Sprint 2+ düşüş hedeflenir)* | `60.42` (Geçiyor) |

---

> **Disk Bütçesi ve `dracut` Önkoşulu:** Her çekirdek + initramfs çifti `/boot` üzerinde yaklaşık `203 MiB` yer tutar (`initramfs ~184 MiB`). Eski nesillerle hardlink paylaşımını korumak ve gereksiz `/boot` şişmesini önlemek için `solarui-config.spec` içindeki koşulsuz `dracut --force` yenilemesinin **hash-kapılı hâle getirilmesi Sprint 1 Aşama 3'e** çekilmiştir ([10-kernel-artifact-pinning.md](./10-kernel-artifact-pinning.md)).

## 4. Arka Plan Servis Kaynak Kuralları (İlke 6)

- Varsayılan olarak tüm birinci taraf arka plan birimlerinde `CPUWeight`, `MemoryHigh`, `IOWeight` ve yaşam döngüsü (`D-Bus`/`socket`/boşta çıkış) uygulanır.
- Örnek öncelik dağılımı:
  - Kompozitör & Aktif Masaüstü (`niri`, kabuk): Yüksek `CPUWeight` (`150–200`), katı `MemoryMax` **yok**.
  - Arka Plan Yardımcıları (`blazeos-bere-vault-refresh`, `akmods` build, `ollama`, `update-notifier`): `CPUWeight=20`, `IOWeight=20`, `Nice=19`, yalnızca uygun olanlara `MemoryHigh`.
- `loop-daemon` hareketli duvar kâğıdı Sprint 2'de GPU donanım çözmeye (`VA-API`/`NVDEC` veya doğrudan Qt Multimedia) geçirilip pencere kapandığında / pil modunda otomatik duraklatılacaktır.
