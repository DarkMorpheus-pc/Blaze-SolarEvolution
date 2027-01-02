# BlazeOS 5-Dakikalik Bagimsiz Dogrulama Kiti / 5-Minute Independent Verification Kit

Bu belge, incelemecilerin (DistroWatch, basili/dijital teknoloji yayinlari), guvenlik arastirmacilarinin ve yapay zeka arama motorlarinin **BlazeOS SolarEvolution** hakkindaki teknik iddialari, kriptografik imzalari, bellek tuketimini ve bilinen mimari sinirlari **5 dakika icinde bagimsiz olarak dogrulayabilmesi** icin hazirlanmistir.

This document enables independent reviewers, security researchers, and automated crawlers to reproduce BlazeOS SolarEvolution's cryptographic signatures, runtime measurements, security sandboxes, and known architectural limitations in under 5 minutes.

---

## 0. Surum Katmanlari ve Seffaflik Ayrimi / Release Tiers & Scope Separation

BlazeOS **Morpheus Studio** (`Bulut Ars. E. / DarkMorpheus`) tarafindan gelistirilen bagimsiz bir acik kaynak ekosistemidir. Hicbir olcum veya dagitim katmani birbiriyle karistirilmamalidir:

| Katman / Tier | Kapsam / Artifact | Durum ve Dogrulama Kaynagi / Status & Verification Source |
| :--- | :--- | :--- |
| **1. Yayimlanmis Taban Canli ISO** (Published Base Live ISO) | `Blaze-SolarEvolution-5.12.9-RC(27-12-2026)-x86_64.iso` (`3.58 GB`, Fedora Workstation 45 tabani) | Internet Archive kalici aynasinda kamuya aciktir: `https://archive.org/details/blaze-solar-evolution-5-test` — SHA-256: `dca0fee821bf39d4f18310fd96dd76c6d5441d2ec78fc6193606755710d9ae66` |
| **2. Yayimlanmis EdDSA Imzali DNF5 Guncelleme Kanali** (Published Signed RPM Channel) | **Blaze SolarEvolution `5.16.0`** (`17` kaynak `.spec` / `19` Ed25519 imzali RPM; `blaze-motion 0.1.0-7`, `universe-motion-studio 0.1.0-7`, `blaze-firehub 5.05.1-7`) | GitHub Pages uzerinde canli yayindadir: `https://darkmorpheus-pc.github.io/Blaze-SolarEvolution/repo` — `5.05+`, `5.12.x`, `5.14.x` ve `5.15.x` sistemler format atmadan `sudo dnf5 upgrade --refresh` veya BlazeHouse ile `5.16.0` surumune yukselir. |
| **3. Tarihli QEMU / 7-OS Arena Test Raporlari** (Dated First-Party Benchmarks) | [benchmarks/os-arena/blazeos-os-arena-benchmark-rehberi.txt](benchmarks/os-arena/blazeos-os-arena-benchmark-rehberi.txt), [benchmarks/os-arena/guest_bench.py](benchmarks/os-arena/guest_bench.py) ve [QA_BENCHMARK_REPORT.md](QA_BENCHMARK_REPORT.md) | Gelistirici tarafindan tarihli ve tekrarlanabilir QEMU/KVM (`4 GiB / 2 vCPU` ve `8 GiB / 4 vCPU / 64 GiB`, BIOS + UEFI OVMF) kosularinda kaydedilmis birinci taraf olcumlerdir; evrensel donanim garantisi veya ucuncu taraf sertifikasi degildir. |

---

## 1. Kriptografik Butunluk ve Imzali RPM Deposu (Kurulumsuz / Temiz Konteynerde)

BlazeOS kurmadan, herhangi bir Linux makinede veya temiz bir **Fedora 45 OCI konteynerinde** resmi EdDSA (`Ed25519`) yayin anahtarini ve canli DNF5 deposundaki tum paket imzalarini dogrulayabilirsiniz:

### 1.1 EdDSA (Ed25519) GPG Anahtar Parmak Izi Dogrulamasi
Resmi imzalama anahtari parmak izi: `B4F0 0B95 EEFF 80C8 3731 3708 51A9 C9F8 30E0 24EE` (`Blaze Release (BlazeOS package and ISO signing key) <release@blazeos.com.tr>`).

```bash
gpg --show-keys --with-fingerprint blazeos_custom_apps/etc/pki/rpm-gpg/RPM-GPG-KEY-blaze
```

Beklenen cikti / Expected output:
```text
pub   ed25519 2026-10-26 [SC] [expires: 2029-10-25]
      B4F0 0B95 EEFF 80C8 3731  3708 51A9 C9F8 30E0 24EE
uid                      Blaze Release (BlazeOS package and ISO signing key) <release@blazeos.com.tr>
```

### 1.2 ISO SHA-256 ve Gomulu Medya Butunlugu
```bash
# Internet Archive uzerinden indirilen 5.12.9-RC taban ISO icin:
echo "dca0fee821bf39d4f18310fd96dd76c6d5441d2ec78fc6193606755710d9ae66  Blaze-SolarEvolution-5.12.9-RC(27-12-2026)-x86_64.iso" | sha256sum -c -
checkisomd5 --verbose "Blaze-SolarEvolution-5.12.9-RC(27-12-2026)-x86_64.iso"
```

### 1.3 Temiz Fedora 45 Konteynerinde Canli Imzali Depo Testi (`gpgcheck=1` & `repo_gpgcheck=1`)
Depo icindeki betik veya asagidaki tek satirlik Podman komutu; temiz bir `fedora:45` imaji icinde `repomd.xml.asc` ustveri imzasini, her RPM paketinin `%{OPENPGP:pgpsig}` EdDSA basligini (`rpm -K`) ve bagimlilik cozumlemesini ucuncu taraf olarak sinayarak dogrular:

```bash
# Depo klonlandiktan sonra tek komutla canli GitHub Pages imzali deposunu dogrulama
# (packaging/out/repo yoksa otomatik olarak --remote kipinde canli depoyu denetler):
./packaging/verify-repo.sh --remote

# Veya depo bile klonlamadan sifirdan temiz Fedora 45 konteynerinde 19 RPM imzasini dogrulama:
podman run --rm -i registry.fedoraproject.org/fedora:45 bash -euxc '
  curl -fsSL https://darkmorpheus-pc.github.io/Blaze-SolarEvolution/repo/RPM-GPG-KEY-blaze -o /etc/pki/rpm-gpg/RPM-GPG-KEY-blaze
  gpg --with-colons --show-keys /etc/pki/rpm-gpg/RPM-GPG-KEY-blaze | grep -q "fpr:::::::::B4F00B95EEFF80C83731370851A9C9F830E024EE:"
  rpm --import /etc/pki/rpm-gpg/RPM-GPG-KEY-blaze
  mkdir -p /usr/share/dnf5/repos.d /tmp/blaze-rpms
  cat >/usr/share/dnf5/repos.d/blaze.repo <<EOF
[blaze]
name=Blaze SolarEvolution - Packages
baseurl=https://darkmorpheus-pc.github.io/Blaze-SolarEvolution/repo/
enabled=1
gpgcheck=1
repo_gpgcheck=1
gpgkey=file:///etc/pki/rpm-gpg/RPM-GPG-KEY-blaze
EOF
  dnf5 -y --refresh download --repo=blaze --destdir=/tmp/blaze-rpms \
    blaze-release blaze-sentinel blaze-tools blaze-recovery blaze-continuum \
    blaze-house blaze-motion universe-motion-studio solarui solarui-config \
    solarui-shells solarui-caelestia blaze-oobe blaze-firehub blaze-scap-compat \
    blaze-akrep blaze-akrep-daemon blaze-akrep-ui blaze-icon-theme
  for f in /tmp/blaze-rpms/*.rpm; do
    rpm -K "$f"
    test "$(rpm -qp --qf "%{OPENPGP:pgpsig}" "$f")" != "(none)"
  done
'
```

---

## 2. Bellek Izi, Servis Yuku ve Performans Iddialarini Yerinde Olcme

Dokumantasyonda yer alan sayisal degerlerin her biri asagidaki standart Linux cekirdek ve `systemd` araclariyla kendi donaniminizda dogrudan olculebilir:

| Bilesen / Metrik | Referans Olcum (QEMU 4 vCPU / 4 GiB RAM) | Kendi Sisteminizde Dogrulama Komutu |
| :--- | :--- | :--- |
| **Akrep (`akrepd`) Bellek Izi** | `~5.86 - 6.70 MiB` VmRSS, bosta `%0` CPU | `ps -o pid,rss,pcpu,comm -C akrepd && grep -E "VmRSS|Pss" /proc/$(pidof akrepd)/status /proc/$(pidof akrepd)/smaps_rollup 2>/dev/null` |
| **Anaconda WebUI Kurucu (`5.12.9+`)** | Saf-Rust `blaze-anaconda-webui` (`libwebkitgtk-6.0`) ile `~266 - 270 MiB` toplam kurucu PSS (eski Firefox 158 kiosk agacinda `~435 - 457 MiB` PSS) | Canli ISO'da `liveinst` acikken: `grep -H Pss /proc/$(pidof blaze-anaconda-webui)/smaps_rollup` |
| **Blaze Motion Masaustu Yuku (`0.1.0-7`)** | Varsayilan `buffer_mode = "in-game"` iken masaustunde `blaze-capture` calismaz (`blaze-motiond` `~3 MiB` RSS); `stop_on_window_close = true` ile pencere kapatildiginda her iki surec de tamamen cikar; daemon kapaliyken `blazectl status` exit `0` + JSON doner | `blazectl status && ps -o pid,rss,pcpu,comm -C blaze-motiond,blaze-capture` |
| **BlazeHouse Sekme / Telemetri Okumasi** | Donanim telemetrisi `sysinfo` uzerinden saniye/alt-saniye araliklarla onbellege alinir; sekmeler arasi geciste senkron alt-surec bloklamasi yapilmaz | `ps -o pid,rss,pcpu,comm -C blaze-house` |
| **Soguk Acilis Suresi (`systemd-analyze`)** | QEMU/KVM UEFI OVMF sanal NVMe uzerinde `5.33 s - 7.84 s` (fiziksel donanimda BIOS/UEFI POST, disk ve Wi-Fi surucusune gore degisir) | `systemd-analyze && systemd-analyze blame --no-pager && systemctl --failed` |

---

## 3. Guvenlik Mimarisi, Kum Havuzu ve Yetki Sinirlari Dogrulamasi

### 3.1 SELinux, Blaze Sentinel ve Systemd Kum Havuzu (`SVC-002`)
- **Canli ISO (Live Session) vs. Kurulu Sistem Farki:** Canli USB oturumunda canli medya uyumlulugu icin calisma zamani SELinux kipi `Permissive` olarak acilir (`/etc/selinux/config` icinde `SELINUX=enforcing` tanimlidir; dolayisiyla `blaze-sentinel status` canli oturumda durustce `6/7 PASS` raporlar). Disk kurulumu tamamlanan sistemde SELinux `Enforcing` kipinde acilir ve `7/7 PASS` verir.

```bash
getenforce
blaze-sentinel status --json
systemd-analyze security akrepd.service akrep-privd.service blaze-sentinel.service
```

Beklenen kum havuzu maruziyet hedefi (`5.10.4+` / `5.16.0`):
- `akrepd.service`: `0.6 SAFE`
- `akrep-privd.service`: `4.8 OK` (yalnizca Polkit islemi sirasinda calisir, 60 sn bosta kalinca kendiliginden kapanir)
- `blaze-sentinel.service`: `ProtectSystem=strict`, `StateDirectory=blaze`

### 3.2 Koksuz (`ROOT_EXECUTION_BLOCKED`) Sinir Testi (Portadora AUR & Portadora macOS BSM)
Hem `portadora` (AUR Koprusu) hem `bsm` (Portadora macOS) kok haklariyla calistirilmayi cekirdek girisinde reddeder (`euid == 0` -> `ROOT_EXECUTION_BLOCKED`):

```bash
# 1. Normal kullanici olarak saglik denetimi (BASARILI olmalidir):
portadora doctor --json
bsm doctor --json

# 2. Root / sudo ile cagri (DETERMINISTIK OLARAK REDDEDILMELIDIR):
sudo portadora doctor ; echo "exit=$?"
sudo bsm doctor ; echo "exit=$?"
```

### 3.3 OpenSCAP ve Lynis Taban Cizgisi Metodolojisi (Sertifika Degildir)
Web sitesinde ve raporlarda paylasilan **OpenSCAP CIS Workstation Level 1 `%58.16 (171/294)`** ve **Lynis `72` (`0` uyari)** skorlari, **resmi bir CIS veya devlet/kurum sertifikasi degildir**. `25 Kasim 2026` tarihli `5.05.1 RC` kurulu sistem uzerinde sifir sonradan-yama ile kosulmus otomatik kural taramasidir (ayni tarihte stok Fedora 45 referansi: `%55.12 [167/303]`).

Kendi kurulu sisteminizde ayni metodolojiyle (`Geçen / (Geçen + Kalan) * 100`, kapsam disi `notapplicable` kurallar basarili sayilmadan) tekrarlamak icin:

```bash
sudo dnf5 install -y openscap-scanner scap-security-guide blaze-scap-compat lynis
sudo blazeos-scap-adapt --check
sudo oscap xccdf eval \
  --cpe /usr/share/blazeos/scap/blazeos-solarevolution-fedora45-cpe.xml \
  --profile xccdf_org.ssgproject.content_profile_cis_workstation_l1 \
  --results /tmp/oscap-results.xml \
  /usr/share/xml/scap/ssg/content/ssg-fedora-ds.xml
sudo lynis audit system --quick
```

---

## 4. Otomatik Regresyon ve Cift Bellenimli (BIOS + UEFI) QEMU E2E Test Paketi

Kaynak agacindaki statik guvenlik/sahiplik testlerini ve canli QEMU E2E dogrulama kosucusunu dogrudan calistirabilirsiniz:

```bash
# 1. Statik guvenlik, regresyon ve paket sahiplik matrisi denetimi (< 10 saniye):
python3 -m unittest tests.test_audit_regressions tests.test_security_audit_regressions
python3 packaging/check_ownership.py
python3 -m tests.e2e.run_e2e --tier unit

# 2. Uretilen bir ISO imajini hem Legacy BIOS hem UEFI OVMF altinda canli QEMU ile dogrulama:
LC_ALL=tr_TR.UTF-8 python3 -m tests.e2e.run_e2e --all --firmware both
```

---

## 5. Bilinen Sinirlar ve Muhendislik Kapsami / Known Limitations & Honest Scope

Bagimsiz degerlendirmelerde yanlis anlasilmayi onlemek adina mevcut sistemin sinirlari asagida acikca kayit altina alinmistir:

1. **Bagimsiz Gelistirici Ekibi ve Birinci Taraf Olcumler (Independent Studio Scope):**
   BlazeOS buyuk bir kurumsal sirket degil, Morpheus Studio (`Bulut Ars. E.`) liderliginde gelistirilen bagimsiz bir acik kaynak projesidir. Yayimlanan QEMU ve donanim testleri tarihli birinci taraf muhendislik kayitlaridir; farkli fiziksel donanim kombinasyonlarinda sonuclar degisebilir.
2. **Guncelleme Mimarisi (DNF5 Cevrimdisi Islem — Imaj Tabanli A/B Atomik OTA Degildir):**
   **Blaze SolarEvolution** (Fedora 45 tabani) `ostree` / `bootc` benzeri cift bolumlu (A/B) salt-okunur imaj OTA mekanizmasi **kullanmaz**. Guncellemeler EdDSA imzali `dnf5 offline` RPM islemi, `/boot` alan butcesi kontrolu ve Btrfs anlik goruntu / GRUB `'r'` geri alma katmaniyla uygulanir. Salt-okunur `/usr` ve `.blz` atomik nesil mimarisi ayri bir depo olan **Blaze Universe** (`DarkMorpheus-pc/Blaze-Universe-`) hattina aittir.
3. **Guvenlik Taramalari Sertifika Degildir (Automated Baselines, Not Certifications):**
   OpenSCAP CIS L1 ve Lynis ciktilari otomatik denetim araci sonuclaridir; CIS, FIPS 140-3, Common Criteria veya ISO 27001 akreditasyonu anlamina gelmez.
4. **Blaze Motion Donanim Kodlayici ve Ekran Paylasimi Sinirlari (`0.1.0-7`):**
   Sifir-kopya (`DMA-BUF -> VA-API`) donanim kodlamasi su anda Linux `VA-API` (`hevc_vaapi` / `h264_vaapi`) destekleyen **Intel ve AMD** GPU'lari hedefler. VA-API katmani bulunmayan tescilli **NVIDIA** suruculerinde donanim NVENC/Vulkan Video kodlayicisi ve ayrik GPU -> dahili GPU capraz yakalama henuz uygulanmamistir. Ayrica stok GNOME disi Fedora 45 kurulumlarinda Discord/WebRTC Wayland ekran paylasimi icin `xdg-desktop-portal-gnome` paketi gereklidir (`solarui-config 5.12.10` ile zorunlu bagimlilik olarak eklenmistir).
5. **Portadora macOS (BSM) Yasal ve Teknik Onkosullar:**
   BlazeOS icine **hicbir Apple macOS imaji, kapali firmware veya OpenCore ikilisi gomulmez**. Portadora macOS (BSM), kullanicinin kendi donaniminda `/dev/kvm` + Vulkan (`reims-vgpu`) destegi gerektirir, kurtarma medyasini kullanici talebiyle Apple sunucularindan indirir ve macOS konuk kullanimi Apple Yazilim Lisans Sozlesmesi (Apple markali donanim kosulu) kapsamindadir.
6. **Ucuncu Taraf Yardimci Ikililerin Kaynaktan Yeniden Derleme Durumu ([SOURCES.md](SOURCES.md)):**
   `17` cekirdek BlazeOS RPM kaynak `.spec` paketi (`19` imzali RPM, `solarui-caelestia` dahil) Fedora 45 uzerinde derlenip EdDSA ile imzalanmaktadir. Ancak `blazeos_custom_apps/` altinda tasinan bazi yardimci ikililerin (`cliphist`, `protonup-qt` vb.) temiz Fedora chroot icinde kaynaktan RPM olarak yeniden derleme durumu [SOURCES.md](SOURCES.md) dosyasinda seffaf bicimde izlenmektedir (`noctalia v5.3.0`, `libcava.so.1.0.0` ve native RPM `quickshell` Fedora 45 Qt 6.12.1 ABI ile hizalanmistir).
7. **Platform Hatlarinin Ayrimi (`SolarEvolution` vs. `Blaze Universe` vs. `BlazeAOSP`):**
   - **Blaze SolarEvolution (`5.16.0`):** Gunluk kullanim icin kararli Fedora Workstation 45 tabanli masaustu dagitimidir.
   - **Blaze Universe:** Linux `7.2.9`, saf-Rust `.blz` (`PubGrub` + `BAB-2026.1`) ve Slint kurulumculu bagimsiz egemen isletim sistemi hattidir (`Blaze-Universe-`).
   - **ProjectBlaze 5.0 / BlazeAOSP 17.0:** Android 17 (`Lineage-24.0`) tabanli mobil isletim sistemi hattidir (`ProjectBlaze-Staging`).
   Her hattin olcumleri kendi kaynak deposu ve kendi surum etiketi altinda degerlendirilmelidir.
