# SolarUI Ayarlari Yeni Nesil Tasarim ve Mimari Spesifikasyonu

**Tarih:** 2026-12-30  
**Hedef:** Blaze SolarEvolution 5.14.4 (`solarui/crates/solar-shell`, `solarui/crates/solar-common`)  
**Referans Konsept:** Konsept C — Blaze Hibrit (`ColorOS 17 Living Flow` + `Vivo OriginOS 6 Light & Shadow Space`)

## 1. Amac ve Problem Tanimi
Mevcut SolarUI Ayarlari penceresi eski/beta hissi veriyor:
- `StackTransitionType::None` (0ms sert gecis).
- 20 sekme olmasina ragmen arama cubugu (`Ctrl+K`), geri/ileri gecmisi ve hizli tema modu anahtari yok.
- Sol kenar cubugunda monokrom sembolik ikonlar ve duz `border-left: 2px` aktif cizgi var.
- Duz `.section-box` kutulari; hero kimlik/metrik kartlari, squircle ikon rozetleri, modern switch/slider ve kenar onay rozetleri eksik.
- `settings_gui.rs` icinde `5.12.9` surum dizesi sabit yazilmis (mevcut taban surum `5.14.4`).

## 2. Secilen Yaklasim ve Kapsam (Yaklasim 2 — Uctan Uca)
- **Secilen Yaklasim:** Moduler GTK4 + Cairo yenilemesi (`settings_design.rs` + `living_flow.rs` + `theme.rs` + `settings_gui.rs` + `display_settings_gui.rs` + `power_manager_gui.rs`).
- **Degerlendirilen Alternatifler:**
  - *Yaklasim 1 (Sadece CSS cilasi):* Hizli ama arama, squircle ikon rozetleri, hero bento satirlari ve geri/ileri gezinme eksik kalir.
  - *Yaklasim 3 (Sifirdan QML/Slint):* Mevcut 10.300 satirlik calisan GTK4 baglamalarini ve ortak `LiveLivingFlowTheme` senkronizasyonunu boler.
- **Kapsam:** Kabuk iskeleti + ortak bilesenler + tum 20 sekme (mevcut hicbir backend baglantisi, D-Bus/nmcli/bluetoothctl/timedatectl/niri-ipc cagrisi degistirilmeden veya sahte veriyle taklit edilmeden).

## 3. Tasarim Tokenlari ve Bilesenler
1. **`solar-common/src/theme.rs`:**
   - `StudioRadiusScale::Soft` -> `(24, 20, 14, 10, 14)` (Living Flow olcek oranlari korunarak `window >= card > control`).
2. **`solar-shell/src/living_flow.rs`:**
   - Koyu ve cam kartlarda ince ust kenar `specular rim` (`inset 0 1px 0`), ferah ic bosluklar.
   - Sol ray aktif hapinda sert `border-left: 2px` yerine yuzer buzlu cam/vurgu dolgu + yumusak rim kenarlik.
   - ColorOS 17 dolgun hap `switch` (aktifken vurgu dolgusu + golgeli beyaz topuz).
   - OriginOS 6 ince rayli, **ici bos beyaz merkezli vurgu halkali `scale` tutamaci** (slider).
   - `PerformanceTier::Legacy` tespit edildiginde `.lf-reduced-motion` ile gecis animasyonlari ve hover isik efektleri devre disi birakilir.
3. **`solar-shell/src/settings_design.rs` (Yeni Moduler Bilesen Kutuphanesi):**
   - `read_blaze_os_version()` — `/etc/os-release` `VERSION_ID` okur, yoksa `"5.14.4"` doner.
   - `is_legacy_tier_active()` — `PerformanceTier::Legacy` kontrolu (config + `HardwareDetector` uyumlu).
   - `SettingsPageMeta` + `build_squircle_badge()` — Tum 20 sekme icin Cairo ile cizilen canli degrade + ust specular yansimali ColorOS 17 squircle ikon rozetleri.
   - `SearchIndexItem` + `filter_search_items()` — Tum 20 sekme ve alt ayarlari kapsayan cift dilli (TR/EN) canli arama indeksi (`Ctrl+K`).
   - `build_page_hero_header()` — Cercevesiz OriginOS 6 baslik + 40px squircle ikon rozeti.
   - `build_system_hero_row()` — `Blaze SolarEvolution <surum>` hero kimlik karti (gercek `statvfs` `/` disk kullanim cubugu) + gercek `/proc/meminfo` ve `/proc/loadavg` verileriyle cizilen OriginOS 6 es merkezli halka gostergesi.
   - `attach_radial_hover_glow()` — ColorOS 17 dokunmatik/imlec isik halesi (`DrawingArea` overlay, yalnizca pointer hareketinde cizim, `Legacy` modunda kapali).
   - `build_quick_mode_segment()` — Ust cubukta canli `Koyu | Cam | Acik` (`Dark | Glass | Light`) hizli tema modu secici.
4. **Kabuk ve 20 Sekme Guncellemesi:**
   - Ust cubukta `Ctrl+K` canli arama cubugu (klavye ok tuslari + Enter + Escape destekli popover sonuc listesi), `FluidCloud` durum hapi, `Koyu | Cam | Acik` hizli secici ve sembolik pencere butonlari.
   - Sayfa degisimlerinde `StackTransitionType::Crossfade` (190ms; `Legacy` profilde `None` / 0ms).
   - Breadcrumb + Geri/Ileri gezinme dugmeleri (`Alt+Left` / `Alt+Right`).
   - Sol ray alt kisminda `TR / EN` secici ve dinamik surum etiketi.
   - `personalize_tab` ve `about_tab`: Konsept C Hero Bento satiri + dinamik `/etc/os-release` surum.
   - `display_settings_gui.rs` ve `power_manager_gui.rs`: `build_page_hero_header` ve Living Flow token uyumu.
   - Diger tum sekmeler (`solarwallpaper`, `sddm`, `clock`, `taskbar`, `shell`, `caelestia`, `noctalia`, `lock_motion`, `wifi`, `bluetooth`, `datetime`, `perf`, `health`, `omnibar`, `magic-pointer`, `hud`): `build_page_header` uzerinden otomatik squircle hero baslik + yukseltilmis cam kart/switch/slider/buton dili + `Ctrl+K` arama indekslemesi.

## 4. Degismezler ve Risk Kontrolleri
- Hicbir `/home/<kullanici>` sabit yolu eklenmez.
- Hicbir sahte/mock veri gosterilmez; `/proc/meminfo`, `/proc/loadavg`, `statvfs` ve `/etc/os-release` gercek sistem verisi okur, okunamazsa durustce `"—"` gosterir.
- `Legacy` donanim profilinde animasyonlar ve hover isik katmani kapanir (AGENTS.md Kural 6).
- `power_manager_gui.rs` CSS kurallari `BlazeAppearanceConfig` tema renkleriyle senkron kalir; Koyu/Acik/Cam gecisinde kirilmaz.
- Tum mevcut `cargo test` birim testleri korunur; yeni `settings_design` birim testleri eklenir.

## 5. Dogrulama Plani
- `cargo test -p solar-common` ve `cargo test -p solar-shell --bin solar-shell` (veya ilgili test hedefleri) + `cargo build -p solar-shell`.
- `trust-reviewer` ile salt okunur denetim.
- Kullanici su an uzaktan bagli oldugu ve canli QEMU / masaustu goruntulemesi burada kosulamadigi icin canli gorsel dogrulama raporunda durustce `UNVERIFIED` (evde / QEMU'da dogrulanacak) olarak isaretlenecektir.
