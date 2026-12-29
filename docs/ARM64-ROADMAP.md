# Blaze SolarEvolution ARM64 (aarch64) Yol Haritasi, Paketleme ve Donanim Surucu Mimarisi

Bu belge, BlazeOS'un `x86_64` hattini bozmadan `aarch64` mimarisine tasinmasi icin tamamlanan Faz 1A, Faz 1B ve Faz 2 altyapisini ve ARM64 dizustu/SoC surucu stratejisini ozetler.

## 1. Tamamlanan Altyapi

### Faz 1A — Twin-Lane Guncelleme Mimarisi ve Cekirdek ABI Duzeltmeleri
- Tek depo (`Blaze-SolarEvolution`) icinde izole `repo/x86_64/` ve `repo/aarch64/` hatlari (`packaging/blaze.repo`, `packaging/publish-repo.sh --arch`, `blazeos-update-notifier --arch`).
- `aarch64` `O_NOFOLLOW` / `ioctl` ABI uyumu (`blaze-recovery`, `solar-common`, `solar-shell`), DeviceTree/platform-bus SoC GPU + pil algilama ve `BOOTAA64.EFI` / `shimaa64.efi` / `grubaa64.efi` zincirleme yukleme.

### Faz 1B — Portadora, Kurtarma (BERP/BERE), Initrd ve Guc/Donanim Uyumu
- `blaze-portadora`: `HOST_ARCH` + `AArch64` `ldconfig` etiketi, `*_aarch64` PKGBUILD/.SRCINFO sapma denetimi, fail-closed `ArchOciSandbox` (`PORTADORA_ARCH_OCI_IMAGE` dogrulamali).
- `blaze-bootloader`, `berp-recovery-gui`, `installation.py`, `99blaze-bere`: `BOOTAA64.EFI` onarimi, ARM64 Legacy BIOS fail-closed korumasi, `mmcblk` eMMC/SD destegi, `patch_f45_initrd.sh` offset-0 Zstd + ELF `e_machine` dogrulamasi.
- `blazeos-power-ctl`: ACPI `platform_profile`/EPP bulunmayan ARM64 SoC'larda `O_NOFOLLOW` korumali `scaling_governor` yedeği.
- `blaze-bsm`: `aarch64` uzerinde acik `Blocked` + `UNSUPPORTED_HOST_ARCH_FOR_KVM_MACOS` korumasi.

### Faz 2 — Coklu Mimari RPM Paketleme, Native ARM64 CI ve ISO Hatti
- **RPM Specs (`packaging/specs/*.spec`):** 9 mimariye ozgu spec (`blaze-akrep`, `blaze-continuum`, `blaze-house`, `blaze-motion`, `blaze-recovery`, `blaze-sentinel`, `solarui`, `solarui-caelestia`, `universe-motion-studio`) `ExclusiveArch: x86_64 aarch64` olarak acildi (`blaze-firehub.spec` ARM64 Electron dist gelene kadar `x86_64` olarak izlenir).
- **Coklu Mimari RPM Derleyici (`packaging/build-rpms.sh` & `packaging/verify-repo.sh`):**
  - `--arch x86_64|aarch64|auto`, `--overlay DIR`, `--out DIR`, `--packages ...`, `--unsigned`, `--dry-run`.
  - Fail-closed **ELF `e_machine` Kirlenme Kapisi**: `aarch64` paketine yanlislikla `x86_64` ELF sizmasini ve `noarch` paketlere herhangi bir ELF girmesini derleme oncesi reddeder.
- **Temiz ARM64 Overlay Hazirlama (`scripts/stage-arm64-overlay.sh`):**
  - Paylasilan `blazeos_custom_apps/` agacini bozmadan kopyalar, tum yabanci `x86_64` ELF'leri ve eski `quickshell` sarmalayicilarini temizler, native `aarch64` derlenmis ikilileri (`solarui`, `niri`, `noctalia`, `caelestia`, `M3Shapes`) ve sembolik baglantilari dogrulayarak yerlestirir ve `/etc/modules-load.d/blazeos-arm64-cpufreq.conf` (`scmi-cpufreq`) ekler.
- **Native GitHub Actions ARM64 CI (`.github/workflows/arm64-build.yml`):**
  - `ubuntu-24.04-arm` + Fedora 45 konteyneri uzerinde 4 is: `build-solarui-arm64`, `build-niri-arm64`, `build-vendor-shells-arm64`, `verify-arm64-suite`.
- **Coklu Mimari ISO Hatti (`build_f45_final.sh --arch aarch64`):**
  - `x86_64` varsayilanini tek bayt bozmadan `aarch64` icin `work_f45_stable_aarch64`, `/boot/aarch64/loader/initrd`, imzali Fedora 45 native `aarch64` paketleri (`quickshell`, `sddm`, `kitty`, `plymouth-plugin-script`, `qt6-*` + ARM64 surucu yigini — overlay oncesi yuklenir) ve fail-closed pre-squashfs ELF64 LE `e_machine` kapisi saglar.

## 2. ARM64 Dizustu ve SoC Surucu Mimarisi (Snapdragon X Elite / Plus vb.)

`x86_64` tarafindan farkli olarak ARM64 dunyasi iki ana donanim sinifina ayrilir:

1. **Standart UEFI + ACPI Sistemler (Sunucu/Bulut/VM — Ampere Altra, AWS Graviton, Hetzner CAX, QEMU `virt`):**
   - Standart Fedora 45 `aarch64` cekirdegi ve `grub2-efi-aa64` / `shim-aa64` ile tek imajdan dogrudan acilir.
2. **DeviceTree (DTB) Tabanli Dizustu ve SBC'ler (Qualcomm Snapdragon X Elite/Plus, Lenovo Yoga Slim 7x, Dell XPS 13 9345, Surface Laptop 7, Raspberry Pi, Rockchip/RK3588):**
   - **Cekirdek Suruculeri:** Fedora 45 (Linux 7.x) cekirdegi Qualcomm X1E/X1P CPU, USB4/NVMe, PCIe, Wi-Fi ve acik kaynak **Freedreno / Turnip (Vulkan)** Adreno GPU suruculerini ana hatta (mainline) tasir.
   - **DeviceTree Yukleme (`dtbloader`):** Windows-on-ARM dizustuleri ACPI yerine model-ozgu `.dtb` ister; Fedora ARM64 UEFI ortaminda `dtbloader` DMI kimligine gore dogru `.dtb` dosyasini secip cekirdege aktarir.
   - **Firmware Paketleri:** `build_f45_final.sh --arch aarch64` imajina `linux-firmware`, `mesa-dri-drivers`, `mesa-vulkan-drivers` ve mevcutsa `dtbloader`, `qcom-firmware`, `qcom-wwan-firmware`, `qcom-accel-firmware` dahil edilir. Ayrica `scmi-cpufreq` otomatik yuklenir.
   - **Model-Ozgu Windows Firmware (DSP/Ses/Bazi GPU Blob'lari):** Lisans nedeniyle `linux-firmware` icine henuz girmemis bazi Snapdragon laptop modellerinde Windows bolumunden `qcom-firmware-extract` ile tek seferlik firmware cikarma gerekir; bu nedenle Snapdragon dizustulerde BIOS/firmware guncellemeleri icin kucultulmus Windows bolumunun korunmasi onerilir.
   - **Ozel Istisna — Apple Silicon (M1/M2/M3/M4):** Standart UEFI ISO ile acilmaz; `m1n1` + U-Boot zinciri ve **Fedora Asahi Remix** cekirdek/firmware altyapisi uzerinden kurulup uzerine BlazeOS `repo/aarch64/` RPM paketleri yuklenebilir.

## 3. Kullanim Komutlari

```bash
# 1. Yapilandirmayi onizle (dry config check)
./build_f45_final.sh --arch aarch64 --print-config

# 2. Native aarch64 artifact'lariyla temiz ARM64 overlay hazirla
scripts/stage-arm64-overlay.sh \
  --solarui-bins /path/to/blaze-solarui-aarch64-f45 \
  --niri-bin /path/to/blaze-niri-aarch64-f45/niri \
  --shells-dir /path/to/blaze-shells-native-aarch64-f45/aarch64-shells.tar.zst \
  --out work_f45_stable_aarch64/overlay

# 3. aarch64 RPM'leri dogrula / derle
packaging/build-rpms.sh --arch aarch64 --overlay work_f45_stable_aarch64/overlay --dry-run
packaging/build-rpms.sh --arch aarch64 --overlay work_f45_stable_aarch64/overlay --out packaging/out-aarch64

# 4. Twin-Lane yayinla (x86_64 hattina dokunmadan)
packaging/publish-repo.sh --arch aarch64 --repo-dir packaging/out-aarch64/repo --stage-only staging/gh-pages-aarch64

# 5. Yerel veya bulut ARM64 makinede QEMU UEFI testi
scripts/test-arm64-qemu.sh --iso Blaze-SolarEvolution-5.14.4-RC-aarch64.iso --ram 4096 --cpus 2
```
