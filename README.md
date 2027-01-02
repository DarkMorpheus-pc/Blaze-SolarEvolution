# Blaze SolarEvolution 5.16.0

[**Upgrade to BlazeOS (Base Live ISO — Archive.org 5.12.9-RC)**](https://archive.org/details/blaze-solar-evolution-5-test) · [**5-Minute Verification Kit (VERIFY.md)**](VERIFY.md) · [**7-OS Arena Benchmark Guide (.txt)**](benchmarks/os-arena/blazeos-os-arena-benchmark-rehberi.txt) · [**Adversarial QA Report**](QA_BENCHMARK_REPORT.md) · [**Sources & Licenses**](SOURCES.md)

<h3 align="center">Fedora 45-Based Modular Wayland Desktop Distribution (SolarUI, Hybrid Niri & EdDSA-Signed DNF5 Updates)</h3>

<table>
  <tr>
<td align="center"><img width="1920" height="1080" alt="image" src="https://github.com/user-attachments/assets/5920c95e-7eb7-45f7-a143-0fc017d98758" /> </td>
<td align="center"><img width="1920" height="1080" alt="image" src="https://github.com/user-attachments/assets/f18d164a-26cb-4410-919f-4ca209b4164b" /> </td>
    </tr>
</table>
<table>
  <tr>
<td align="center"><img width="1920" height="1080" alt="image" src="https://github.com/user-attachments/assets/d94ad7a8-f480-493c-ba72-4377dc528baf" /> </td>
<td align="center"><img width="1920" height="1080" alt="image" src="https://github.com/user-attachments/assets/9fde493a-9284-4e0b-819f-8fd292daaaa8" /> </td>
  </tr>
</table>


<p align="center">
  <b>"From evolution to expansion — welcome to the galaxy."</b>
</p>

---

## Bagimsiz Dogrulama ve Bilinen Sinirlar / Independent Verification & Known Limitations

BlazeOS **Morpheus Studio** (`Bulut Ars. E. / DarkMorpheus`) tarafindan gelistirilen bagimsiz bir acik kaynak masaustu dagitimidir. Incelemeciler ve arastirmacilar tum kriptografik imzalari, bellek olcumlerini ve kum havuzu sinirlarini **[VERIFY.md](VERIFY.md)** icindeki komutlarla 5 dakika icinde dogrulayabilir:

- **Yayimlanmis Artefakt Ayrimi:** Internet Archive aynasi su anda `5.12.9-RC (27-12-2026)` taban Canli ISO kalibini (`SHA-256: dca0fee821bf39d4f18310fd96dd76c6d5441d2ec78fc6193606755710d9ae66`) sunar; GitHub Pages uzerindeki EdDSA (`Ed25519`) imzali DNF5 deposu (`https://darkmorpheus-pc.github.io/Blaze-SolarEvolution/repo`) ise kurulu sistemleri yerinde **`5.16.0`** (`17` kaynak `.spec` / `19` imzali RPM, `@factory` Btrfs snapshot, `solar-crash-watch`, `0` dis ag dinleyicisi, `blaze-motion 0.1.0-7`, `blaze-firehub 5.05.1-7`, `blaze-sentinel 0.3.1-7`) surumune yukseltir.
- **Hizli Imza ve Depo Kontrolu (Kurulumsuz):**
  ```bash
  gpg --show-keys --with-fingerprint blazeos_custom_apps/etc/pki/rpm-gpg/RPM-GPG-KEY-blaze
  ./packaging/verify-repo.sh
  python3 -m unittest tests.test_audit_regressions tests.test_security_audit_regressions
  ```
- **Durust Mimari Kapsam ve Bilinen Sinirlar:**
  1. **Guncelleme Modeli:** SolarEvolution imaj-tabanli A/B atomik OTA (`ostree`/`bootc`) degil, cift GPG kontrolu (`gpgcheck=1`, `repo_gpgcheck=1`), `/boot` alan butcesi ve Btrfs anlik goruntu / GRUB `'r'` geri alma destekli **DNF5 cevrimdisi paket guncellemesi** kullanir.
  2. **Guvenlik Taramalari:** Raporlanan OpenSCAP CIS Workstation L1 (`%62.24 [183/294]`) ve Lynis (`74`, `0` uyari) sonuclari izole QEMU VM'lerde (`4 GiB / 2 vCPU / 32 GiB` ve `8 GiB / 4 vCPU / 64 GiB`) kosulmus tekrarlanabilir otomatik tarama ciktisidir; resmi bir CIS/FIPS sertifikasi degildir.
  3. **Donanim Kodlayici ve BSM Kapsami:** Blaze Motion sifir-kopya kaydi su anda Linux `VA-API` (`Intel` / `AMD`) donanim kodlayicilarini destekler (tescilli NVIDIA NVENC arka ucu henuz uygulanmamistir). Portadora macOS (BSM) icine hicbir Apple/OpenCore ikilisi gomulmez; `/dev/kvm`, `reims-vgpu` ve kullanici tarafindan indirilen kurtarma medyasi gerektirir.
  4. **Ucuncu Taraf Ikili Izleme:** Cekirdek `17` kaynak `.spec` / `19` imzali BlazeOS RPM paketi kaynaktan derlenip imzalanirken, [SOURCES.md](SOURCES.md) icinde `"Dogrulanacak"` olarak isaretlenen bazi ucuncu taraf yardimci ikililerin temiz Fedora chroot yeniden derleme sureci devam etmektedir (`noctalia` `v5.3.0`, `libcava.so.1.0.0` ve `quickshell` Fedora 45 ABI'de yerel olarak derlenmistir).

---

## Surum Notlari (Release Notes) — Blaze SolarEvolution 5.16.0

Bu OS Arena mimari yukseltme, guvenlik sertlestirmesi ve sistem sagligi surumu (`5.16.0`, `+0.01`, Fedora 45 tabanli), 4 turlu karsilastirmali izole sanal makine testlerinden elde edilen performans, kurtarma, paket butunlugu ve sifir dis ag yuzeyi iyilestirmelerini birlestirir:

- **GC-Korumali Gun-0 `factory` (`@factory`) Anlik Goruntusu & Akilli DNF5 Kalkani (`blaze-tools-5.16.0-1`):** `blaze-snapshot` icine otomatik budamadan muaf salt-okunur `/.blaze-snapshots/factory` (`factory-init`, `factory-status`, `factory-reset --confirm`) ve DNF5 islem oncesi `/` + `/boot` bos alan kontrolu eklendi; `libdnf5-plugin-actions` zorunlu bagimlilik yapilarak terminalden calistirilan `dnf5 upgrade` islemlerinde bile otomatik Btrfs geri donus noktasi garanti altina alindi; `blazeos-update` icine `prepare-security` ve `policy-status` eklendi.
- **Proaktif Cokme & OOM Gozcusu (`solarui-5.16.0-1`, `solarui-config-5.16.0-1`):** `solar-shell crash-watch` (`solar-crash-watch.service`) ile `systemd-coredump` uygulama cokmeleri ve cekirdek / `systemd-oomd` bellek tasmalari 60 sn firtina tekillestirmesiyle gercek zamanli izlenir, `$XDG_STATE_HOME/solarui/crash-watch/events.jsonl` (`0700`/`0600`) altina kaydedilir ve SolarUI Ayarlari v2 -> Sistem Sagligi sayfasindan canli yonetilir.
- **Sifir Disa Acik Soket, Cekirdek Sertlestirmesi & `blaze-tpm-shield` (`solarui-config-5.16.0-1`, `blaze-tools-5.16.0-1`, `blaze-release-5.16.0-1`):** `systemd-resolved` icinde `LLMNR=no` ve `MulticastDNS=no` zorlanarak `5355` portlari kapatildi ve kullanilmayan `avahi`/`gssproxy`/`nfs-client` acilis birimleri varsayilan kapali duruma hizalandi; `99-blaze-optimization.conf` icine oyun/Proton ve rootless Podman uyumlulugunu bozmadan `kernel.kptr_restrict = 2`, `net.core.bpf_jit_harden = 2`, `dev.tty.ldisc_autoload = 0`, `vm.unprivileged_userfaultfd = 0`, `kernel.sysrq = 176` ve `kernel.sched_autogroup_enabled = 1` eklendi; kullanilmayan eski yardimcilarin SUID bitleri daraltildi ve istege bagli `LUKS2 + TPM2 (PCR 7 + PIN)` muhurleme araci `/usr/bin/blaze-tpm-shield` eklendi.
- **Acilis Zinciri, Btrfs `noatime`, Kurulum Hizi ve VM/UX Duzeltmeleri (`blaze-recovery-5.16.0-1`, `solarui-5.16.0-1`):** `blaze-optimization.service` `Before=display-manager.service` blokajindan cikarildi, aktif ZRAM cift baslatmasi kaldirildi ve `zswap` cifte sikistirmasi kapatildi; `blaze-config-migrate` icine geri alinabilir Btrfs `noatime` (`0006`) ve sysctl (`0007`) goc adimlari eklendi; kurulu sistemde `Sistemi kur` dugmesi gizlendi; Yilbasi katmanina sanal/yazilimsal GPU (`llvmpipe`/QEMU) algilamasi eklendi; BERE kasasi cok cekirdekli `zstd -3` ve Anaconda `rsync --info=progress2` ile hizlandirildi ve ISO/kurulu sistem `dnf5 check --dependencies` `rc=0` butunlugu saglandi.

## Onceki Surum — Blaze SolarEvolution 5.15.4

Bu gizlilik deneyimi ve kullanilabilirlik guncellemesi (`5.15.4`, `+0.00.1`, Fedora 45 tabanli), **Blaze AI Gizlilik ve KVKK Aydinlatmasi** penceresini sifirdan **Blaze Kinetic** tasarim diliyle yeniler ve **Circle to Search** ozelligini ilk kurulumda yanlislikla acilmayacak sekilde istege bagli duruma alir:

- **Blaze Kinetic KVKK & Gizlilik Deneyimi (`solarui-5.15.4-1`):** Eski lacivert pencere yerine sifir-mavi monokrom Blaze Kinetic tasarimi (Dark Carbon, Pure OLED, Matte Porcelain Light, Frosted Glass uyumu), 5x7 dot-matrix amblem, 3 sutunlu canli telemetri / yerel kasa (`0600`) / Circle to Search durum seridi, etkilesimli 2 sutunlu kapsam secici (`Yalnizca Yerel 127.0.0.1` vs `Bulut + Yerel AI`), satir ici `Yerel sohbet bellegi` ve `AI web arastirmasi` anahtarlari, KVKK md. 9/11 acik riza yukseltme kapisi, tek tikla onay geri cekme / yerel veri temizleme ve SolarUI Ayarlari Omnibar KVKK yonetim karti eklendi.
- **Circle to Search Stok Kapali & Canli Egitim Videosu (`solarui-5.15.4-1`, `solarui-config-5.15.4-1`):** `MagicPointerConfig::enabled` stok olarak `false` yapildi; kapaliyken arka planda `magic-pointer-daemon` veya `niri msg` izleyici baslatilmaz (`PR_SET_PDEATHSIG` + zombi toplayici sertlestirmesi). SolarUI Ayarlari -> Circle to Search ekraninda etkinlestirme anahtarinin hemen yanina canli QEMU oturumundan kaydedilmis yerel GTK4 `MediaFile` fare sallama egitim videosu (`/usr/share/solarui/tutorials/circle-to-search-shake.{webm,jpg}`) eklendi.

## Onceki Surum — Blaze SolarEvolution 5.15.3

Bu guvenlik denetimi, OOBE/kurulum deneyimi ve performans surumu (`5.15.3`, Fedora 45 tabanli), `5.15.2.1` SolarUI guncellemelerinin tamamini icerir ve statik test raporundaki tum `B-01..B-10` bulgularini, yeni OOBE/Anaconda kurulum deneyimini ve kurulum sonlandirma hizlandirmalarini sunar:

- **Statik Test Raporu Duzeltmeleri (`B-01..B-10`):** `blaze-bsm` WebDAV sunucusunda kesik `PUT` (`400`/`411`/`501`) ve ayni-dosya/hardlink `COPY` (`403` + atomik gecici dosya) korumalari eklendi; `bsmd` WebDAV dinleyicisi `set_config` / `webdav_reload` ile canli olarak baslatilip durdurulur; WebUI-daemon `readonly`/`disabled` semasi ve `reims-ctl/vms/<vm>` snapshot geri yukleme yolu esitlendi; OOBE klavye secimi `/etc/sddm/niri.kdl` ve `/etc/sddm/weston.ini` dosyalarina yansitildi; FireBond Android `RelayClient` `?limit=3` sayfalamali ve kesilmeye karsi `IOException` korumali okuma kullanir; Anaconda secimleri root-sahipli `0700` `/run/anaconda/choices` altina tasindi (`O_NOFOLLOW` + `fstat`); `blazeos-remove-solarui` RPM/kurtarma dosyalarina dokunmadan `rpm -V` uyumlu oturum maskelemesine gecirildi; `blazeos-control` AccountsService `RealName`/`Icon`/`Language` alanlarini sinirli `--apply-session` ile korur; `solar-common` yedek yapilandirma yolu `/run/user/<uid>/solarui-config` olarak degistirildi ve CI `target_releasever` `choice` izin listesine alindi.
- **OOBE & Anaconda WebUI Kurulum Deneyimi (`blaze-oobe-5.15.3-1`, `solarui-5.15.3-1`):** OOBE'ye 5 hazir klavye kisayolu profili (**BlazeOS**, tek `Super` tusu ile arama acan **Windows**, **Hyprland**, **macOS**, **GNOME/KDE**) ve canli kisayol rehberi eklendi; OOBE kabuk secimi ile Anaconda masaustu secimine gercek ekran goruntulu on izleme paneli, tum kurulum seceneklerinin yanina `(i)` bilgi baloncuklari ve daha sicak bir karsilama dili eklendi.
- **Anaconda Sonlandirma Hizlandirmasi & Canli Ilerleme (`blaze-recovery-5.15.3-1`, `blaze-tools-5.15.3-1`):** 4 GiB VM'lerde bellek darbogazina yol acan sabit `440M` cgroup kisiti kademeli `1600M` politikasina alindi (`<= 2.5 GiB` icin `440M` korunur); kullanilmayan 260 MiB `0-rescue` dracut imaji kapatildi (`dracut_rescue_image="no"`); `BLAZE_REC` kurtarma kasasi kopyalamasi `posix_fallocate` + 4 MiB tek-gecis akisli SHA-256 + `POSIX_FADV_DONTNEED` ve gercek zamanli yuzde bildirimiyle (`BERE_PROGRESS`) Anaconda WebUI "Sonlandirma" ekranina canli olarak baglandi.

## Onceki Surum — Blaze SolarEvolution 5.15.0

Bu ozellik ve guncelleme guvenilirligi surumu (`5.15.0`, `+0.01`, Fedora 45 tabanli), bastan tasarlanan **SolarUI Ayarlari v2 (3 Moduler Tasarim Dili Paketi)** motorunu, **`blaze_prime` 60fps 3B SuperWallpaper** paketini ve **guncelleme sonrasi Btrfs geri donus / cokme korumasi** sertlestirmelerini tek atomik DNF5 yukseltmesinde sunar:

- **SolarUI Ayarlari v2 & 3 Moduler Tasarim Dili Paketi (`solarui-5.15.0-1`):** `Ctrl+K` canli arama, `SystemUI'yi yenile` akisi, `Legacy` sifir-animasyon/opak kapisi ve birbirinden tam yalitilmis 3 yerel GTK4+Cairo tasarim dili: **Blaze Kinetic** (stok; saf monokrom omurga, `5x7` nokta-matris basliklar ve Blaze Kor vurgusu), **Solar Glass** (Part 2; optik cam kenarlari, G2 squircle ikonlar ve yatay kapsul anahtarlar) ve **Living Expressive** (Part 3; cevrimdisi Google HCT dinamik renk motoru, 3 bolmeli Pixel HCT pasta renk daireleri, resmi `m3.material.io` Spatial/Effects hareket fizigi, onay/carpi ikonlu `54x32px` anahtarlar, `16px` durak noktali daralan dikey kaydiricilar, Connected Button Groups ve 35-sekil organik vitrin).
- **Guncelleme Sonrasi Cokme & Btrfs Geri Donus Sertlestirmesi (`blaze-recovery-5.15.0-1`, `blaze-tools-5.15.0-1`, `solarui-config-5.15.0-1`):** `blaze-bootctl` / `blaze-boot-state` icinde `/run/blaze/boot-state.lock` ve `/run/blaze/pending-reboot-after-swap` kilidiyle canli root takasi sonrasinda ayni acilistaki tum Btrfs mutasyonlari ve `blazeos-offline-update` calismasi guvenle ertelenir; mahsur kalmis (stranded) snapshot hedefleri reddedilir; `solarui-config` `%post` korumasina eklenen kural kurulu sistemlerin guncellemesinde `blazeos-postinstall` / `grub2-mkconfig` yeniden tetiklenmesini onler; `blaze-death-screen` ve `60-blaze-io-schedulers.rules` sertlestirildi.
- **Yeni 60fps 3B SuperWallpaper (`blaze_prime`) & CPE 2.3 Hizalama (`solarui-5.15.0-1`, `blaze-release-5.15.0-1`, `blaze-scap-compat-5.15.0-1`):** Asteroit halkali magma gezegeni `blaze_prime` 60fps dongusu ve gecis paketi eklendi; `blaze-release`, `blaze-scap-compat` ve tum kilitli (`lockstep`) OS paketleri `5.15.0-1.blaze` surumune hizalandi.

## Onceki Surum — Blaze SolarEvolution 5.14.4

Bu kararlılık, dogrulama sıkılastırması ve uyumluluk ince ayar surumu (`5.14.4`, `+0.00.1`, Fedora 45 tabanli), `5.14.3` denetimi sonrasi belirlenen guvenilirlik ve dokumantasyon iyilestirmelerini icerir:

- **FireHub Yorum & Cevrimdisi Dogrulama (`blaze-firehub-5.05.1-7`):** Paylasilan `review-validation.js` yardimcisiyla `addReview` ve `deleteReview` girislerine `typeof appId === 'string'` korumasi eklendi ve dogrudan uretim modulu davranisi adversarial test paketinde dogrulandi.
- **Blaze Motion CLI Esnekligi (`blaze-motion-0.1.0-7`):** `blazectl status --json --exit-code` ve `--exit-code --json` bayrak kombinasyonlari her sirada desteklendi; belge yorumu ve durum cikis kodu birim testleri genisletildi.
- **OOBE Temizlik, Qt 6.12 Manifest Dogrulamasi & Depo Tutarliligi (`blaze-oobe-5.14.4-1`):** `blaze-setup` yedek calisma zamani gecici dizini cikista `atexit` ile temizlenir; `build_f45_final.sh` `packages/qt612/SHA256SUMS` dosyasindaki yalnizca dogrulanmis RPM listesini kurar; `verify-repo.sh`, `README.md` ve `VERIFY.md` `19` RPM ve `5.14.4` surum bilgilerine hizalandi.

## Onceki Surum — Blaze SolarEvolution 5.14.3

Bu guvenlik denetimi, kabuk esligi ve kardes depo duzeltme surumu (`5.14.3`, `+0.00.1`, Fedora 45 tabanli), 4 fazli izole VM denetimindeki tum iyilestirmeleri (birlesik skor `75.00 -> 89.35 / 100`), kardes depo duzeltmelerini ve birlesik **Qt 6.12.1 ABI** ISO hizalamasini sunar:

- **Kullanilabilirlik Korumali Guvenlik & Benchmark (`blaze-sentinel-0.3.1-7`, `blaze-scap-compat-5.14.3-1`, `blaze-oobe-5.14.3-1`):** OpenSCAP CPE 2.3 XSD dogrulamasi ve XXE korumasi (`blazeos-scap-adapt`), `blaze-setup` `mkdtemp` duzeltmesi, `blaze-sentinel.service` maruziyeti `6.6 -> 1.3 OK`, `blaze-recovery-gui.service` `9.5 -> 8.1 EXPOSED`, CIS Workstation L1 `%58.16 -> %62.24` (`183/294`), Lynis `72 -> 74` (`0` uyari).
- **BERP / BERE Kurtarma Dayanikliligi (`blaze-recovery-5.14.3-1`):** Bozuk `/etc/fstab` + `chmod 000 /etc/shadow` (`U1`) senaryosunda `20s` timeout ile `blaze-death-screen` ve `BLAZE_REC` grafiksel kurtarma akisi; bozuk `/boot/grub2/grub.cfg` (`U3`) senaryosunda `grub-efi-stub.cfg` otomatik `BLAZE_REC` gecisi ve `blaze-doctor` `PKG-001` / `PKG-003` duzeltmeleri (`0 FAIL`).
- **SolarUI Kabuk Esligi & Blaze AI Motion (`solarui-5.14.3-1`, `solarui-config-5.14.3-1`, `solarui-shells-5.14.3-1`, `solarui-caelestia-5.14.3-1`):** `end4-pC` Color Schemes `SOLARUI_THEME_LOCK=1` altinda duzeltildi (`matugen-shell.toml`, `FileDialog`); `ii-p3drovfx` mukerrer `id: root` hatasi giderildi; 6 Blaze AI Motion karakteri dinamik OS surumu, `soul.md` (`0600`) baslangic olusturma, sicaklik/dusunme bayraklari ve kimlik cipa (`drift anchor`) tutarliligiyla guncellendi.
- **Kardes Depo & Qt 6.12.1 ABI Duzeltmeleri (`blaze-firehub-5.05.1-6`, `blaze-motion-0.1.0-6`, `Noctalia`, `libcava`):** FireHub cevrimdisi Firestore `collection()` korumalari ve dogrudan Wayland (`ozone-platform=wayland`) baslatmasi; `blazectl status` durmus daemon icin yapisal JSON + `exit 0` (`--exit-code` ile `exit 3`); Noctalia `5.3.0` yerel Fedora 45 yeniden derlemesi (`libcurl.so.4` uyarisi giderildi) ve `/etc/profile.d/blaze-noctalia.sh`; `solarui-caelestia` icinde `libsndio.so.7` bagimliligi olmayan yerel Fedora 45 `libcava.so.1.0.0` ve Live ISO'da birlesik Qt 6.12.1 + `quickshell` ABI hizalamasi.

## Onceki Surum — Blaze SolarEvolution 5.14.2

Bu kabuk guncellemesi ve yerellestirme surumu (`5.14.2`, `+0.00.1`, Fedora 45 tabanli), **Caelestia Shell `v2.6.0`** yukseltmesini, yeni bagimsiz `solarui-caelestia` RPM paketlemesini ve **%100 tamamlanmis 873 girdili Turkce (`tr`) katalogunu** sunar:

- **Caelestia Shell `v2.6.0` (Fedora 45 / Qt 6.12 ABI — `solarui-caelestia-5.14.2-2.blaze`):** `caelestia-dots/shell v2.6.0` (`e357dfb`) tabanina yukseltildi; `Caelestia.Multimedia`, `Caelestia.Shaders`, `Caelestia.State` ve `Caelestia.I18n` dahil 12 C++ QML eklentisi Fedora 45 Podman container'inda yeniden derlendi.
- **Tum BlazeOS / Niri / SolarUI Yamalari Tasindi:** `services/NiriService.qml`, `daemons/GameMode.qml`, `services/Weather.qml` (otomatik `ip-api.com` gizlilik yamasi), `modules/background/Background.qml` (SuperWallpaper dongu algilama ve bos `Region` maskesi), `modules/lock/*` (`BlazeClockFace` + `SetLockedHint` + opak kilit ekrani), `modules/drawers/Regions.qml` (pozitif-birlestirme Wayland girdi maskesi), `modules/nexus/pages/solarui/*`, `utils/{Icons,Paths,SysInfo}.qml` (`Quickshell.hasThemeIcon` korumasi) ve `CalcItem.qml` (`bash` geri donusu) eksiksiz korundu.
- **Tam Turkce Yerellestirme (`873/873`, 0 fuzzy, 0 eksik — `solarui-caelestia` & `solarui-shells`):** Eski `%%%1` -> `%%1` yuzde hatasi ve yanlis `msgmerge` fuzzy tahminleri temizlendi; `translator.cpp` once gomulu `:/qt/qml/Caelestia/I18n/<lang>.mo` kaynagini okuyup ardindan `/usr/share/caelestia/translations/*.mo` yedegine dusecek ve acik `en` secimini koruyacak sekilde guncellendi. `msgfmt --check --check-format` ve `scripts/trs-check.py` sifir hata verdi; `quickshell 0.2.1` uzerinde canli dogrulandi.
- **Mevcut Kullanicilar Icin Otomatik Yukseltme (`solarui-5.14.2-2.blaze`, `solarui-config-5.14.2-2.blaze`, `solarui-shells-5.14.2-2.blaze`, `solarui-caelestia-5.14.2-2.blaze`):** `solarui-config` artik `solarui-caelestia = 5.14.2-2.blaze` gereksinimini tasir; `CaelestiaProvider::sync_updated_user_files` (`.blaze-sync-5142-r2`) mevcut kullanicilarin `~/.config/quickshell/caelestia` agacini atomik olarak `v2.6.0` surumune yukseltip eski `v2.6.0` oncesi dosyalari guvenli sekilde temizler. `5.14.2-2` duzeltmesi Niri oturumunda `ShellState.forActive()`/`componentsForActive()` null donusunu, `Shortcuts.qml`/`OsIcon.qml` null korumalarini, `GameMode.qml` `PersistentState.doNotDisturb` kullanimini ve `Colours.qml` Hyprland korumasini ekler.

## Surum Notlari (Release Notes) — Blaze SolarEvolution 5.14.1

Bu duvar kagidi motoru ve gorsel iyilestirme surumu (`5.14.1`, `+0.00.1`, Fedora 45 tabanli), **Birlesik SuperWallpaper (%0 Bosta Yuk)** mimarisini, **"Boyut degistiriliyor..."** kabuk gecisi entegrasyonunu, Intel UHD GT2 shader optimizasyonunu ve 3 yeni canli duvar kagidini sunar:

- **Birlesik SuperWallpaper Modu (Video + GPU Shader, %0 Bosta GPU — `solarui-5.14.1-1.blaze`):** Hem 3B gezegen/video paketleri hem de Qt6 GPU shader'lari artik SuperWallpaper (`Transition`) modunu destekler. `Super+L` ile kilitlenirken duvar kagidi yumusakca geri sarip net/bulaniksiz (`SOLAR_LOCK_BLUR=0`) `blaze-lock` uzerinde 0. kareyi tutar; kilit acilinca `inotify` tabanli izleyici ileri dalisi baslatir ve kubik `ease-out` yavaslamayla masaustunde `%0` bosta GPU yukunde durur.
- **"Boyut degistiriliyor..." SuperWallpaper Koreografisi (`solarui-5.14.1-1.blaze`):** SuperWallpaper aktifken kabuk degisimi sirasinda agir bulaniklik/flas yerine duvar kagidi geri sarar, yeni kabuk hazir oldugunda ayna-zaman (`mirrorMs`) noktasindan yumusakca ileri dalis oynar.
- **Intel UHD GT2 Optimizasyonu & 3 Yeni Duvar Kagidi (`solarui-5.14.1-1.blaze`):**
  - **Ipek Dalga (`silk_wave.frag.qsb`):** Omurga sinirli erken cikis, dongu disi sabit tasima ve 22 kalibre lif ile Intel UHD GT2 uzerinde ~6-8x hizlandirildi.
  - **Sivi Cam Kureler (`liquid_glass.frag.qsb`, `13.9 KiB`):** Sifir dongulu 4 analitik kirilmali cam kure shader'i; SolarUI Ayarlari'ndaki renk noktalariyla (`Okyanus Mavi`, `Gunbatimi Turuncu`, `Kraliyet Moru`, `Zumrut`, `Sistem Rengi`) Quickshell yeniden baslamadan `450ms` canli renk donusumu yapar ve SDDM 0. karesini secili renge gore esitler.
  - **Super Saturn (`super_saturn.webm` + `super_saturn_transition.webm`, `1080p @ 60 FPS`):** Blender Cycles OptiX ile islenmis yorunge dalisi (gomulu kubik `ease-out`) ve kesintisiz yorunge suruklenme dongusu.
  - **Super Dunya (`super_earth.webm` + `super_earth_transition.webm`, `1080p @ 60 FPS`):** %100 prosedurel Blender Cycles OptiX mavi gezegen dalisi (okyanus pariltisi, bulut golgeleri, Rayleigh atmosfer halosi, gece sehir isiklari) ve kesintisiz yorunge dongusu.

---

## Onceki Surum — Blaze SolarEvolution 5.14.0

Bu ozellik ve masaustu gorsel motoru surumu (`5.14.0`, `+0.01`, Fedora 45 tabanli), **Hibrit SolarWallpaper Motoru**'nu (yerel Qt6 `.frag.qsb` GPU shader arka ucu + HyperOS tarzi zincirli 60 FPS video gecisi) devreye alir ve 3 yeni amiral gemisi canli duvar kagidi ekler:

- **Yerel Qt6 GPU Shader Duvar Kagidi Motoru & Canli Acik/Koyu Tema Gecisi (`solarui-5.14.0-1.blaze`):** `/usr/share/solarui/solarwallpaper-bg/shell.qml` uzerinde `mask: Region {}` korunarak on-derlenmis Vulkan/GLSL `.frag.qsb` shader'larini (`ShaderEffect`) donanimda 60 FPS / yazilim render ortaminda otomatik kisili veya guvenli poster yedegiyle calistiran motor eklendi. `appearance_sync.rs` sistem temasi degistiginde calisan shader duvar kagidina canli sinyal gonderir ve `450ms` yumusak `uDarkMode` donusumu uygular; pencere arkayi kapattiginda veya oyun/tam ekran sirasinda sifir GPU tuketimiyle duraklar.
- **HyperOS Tarzi Zincirli 60 FPS SDDM -> Masaustu Acilim Gecisi (`solarui-5.14.0-1.blaze`):** `transition_video` tasiyan duvar kagitlari Surekli Dongu modunda bile oturum acilisinda SDDM Kare 0'dan (kapali form) 60 FPS acilarak sifir kesintiyle canli donguye devreder; kilit/cikista geri kapanir. RAII `LoopDaemonCleanupGuard`, `flock` gecis/daemon kilitleri ve symlink/yol kacisi dogrulamasiyla sertlestirildi.
- **3 Yeni Amiral Gemisi Canli Duvar Kagidi & FlowBox Galeri (`solarui-5.14.0-1.blaze`):**
  - **Prizma Squircle (`prism_squircle.frag.qsb`, `12.1 KiB`):** 4K/60 FPS sifir bantlasmali kromatik dagilimli optik cam prizma; Acik temada studyo mat gri, Koyu temada obsidyen cama canli donusur.
  - **Ipek Dalga (`silk_wave.frag.qsb`, `8.3 KiB`):** 4K/60 FPS 44 lifli 3B ipek serit dalgasi; Koyu temada saf OLED siyah uzerinde gumus ipek, Acik temada porselen beyaz uzerinde koyu grafit dalgaya canli donusur.
  - **Kinetik Yaprak (`kinetic_bloom.webm` + `kinetic_bloom_transition.webm`, `1080p @ 60 FPS`):** Blender Cycles OptiX ile islenmis turkuaz heykelsi yaprak acilimi (`2.5s`) ve kesintisiz nefes alma dongusu (`6.0s`).
  - **SolarUI Ayarlari FlowBox Galerisi:** Yetenek rozetleri (`GPU Shader`, `3D Video`, `60 FPS`), `.frag.qsb` dosya secici ve posteri olmayan harici shader'lar icin guvenli statik duvar kagidi yedegi eklendi; `/usr/share/backgrounds/blazeos/solarwallpapers` sahipligi 100 MiB depo siniri icinde kalmak uzere `solarui` paketine tasindi.

---

## Onceki Surum — Blaze SolarEvolution 5.13.0

Bu ozellik ve masaustu deneyimi surumu (`5.13.0`, `+0.01`, Fedora 45 tabanli), coklu monitor destegini uctan uca yeniler, **Blaze Power Manager** donanim/termal guc yoneticisini ekler, manuel kabuk gecislerine sinematik boyut gecisi kazandirir ve Dosyalar uzerinden anlik duvar kagidi senkronizasyonunu duzeltir:

- **Blaze Power Manager (`solarui-5.13.0-1.blaze`, `solarui-config-5.13.0-1.blaze`):** Bagimsiz uygulama (`solar-shell power`, `blaze-power-manager.desktop`) ve SolarUI Ayarlar `Guc ve Pil` sekmesi olarak sunulan yerel GTK4/Cairo guc ve termal kontrol merkezi. Canli pil yuzdesi, pil sagligi, sarj/desarj hizi (`W` / `%/sa`), kalan sure, fan devri (`RPM`) ve CPU sicakligi; 4 kartli **Termal Yonetim** (`Optimize`, `Serin / Cool`, `Sessiz`, `Ultra Performans` + OS guc profili esitleme); 5 modlu **Pil Sarj Ayarlari** (`Uyarlanabilir`, `Oncelikli AC`, `Standart`, `ExpressCharge`, `Ozel` %50-95 / %55-100 histerezisli esikler); geri alinabilir **Pil Uzatici (Battery Extender)**; ve destekleyen donanimlarda Dell WMI sysman firmware kontrolleri icerir. Tum ayricalikli sysfs yazimlari yalnizca izin listeli, `O_NOFOLLOW` ve `python3 -I` korumali Polkit yardimcisi (`/usr/libexec/blazeos-power-ctl`) uzerinden yapilir.
- **Dinamik Tek/Coklu Monitor Ekran Ayarlari ve 15 sn / `Esc` Siyah Ekran Korumasi (`solarui-5.13.0-1.blaze`):** Tek monitorde sade duzen; 2+ monitorde etkilesimli yerlesim haritasi ve her ekran icin bagimsiz Cozunurluk, Hz, Olcek, Dondurme (`0/90/180/270`), VRR (`Kapali`/`Acik`/`Istege bagli - Oyunlar`), Birincil Ekran ve Ac/Kapa kontrolleri. Degisiklikler once yalnizca gecici olarak Niri'ye uygulanir ve klavye odagi **Geri Al (`Esc`)** dugmesinde olan 15 saniyelik onay cubugu acilir; yalnizca **Koru** secildiginde `niri.kdl` uzerine kalici yazilir.
- **Gercek Coklu Monitor Circle to Search (`Blaze Magic Pointer`):** Her aktif monitor icin paralel `grim -o <ekran>` yakalamasi ve bagimsiz tam ekran katmani (`fullscreen_on_monitor`) ile coklu ekranlarda goruntu sunmesi giderildi; ekranlar arasi ortak secim (4 bolgeye kadar) ve tek `Esc` ile kapanis eklendi.
- **3 Vuruslu "Boyut degistiriliyor..." Kabuk Gecis Katmani (`/usr/share/solarui/shell-transition/shell.qml`):** Manuel kabuk degisimlerinde gri ekran gorunmesini engellemek icin `WlrLayer.Overlay` uzerinde 3 ritimli uzaklasma, GPU blurlu duvar kagidi (`MultiEffect` + otomatik yazilim render yedegi) ve yeni kabuk hazir olunca 3 vuruslu yaklasma animasyonu eklendi.
- **Dosyalar (Nautilus) Anlik Duvar Kagidi Senkronizasyonu:** Dosyalar'dan `"Arka plan olarak ayarla"` secildiginde `end4-pC` ve `ii-p3drovfx` aktif kabuklarina canli Quickshell IPC ile aninda uygulanir; video duvar kagidi dongusunden temizce cikilir.

---

## Onceki Surum — Blaze SolarEvolution 5.12.10

Bu ses/ekran yakalama guvenilirligi, Wayland portal uyumlulugu ve tani dogrulugu guncellemesi (`5.12.10`, `+0.00.1`, Fedora 45 tabanli), **Blaze Motion `0.1.0-5`** ses mikseri ve ekran kontrol panelini tamamlar, GNOME disi sistemlerde Discord/WebRTC ekran paylasimi portal eksigini kapatir ve `blaze-doctor` yetki siniri raporlamasini iyilestirir:

- **Blaze Motion Tek Izli Canli Miks, Coklu Iz ve Ekran/Ses Kontrol Paneli (`blaze-motion-0.1.0-5.blaze`):** Varsayilan olarak masaustu ve mikrofon sesini tek `48 kHz` AAC izinde canli birlestiren (`amix`) mimariye gecildi; boylece kaydedilen her klip Discord, VLC ve tarayicilarda aninda mikrofonlu oynatilirken Ayarlar panelindeki `"Ayri ses izleri (coklu kanal)"` (`separate_tracks`) anahtariyla kurgu icin ayri iz (`-map`) modu acilabilir. PipeWire cikis/mikrofon aygit secici, bagimsiz `%0 - %200` kazanc ayari, sessiz mikrofonlarda kaydin dusmesini onleyen monotonik PTS sessizlik dolgusu, DRM ekran secici, VA-API cikis olcekleme ve fare imleci gorunurluk anahtari eklendi.
- **Wayland Ekran Paylasimi Portal Bagimliligi & MIME Standart Uyumu (`solarui-config-5.12.10-1.blaze`):** Stok GNOME masaustu bulunmayan kurulumlarda Discord/WebRTC Wayland ekran paylasimi icin zorunlu `xdg-desktop-portal-gnome` arka ucu paket bagimliliklarina dahil edildi; `solarui-mimeapps.list` masaustu-ozel `[Default Applications]` spesifikasyonuna hizalanarak `xdg-desktop-portal` uyarisi giderildi.
- **Yetki Farkindalikli Sistem Doktoru (`blaze-recovery-5.12.10-1.blaze`):** `blaze-doctor` normal kullanici yetkisiyle calistirildiginda yalnizca `root` okuma iznine sahip nesil ve goc defterlerini (`/var/lib/blaze/generations/registry.json` vb.) hatali `FAIL` yerine aciklayici `SKIP` durumuyla siniflandirir.
- **Onceki 5.12.4 - 5.12.9 Iyilesmeleri (Tam Dahil):** Saf-Rust WebKitGTK 6.0 Anaconda WebUI ana bilgisayari (`/usr/libexec/blaze-anaconda-webui`), `Text.CurveRendering` optik Liquid/Frosted Glass saat shaderlari, FireHub `5.05.1-5`, saf-Rust Portadora AUR Bridge ve Universe Motion Studio `0.1.0-7` tam olarak korunur.

---

## Onceki Surum — Blaze SolarEvolution 5.12.9

Bu kurulum sihirbazi guvenilirlik ve kaynak kod optimizasyonu guncellemesi (`5.12.9`, `+0.00.1`, Fedora 45 tabanli), varsayilan sistem kurucusunu tum BlazeOS ozellestirmeleri (9 masaustu ortami, Btrfs varsayilani, onyukleyici ve BERE kurtarma kasasi secenekleri) korunan **stok Fedora 45 Anaconda Cockpit WebUI** motoruna geri dondurur ve Anaconda'yi kaynak kodundan uctan uca hizlandirir:

- **Saf-Rust WebKitGTK 6.0 Anaconda WebUI Ana Bilgisayari (`/usr/libexec/blaze-anaconda-webui`, `solarui-5.12.9-1.blaze`):** Agir Firefox 158 surec agaci (~435-457 MiB PSS) yerine ISO'da hazir bulunan `libwebkitgtk-6.0.so.4` uzerinde calisan saf-Rust GTK4 kiosk ikilisi devreye alindi. `ROOT_EXECUTION_BLOCKED`, katı loopback (`127.0.0.1`/`localhost`) gezinme sinirlamasi, `extlink:`/`anaconda-gnome-control-center:` yonlendirmesi, `WEBKIT_CACHE_MODEL_DOCUMENT_VIEWER`, cercevesiz Niri `app_id="liveinst"` penceresi ve hata/uyumsuzluk durumunda otomatik sertlestirilmis Firefox 158 yedegi (`BLAZE_WEBUI_ENGINE=firefox` veya cikis kodu `2`) sunar.
- **Derin Anaconda Kaynak Kod Optimizasyonlari (`solarui-config-5.12.9-1.blaze`, `liveinst`, `pyanaconda`):** `99-blazeos.conf` icinde kullanilmayan `Subscription` ve `Addons.*` D-Bus modulleri ile baslangic gecikmesi yaratan `use_geolocation` kapatildi (~40-60 MiB RAM kazanci); `liveinst` 17 sirali `modprobe` catallamasi tek `/sbin/modprobe -a -q` cagrisina indirildi ve gereksiz `pkexec --user` turlari `runuser` ile degistirildi; `webui-desktop` 50 ms `/dev/tcp/127.0.0.1/80` hazirlik kontrolu ve `<= 5 GiB` dusuk RAM cgroup v2 `MemoryHigh` kapsami ile hizlandirildi; `InstallFromImageTask` icinde gereksiz on-`os.sync()` ve KIWI-ozgu 3 ek `rsync -rx` gecisi kaldirilarak tek gecisli `--inplace` kopyalamaya gecildi (SELinux xattr korumali); kullanilmayan 8.8 MB `.map` dosyalari temizlendi ve yamanmis `pyanaconda` dosyalari on-derlendi.
- **Secmeli GTK4 Kurucu Yarisi Duzeltildi (`solarui-5.12.9-1.blaze`):** Istege bagli `BLAZE_NATIVE_INSTALLER=1` modundaki `NoResultError` yarisi `anaconda_dbus.rs` icinde onbelleksiz `CacheProperties::No` vekili ve `Start()` oncesi `Stopped` D-Bus sinyali aboneligi ile giderildi.
- **Onceki 5.12.4 - 5.12.8 Iyilesmeleri (Tam Dahil):** `Text.CurveRendering` vektor saat stilleri + gercek optik Liquid/Frosted Glass shaderlari, FireHub `5.05.1-5` guvenilir kurulum/kaldirma, saf-Rust Portadora AUR Bridge, Blaze Motion `0.1.0-4` ve Universe Motion Studio `0.1.0-7` tam olarak korunur.

---

## Onceki Surum — Blaze SolarEvolution 5.12.8

Bu gorsel keskinlik, optik cam shader ve uygulama magazasi guvenilirlik guncellemesi (`5.12.8`, `+0.00.1`, Fedora 45 tabanli), tum SDDM ve kilit ekrani saat stillerindeki piksellenme sorununu kokten giderir, gercek canli duvar kagidi kirilmali **macOS Liquid Glass** ve **Frosted Glass** shader boru hattini devreye alir ve **FireHub `5.05.1-5`** kurulum/kaldirma guvenilirligini bastan sona duzeltir:

- **Vektor Keskinlik & Gercek Optik Liquid / Frosted Glass Saat Stilleri (`solarui-config-5.12.8-1.blaze`, `solarui-5.12.8-1.blaze`, `solarui-shells-5.12.8-1.blaze`):** `BlazeClockFace.qml` ve tum 5 kilit/SDDM tuketicisinde (Pixie SDDM, `blaze-lock`, `end4-pC`, `ii-p3drovfx`, `Caelestia`) `Text.CurveRendering` analitik GPU vektor Bezier glif cizimi devreye alindi; piksellenmeye yol acan `layer.textureSize` mipmapsiz kucultme ve sert esikli `MultiEffect` maskeleri kaldirildi. On-derlenmis 4 adet Qt6 RHI Vulkan-GLSL `.frag.qsb` shader (`liquid_glass`, `frosted_glass`, `balloon_outline`, `diecut_mask`) ile canli duvar kagidini gercek zamanli kiran 3D egimli Fresnel/prizma Liquid Glass ve genis bulanik canlilik egri/mikro-grenli Frosted Glass gorunumu saglandi; SolarUI Ayarlari Cairo onizleme kartlari da yeni optik stile yukseltildi.
- **FireHub Guvenilir Kurulum, Kaldirma ve Katalog Onarimi (`blaze-firehub-5.05.1-5.blaze`):** Kok-hakki ile rootless `portadora` cagrisina yol acan (`ROOT_EXECUTION_BLOCKED`) tum `pkexec`/`sudo portadora` cagri noktalari tamamen kaldirildi; BlazeOS/Fedora sistem RPM islemleri her zaman `dnf` ile, `.blz` paketleri ise rootless `/usr/bin/portadora` ile calistirilir. Kaldirma akisi `rpm -qf` ile gercek sahip RPM paketini cozer, hem `--user` hem `--system` Flatpak + sistem RPM + Portadora coklu kurulumlarini tek duzenli planda temizler, kritik cekirdek OS paketlerini korur ve islem sonunda gercek silinmeyi yeniden dogrular. Ayrica 10 bozuk Flathub/RPM/URL katalog girdisi guncellendi ve UI durum kartlari aninda senkronlanir hale getirildi.
- **Onceki 5.12.4 - 5.12.7 Iyilesmeleri (Tam Dahil):** Saf-Rust Portadora AUR Bridge (`blaze-portadora-webui`), Blaze Motion `0.1.0-4` pencere-kapaninca-tam-kapatma + klip kayit ses efekti, Universe Motion Studio `0.1.0-7`, SolarUI %65 Kompakt Kisayol Merkezi ve `/boot` korumali cevrimdisi guncelleme motoru tam olarak korunur.

---

## Onceki Surum — Blaze SolarEvolution 5.12.7

Bu mimari guclendirme ve hata duzeltme guncellemesi (`5.12.7`, `+0.00.1`, Fedora 45 tabanli), **Portadora AUR Koprusu** arayuzunu %100 saf-Rust (`libwebkitgtk-6.0.so.4` + surec-ici `blaze-portadora`) ikilisine tasir, yuksek cozunurluklu gorsel/ikon yukleme ve koyu tema acilir menu sorunlarini giderir ve **Blaze Motion `0.1.0-4`** icin pencere-kapaninca-tam-kapatma ile saf-Rust klip kayit ses efektini ekler:

- **Saf-Rust Portadora AUR Bridge & Guvenli Medya Onbellegi (`solarui-5.12.7-1.blaze`):** Eski Python yardimcisi yerine sifir yorumlayicili, bellek-guvenli saf-Rust ELF ikilisi (`/usr/libexec/blaze-portadora-webui`) devreye alindi. `blaze-portadora` motorunu dogrudan surec icinde cagirir, `libc::getrandom` tek-kullanimlik `boot_nonce`, es-UID `/proc/net/tcp`, `HttpOnly; SameSite=Strict` cerez, adim-adim yonlendirme/ozel-IP dogrulamali `/api/media` onbellek vekili (`Content-Security-Policy: default-src 'none'; sandbox`, `0700` onbellek), vektor `portadora-logo.svg` + 4x AA 512x512 ikon, koyu/acik mat ozel `AppDropdown` menuleri ve 5 asamali deterministik uyumluluk rozetleri sunar.
- **Blaze Motion Kaynak Kontrolu & Klip Ses Efekti (`blaze-motion-0.1.0-4.blaze`):** Varsayilan acik `stop_on_window_close` secenegi eklendi; uygulama penceresi kapatildiginda `blaze-capture` ve `blaze-motiond` aninda kapatilarak eski bilgisayarlarda arka plan CPU/GPU/RAM/Mikrofon/Ekran yuku sifirlanir (isteyen kullanici ayarlardan arka planda tutabilir). Klip alindiginda veya canli isaret birakildiginda saf-Rust sentezlenmis kristal onay ses efekti (`pw-play` / `paplay`) ve ayarlarda canli `Test Sesi Cal` dugmesi eklendi.
- **Onceki 5.12.4 - 5.12.6 Iyilesmeleri (Tam Dahil):** Universe Motion Studio `0.1.0-7` canli tarayici onizleme/varlik secici, SolarUI Ayarlari %65 Kompakt Kisayol Merkezi, MSAA keskinlestirilmis SDDM/kilit ekrani saat stilleri + macOS Liquid/Frosted Glass saatleri ve `/boot` alan/hardlink/otomatik-GC korumali cevrimdisi guncelleme motoru tam olarak korunur.

---

## Onceki Surum — Blaze SolarEvolution 5.12.6

Bu ince ayar ve arayuz guncellemesi (`5.12.6`, `+0.00.1`, Fedora 45 tabanli), **Portadora AUR Koprusu** icin yeni App Store tasarimli WebKitGTK 6.0 arayuzu ile seffaf 512x512 logoyu ve **Universe Motion Studio `0.1.0-7`** canli tarayici onizleme/varlik secici guncellemesini getirir:

- **Portadora AUR Bridge WebKitGTK 6.0 WebUI & Seffaf Logo (`solarui-5.12.6-1.blaze`):** `solarui/portadora-webui` (React + TypeScript + Tailwind) arayuzu `/usr/share/blaze-portadora-ui` altina derlenerek kok-haklari gerektirmeyen `WebKitGTK 6.0` ana bilgisayari (`/usr/libexec/blaze-portadora-webui`) uzerinden `/usr/bin/solar-shell portadora` ile entegre edildi. Gercek `/usr/bin/portadora` komutlarina (AUR arama, deterministik denetim, Audit-to-Install parmak izli kurulum, RPM `.spec`/derleme, izin manifesti, geri alma, kaldirma, sistem doktoru ve BSM koprusu), es-UID `/proc/net/tcp` + `boot_nonce` + `X-Portadora-Token` dogrulamasina ve yeni seffaf `blaze-portadora.png` (512x512) logosuna sahiptir (`BLAZE_PORTADORA_FORCE_GTK=1` ile GTK4 yedegi korunur).
- **Universe Motion Studio (`universe-motion-studio-0.1.0-7.blaze`):** Tam panel canli tarayici onizleme (overlay tampon senkronizasyonu, cihaz gorunum modlari, inspect-to-line, konsol cekmecesi, serbest HTML kaydetme korumasi), Monaco Editor icinde `Dosyalarda sec` varlik secici tamamlayicisi ve C/Rust derleme yolu esleme (`CFLAGS` + `RUSTFLAGS`) ile sifir gelistirici yolu korumasi eklendi.
- **Onceki 5.12.4 - 5.12.5 Iyilesmeleri (Tam Dahil):** Blaze Motion kuresel kisayol senkronizasyonu (`blaze-motion-0.1.0-3.blaze`), SolarUI Ayarlari %65 Kompakt Kisayol Merkezi, MSAA keskinlestirilmis SDDM/kilit ekrani saat stilleri + macOS Liquid/Frosted Glass saatleri ve `/boot` alan/hardlink/otomatik-GC korumali cevrimdisi guncelleme motoru tam olarak korunur.

---

## Onceki Surum — Blaze SolarEvolution 5.12.3

Bu ince ayar surumu (`5.12.3`, `+0.00.1`, Fedora 45 tabanli), **Portadora macOS (BSM)** arayuzune TR/EN dil destegi ile seffaf yeni logoyu ekler ve **Blaze Motion F8 / ozel kisayol klipleme** sorununu cozer:

- **BSM TR/EN WebUI & Seffaf Logo (`solarui-5.12.3-1.blaze`):** `solarui/bsm-webui` icerisine tam TR/EN `i18n` sozlugu ve arac cubugu `TR | EN` secicisi eklendi; siyah arka plani temizlenmis seffaf `blaze-bsm.png` (512x512) sistem ikonu ve WebUI yan cubuk logosu (`/assets/portadora-logo.png`) entegre edildi.
- **Blaze Motion Canli Niri Kisayol Yenileme (`blaze-motion-0.1.0-2.blaze`, `blaze-tools-5.12.3-1.blaze`):** `blaze-motiond` acilisinda ve kullanici arayuzunden `F8` / ozel kisayol degistirildiginde `blaze-motion.kdl` yazildiktan sonra etkin Niri soketine dogrudan `LoadConfigFile` gonderilir; `blazeos-wayland-session-ready` eski kullanici `niri.kdl` dosyalarina eksik `include optional=true "blaze-motion.kdl"` satirini otomatik ekler.

---

## Onceki Ince Ayar Surumu — Blaze SolarEvolution 5.12.2

Bu ince ayar surumu (`5.12.2`, `+0.00.1`, Fedora 45 tabanli), **Portadora macOS (BSM)** icin Apple HIG / macOS Sequoia-Tahoe tasarim diline sahip yeni WebKitGTK 6.0 yonetim arayuzunu canli `bsm` arka ucuyla birlestirir:

- **Yeni Portadora macOS (BSM) Arayuzu (`solarui-5.12.2-1.blaze`):** `solarui/bsm-webui` (React + TypeScript + Tailwind) arayuzu `/usr/share/blaze-bsm-ui` altina derlenerek kok-haklari gerektirmeyen `WebKitGTK 6.0` ana bilgisayari (`/usr/libexec/blaze-bsm-webui`) uzerinden `/usr/bin/blaze-bsm` (`solar-shell bsm`) ile entegre edildi. Koyu/acik tema kaliciligi, kenar cubugu arama ve geri/ileri gezintisi, gercek `bsm` calisma zamani/doktor/uygulama/WebDAV/Btrfs CoW snapshot islemleri ve yerel `X-BSM-Token` guvenlik dogrulamasi ile calisir (`BLAZE_BSM_FORCE_GTK=1` ile GTK4 yedegi korunur).

---

## Onceki Ozellik & Kararlilik Surumu — Blaze SolarEvolution 5.12.1

Bu ozellik ve kararlilik surumu (`5.12.1`, `+0.01` yeni alt sistem + `+0.00.1` BERE duzeltmesi, Fedora 45 tabanli), **Portadora macOS (BSM)** yerel macOS alt sistemini, **Tam macOS Modu** performans optimizasyonunu ve **BERE grafik kurtarma ortamindaki (WebKitGTK 6.0) yuzde 100 CPU donma duzeltmesini** bir arada sunar:

- **Portadora macOS / BSM (`solarui-5.12.1-1.blaze`):** `blaze-portadora` ile kardes mimaride gelistirilen kok-haklari gerektirmeyen (rootless) KVM + `reims-vgpu` (Metal -> Vulkan) + Wayland/Niri macOS alt sistemi (`/usr/bin/bsm`, `bsmd`, `bsmlaunch`, `blaze-bsm`, `bsm-compositor`). Her iki ucta `SO_PEERCRED` dogrulamali `0600` UNIX soket IPC, kosulsuz `ROOT_EXECUTION_BLOCKED` korumasi, kullanici kapsamli `compat-lib`, Btrfs `+C` anlik reflink yedekleri, 4 sekmeli GTK4 yonetim arayuzu, Portadora baslik koprusu ve `Recommends: spice-server` destegi ile gelir.
- **Tam macOS Modu & BSM Performans Optimizasyonu (`blaze-bsm-fullscreen`, `bsm optimize`, `bsm eject`):** Acik olan SolarUI masaustu kabugunu (`Noctalia`/`Caelestia`/`end4-pC`/`ii-p3drovfx`/`We10X`) ve arka plan yardimcilarini supervisor yeniden baslatma kilidiyle guvenle askiya alir, `reims-vgpu` penceresini Niri'de tam ekrana odaklar ve VM kapandiginda onceki kabugu eksiksiz geri yukler; `bsm eject` ve `bsm optimize` ile tek tikla kurulum imaji cikarma ve maksimum performans on ayari saglar; `blaze-freeze-guard` tam ekran macOS oturumunu taniyarak yanlis kurtarma mudahalelerini onler.
- **BERE Grafik Arayuzu Donma Duzeltmesi & Eszamanli Sertlestirme (`blaze-recovery-5.12.1-1.blaze`):** `_BERE_I18N_BRIDGE_JS` icindeki `MutationObserver` + kosulsuz `lockBtn.textContent` atamasinin tetikledigi sonsuz mikro-gorev acikligi (`WebKitWebProcess` yuzde 98,8 CPU kilitlenmesi) deger-degisiklik korumasi (`!==`), `disconnect`/`takeRecords`/`observe` sarmalamasi ve makro-gorev (`setTimeout(..., 0)`) birlestirmesiyle kesin olarak cozuldu. `ReusableHTTPServer` tek is parcacikli `HTTPServer`'dan `ThreadingHTTPServer` (`daemon_threads = True`) yapisina yukseltildi; hedef kok (`/mnt/bere_target`), `BLAZE_REC` kasasi (`/run/bere_vault_ro`), USB (`/run/bere_usb/*`), ISO deposu (`/mnt/bere_iso_store_*`), Btrfs top-level (`/mnt/bere_btrfs_top`), chroot bind-mount ve `ISO_PULL_LOCK` islemleri atomik kilitlerle ve hata-guvenli `try/finally` ayirma korumalariyla sertlestirildi; `app.js` icinde paralel `ensureApiToken()` cagrilari tek ucuslu (single-flight) hale getirildi.
- **Onceki 5.11.0 Ozellikleri (Tam Dahil):** Blaze Cyber Intelligence (Faz 1), Blaze Motion (`blaze-motion-0.1.0-1.blaze`) ve Universe Motion Studio (`universe-motion-studio-0.1.0-6.blaze`) tam uyumlu olarak korunur.

---

## Onceki Buyuk Ozellik Surumu — Blaze SolarEvolution 5.11.0

Bu buyuk ozellik surumu (`5.11.0`, `+0.01` Fedora 45 tabanli), **Blaze Cyber Intelligence (Faz 1)** yerel siber guvenlik denetim motorunu, **Blaze Motion** yerel oyun klip kaydedicisini ve **Universe Motion Studio** yerel gelistirme ortamini imzali birinci parti RPM paketleri ve tam SolarUI entegrasyonu ile BlazeOS ekosistemine dahil eder:

- **Blaze Cyber Intelligence — Faz 1 (`solarui` + `/usr/libexec/blaze-cyber-qemu-bridge`):** Yalnizca Blaze AI Motion Ayarlarindan acilip kapatilan Siber Mod, 3 karakter kilidi (`Persephone`, `Stolas`, `Koz`), kalici non-chatbot uyari bandi, `llama-server` Router Mode (`ModelScheduler`) 4 uzman LoRA yonetimi, saf-JSON uzman semalari + deterministik Rust `EvidenceVault` / `EvidenceGate`, sabit-argv SAST/Diff-Hunter, CaMeL karantinali web istihbarat guvenlik duvari ve basliksiz tek basina calisabilen `blaze-cyber-qemu-bridge` canli QEMU denetim koprusu.
- **Blaze Motion — Capture the moment with Blaze! (`blaze-motion-0.1.0-1.blaze` -> `0.1.0-5.blaze`):** Sifir-polling Wayland + PipeWire DMA-BUF + VA-API HEVC/H.264 oyun klip kaydedici ve yerel Tauri 2 stüdyo uygulamasi (`/usr/bin/blaze-motion`, `blaze-motiond`, `blaze-capture`, `blazectl`). Varsayilan `in-game` kayit politikasi (masaustunde `blaze-capture` kapali tutularak kodlayici yuku olusturmaz; pencere kapatildiginda tam cikis varsayilandir), Live ISO korumali kullanici servisi (`ConditionPathExists=!/run/initramfs/live`) ve SolarUI Niri `include optional=true` ile `F8 / Shift+F8 / F10` kuresel klip kisayollari.
- **Universe Motion Studio (`universe-motion-studio-0.1.0-6.blaze`):** Rust + Tauri 2 + Monaco Editor + Tree-sitter + LSP (`rust-analyzer` / `typescript-language-server`) + GDB/MI + Blaze AI Motion yerel cok dilli IDE. SHA-256 sabitlenmis siki WebView CSP guvenligi, strip edilmis ve sifir gelistirici yolu iceren dagitim ikilisi.

---

## Onceki Surum Notlari — Blaze SolarEvolution 5.10.4

Bu surum (`5.10.4`, `+0.00.1` Fedora 45 tabanli), **Portadora P2 Build Intelligence, Fedora 45 Mock Temiz Chroot / Bit-Birebir Tekrarlanabilirlik Dogrulamasi** ile kalan Akrep systemd sertlestirmesini (`SVC-002`) ve QA regresyon hizalamalarini (`QA-001`, `QA-002`) tamamlar:

- **Portadora P2 Build Intelligence (`build_intel.rs`):** Linux cgroup v2 (`cpu.max`, `memory.max`, `memory.current`) ve `/proc/meminfo` duyarli masaustu dostu akilli paralellik (`MAKEFLAGS=-jN`, `CARGO_BUILD_JOBS=N`, `--cpus`, `--memory`), `ccache` / `sccache` ozel `0700` onbellek kesfi ve `BuildFingerprint` tabanli icerik-adresli RPM onbellegi (`O_NOFOLLOW`, `0700`/`0600`, disk uzerinde SHA-256 butunluk dogrulamasi ve herhangi bir girdi degistiginde otomatik gecersizlestirme).
- **Gercek Fedora 45 Mock Clean Chroot (`--clean-chroot`) & Ayri Tekrarlanabilirlik Sonucu (`--verify-reproducible`):** Deterministik `SOURCE_DATE_EPOCH` + `AT_SYMLINK_NOFOLLOW` zaman damgasi sabitlemesi, guvenlik sinirli Mock profil dogrulamasi (`MOCK_CONFIG_MISSING` / `MOCK_PERMISSION_DENIED`) ve `AuditVerdict` / `RpmVerificationStage` durumlarindan tamamen bagimsiz iki gecisli bit-birebir `ReproducibilityStatus` (`NotChecked | Reproducible | NonReproducible | Failed`).
- **Tam Disk Kurulu Btrfs Geri Alma (Rollback) Canli QEMU Kaniti:** 20 GiB sanal disk uzerinde ayri `root`, `home`, `var_log`, `var_lib_blaze`, `var_lib_flatpak`, `var_lib_containers`, `var_lib_libvirt` Btrfs alt hacimleriyle kurulum sonrasi bozuk kok degisikligi enjekte edilip gercek geri alma + yeniden baslatma yapilarak `/var/lib/blaze` defteri ve kullanici Portadora uygulamalarinin/verilerinin yuzde 100 korundugu canli dogrulandi.
- **Akrep Systemd Kum Havuzu Sertlestirmesi (`SVC-002`, `blaze-akrep-1.0.0-7`) & QA Temizligi (`QA-001`, `QA-002`):** `akrepd.service` maruziyet puani `7.8 -> 0.6 SAFE`, `akrep-privd.service` `8.9 -> 4.8 OK` seviyesine cekildi; tum regresyon ve E2E test paketi eksiksiz hizalandi.

---

## Onceki Surum Notlari — Blaze SolarEvolution 5.10.3

Bu guvenlik, paketleme ve uctan uca denetim surumu (`5.10.3`, `+0.00.1` Fedora 45 tabanli), **Portadora Gercek Fedora 45 RPM Derleme & Dogrulama Motoru** ile kapsamli Red Team sistem guvenligi sertlestirmelerini getirir:

- **Portadora Gercek Fedora 45 RPM Derleme & Dogrulama (`portadora build-rpm`, `verify-rpm`, GTK4 `RPM Derle (.rpm)`):** FHS uyumlu `/usr/lib/portadora-rpm/<pkg>` + `/usr/bin/portadora-rpm-<pkg>` yerlesimi, TOCTOU korumali `O_NOFOLLOW` anlik goruntu, JSON kodlu `rpm -qp` dosya/mod/SUID/aygit/cok-atlamali symlink denetimi, sifir scriptlet/trigger kurali, `rpmlint` 2.x dogrulamasi ve durust `SpecGenerated -> RpmBuilt -> RpmVerified` ilerlemesi (gercek Fedora 45 `dnf5 install -> upgrade -> remove` yasam dongusuyle dogrulandi).
- **BERP Kurtarma & OOBE Yerel Guvenlik Sertlestirmesi (`BERP-001`, `OOBE-001..004`):** `berp-recovery-gui` ve `blaze-setup` yerel HTTP arayuzlerinde cekirdek `/proc/net/tcp` aktif soket UID + sifir-olmayan inode dogrulamasi (yetim soket UID 0 taklit engeli), tek kullanimlik `BOOT_NONCE` -> `303 See Other` + `HttpOnly; SameSite=Strict` oturum cerezi, `chpasswd` satir sonu/NUL enjeksiyon engeli, sinirli `Content-Length` (`400`/`413`) ve OOBE arayuzu/arka ucunda 5. kabuk `ii-p3drovfx` destegi.
- **Sistem Servisleri & Kimlik Tutarliligi (`OS-002`, `SVC-001`, `CTRL-001`):** `00-blazeos.preset` icine cekirdek Blaze/BERP birimlerinin eklenmesi (ilk acilista `rpm -Va` eksiksiz), `blaze-sentinel.service` icin `ProtectSystem=strict` + `StateDirectory=blaze` + `UnsetEnvironment=HOME` kum havuzu sertlestirmesi ve `blazeos-control` / `blazeos-update-notifier` / `blaze-recovery` dinamik surum okuma duzeltmeleri.

---

## Onceki Surum Notlari — Blaze SolarEvolution 5.10.2

Bu kararlik ve guvenlik sertlestirme surumu (`5.10.2`, `+0.00.1` Fedora 45 tabanli), **Portadora AUR Koprusu & Rootless CIL** cekirdegini canli 11 paketlik QEMU testlerinden elde edilen bulgularla sertlestirir:

- **P0 Guvenlik Sertlestirmesi:** Ortak cekirdekte (CLI + GTK4 GUI) kosulsuz `ROOT_EXECUTION_BLOCKED` korumasi; sabit `64 KiB` bellekli akisli tar/deb cikarici (`1 GiB` siniri, `64:1` sikistirma orani, `16.384` girdi, `statvfs` alan kontrolu, asama bazli zaman asimi ve `dirfd` `O_NOFOLLOW` TOCTOU savunmasi); uygulama basina `permissions.toml` Tehdit Profilleri (`cli-strict`, `cli-net`, `gui-standard`) ve `--clearenv` sir izolasyonu + `bwrap --args <fd>` ile kontrollu tek seferlik sir enjeksiyonu (`--inject-secret KEY`).
- **P1 Uyumluluk & Live ISO Guvenilirligi:** `eval` olmadan saf-Rust sinirli Bash kume acilimi (`${pkgbase}-{bin,appimage}`), genisletilmis Arch -> Fedora 45 bagimlilik veritabani (`libgcc`, `util-linux-libs`, `xdg-user-dirs`, `libayatana-*`, `dconf`, `dbus-glib` vb.), saf-Rust GNU `.deb` (`ar` + `data.tar.{gz,xz,zst}`) cikarici, katmanli Podman depolama secimi (kurulu sistemde SELinux Enforcing koruyan `native_overlay` / `fuse-overlayfs`; Live ISO'da UID kapsamli `0700` `/tmp` VFS yedegi) ve surum geri alma (`portadora rollback`).
- **Durust Dogrulama ve Provenance (P2 Veri Modeli):** Iki modlu AUR mimarisi (`NativePort` / `ArchFidelity`), `RpmVerificationStage` (`SpecGenerated -> RpmBuilt -> RpmVerified -> RpmLifecycleTested`), `BuildFingerprint` temeli ve 3 katmanli regresyon laboratuvari (56 birim/entegrasyon testi + canli QEMU UEFI/BIOS dogrulamasi).

---

## Onceki Surum Notlari — Blaze SolarEvolution 5.10.1

Bu buyuk ozellik surumu (`5.10.1`, Fedora 45 tabanli), kilit ve giris ekranlarina Pixel esintili saat motorunu, Fedora 45 icin rootless AUR koprusunu (**Portadora**) ve donan oyun/dizgici kurtarma gozcusu **Blaze Freeze-Guard** mimarisini getirir:

- **Pixel Esintili SDDM & Kilit Ekrani Saat Stilleri:** Tum 5 masaustu kabugunda (Noctalia, Caelestia, end4-pC, ii-p3drovfx, We10X) ve Pixie SDDM giris ekraninda tek ortak saf-Qt6 saat motoru (`BlazeClockFace.qml`): Klasik, Dynamic 2x2, Small Yatay, Number Overlap (die-cut), Inflate (Cherry Bomb One) ve Puff (DynaPuff) — yuzde 100 SIL OFL 1.1 fontlar, istege bagli yerel `.ttf/.otf` font yukleyici ve SolarUI Ayarlari canli Cairo onizleme secici.
- **Portadora AUR Koprusu & Rootless CIL (`/usr/bin/portadora`, `solar-shell portadora`):** `~/.local/share/portadora/` altinda sifir root / SELinux Enforcing uyumlu izolasyon, saf-Rust USTAR/PAX guvenli arsiv acici, deterministik PKGBUILD guvenlik kapisi (kritik bulguda mutlak `Rejected` vetosu), Portability Score (`0-100`), Arch -> Fedora 45 bagimlilik veritabani, saf-Rust ELF64 ABI kesfi, Fedora 45 RPM `.spec` uretici, Hibrit Cift Strateji (Native `bwrap` + Arch OCI `podman` sandbox) ve KVKK onayli yerel Ollama danismani.
- **Blaze Freeze-Guard (`/usr/bin/blaze-freeze-guard`):** Tam ekran Wine/Proton/Steam oyun veya dizgici kilitlenmelerinde 5-8 sn icinde once yalnizca donan oyunu kapatan (Aşama 1), kilitlenme surerse 9 sn'de `solar-session` icinden Niri dizgicisini oturum icinde otomatik yeniden baslatan (Aşama 2, 10 dk'da en fazla 2 kez firtina korumali, kok sistem geri almasina dokunmayan) bagimsiz kullanici gozcusu ve SolarUI Ayarlari Sistem Sagligi paneli.

---

## Onceki Surum Notlari — Blaze SolarEvolution 5.07.1

Bu ozellik surumu (`5.07.1`), Blaze AI Motion platformunu evrensel bir kodlama ve sistem hata ayiklama merkezine (**Blaze Agent Hub**) donustururken, `5.06.2` cevrimdisi guncelleme ve GRUB anlik geri alma guvencelerini uzerine ekler:

- **Blaze SysDoctor & Muhendislik Kadrosu (`Ajanlar & SysDoctor`):** Persephone (Bas Mimar & SysDoctor), Stolas (Kodlama & Hata Ayiklama) ve Koz (Kaos / QA & Otomasyon) rolleri; 10 salt-okunur sistem tani probu (`blaze-doctor`, Btrfs, GRUB/BLS, systemd, journal, coredump, SELinux AVC, Niri/Wayland, Sentinel), otomatik sir maskeleme ve `solar-shell sysdebug` CLI araci.
- **Evrensel MCP & OAuth 2.1 PKCE Merkezi (`Eklentiler & MCP`):** Streamable HTTP ve yerel `stdio` MCP istemcisi, saf-Rust OAuth 2.1 PKCE (RFC 9728/8414/7591), Freedesktop Secret Service / `0600 O_NOFOLLOW` gizli kasasi ve GitHub, Figma, Cloudflare resmi entegrasyon katalogu (`solar-shell mcp`).
- **Harici Kodlama Ajanlari Koprusu (`/ajan`):** Kullanicinin kendi kurulu Claude Code, OpenCode (ACP JSON-RPC), Codex CLI ve Cursor CLI araclarina salt-okunur kilit korumali gorev devri; Antigravity (`agy`) icin durust etkilesimli terminal destegi (`solar-shell coding-bridge`).
- **Coklu Ajan Kadrosu (`/kadro` / `/swarm`):** Persephone (salt-okunur plan) -> Stolas (uygulama + onay kapisi) -> Koz (`VERDICT: PASS/FAIL` dogrulama, en fazla 1 yeniden deneme) boru hatti ve `solar-shell swarm status`.
- **Dayanikli Cevrimdisi Guncelleme ve Anlik GRUB Geri Alma (`5.06.2`):** `DNF_SYSTEM_UPGRADE_NO_REBOOT=1` ile erken yeniden baslatma yarisinin giderilmesi, geri alinan Btrfs alt hacimlerinde `/system-update` temizligi ve GRUB ust duzey `r` kisa yol tusuyla anlik geri alma girisi.

---

## Onceki Surum Notlari — Blaze SolarEvolution 5.05

Bu surum (`5.05`), SolarEvolution ekosistemine FireHub 1.9.0 BCDL Kinetic Glass ve GPL-3.0 lisans uyumunu, saglamlastirilmis Anaconda OOBE / SDDM ilk acilis mimarisini, arindirilmis ve modernlestirilmis SolarUI Masaustu Rehberini, optimize edilmis BlazeHouse kontrol merkezini, guncel stok Noctalia arama motorunu, coklu masaustu provizyonunu ve dayanikli kurtarma (BERP/BERE) katmanini kazandirir:

### 1. FireHub 1.9.0 & Acik Kaynak GPL-3.0 Uyumu
- **GPL-3.0 Lisans Hizalanmasi:** FireHub Hakkinda ve Lisans bolumu resmi GNU General Public License Version 3 (GPL-3.0) metnine ve resmi kaynak deposuna (`https://github.com/DarkMorpheus-pc/Blaze-Fire-Hub`) baglandi.
- **BCDL Kinetic Glass Tasarim Dili:** Akrilik cam yuzeyler, dinamik bulaniklik ve modern sekme arayuzu ile akici magazacilik deneyimi.
- **Blaze Vault Kriptografik Zirh:** 3-parcali Shamir/XOR bayt parcalama, bellek temizleme (`Uint8Array.fill(0)`), AST kod karartma ve runtime anti-debug kilitleri ile guvenli API altyapisi.
- **Guncelleme Merkezi (Updates Hub):** Canli Flatpak ve sistem guncelleme takibi, surum karsilastirmasi ve tek tikla toplu guncelleme.
- **Yerlesik Cevrimdisi Ikon Paketi:** 90+ populer uygulamanin 128x128 ikonlari dogrudan paket icine gomulerek harici CDN bagimliligi ve ag gecikmesi sifirlandi.

### 2. SolarUI Masaustu Rehberi, Kisisellestirme ve Ekran Yonetimi
- **Arindirilmis Baslik ve Tam Pencere Kontrolleri:** Masaustu rehberi ve SolarUI / Electron / SSD uygulamalarinda (FireHub, ucbirimler vb.) 30px baslik cubugu uzerinde arka plana kucultme, tam ekran/buyutme ve kapatma kontrolleri tam uyumlu hale getirildi (`99_blazeos-wm.gschema.override` ve Niri `server-titlebar`).
- **Evrensel Duvar Kagidi Koprusu:** SolarUI Ayarlari (`Duvar Kagidi ve Tema`) ve Dosya Gezgini (`Nautilus`) uzerinden secilen duvar kagitlari Noctalia, We10X, Caelestia ve end4-pC kabuklarina canli olarak senkronize edilir.
- **Manuel Cozunurluk ve Yenileme Hizi (Hz) Secici:** Bagli her ekran icin donanim EDID cozunurlukleri, tazeleme hizlari (60 Hz, 75 Hz, 120 Hz, 144 Hz, 240 Hz vb.), bagimsiz DPI olcegi ve ozel cozunurluk/Hz tanimlama araci SolarUI Ayarlarina eklendi.
- **We10X (Tanidik Klasik Duzen) Kisisellestirme Paketi:** Koyu, acik ve tam siyah (OLED) gorunum modlari; kirmizi, mavi, koyu antrasit, zumrut yesili, mor, kehribar hazir renkleri; sinirsiz RGB/Hex ozel renk secici ve gorev cubugu/Baslat menusu/baslik cubugu renklendirme destegi eklendi.
- **Dinamik Kisayol Haritasi:** Mod + Space (Omnibar), Mod + G (GameZone), Mod + I (Ayarlar), Mod + S (Kontrol Merkezi) ve elastik pencere fizigi kisayollari aninda erisilebilir hale getirildi.
- **Cift Terminal ve Fastfetch:** Kitty GPU hizlandirmali ucbirim ile Alacritty destegi, ozel SolarUI ASCII sanati ve donanim telemetrisi ile entegre edildi.

### 3. Anaconda Kurulum Sonrasi OOBE ve SDDM Otomatik Giris Guvenligi
- **Ilk Acilis Parola Kilitlemesi Giderildi:** Kurulum sonrasi SDDM oturum yoneticisinin `blaze-setup` kullanicisinda parola sormasina yol acan `/etc/shadow`, `MinimumUid` ve PAM autologin zinciri guclendirildi (`00-blaze-oobe.conf` ve `sddm-autologin`).
- **Kesintisiz Profil Olusturma:** Kurulum bittikten sonra tam ekran OOBE sihirbazi parola sormadan dogrudan acilarak kullanici adi, parola, kabuk tercihi ve sistem ayarlari adim adim tamamlanir.
- **Atomik Hijyen:** Kurulum sihirbazi tamamlandiginda gecici servisler, autologin kayitlari ve gecici yapilandirmalar otomatik olarak sistemden temizlenir; SDDM dogrudan olusturulan kullanici hesabini karsilar.

### 4. BlazeHouse Sistem Kontrol Merkezi ve Donanim Telemetrisi
- **BCDL Kinetic Glass Arayuzu:** Kullanici deneyimi korunan klasik ve ergonomik tasarim duzeni, bellek-ici donanim onbelleklemesi ile sekme gecislerinde senkron alt-surec bloklamasini onler.
- **Tabular Rakam Telemetrisi:** CPU, GPU, ZRAM bellek kullanimi, fan devri ve sicaklik degerleri `sysinfo` uzerinden periyodik (saniye ve alt-saniye) araliklarla izlenir.
- **Fedora / DNF5 Guvenli Cevrimdisi Guncelleme:** Sistem calisirken paket degisimi yapilmaz; guncellemeler hazirlanir ve Plymouth acilisinda dogrulanmis olarak uygulanir.

### 5. Coklu Masaustu Ortami (DE) ve Kesintisiz SDDM Provizyonu
- **Secilebilir Masaustu Ortamlari:** Anaconda uzerinden secilen KDE Plasma, GNOME, COSMIC, XFCE, Cinnamon ve Sway ortamlari icin cekirdek paketler hazirlanir.
- **Bloklamayan Arka Plan Provizyonu:** Paket indirmeleri SDDM baslangicini engellemez; kullanici SolarUI oturumuna girerken arka planda tamamlanir ve SDDM aninda yenilenir.
- **Minimal veya Tam Profil:** Temel bilesenler veya tam Fedora uygulama grubu tercihi desteklenir.

### 6. Caelestia Tam Turkce Entegrasyonu ve Canli Dil Secimi
- **Yuzde 100 Turkce Yerellestirme:** Caelestia kaynak kodundaki 670+ arayuz dizesi (Nexus Ayarlari, Yan Panel, Sistem Tepsisi, Bildirimler, Kilit Ekrani, Medya Oynatici, Hizli Anahtarlar, Saat, Ag ve Guc Menuleri) Turkcelestirildi.
- **Yerel Qt Ceviri Motoru:** C++ `CaelestiaQTranslator` ile calisma aninda O(1) bellek erisimiyle Turkce dizeler cozulur.
- **Nexus Ayarlarinda Canli Dil Secici:** Dil ve Bolge sayfasinda Sistem Dili, Turkce ve English secenekleri arasinda oturumu yeniden baslatmadan aninda gecis yapilabilir.

### 7. BERP, Zirhli BLAZE_REC Kurtarma Bolumu ve BERE USB ISO Yoneticisi
- **Fiziksel Zirhli Kurtarma Bolumu (`BLAZE_REC`):** Anaconda otomatik bolumlemesi sirasinda kok dosya sisteminden bagimsiz 2.5 GiB salt-okunur fiziksel GPT kurtarma bolumu (`RequiredPartition` + `ReadOnly bit 60`, `UDISKS_IGNORE=1`) olusturulur; kok sistem tamamen silinse dahi tam grafiksel Wayland BERE ayakta kalir.
- **BERE USB Gezgini ve Coklu Motorlu ISO Baslatici:** Takili USB belleklerdeki (`FAT32`, `exFAT`, `NTFS`, `ext4`, `Btrfs`) ISO kalip dosyalari salt-okunur taranip dahili diske (`/home/.blaze-isos/`) cekilebilir ve `kexec` aninda gecis veya GRUB2 uzerinden `RAM'e Yukle` (`rd.live.ram=1` / `toram` / `copytoram=y`) secenegiyle baslatilabilir.
- **BERP (Blaze Emergency Recovery Platform) & Blaze Sentinel:** Bagimsiz ramdisk konsol onarim araci (TUI), Btrfs Zaman Makinesi ve arka plan SELinux/donanim guvenlik nobetcisi birlikte calisir.

### 8. Ag, Guvenlik ve Sistem Optimizasyonlari
- **Telemetri ve Gecikme Onleme:** NetworkManager captive portal sorgusu devreden cikarildi; sistem loglarini ve disk G/C'sini yoran gereksiz arka plan servisleri (`auditd`, `sssd`, `stratisd`, `mcelog`) arindirildi.
- **ZRAM ve Dusuk Gecikme Sistem Yapilandirmasi:** Yuksek sikistirma algoritmali ZRAM takas alani ve dusuk gecikmeli `sysctl` / zamanlayici iyilestirmeleri uygulandi.

---

## Blaze Katmani — Fedora Tabanindan Farklar

SolarEvolution, Fedora uzerine basit bir tema giydirmesi degildir; ozel olarak gelistirilen Rust, Python ve C++ bilesenlerini barindirir: **SolarUI** (Niri tabanli Wayland oturum ve dinamik kabuk motoru), **BlazeHouse** (18 sayfali BCDL sistem yonetim merkezi), **FireHub** (GPL-3.0 uyumlu magaza ve guncelleme motoru), **BERE** (grafiksel kurtarma ortami), **BERP** (TUI acil durum kurtarma), **Blaze Sentinel** (SELinux, guvenlik duvari ve donanim nobetcisi) ve **Blaze GameZone** (tam ekran oyun ve konsol modu).

- 5 dakikalik bagimsiz dogrulama kiti ve bilinen sinirlar: **[VERIFY.md](VERIFY.md)**
- Dusmanca QA ve QEMU kiyaslama raporu: **[QA_BENCHMARK_REPORT.md](QA_BENCHMARK_REPORT.md)**
- Dogrulanmis ozellik tablosu ve durumlar: **[docs/FEATURES.md](docs/FEATURES.md)**
- Bilesen kaynaklari ve lisans dokumu: **[SOURCES.md](SOURCES.md)**
- Sistem guncelleme mimarisi: **[UPDATE-SYSTEM-5.05.md](docs/UPDATE-SYSTEM-5.05.md)**

---

## About (Hakkinda)

**Blaze SolarEvolution 5.16.0** is an independent Linux desktop distribution built on Fedora Workstation 45 for developers, gamers, and desktop users who want a modular Wayland workflow with cryptographic RPM verification and Btrfs rollback safety.

The system ships **SolarUI** (patched hybrid floating-first Niri 26.04 Wayland + 5 live-switchable shells: Noctalia, We10X, Caelestia, end4-pC, and `ii-p3drovfx`) as its offline stock desktop. Six downloadable desktop environments and the bundled standalone Niri session can be selected when the installer verifies access to the official Fedora repositories. Each downloadable desktop offers a minimal or full application profile. GRUB2 and the bundled upstream Limine release are available as bootloader choices on supported firmware.

---

## Key Features (Temel Ozellikler)

- **SolarUI Desktop Ecosystem:** A clean, fluid desktop experience with glassmorphism support, built on the Niri Wayland window manager, the fast C++ Noctalia shell, and the elegant Caelestia shell.
<p align="center">
  <img width="1205" height="753" alt="image" src="https://github.com/user-attachments/assets/beac43d9-0943-44c9-b951-712629f23456" />
</p>

- **SolarUI and 7 Optional Desktop Sessions:**
  - **SolarUI:** The default fluid Niri desktop with independently selectable complete shell engines (Available Offline)
  - **GNOME:** Installed on demand from the official Fedora repositories
  - **Niri (Standalone):** An optional standalone session using SolarUI's bundled Niri compositor
  - **KDE Plasma:** Highly customizable Plasma 6 on Wayland
  - **COSMIC:** An independent, modern, Rust-based desktop by System76
  - **Cinnamon:** A classic and practical desktop layout
  - **XFCE:** A lightweight X11 desktop environment
  - **Sway:** An i3-compatible, keyboard-driven Wayland tiling environment
- **Limine & GRUB2 Bootloader Support:** GRUB2 remains the Secure Boot compatible default (with top-level `'r'` Btrfs rollback shortcut). UEFI installations can select the bundled official Limine release without third-party repository dependencies.
- **BlazeHouse & System Control:** Tauri v2 control center featuring periodic `sysinfo` hardware telemetry with tabular numerals, cached tab navigation, EdDSA-verified DNF5 offline updates, and ZRAM tuning.
- **FireHub 1.9.0 (`blaze-firehub 5.05.1-7`) Software Center:** BCDL Kinetic Glass interface, Updates Hub for Flatpak & system packages, offline Firestore guards, and Blaze Vault key sharding under GPL-3.0.
- **ZRAM & Kernel Sysctl Configuration:** DNF5 parallel download settings, default ZRAM swap configuration, and documented `sysctl` parameters (`vm.max_map_count=2147483642` for Proton/Wine workloads).
- **Online & Offline ISO Architecture:** Build support for a ~3.6 GB Online Live ISO (tuned for 4 GiB RAM installer budgets via `blaze-anaconda-webui`) and a 10 GB+ Offline ISO.

---

## Architecture (Sistem Yapisi)

```text
Blaze-SolarEvolution 5.16.0
|-- VERIFY.md                   # 5-minute independent verification kit & known limitations
|-- QA_BENCHMARK_REPORT.md      # Dated QEMU/KVM adversarial QA & memory measurements
|-- SOURCES.md                  # First-party & third-party binary provenance ledger
|-- build_f45_final.sh          # Online ISO build script (Squashfs + xorriso + SELinux)
|-- build_f45_offline.sh        # Offline ISO build script
|-- packaging/                  # 17 RPM .spec files, ownership manifest & verify-repo.sh
|-- blazeos_custom_apps/        # Custom-developed system tools and desktop configurations
|   |-- etc/                    # Systemd, SDDM, PAM, and Anaconda configs
|   |-- usr/bin/
|   |   |-- blazeos-control     # GTK4 Control Center
|   |   |-- blazeos-welcome     # Welcome and initial setup wizard
|   |   |-- blaze-bootloader    # Limine / GRUB2 switching tool
|   |   |-- blazeos-postinstall # Post-installation automation service
|   |   |-- blaze-optimize      # ZRAM & kernel optimizations
|   |   |-- firehub             # FireHub smart Wayland wrapper
|   |   |-- berp-recovery-gui   # Emergency recovery launcher
|   |   |-- blaze-house         # Blaze House control center (Tauri v2)
|   |   |-- akrepd / akrep-ui   # Privilege-separated Akrep Security Center
|   |   |-- portadora / bsm     # Rootless AUR Bridge & Portadora macOS (BSM) CLI
|   |   |-- blaze-motion        # Wayland DMA-BUF + VA-API clip recorder & studio
|   |   |-- universe-motion-studio # Local Rust + Tauri 2 multi-language IDE
|   |   |-- blaze-freeze-guard  # Game & compositor hard-freeze watchdog
|   |   |-- solar-shell         # SolarUI desktop supervisor & Blaze AI Motion
|   |   `-- solar-settings      # SolarUI configuration GUI
|   |-- usr/share/caelestia/    # Caelestia translations (tr.mo, tr_TR.mo, tr_Latn_TR.mo)
|   `-- usr/lib64/quickshell/   # Quickshell Caelestia I18n and plugin modules
|-- solarui/                    # SolarUI Rust crates (solar-shell, session, akrep, portadora, bsm, freeze-guard)
|   `-- vendor/caelestia-shell/ # Caelestia shell QML and C++ I18n plugin code
|-- tests/                      # System audit, security & QEMU E2E verification suite
|-- Blaze-SolarEvolution-5.12.5-RC-x86_64.iso.sha256 # Archive.org base Live ISO checksum
`-- README.md                   # Release documentation (5.16.0)
```

---

## Build Requirements (Derleme Gereksinimleri)

To build the ISO image locally, the following packages and tools must be installed on your system:

- **Operating System:** Fedora 40+, Arch Linux, CachyOS, or a RHEL-based 64-bit Linux distribution
- **Disk Space:** At least 30 GB of free tmpfs / disk space
- **Required Tools:**
  ```bash
  # On Fedora / RHEL:
  sudo dnf install -y xorriso isolinux squashfs-tools isomd5sum libattr-devel

  # On Arch Linux / CachyOS:
  sudo pacman -S --needed xorriso squashfs-tools attr
  ```

---

## How to Build (ISO Derleme Adimlari)

### 1. Clone the Repository
```bash
git clone https://github.com/DarkMorpheus-pc/Blaze-SolarEvolution.git
cd Blaze-SolarEvolution
```

### 2. Prepare the Base ISO Image
Place the Fedora Workstation 45 / 44 Live ISO image in the `f45_base/` directory.

### 3. Run the ISO Build Script

- **Online ISO Build (3.5 GB):**
  ```bash
  chmod +x build_f45_final.sh
  sudo ./build_f45_final.sh
  ```

- **Full Offline ISO Build (10 GB+):**
  ```bash
  chmod +x build_f45_offline.sh
  sudo ./build_f45_offline.sh
  ```

Once the build is complete, your ISO image will be available in the repository root directory (`Blaze-SolarEvolution-5-x86_64.iso`) and will pass the MD5 verification check (`checkisomd5 PASS`).

Official SHA-256 checksums are published alongside each ISO build (`Blaze-SolarEvolution-5.12.5-RC-x86_64.iso.sha256` for the public Archive.org base ISO; `Blaze-SolarEvolution-5-x86_64.iso.sha256` for local/RC builds). Signed `5.16.0` RPM packages can be verified independently using `./packaging/verify-repo.sh` as documented in [VERIFY.md](VERIFY.md).

---

## SolarUI Keyboard Shortcuts (Kisayol Tuslari)

| Shortcut | Action (Islev) |
| :--- | :--- |
| `Mod + Return` | Terminal (Kitty / Ptyxis / Alacritty) Ac |
| `Mod + Space` | Solar Omnibar — Uygulama, Arama ve Hesaplama |
| `Mod + G` | Blaze GameZone — Konsol & Oyun Modu |
| `Mod + S` | SolarUI Kontrol Merkezi |
| `Mod + I` | Masaustu ve Kabuk Ayarlari (Solar Settings) |
| `Mod + Alt + R` | Masaustu Kabugunu Yeniden Baslat (Supervisor) |
| `Mod + T` / `Mod + F` | Yuzen Pencere / Tam Ekran Gecisi |
| `Mod + Q` / `Alt + F4` | Aktif Pencereyi Kapat |
| `Mod + Shift + E` | Oturumu Kapat / Cikis Menusu |

---

## License, Privacy, Security & Trademarks

This project is released under the **GNU GPL-3.0-or-later** license and provided **"AS IS"** without warranty (see [LICENSE](LICENSE) and [NOTICE](NOTICE)).

- **Privacy & KVKK Disclosure:** [PRIVACY.md](PRIVACY.md) · https://blazeos.com.tr/privacy/ · `kvkk@blazeos.com.tr`
- **Terms & Trademark Non-Affiliation:** [TRADEMARK.md](TRADEMARK.md) · https://blazeos.com.tr/terms/ (BlazeOS is an independent open-source project and is not affiliated with Red Hat, Inc. or the Fedora Project.)
- **Security Policy & EdDSA Key:** [SECURITY.md](SECURITY.md) · `security@blazeos.com.tr` · GPG Fingerprint `B4F0 0B95 EEFF 80C8 3731 3708 51A9 C9F8 30E0 24EE`
- **Official Contact:** `contact@blazeos.com.tr` · Maintainer: **Bulut Ars. E. (DarkMorpheus) — Morpheus Studio**

### Tesekkurler ve Katkilar

SolarUI ve Blaze SolarEvolution asagidaki acik kaynak projelerin calismalarindan faydalanir. Proje adlari, lisanslari ve upstream kimlikleri korunur:

- [Noctalia](https://github.com/noctalia-dev/noctalia)
- [Caelestia Shell](https://github.com/caelestia-dots/shell) ve [M3Shapes](https://github.com/soramanew/m3shapes) (Apache-2.0 Material 3 QML sekilleri)
- [end4-pC](https://github.com/pctrade/end4-pC)
- [We10XOS-kde](https://github.com/yeyushengfan258/We10XOS-kde) & [We10X-icon-theme](https://github.com/yeyushengfan258/We10X-icon-theme) — GPL-3.0 klasik masaustu gorsel varliklari, duvar kagitlari ve ikon temasi
- [illogical-impulse / dots-hyprland](https://github.com/end-4/dots-hyprland)
- [Pardus GNOME Greeter](https://github.com/pardus/pardus-gnome-greeter) — LGPL-3.0 gorunum ve ilk oturum deneyimi ilhami
- [Pixie SDDM](https://github.com/xCaptaiN09/pixie-sddm) (xCaptaiN09) — MIT lisansli Google Pixel / Material Design 3 esintili SDDM giris temasi
- [Plus Jakarta Sans](https://github.com/tokotype/PlusJakartaSans), [DM Sans](https://github.com/googlefonts/dm-fonts) ve [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) — SIL OFL 1.1 acik kaynak arayuz ve kod yazi tipleri

Designed & Crafted for **BlazeOS** by **DarkMorpheus**.
