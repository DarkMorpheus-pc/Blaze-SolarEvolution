# Kaynaklar ve Lisanslar / Sources & Licenses

Bu belge `blazeos_custom_apps/` içindeki ikili dosyaların nereden geldiğini ve hangi lisansla dağıtıldığını kayıt altına alır. **Durum** sütunu dürüsttür: doğrulanmamış olanlar "Doğrulanacak" olarak işaretlidir.

GPL/LGPL bileşenler için kaynak kodu teklifi: upstream bağlantısı ve sürüm aşağıdadır. İstek üzerine tam kaynak ağacı `DarkMorpheus-pc` GitHub hesabından sağlanır.

## Kendi yazdığımız (Blaze) / First-party

| İkili | Kaynak | Lisans | Derleme |
|---|---|---|---|
| `blaze-sentinel` | [Blaze-Universe-/crates/blaze-sentinel](https://github.com/DarkMorpheus-pc/Blaze-Universe-) | MIT/GPL (depo `LICENSE`) | `cargo build --release -p blaze-sentinel` |
| `blaze-continuum` | Blaze-Universe-/crates/blaze-continuum | MIT/GPL | `cargo build --release -p blaze-continuum` |
| `blaze-recovery`, `blaze-doctor`, `blaze-bootctl`, `blaze-gen`, `solar-core`, `solar-shell`, `solar-session`, `blaze-anaconda-webui`, `blaze-portadora-webui`, `blaze-bsm-webui`, `portadora`, `blaze-freeze-guard` | Bu depo (`solarui/crates/`) ve [SolarUI](https://github.com/DarkMorpheus-pc/SolarUI) | GPL-3.0-or-later | `cd solarui && cargo build --workspace --release` |
| `akrepd`, `akrep-privd`, `akrep-ui` | Bu depo (`solarui/crates/akrep-*` / `packaging/specs/blaze-akrep.spec`) | GPL-3.0-or-later | `cd solarui && cargo build --release` |
| `blaze-motion`, `blaze-motiond`, `blaze-capture`, `blazectl` | [BlazeMotion](https://github.com/DarkMorpheus-pc/BlazeMotion) (`crates/` + `ui/`) | Apache-2.0 | `cd ui && npm run build && cd .. && cargo build --release` |
| `universe-motion-studio` | [Universe-Studio](https://github.com/DarkMorpheus-pc/Universe-Studio) (`crates/` + `src-tauri/`) | MIT | `./packaging/build-rpm.sh` |
| `blaze-house` | [BlazeHouse-](https://github.com/DarkMorpheus-pc/BlazeHouse-) (`modern-ui` + `src-tauri`) | GPL-3.0 | `npm run build && cargo build --release` |
| `firehub` | [Blaze-Fire-Hub](https://github.com/DarkMorpheus-pc/Blaze-Fire-Hub) | Depo lisansı | `npm run dist` (Electron) |
| Python/Bash araçları (`blaze-setup`, `blaze-style-center`, `blaze-ghost-overlay`, `blaze-death-screen`, `berp-recovery-gui`, `blazeos-*`) | Bu depo | GPL-3.0 | Kaynak betik |
| Plymouth Nyan Cat güncelleme varlıkları (`plymouth/themes/blazeos/nyan/*.png`, `sounds/blazeos/nyan-cat.ogg`) | Bu depo (`scripts/generate_nyan_easter_assets.py`, deterministik 1. taraf piksel sprite ve 8-bit chiptune sentezi) | GPL-3.0 | `python3 scripts/generate_nyan_easter_assets.py` |

## Üçüncü taraf / Third-party

| İkili | Upstream | Lisans | Durum |
|---|---|---|---|
| `niri` | https://github.com/YaLTeR/niri (26.04 + BlazeOS `niri-src` minimize & We10X server-titlebar yamaları) | GPL-3.0 | Yerel `niri-src/` ağacından derlenmektedir |
| `noctalia`, `quickshell.bin`, `qs` | https://github.com/noctalia-dev/noctalia ve Quickshell | GPL-3.0 / LGPL-3.0 | Doğrulanacak (derleme kaynağı) |
| `caelestia` ve QML/C++ eklentileri | https://github.com/caelestia-dots/shell | GPL-3.0 | Yerel Türkçe yama ve yeniden derleme; yamalar `solarui/vendor/caelestia-shell` içinde |
| `we10x-shell` (`We10X` görsel varlıkları, duvar kâğıtları ve ikon teması; `sddm/` hariç) | https://github.com/yeyushengfan258/We10XOS-kde (`270f0d7`) ve https://github.com/yeyushengfan258/We10X-icon-theme (`0f52ff2`) | GPL-3.0 | Quickshell QML portu `solarui/vendor/we10x-shell`, ikonlar `usr/share/icons/We10X` içinde |
| `blaze-icon-theme` (`Colloid-Grey`, `Colloid-Grey-Light`, `Colloid-Grey-Dark`) | https://github.com/vinceliuice/Colloid-icon-theme (`ceac6608ecd0e40025cbc2ebbd32bf0e0f4ebc6a`, `-t grey`) | GPL-3.0 | Bağımsız `blaze-icon-theme` noarch RPM'i olarak paketlenmektedir |
| `sddm`, `sddm-greeter-qt6` | https://github.com/sddm/sddm (0.21) | GPL-2.0+ | Doğrulanacak |
| `seatd`, `weston*` | https://sr.ht/~kennylevinsen/seatd, https://gitlab.freedesktop.org/wayland/weston | MIT | Doğrulanacak |
| `limine` | https://github.com/limine-bootloader/limine (12.9.0) | BSD-2-Clause | Resmi sürüm |
| `cliphist` | https://github.com/sentriz/cliphist | GPL-3.0 | Doğrulanacak |
| `protonup-qt` | https://github.com/DavidoTek/ProtonUp-Qt | GPL-3.0 | Doğrulanacak |
| Kitty | https://github.com/kovidgoyal/kitty | GPL-3.0 | Fedora paketinden |
| `blaze-bsm` (`bsm`, `bsmd`, `bsmlaunch`, `bsm-compositor`) — WSM portu | https://github.com/mxhm11cr/WSM (Apache-2.0); harici `reims-vgpu`/`metal2vulkan` (https://github.com/steelbrain/reims-vgpu, GPL-2.0-or-later OR LGPL-3.0-or-later) ve yamalar `solarui/crates/blaze-bsm/data/` | Apache-2.0 AND GPL-3.0-or-later (harici toolchain: GPL-2.0-or-later OR LGPL-3.0-or-later) | Kaynak `solarui/crates/blaze-bsm` içinde; Apple macOS / OpenCore dağıtıma dahil değildir |
| Anaconda WebUI masaüstü ön izleme görselleri (`usr/share/cockpit/anaconda-webui/previews/{gnome,kde,cosmic,cinnamon,xfce,sway}.jpg`) | Wikimedia Commons resmi/topluluk ekran görüntüleri (`GNOME 48.0 on GNOME OS (2).png`, `KDE Plasma 6.4.5 Light.png`, `COSMIC Epoch 1.0.0 alpha with apps.png`, `Fedora Linux 38 Cinnamon default desktop - English.png`, `XFCE 4.20.png`, `Sway 1.4 Window Manager.png`) | GPL / GPLv3 / CC BY-SA 4.0 | Çevrimdışı kurulum ön izlemeleri için 800px JPEG olarak sıkıştırılmıştır (`solarui.jpg`, `niri.jpg` ve OOBE kabuk ön izlemeleri 1. taraf BlazeOS yakalamalarıdır) |

## Bilinen risk / Known risk

Üçüncü taraf ikililerin bir kısmı Arch/CachyOS üzerinde derlenmiş görünmektedir (derleyici ve kütüphane dizeleri bunu gösteriyor). Fedora'da çalışmaları test edilmiştir, ancak **Fedora konteynerinde kaynaktan yeniden derleme** (RPM paketleme) tamamlanana kadar bu satırlar "Doğrulanacak" kalır. Bağımsız imza ve paket doğrulama adımları için ayrıca bkz. **[VERIFY.md](VERIFY.md)**.
