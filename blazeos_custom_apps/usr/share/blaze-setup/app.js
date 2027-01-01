/* ==========================================================================
   BlazeOS Apple-Style "Hello" Setup Assistant Logic
   Strict Zero Emojis • Native macOS Monterey / Sonoma Design Language
   Web Animations API Cursive Handwriting • Live Shell Previews • Keybind Presets
   ========================================================================== */

document.addEventListener("DOMContentLoaded", () => {
    if (window.location.search && window.location.search.includes("boot=")) {
        try {
            window.history.replaceState({}, "", "/index.html");
        } catch (_) {}
    }
    // ── 1. State Management & Translations ────────────────────────────────
    let currentWordIndex = 0;
    let isWizardActive = false;
    let currentSlide = 0;
    const totalSlides = 6;
    let wordTimer = null;
    let currentLang = "tr";
    let keybindManuallyChosen = false;

    const OOBE_I18N = {
        tr: {
            hello_prompt: "Hazırsan başlayalım — bir tuşa bas veya tıkla",
            slide0_title: "Hoş geldin! Hangi dilde devam edelim?",
            slide0_subtitle: "BlazeOS'u senin dilin ve klavye düzeninle hazırlayalım. Merak etme, istediğin zaman Sistem Ayarları'ndan değiştirebilirsin.",
            kb_tr_desc: "Q Klavye Düzeni",
            kb_trf_desc: "F Klavye Düzeni",
            kb_en_desc: "US Standard QWERTY",
            kb_de_desc: "Standard QWERTZ",
            kb_fr_desc: "Standard AZERTY",
            kb_test_label: "Klavyeni hemen deneyebilirsin:",
            kb_test_ph: "Bir şeyler yazıp tuşları test et: ğüşıöç 123 !?@",
            kb_applied_ph: "Klavye ({0}) hazır. Hemen dene: ğüşıöç 123 !?@",
            slide1_title: "Hadi internete bağlanalım",
            slide1_subtitle: "Güncellemeleri ve sürücüleri kolayca alabilmen için bir ağ seçebilir ya da şimdilik çevrimdışı devam edebilirsin.",
            net_scanning: "Etraftaki ağlara bakıyoruz...",
            net_offline_title: "Şimdilik internet olmadan devam et",
            net_offline_desc: "Kurulumu tamamen yerel ve çevrimdışı tamamlayabilirsin. Masaüstüne geçince tek tıkla bağlanırsın.",
            btn_refresh_network: "Ağları Yenile",
            net_no_active: "Aktif ağ bağlantısı görünmüyor",
            net_no_active_desc: "Kablo veya kablosuz ağ henüz bağlı değil — sorun değil, çevrimdışı devam edebilirsin",
            net_offline_badge: "Çevrimdışı",
            net_wifi_label: "Kablosuz (Wi-Fi)",
            net_eth_label: "Kablolu Bağlantı (Ethernet)",
            net_connected_badge: "Bağlandı",
            net_disconnected_badge: "Bağlı Değil",
            net_scan_error: "Ağ taraması tamamlanamadı",
            net_scan_error_desc: "İstersen yenileyebilir ya da çevrimdışı devam edebilirsin",
            net_error_badge: "Uyarı",
            slide2_title: "Seni biraz tanıyalım",
            slide2_subtitle: "Bilgisayarın seni adınla karşılasın ve dosyaların sana özel kalsın diye hesabını oluşturalım.",
            field_fullname: "Adın soyadın:",
            ph_fullname: "Ad ve Soyad",
            field_username: "Kullanıcı adı:",
            ph_username: "kullanıcı adı",
            hint_username: "Kişisel klasörün bu adla oluşturulacak.",
            field_hostname: "Bilgisayar adı:",
            hint_hostname: "Yerel ağda ve terminalde bu isimle görünürsün.",
            field_password: "Parola:",
            ph_password: "yeni parola",
            ph_password_confirm: "tekrar yaz",
            hint_pass_match: "Harika, parolalar birebir eşleşiyor.",
            hint_pass_mismatch: "Parolalar eşleşmiyor, tekrar kontrol eder misin?",
            hint_pass_set: "Akılda kalıcı ama güçlü bir parola seç.",
            field_root_password: "Root parolası:",
            ph_root_password: "isteğe bağlı",
            ph_root_password_confirm: "doğrula",
            hint_root_password: "Boş bırakırsan root hesabı güvende kalmak için kilitli durur (sudo yetkin çalışmaya devam eder).",
            alert_root_pass_mismatch: "Root parolaları eşleşmiyor, lütfen tekrar kontrol et.",
            wifi_connect: "Bağlan",
            wifi_connecting: "Bağlanıyor...",
            wifi_pass_ph: "Wi-Fi parolası",
            wifi_open: "Açık Ağ",
            wifi_secured: "Şifreli",
            field_hint: "İpucu:",
            ph_hint: "isteğe bağlı",
            avatar_label: "Profil Simgesi",
            chk_admin_label: "Bu hesabın bilgisayarı yönetmesine izin ver (sudo yetkisi)",
            chk_autologin_label: "Açılışta parola sormadan doğrudan oturum aç",
            slide3_title: "Masaüstün nasıl görünsün?",
            slide3_subtitle: "Beş farklı SolarUI kabuğundan sana en yakın geleni seç — tıkladıkça sol tarafta gerçek görünümünü inceleyebilirsin.",
            shell_section_label: "SolarUI Kabuğu Seç:",
            preview_live_label: "Canlı Ön İzleme",
            badge_recommended: "ÖNERİLEN",
            badge_win_switchers: "WINDOWS'TAN GEÇENLER İÇİN",
            badge_artistic: "STİL & ANİMASYON",
            badge_m3: "MATERIAL 3",
            badge_island: "DİNAMİK ADA",
            shell_noctalia_desc: "Hafif, ultra akıcı ve modern stok Wayland masaüstü deneyimi. Kararlı performans ve düşük bellek tüketimi.",
            shell_caelestia_desc: "Sol kenar çubuğu, zengin animasyonlar ve derinlemesine özelleştirilebilen QML bileşenleri.",
            shell_end4_desc: "Material 3 Expressive tasarımı, şık saat widget'ı ve üretkenlik odaklı yan paneller.",
            shell_ii_desc: "Dinamik ada, Material 3 akıcı paneller ve özel ikon paketiyle modernize edilmiş Niri kabuğu.",
            shell_we10x_desc: "Alt görev çubuğu, Başlat menüsü, masaüstü simgeleri ve Aero Snap ile sıfır yabancılık sunan klasik düzen.",
            chips_noctalia: "Üst Çubuk|Düşük RAM|Stok Deneyim",
            chips_caelestia: "Sol Kenar Çubuğu|Akıcı Animasyon|Özel QML",
            chips_end4: "Material 3|Saat Widget'ı|Üretkenlik",
            chips_ii: "Dinamik Ada|Hızlı Paneller|Özel İkonlar",
            chips_we10x: "Alt Görev Çubuğu|Başlat Menüsü|Aero Snap",
            color_mode_label: "Renk Modu:",
            mode_light: "Açık",
            mode_dark: "Koyu",
            mode_auto: "Otomatik",
            appearance_info: "SolarUI, GTK/Qt uygulamaları ve giriş ekranına anında uygulanır.",
            slide4_kb_title: "Klavye kısayolların nasıl olsun?",
            slide4_kb_subtitle: "Alıştığın tuş kombinasyonlarından vazgeçmene gerek yok. Sana en doğal gelen düzeni seç, biz tüm Niri kısayollarını hazırlayalım.",
            kb_preset_blazeos_title: "BlazeOS Varsayılan",
            kb_preset_blazeos_desc: "Stok SolarUI & Niri deneyimi: Super+R başlatıcı, Super+Space Omnibar, Super+Oklar pencere gezintisi.",
            kb_preset_windows_title: "Windows Alışkanlığı",
            kb_badge_win_tap: "TEK SUPER TUŞU",
            kb_preset_windows_desc: "Yalnızca Super (Win) tuşu ile arama/başlatıcı, Alt+F4 kapat, Win+E dosyalar, Win+Oklar Aero Snap, Win+Shift+S ekran alıntısı.",
            kb_preset_hyprland_title: "Hyprland / CachyOS / End-4",
            kb_badge_hypr: "TILING + VIM",
            kb_preset_hyprland_desc: "Super+Q/C kapat, Super+H/J/K/L odaklan, Super+V yüzer mod, Super+F tam ekran, Super+1..9 ve Shift+1..9 masaüstü taşıma.",
            kb_preset_macos_title: "macOS Alışkanlığı",
            kb_badge_mac: "SPOTLIGHT",
            kb_preset_macos_desc: "Super+Space Spotlight/Omnibar, Super+Q/W kapat, Ctrl+Yukarı Mission Control, Super+Shift+3/4 ekran görüntüsü.",
            kb_preset_gnome_title: "Klasik Linux (GNOME / KDE)",
            kb_badge_linux: "KLASİK",
            kb_preset_gnome_desc: "Tek Super tuşu ile menü, Ctrl+Alt+T terminal, Alt+F4 kapat, Super+Sol/Sağ yasla, Super+PageUp/Down masaüstleri.",
            kb_cheatsheet_sub: "Öne çıkan kısayollar",
            kb_customize_hint: "İstediğin herhangi bir kısayolu daha sonra SolarUI Kısayol Merkezi'nden tek tıkla özelleştirebilirsin.",
            kb_we10x_auto_hint: "We10X seçtiğin için Windows kısayollarını senin için öne çıkardık — dilersen başka bir düzen seçebilirsin.",
            kb_act_launcher: "Uygulama Arama / Başlatıcı",
            kb_act_omnibar: "Hızlı Arama / Omnibar",
            kb_act_terminal: "Terminal",
            kb_act_files: "Dosya Yöneticisi",
            kb_act_close: "Pencereyi Kapat",
            kb_act_window: "Pencere Yerleşimi",
            kb_act_focus: "Pencere Odaklama",
            kb_act_overview: "Genel Bakış / Pencere Geçişi",
            kb_act_workspaces: "Çalışma Alanları",
            kb_act_screenshot: "Ekran Görüntüsü",
            kb_act_lock: "Ekranı Kilitle",
            kb_key_arrows: "Oklar",
            kb_key_lr: "Sol/Sağ",
            kb_key_up: "Yukarı",
            kb_key_lrup: "Sol/Sağ/Yukarı",
            shell_noctalia_name: "Noctalia (Stok)",
            chk_legal_label: "BlazeOS'un bağımsız açık kaynak yazılım olarak GNU GPL-3.0 (\"OLDUĞU GİBİ / AS IS\") koşullarıyla sunulduğunu, varsayılan olarak sistem telemetrisi toplamadığını ve isteğe bağlı bulut yapay zeka özelliklerinin ayrı KVKK onayına tabi olduğunu okudum (blazeos.com.tr/privacy · /terms).",
            alert_legal_required: "Masaüstüne geçmeden önce açık kaynak lisans ve gizlilik bildirimini onaylaman gerekiyor.",
            slide5_title: "BlazeOS senin için hazırlanıyor",
            slide5_subtitle: "Son dokunuşları yapıyoruz — birkaç saniye içinde yepyeni masaüstünle buluşacaksın.",
            task_keymap: "Dil ve klavye düzenin ayarlanıyor",
            task_network: "Ağ bağlantın ve sistem saati kontrol ediliyor",
            task_user: "Kişisel hesabın ve şifrelemen oluşturuluyor",
            task_appearance: "Masaüstü kabuğun, teman ve kısayolların kaydediliyor",
            task_finalize: "Her şey son kez doğrulanıyor ve oturumun açılıyor",
            badge_pending: "[BEKLİYOR]",
            badge_active: "[İŞLENİYOR]",
            badge_done: "[TAMAMLANDI]",
            badge_error: "[HATA]",
            btn_back: "Geri",
            btn_next: "Devam Et",
            btn_finish: "Masaüstümü Hazırla",
            btn_start: "Hazırlanıyor",
            btn_launch_desktop: "Masaüstüne Geç",
            alert_invalid_user: "Lütfen harfle başlayan geçerli bir kullanıcı adı gir.",
            alert_invalid_host: "Lütfen yalnızca harf, rakam ve tire içeren bir bilgisayar adı gir.",
            alert_empty_pass: "Güvenliğin için boş parola kullanılamaz — lütfen bir parola belirle.",
            alert_pass_mismatch: "Girdiğin parolalar eşleşmiyor, lütfen tekrar kontrol et."
        },
        en: {
            hello_prompt: "Ready when you are — press any key or click to begin",
            slide0_title: "Welcome! Which language feels like home?",
            slide0_subtitle: "Let's set up BlazeOS in your preferred language and keyboard layout. You can always change this later in Settings.",
            kb_tr_desc: "Turkish Q Layout",
            kb_trf_desc: "Turkish F Layout",
            kb_en_desc: "US Standard QWERTY",
            kb_de_desc: "Standard QWERTZ",
            kb_fr_desc: "Standard AZERTY",
            kb_test_label: "Try your keyboard right here:",
            kb_test_ph: "Type anything to test your keys: abc 123 !?@",
            kb_applied_ph: "Keyboard ({0}) is ready. Try typing: abc 123 !?@",
            slide1_title: "Let's get you online",
            slide1_subtitle: "Connect to a network for updates and drivers, or simply continue offline and connect whenever you like.",
            net_scanning: "Looking for nearby networks...",
            net_offline_title: "Continue offline for now",
            net_offline_desc: "Finish setup completely locally. You can connect to Wi-Fi right from your desktop anytime.",
            btn_refresh_network: "Refresh Networks",
            net_no_active: "No active network found",
            net_no_active_desc: "No wired or wireless connection yet — no worries, offline setup works great",
            net_offline_badge: "Offline",
            net_wifi_label: "Wireless (Wi-Fi)",
            net_eth_label: "Wired Connection (Ethernet)",
            net_connected_badge: "Connected",
            net_disconnected_badge: "Not Connected",
            net_scan_error: "Could not scan networks",
            net_scan_error_desc: "You can try refreshing or continue offline",
            net_error_badge: "Notice",
            slide2_title: "Tell us a little about you",
            slide2_subtitle: "Create your personal account so BlazeOS greets you by name and keeps your files safe.",
            field_fullname: "Full name:",
            ph_fullname: "Your Name",
            field_username: "Username:",
            ph_username: "username",
            hint_username: "Your personal home folder will use this name.",
            field_hostname: "Computer name:",
            hint_hostname: "How this machine appears on your local network and terminal.",
            field_password: "Password:",
            ph_password: "new password",
            ph_password_confirm: "type again",
            hint_pass_match: "Great, your passwords match.",
            hint_pass_mismatch: "Those passwords don't match yet.",
            hint_pass_set: "Pick a memorable, strong password.",
            field_root_password: "Root password:",
            ph_root_password: "optional",
            ph_root_password_confirm: "verify",
            hint_root_password: "Leave blank to keep root safely locked (your sudo access works right away).",
            alert_root_pass_mismatch: "Root passwords do not match.",
            wifi_connect: "Connect",
            wifi_connecting: "Connecting...",
            wifi_pass_ph: "Wi-Fi password",
            wifi_open: "Open",
            wifi_secured: "Secured",
            field_hint: "Hint:",
            ph_hint: "optional",
            avatar_label: "Profile Icon",
            chk_admin_label: "Let this account manage the computer (sudo privileges)",
            chk_autologin_label: "Sign in automatically when starting up",
            slide3_title: "Make your desktop feel yours",
            slide3_subtitle: "Pick from five SolarUI shells — click any option to preview how it really looks on the left.",
            shell_section_label: "Choose your SolarUI shell:",
            preview_live_label: "Live Preview",
            badge_recommended: "RECOMMENDED",
            badge_win_switchers: "FOR WINDOWS SWITCHERS",
            badge_artistic: "STYLE & MOTION",
            badge_m3: "MATERIAL 3",
            badge_island: "DYNAMIC ISLAND",
            shell_noctalia_desc: "Lightweight, silky-smooth modern stock Wayland shell. Rock-solid speed with low memory usage.",
            shell_caelestia_desc: "Left sidebar, fluid animations, and deeply customizable QML interface components.",
            shell_end4_desc: "Material 3 Expressive design, signature clock widget, and productivity-first side panels.",
            shell_ii_desc: "Modernized Niri shell with Dynamic Island, fluid Material 3 panels, and custom icon pack.",
            shell_we10x_desc: "Familiar classic layout with bottom taskbar, Start menu, desktop icons, and Aero Snap.",
            chips_noctalia: "Top Bar|Low RAM|Stock Experience",
            chips_caelestia: "Left Sidebar|Rich Motion|Custom QML",
            chips_end4: "Material 3|Clock Widget|Productivity",
            chips_ii: "Dynamic Island|Fluid Panels|Custom Icons",
            chips_we10x: "Bottom Taskbar|Start Menu|Aero Snap",
            color_mode_label: "Color Mode:",
            mode_light: "Light",
            mode_dark: "Dark",
            mode_auto: "Auto",
            appearance_info: "Applied seamlessly across SolarUI, GTK/Qt apps, and the login screen.",
            slide4_kb_title: "Pick your keyboard shortcuts",
            slide4_kb_subtitle: "No need to relearn muscle memory. Pick the style you already love and we'll configure Niri for you.",
            kb_preset_blazeos_title: "BlazeOS Default",
            kb_preset_blazeos_desc: "Stock SolarUI & Niri shortcuts: Super+R launcher, Super+Space Omnibar, Super+Arrows focus.",
            kb_preset_windows_title: "Windows Style",
            kb_badge_win_tap: "LONE SUPER KEY",
            kb_preset_windows_desc: "Press Super (Win) alone for app search, Alt+F4 close, Win+E files, Win+Arrows Aero Snap, Win+Shift+S snip.",
            kb_preset_hyprland_title: "Hyprland / CachyOS / End-4",
            kb_badge_hypr: "TILING + VIM",
            kb_preset_hyprland_desc: "Super+Q/C close, Super+H/J/K/L focus, Super+V float, Super+F fullscreen, Super+1..9 workspaces.",
            kb_preset_macos_title: "macOS Style",
            kb_badge_mac: "SPOTLIGHT",
            kb_preset_macos_desc: "Super+Space Spotlight/Omnibar, Super+Q/W close, Ctrl+Up Mission Control, Super+Shift+3/4 screenshots.",
            kb_preset_gnome_title: "Classic Linux (GNOME / KDE)",
            kb_badge_linux: "CLASSIC",
            kb_preset_gnome_desc: "Lone Super key menu, Ctrl+Alt+T terminal, Alt+F4 close, Super+Left/Right snap, Super+PageUp/Down workspaces.",
            kb_cheatsheet_sub: "Key shortcuts at a glance",
            kb_customize_hint: "You can tweak any shortcut later from the SolarUI Shortcuts Center.",
            kb_we10x_auto_hint: "We pre-selected Windows shortcuts to pair with We10X — feel free to pick any preset you prefer.",
            kb_act_launcher: "App Search / Launcher",
            kb_act_omnibar: "Quick Search / Omnibar",
            kb_act_terminal: "Terminal",
            kb_act_files: "File Manager",
            kb_act_close: "Close Window",
            kb_act_window: "Window Placement",
            kb_act_focus: "Window Focus",
            kb_act_overview: "Overview / Window Switcher",
            kb_act_workspaces: "Workspaces",
            kb_act_screenshot: "Screenshot",
            kb_act_lock: "Lock Screen",
            kb_key_arrows: "Arrows",
            kb_key_lr: "Left/Right",
            kb_key_up: "Up",
            kb_key_lrup: "Left/Right/Up",
            shell_noctalia_name: "Noctalia (Stock)",
            chk_legal_label: "I acknowledge that BlazeOS is independent open-source software provided 'AS IS' under GNU GPL-3.0, collects zero OS telemetry by default, and requires separate KVKK/privacy consent before enabling optional cloud AI features (blazeos.com.tr/privacy · /terms).",
            alert_legal_required: "Please confirm the open-source license and privacy notice before finishing setup.",
            slide5_title: "Getting BlazeOS ready for you",
            slide5_subtitle: "Putting the finishing touches in place — your new desktop will be ready in just a few moments.",
            task_keymap: "Setting up your language and keyboard",
            task_network: "Checking network and system clock",
            task_user: "Creating your personal account securely",
            task_appearance: "Applying your shell, theme, and shortcut preset",
            task_finalize: "Finalizing everything and preparing your session",
            badge_pending: "[PENDING]",
            badge_active: "[IN PROGRESS]",
            badge_done: "[DONE]",
            badge_error: "[ERROR]",
            btn_back: "Back",
            btn_next: "Continue",
            btn_finish: "Prepare My Desktop",
            btn_start: "Preparing",
            btn_launch_desktop: "Enter Desktop",
            alert_invalid_user: "Please enter a valid username starting with a letter.",
            alert_invalid_host: "Please enter a valid computer name (letters, digits, and hyphens).",
            alert_empty_pass: "Please set a password to keep your account protected.",
            alert_pass_mismatch: "The passwords you entered do not match. Please double-check."
        },
        de: {
            hello_prompt: "Bereit zum Start — Taste drücken oder klicken",
            slide0_title: "Willkommen! Welche Sprache passt zu dir?",
            slide0_subtitle: "Wir richten BlazeOS direkt in deiner Sprache und Tastaturbelegung ein. Später jederzeit änderbar.",
            kb_tr_desc: "Türkisches Q-Layout",
            kb_trf_desc: "Türkisches F-Layout",
            kb_en_desc: "US-Standard QWERTY",
            kb_de_desc: "Standard QWERTZ",
            kb_fr_desc: "Standard AZERTY",
            kb_test_label: "Tastatur direkt ausprobieren:",
            kb_test_ph: "Teste deine Tasten hier: äöüß 123 !?@",
            kb_applied_ph: "Tastatur ({0}) aktiv. Probier es aus: äöüß 123 !?@",
            slide1_title: "Verbinden wir dich mit dem Netz",
            slide1_subtitle: "Verbinde dich für Updates und Treiber oder mach einfach offline weiter — ganz wie du möchtest.",
            net_scanning: "Suche nach Netzwerken...",
            net_offline_title: "Vorerst ohne Internet fortfahren",
            net_offline_desc: "Schließe die Einrichtung komplett lokal ab. WLAN kannst du später direkt auf dem Desktop verbinden.",
            btn_refresh_network: "Netzwerke aktualisieren",
            net_no_active: "Kein aktives Netzwerk gefunden",
            net_no_active_desc: "Noch keine Verbindung erkannt — offline fortfahren funktioniert problemlos",
            net_offline_badge: "Offline",
            net_wifi_label: "WLAN (Wi-Fi)",
            net_eth_label: "Kabelgebunden (Ethernet)",
            net_connected_badge: "Verbunden",
            net_disconnected_badge: "Nicht verbunden",
            net_scan_error: "Netzwerksuche fehlgeschlagen",
            net_scan_error_desc: "Du kannst erneut suchen oder offline fortfahren",
            net_error_badge: "Hinweis",
            slide2_title: "Erzähl uns kurz, wer du bist",
            slide2_subtitle: "Erstelle dein persönliches Konto, damit BlazeOS dich begrüßen und deine Dateien schützen kann.",
            field_fullname: "Vollständiger Name:",
            ph_fullname: "Vor- und Nachname",
            field_username: "Kontoname:",
            ph_username: "benutzername",
            hint_username: "Dies wird der Name deines Home-Ordners.",
            field_hostname: "Computername:",
            hint_hostname: "Im Netzwerk und Terminal sichtbarer Name.",
            field_password: "Passwort:",
            ph_password: "neues passwort",
            ph_password_confirm: "bestätigen",
            hint_pass_match: "Super, die Passwörter stimmen überein.",
            hint_pass_mismatch: "Passwörter stimmen noch nicht überein!",
            hint_pass_set: "Wähle ein sicheres Passwort.",
            field_root_password: "Root-Passwort:",
            ph_root_password: "optional",
            ph_root_password_confirm: "bestätigen",
            hint_root_password: "Wenn leer, bleibt Root sicher gesperrt (sudo bleibt aktiv).",
            alert_root_pass_mismatch: "Root-Passwörter stimmen nicht überein.",
            wifi_connect: "Verbinden",
            wifi_connecting: "Verbinde...",
            wifi_pass_ph: "WLAN-Passwort",
            wifi_open: "Offen",
            wifi_secured: "Gesichert",
            field_hint: "Hinweis:",
            ph_hint: "optional",
            avatar_label: "Profilsymbol",
            chk_admin_label: "Diesem Benutzer Administratorrechte erteilen (sudo)",
            chk_autologin_label: "Beim Hochfahren automatisch anmelden",
            slide3_title: "Wie soll dein Desktop aussehen?",
            slide3_subtitle: "Wähle aus fünf SolarUI-Oberflächen — links siehst du sofort die echte Vorschau.",
            shell_section_label: "SolarUI-Oberfläche:",
            preview_live_label: "Live-Vorschau",
            badge_recommended: "EMPFOHLEN",
            badge_win_switchers: "FÜR WINDOWS-UMSTEIGER",
            shell_noctalia_desc: "Leichte, extrem flüssige moderne Wayland-Oberfläche mit geringem Speicherbedarf.",
            shell_caelestia_desc: "Seitenleiste, reichhaltige Animationen und anpassbare QML-Komponenten.",
            shell_end4_desc: "Material 3 Expressive Design mit eleganter Uhr und Produktivitäts-Seitenleisten.",
            shell_ii_desc: "Modernisierte Niri-Oberfläche mit Dynamic Island, Material-3-Panels und eigenem Icon-Paket.",
            shell_we10x_desc: "Vertrautes klassisches Layout mit Taskleiste, Startmenü, Desktop-Symbolen und Aero Snap.",
            color_mode_label: "Farbmodus:",
            mode_light: "Hell",
            mode_dark: "Dunkel",
            mode_auto: "Automatisch",
            appearance_info: "Gilt direkt für SolarUI, GTK/Qt und den Anmeldebildschirm.",
            slide4_kb_title: "Welche Tastenkürzel magst du?",
            slide4_kb_subtitle: "Behalte deine gewohnten Shortcuts — wähle einfach dein bevorzugtes Schema.",
            kb_preset_blazeos_title: "BlazeOS Standard",
            kb_preset_windows_title: "Windows-Gewohnheit",
            kb_preset_hyprland_title: "Hyprland / CachyOS / End-4",
            kb_preset_macos_title: "macOS-Stil",
            kb_preset_gnome_title: "Klassisches Linux (GNOME / KDE)",
            kb_cheatsheet_sub: "Wichtigste Tastenkürzel",
            kb_customize_hint: "Jedes Kürzel lässt sich später im SolarUI-Kürzelzentrum anpassen.",
            kb_key_arrows: "Pfeiltasten",
            kb_key_lr: "Links/Rechts",
            kb_key_up: "Hoch",
            kb_key_lrup: "Links/Rechts/Hoch",
            shell_noctalia_name: "Noctalia (Standard)",
            slide5_title: "BlazeOS wird für dich vorbereitet",
            slide5_subtitle: "Noch ein kurzer Moment — dein neuer Desktop ist gleich startklar.",
            task_keymap: "Sprache und Tastatur werden eingerichtet",
            task_network: "Netzwerk und Uhrzeit werden geprüft",
            task_user: "Dein Benutzerkonto wird erstellt",
            task_appearance: "Oberfläche, Design und Tastenkürzel werden gespeichert",
            task_finalize: "Einrichtung wird abgeschlossen",
            badge_pending: "[WARTEND]",
            badge_active: "[IN ARBEIT]",
            badge_done: "[FERTIG]",
            badge_error: "[FEHLER]",
            btn_back: "Zurück",
            btn_next: "Weiter",
            btn_finish: "Desktop vorbereiten",
            btn_start: "Startet",
            btn_launch_desktop: "Zum Desktop",
            alert_invalid_user: "Bitte gültigen Kontonamen eingeben.",
            alert_pass_mismatch: "Passwörter stimmen nicht überein."
        },
        fr: {
            hello_prompt: "Prêt à commencer — appuyez sur une touche ou cliquez",
            slide0_title: "Bienvenue ! Quelle langue préférez-vous ?",
            slide0_subtitle: "Préparons BlazeOS dans votre langue et votre disposition clavier. Vous pourrez changer cela plus tard.",
            kb_tr_desc: "Disposition Turc Q",
            kb_trf_desc: "Disposition Turc F",
            kb_en_desc: "Standard US QWERTY",
            kb_de_desc: "Standard QWERTZ",
            kb_fr_desc: "Standard AZERTY",
            kb_test_label: "Testez votre clavier ici :",
            kb_test_ph: "Essayez vos touches : éèàç 123 !?@",
            kb_applied_ph: "Clavier ({0}) prêt. Essayez : éèàç 123 !?@",
            slide1_title: "Connectons-vous au réseau",
            slide1_subtitle: "Connectez-vous pour les mises à jour et pilotes, ou continuez hors-ligne en toute simplicité.",
            net_scanning: "Recherche des réseaux à proximité...",
            net_offline_title: "Continuer sans Internet pour l'instant",
            net_offline_desc: "Terminez l'installation localement. Vous pourrez vous connecter depuis le bureau ensuite.",
            btn_refresh_network: "Actualiser les réseaux",
            net_no_active: "Aucune interface active",
            net_no_active_desc: "Aucun réseau détecté — vous pouvez continuer hors-ligne",
            net_offline_badge: "Hors-ligne",
            net_wifi_label: "Sans fil (Wi-Fi)",
            net_eth_label: "Connexion filaire (Ethernet)",
            net_connected_badge: "Connecté",
            net_disconnected_badge: "Non connecté",
            net_scan_error: "Échec de l'analyse",
            net_scan_error_desc: "Réessayez ou continuez hors-ligne",
            net_error_badge: "Info",
            slide2_title: "Faisons connaissance",
            slide2_subtitle: "Créez votre compte personnel pour retrouver votre espace et protéger vos fichiers.",
            field_fullname: "Nom complet :",
            ph_fullname: "Prénom et Nom",
            field_username: "Nom de compte :",
            ph_username: "identifiant",
            hint_username: "Ce sera le nom de votre dossier personnel.",
            field_hostname: "Nom de l'ordinateur :",
            hint_hostname: "Nom affiché sur le réseau et dans le terminal.",
            field_password: "Mot de passe :",
            ph_password: "nouveau mot de passe",
            ph_password_confirm: "confirmer",
            hint_pass_match: "Parfait, les mots de passe correspondent.",
            hint_pass_mismatch: "Les mots de passe ne correspondent pas !",
            hint_pass_set: "Choisissez un mot de passe sûr.",
            field_root_password: "Mot de passe root :",
            ph_root_password: "facultatif",
            ph_root_password_confirm: "confirmer",
            hint_root_password: "Si laissé vide, le compte root reste verrouillé par sécurité (sudo reste actif).",
            alert_root_pass_mismatch: "Les mots de passe root ne correspondent pas.",
            wifi_connect: "Connecter",
            wifi_connecting: "Connexion...",
            wifi_pass_ph: "Mot de passe Wi-Fi",
            wifi_open: "Ouvert",
            wifi_secured: "Sécurisé",
            field_hint: "Indice :",
            ph_hint: "facultatif",
            avatar_label: "Icône de profil",
            chk_admin_label: "Autoriser cet utilisateur à administrer cet ordinateur (sudo)",
            chk_autologin_label: "Connexion automatique au démarrage",
            slide3_title: "Personnalisez votre bureau",
            slide3_subtitle: "Choisissez parmi cinq interfaces SolarUI — cliquez pour voir l'aperçu réel à gauche.",
            shell_section_label: "Interface SolarUI :",
            preview_live_label: "Aperçu réel",
            badge_recommended: "RECOMMANDÉ",
            badge_win_switchers: "POUR UTILISATEURS WINDOWS",
            shell_noctalia_desc: "Léger, ultra fluide et moderne sous Wayland.",
            shell_caelestia_desc: "Barre latérale, animations riches et composants QML personnalisables.",
            shell_end4_desc: "Design Material 3 Expressive, horloge élégante et panneaux productifs.",
            shell_ii_desc: "Interface Niri modernisée avec Dynamic Island, panneaux Material 3 fluides et pack d'icônes dédié.",
            shell_we10x_desc: "Disposition classique familière avec barre des tâches, menu Démarrer, icônes du bureau et Aero Snap.",
            color_mode_label: "Mode Couleur :",
            mode_light: "Clair",
            mode_dark: "Sombre",
            mode_auto: "Automatique",
            appearance_info: "S'applique à SolarUI, GTK/Qt et à l'écran de connexion.",
            slide4_kb_title: "Choisissez vos raccourcis clavier",
            slide4_kb_subtitle: "Gardez vos habitudes Windows, Hyprland, macOS ou Linux classique dès la première seconde.",
            kb_preset_blazeos_title: "BlazeOS par défaut",
            kb_preset_windows_title: "Style Windows",
            kb_preset_hyprland_title: "Hyprland / CachyOS / End-4",
            kb_preset_macos_title: "Style macOS",
            kb_preset_gnome_title: "Linux classique (GNOME / KDE)",
            kb_cheatsheet_sub: "Raccourcis principaux",
            kb_customize_hint: "Modifiable à tout moment dans le centre de raccourcis SolarUI.",
            kb_key_arrows: "Flèches",
            kb_key_lr: "Gauche/Droite",
            kb_key_up: "Haut",
            kb_key_lrup: "Gauche/Droite/Haut",
            shell_noctalia_name: "Noctalia (Défaut)",
            slide5_title: "Préparation de votre BlazeOS",
            slide5_subtitle: "Derniers réglages en cours — votre nouveau bureau arrive dans quelques secondes.",
            task_keymap: "Configuration de la langue et du clavier",
            task_network: "Vérification du réseau et de l'heure",
            task_user: "Création de votre compte personnel",
            task_appearance: "Application du bureau, du thème et des raccourcis",
            task_finalize: "Finalisation de votre session",
            badge_pending: "[EN ATTENTE]",
            badge_active: "[EN COURS]",
            badge_done: "[TERMINÉ]",
            badge_error: "[ERREUR]",
            btn_back: "Retour",
            btn_next: "Continuer",
            btn_finish: "Préparer mon bureau",
            btn_start: "Démarrer",
            btn_launch_desktop: "Ouvrir le bureau",
            alert_invalid_user: "Veuillez entrer un nom de compte valide.",
            alert_pass_mismatch: "Les mots de passe ne correspondent pas."
        },
        es: {
            badge_recommended: "RECOMENDADO",
            badge_win_switchers: "PARA USUARIOS DE WINDOWS",
            shell_ii_desc: "Interfaz Niri modernizada con Dynamic Island, paneles Material 3 y paquete de iconos propio.",
            shell_we10x_desc: "Diseño clásico familiar con barra de tareas, menú Inicio, iconos de escritorio y Aero Snap."
        },
        it: {
            badge_recommended: "CONSIGLIATO",
            badge_win_switchers: "PER CHI VIENE DA WINDOWS",
            shell_ii_desc: "Shell Niri modernizzata con Dynamic Island, pannelli Material 3 e pacchetto icone dedicato.",
            shell_we10x_desc: "Layout classico familiare con barra delle applicazioni, menu Start, icone sul desktop e Aero Snap."
        },
        ru: {
            badge_recommended: "РЕКОМЕНДУЕТСЯ",
            badge_win_switchers: "ДЛЯ ПОЛЬЗОВАТЕЛЕЙ WINDOWS",
            shell_ii_desc: "Современная оболочка Niri с Dynamic Island, панелями Material 3 и набором значков.",
            shell_we10x_desc: "Привычный классический рабочий стол с панелью задач, меню Пуск, значками и Aero Snap."
        },
        ar: {
            badge_recommended: "موصى به",
            badge_win_switchers: "للقادمين من ويندوز",
            shell_ii_desc: "واجهة Niri حديثة مع Dynamic Island ولوحات Material 3 وحزمة أيقونات مخصصة.",
            shell_we10x_desc: "تصميم كلاسيكي مألوف مع شريط مهام وقائمة ابدأ وأيقونات سطح المكتب وميزة Aero Snap."
        }
    };

    const SHELL_PREVIEW_META = {
        noctalia: {
            name: "Noctalia (Stok)",
            nameKey: "shell_noctalia_name",
            img: "assets/previews/noctalia.jpg",
            badgeKey: "badge_recommended",
            badgeClass: "",
            descKey: "shell_noctalia_desc",
            chipsKey: "chips_noctalia"
        },
        caelestia: {
            name: "Caelestia",
            img: "assets/previews/caelestia.jpg",
            badgeKey: "badge_artistic",
            badgeClass: "badge-purple",
            descKey: "shell_caelestia_desc",
            chipsKey: "chips_caelestia"
        },
        "end4-pc": {
            name: "end4-pC",
            img: "assets/previews/end4-pc.jpg",
            badgeKey: "badge_m3",
            badgeClass: "badge-green",
            descKey: "shell_end4_desc",
            chipsKey: "chips_end4"
        },
        "ii-p3drovfx": {
            name: "ii-p3drovfx",
            img: "assets/previews/ii-p3drovfx.jpg",
            badgeKey: "badge_island",
            badgeClass: "badge-amber",
            descKey: "shell_ii_desc",
            chipsKey: "chips_ii"
        },
        we10x: {
            name: "We10X",
            img: "assets/previews/we10x.jpg",
            badgeKey: "badge_win_switchers",
            badgeClass: "win-badge",
            descKey: "shell_we10x_desc",
            chipsKey: "chips_we10x"
        }
    };

    const KEYBIND_CHEATSHEETS = {
        blazeos: {
            titleKey: "kb_preset_blazeos_title",
            rows: [
                { actKey: "kb_act_launcher", keys: ["Super", "R"] },
                { actKey: "kb_act_omnibar", keys: ["Super", "Space"] },
                { actKey: "kb_act_terminal", keys: ["Super", "Enter"] },
                { actKey: "kb_act_files", keys: ["Super", "E"] },
                { actKey: "kb_act_close", keys: ["Super", "Q"] },
                { actKey: "kb_act_window", keys: ["Super", "T / M"] },
                { actKey: "kb_act_overview", keys: ["Super", "Tab"] },
                { actKey: "kb_act_workspaces", keys: ["Super", "1..4"] },
                { actKey: "kb_act_screenshot", keys: ["Print"] },
                { actKey: "kb_act_lock", keys: ["Super", "L"] }
            ]
        },
        windows: {
            titleKey: "kb_preset_windows_title",
            rows: [
                { actKey: "kb_act_launcher", keys: ["Super (Win)"] },
                { actKey: "kb_act_omnibar", keys: ["Super", "S"] },
                { actKey: "kb_act_terminal", keys: ["Super", "Enter"] },
                { actKey: "kb_act_files", keys: ["Super", "E"] },
                { actKey: "kb_act_close", keys: ["Alt", "F4"] },
                { actKey: "kb_act_window", keys: ["Win", "@kb_key_arrows"] },
                { actKey: "kb_act_overview", keys: ["Alt", "Tab"] },
                { actKey: "kb_act_workspaces", keys: ["Win", "Ctrl", "@kb_key_lr"] },
                { actKey: "kb_act_screenshot", keys: ["Win", "Shift", "S"] },
                { actKey: "kb_act_lock", keys: ["Win", "L"] }
            ]
        },
        hyprland: {
            titleKey: "kb_preset_hyprland_title",
            rows: [
                { actKey: "kb_act_launcher", keys: ["Super", "R / D"] },
                { actKey: "kb_act_omnibar", keys: ["Super", "Space"] },
                { actKey: "kb_act_terminal", keys: ["Super", "Enter / T"] },
                { actKey: "kb_act_files", keys: ["Super", "E"] },
                { actKey: "kb_act_close", keys: ["Super", "Q / C"] },
                { actKey: "kb_act_window", keys: ["Super", "V / F"] },
                { actKey: "kb_act_focus", keys: ["Super", "H/J/K/L"] },
                { actKey: "kb_act_overview", keys: ["Super", "Tab"] },
                { actKey: "kb_act_workspaces", keys: ["Super", "1..9"] },
                { actKey: "kb_act_screenshot", keys: ["Super", "Shift", "S"] },
                { actKey: "kb_act_lock", keys: ["Ctrl", "Alt", "L"] }
            ]
        },
        macos: {
            titleKey: "kb_preset_macos_title",
            rows: [
                { actKey: "kb_act_launcher", keys: ["Super", "R"] },
                { actKey: "kb_act_omnibar", keys: ["Super", "Space"] },
                { actKey: "kb_act_terminal", keys: ["Super", "Enter"] },
                { actKey: "kb_act_files", keys: ["Super", "E"] },
                { actKey: "kb_act_close", keys: ["Super", "Q / W"] },
                { actKey: "kb_act_window", keys: ["Ctrl", "Super", "F"] },
                { actKey: "kb_act_overview", keys: ["Ctrl", "@kb_key_up"] },
                { actKey: "kb_act_workspaces", keys: ["Ctrl", "@kb_key_lr"] },
                { actKey: "kb_act_screenshot", keys: ["Super", "Shift", "3 / 4"] },
                { actKey: "kb_act_lock", keys: ["Ctrl", "Super", "Q"] }
            ]
        },
        gnome_kde: {
            titleKey: "kb_preset_gnome_title",
            rows: [
                { actKey: "kb_act_launcher", keys: ["Super"] },
                { actKey: "kb_act_omnibar", keys: ["Alt", "F2"] },
                { actKey: "kb_act_terminal", keys: ["Ctrl", "Alt", "T"] },
                { actKey: "kb_act_files", keys: ["Super", "E"] },
                { actKey: "kb_act_close", keys: ["Alt", "F4"] },
                { actKey: "kb_act_window", keys: ["Super", "@kb_key_lrup"] },
                { actKey: "kb_act_overview", keys: ["Alt", "Tab"] },
                { actKey: "kb_act_workspaces", keys: ["Super", "PgUp/PgDn"] },
                { actKey: "kb_act_screenshot", keys: ["Print"] },
                { actKey: "kb_act_lock", keys: ["Super", "L"] }
            ]
        }
    };

    function getDict() {
        return Object.assign({}, OOBE_I18N["en"], OOBE_I18N[currentLang] || {});
    }

    function escapeHtml(str) {
        return String(str || "")
            .replace(/&/g, "&amp;")
            .replace(/</g, "&lt;")
            .replace(/>/g, "&gt;")
            .replace(/"/g, "&quot;")
            .replace(/'/g, "&#39;");
    }

    const setupData = {
        keymap: "tr",
        locale: "tr_TR.UTF-8",
        networkMode: "auto",
        fullname: "",
        username: "",
        hostname: "blazeos",
        password: "",
        rootPassword: "",
        rootPasswordConfirm: "",
        isAdmin: true,
        autologin: false,
        appearance: "dark",
        layout: "noctalia", // Strictly Noctalia by default!
        keybindPreset: "blazeos",
        theme: "solar_amber",
        acousticFeedback: true
    };

    const svgStage = document.getElementById("svg-stage");
    const helloScreen = document.getElementById("hello-screen");
    const wizardScreen = document.getElementById("wizard-screen");
    const startPrompt = document.getElementById("start-prompt");
    const btnBack = document.getElementById("btn-back");
    const btnNext = document.getElementById("btn-next");

    let previewSwitchTimer = null;

    function renderShellPreview(engine) {
        const meta = SHELL_PREVIEW_META[engine] || SHELL_PREVIEW_META.noctalia;
        const dict = getDict();
        const displayName = (meta.nameKey && dict[meta.nameKey]) || meta.name;
        const imgEl = document.getElementById("shell-preview-img");
        const nameEl = document.getElementById("shell-preview-name");
        const badgeEl = document.getElementById("shell-preview-badge");
        const tagEl = document.getElementById("shell-preview-tagline");
        const chipsEl = document.getElementById("shell-preview-chips");

        if (previewSwitchTimer) {
            clearTimeout(previewSwitchTimer);
            previewSwitchTimer = null;
        }
        if (imgEl) {
            if (imgEl.getAttribute("src") !== meta.img) {
                imgEl.classList.add("is-switching");
                previewSwitchTimer = setTimeout(() => {
                    previewSwitchTimer = null;
                    imgEl.setAttribute("src", meta.img);
                    imgEl.setAttribute("alt", `${displayName} Desktop Preview`);
                    imgEl.classList.remove("is-switching");
                }, 90);
            } else {
                imgEl.classList.remove("is-switching");
            }
        }
        if (nameEl) nameEl.textContent = displayName;
        if (badgeEl) {
            badgeEl.textContent = dict[meta.badgeKey] || "";
            badgeEl.className = `shell-preview-overlay-badge ${meta.badgeClass || ""}`.trim();
        }
        if (tagEl) tagEl.textContent = dict[meta.descKey] || "";
        if (chipsEl) {
            const rawChips = dict[meta.chipsKey] || "";
            chipsEl.innerHTML = rawChips
                .split("|")
                .filter(Boolean)
                .map((c) => `<span class="shell-chip">${escapeHtml(c)}</span>`)
                .join("");
        }
    }

    function renderKeybindCheatsheet(preset) {
        const data = KEYBIND_CHEATSHEETS[preset] || KEYBIND_CHEATSHEETS.blazeos;
        const dict = getDict();
        const nameEl = document.getElementById("cheatsheet-preset-name");
        const listEl = document.getElementById("keybind-preview-list");
        const noteEl = document.getElementById("keybind-auto-note");

        if (nameEl) nameEl.textContent = dict[data.titleKey] || preset;
        if (listEl) {
            listEl.innerHTML = data.rows.map((r) => {
                const keysHtml = r.keys
                    .map((k) => {
                        const txt = k.startsWith("@") ? (dict[k.slice(1)] || k.slice(1)) : k;
                        return `<kbd class="kbd-key">${escapeHtml(txt)}</kbd>`;
                    })
                    .join('<span class="kbd-plus">+</span>');
                return `
                    <div class="cheatsheet-row">
                        <span class="cheatsheet-action">${escapeHtml(dict[r.actKey] || r.actKey)}</span>
                        <span class="cheatsheet-keys">${keysHtml}</span>
                    </div>
                `;
            }).join("");
        }
        if (noteEl) {
            if (setupData.layout === "we10x" && preset === "windows" && !keybindManuallyChosen) {
                noteEl.textContent = dict.kb_we10x_auto_hint || dict.kb_customize_hint;
            } else {
                noteEl.textContent = dict.kb_customize_hint || "";
            }
        }
    }

    function applyLanguage(lang) {
        currentLang = OOBE_I18N[lang] ? lang : "en";
        const dict = getDict();
        document.documentElement.dir = currentLang === "ar" ? "rtl" : "ltr";

        document.querySelectorAll("[data-i18n]").forEach((el) => {
            const key = el.getAttribute("data-i18n");
            if (dict[key]) {
                el.textContent = dict[key];
            }
        });

        document.querySelectorAll("[data-i18n-ph]").forEach((el) => {
            const key = el.getAttribute("data-i18n-ph");
            if (dict[key]) {
                el.setAttribute("placeholder", dict[key]);
            }
        });

        renderShellPreview(setupData.layout);
        renderKeybindCheatsheet(setupData.keybindPreset);

        if (typeof updateSlideUI === "function") {
            updateSlideUI();
        }
    }

    // ── 2. Apple-Style Cursive Handwriting SVG Engine ─────────────────────
    function renderWord(wordObj) {
        if (isWizardActive) return;

        svgStage.innerHTML = wordObj.svg;
        const svg = svgStage.querySelector("svg");
        if (!svg) return;

        svg.style.opacity = "1";
        svg.style.transition = "opacity 0.4s ease";

        const paths = svg.querySelectorAll("path");
        let accumulatedDelay = 0;

        paths.forEach((path) => {
            const length = Math.ceil(path.getTotalLength()) || 2500;
            path.style.strokeDasharray = `${length} ${length}`;
            path.style.strokeDashoffset = `${length}`;
            path.style.strokeWidth = "50";
            path.style.strokeLinecap = "round";
            path.style.strokeLinejoin = "round";

            const duration = Math.max(350, Math.min(1300, (length / 1400) * 850));

            path.animate([
                { strokeDashoffset: length },
                { strokeDashoffset: 0 }
            ], {
                duration: duration,
                delay: accumulatedDelay,
                easing: "cubic-bezier(0.35, 0, 0.25, 1)",
                fill: "forwards"
            });

            accumulatedDelay += duration * 0.72;
        });

        const totalDurationMs = accumulatedDelay + 2200;

        wordTimer = setTimeout(() => {
            if (isWizardActive) return;
            svg.style.opacity = "0";

            setTimeout(() => {
                if (isWizardActive) return;
                currentWordIndex = (currentWordIndex + 1) % HELLO_WORDS.length;
                renderWord(HELLO_WORDS[currentWordIndex]);
            }, 450);
        }, totalDurationMs);
    }

    if (typeof HELLO_WORDS !== "undefined" && HELLO_WORDS.length > 0) {
        renderWord(HELLO_WORDS[0]);
    }

    // ── 3. Transition from "Hello" to Setup Wizard ────────────────────────
    function openWizard() {
        if (isWizardActive) return;
        isWizardActive = true;
        clearTimeout(wordTimer);

        helloScreen.classList.add("hidden");
        setTimeout(() => {
            wizardScreen.classList.add("active");
            applyLanguage("tr");
            updateSlideUI();
        }, 300);
    }

    window.addEventListener("keydown", (e) => {
        if (!isWizardActive) {
            e.preventDefault();
            e.stopImmediatePropagation();
            openWizard();
        }
    });

    helloScreen.addEventListener("click", () => {
        if (!isWizardActive) {
            openWizard();
        }
    });

    startPrompt.addEventListener("click", () => {
        openWizard();
    });

    // ── 4. Slide 0: Dil ve Klavye ─────────────────────────────────────────
    const listItems = Array.from(document.querySelectorAll("#slide-0 .list-item"));
    const testInput = document.querySelector(".test-input");

    async function selectLanguageItem(item) {
        if (!item) return;
        listItems.forEach((c) => c.classList.remove("selected"));
        item.classList.add("selected");
        setupData.keymap = item.dataset.keymap;
        setupData.locale = (item.dataset.name || "tr_TR") + ".UTF-8";

        const langMap = { "tr": "tr", "tr-f": "tr", "us": "en", "de": "de", "fr": "fr" };
        const targetLang = langMap[setupData.keymap] || "en";
        applyLanguage(targetLang);

        await callBackend("set_keymap", { keymap: setupData.keymap, locale: setupData.locale });

        if (testInput) {
            testInput.value = "";
            const titleText = item.querySelector(".list-item-title") ? item.querySelector(".list-item-title").textContent : setupData.keymap;
            const dict = getDict();
            const phTpl = dict.kb_applied_ph || "Keyboard ({0}) applied.";
            testInput.placeholder = phTpl.replace("{0}", titleText);
        }
    }

    listItems.forEach((item) => {
        item.setAttribute("tabindex", "0");
        item.addEventListener("click", () => selectLanguageItem(item));
        item.addEventListener("keydown", (e) => {
            if (e.key === "Enter" || e.key === " ") {
                e.preventDefault();
                selectLanguageItem(item);
            }
        });
    });

    window.addEventListener("keydown", (e) => {
        if (!isWizardActive || currentSlide !== 0) return;
        if (document.activeElement === testInput) {
            if (e.key === "Enter") {
                btnNext.click();
            }
            return;
        }

        const selectedIdx = listItems.findIndex((i) => i.classList.contains("selected"));
        if (e.key === "ArrowDown") {
            e.preventDefault();
            const nextIdx = Math.min(listItems.length - 1, selectedIdx + 1);
            selectLanguageItem(listItems[nextIdx]);
            listItems[nextIdx].scrollIntoView({ block: "nearest" });
        } else if (e.key === "ArrowUp") {
            e.preventDefault();
            const prevIdx = Math.max(0, selectedIdx - 1);
            selectLanguageItem(listItems[prevIdx]);
            listItems[prevIdx].scrollIntoView({ block: "nearest" });
        }
    });

    // ── 5. Slide 1: Ağ ve İnternet Bağlantısı ──────────────────────────────
    const netStatusBox = document.getElementById("network-status-box");
    const wifiNetworksBox = document.getElementById("wifi-networks-box");
    const wifiConnectBar = document.getElementById("wifi-connect-bar");
    const wifiConnectSsid = document.getElementById("wifi-connect-ssid");
    const wifiPassInput = document.getElementById("wifi-password-input");
    const btnWifiConnect = document.getElementById("btn-wifi-connect");
    const offlineCard = document.getElementById("offline-option");
    const btnRefreshNet = document.getElementById("btn-refresh-network");
    let pendingWifiSsid = "";

    async function doWifiConnect(ssid, password) {
        if (!ssid) return;
        const dict = getDict();
        if (btnWifiConnect) {
            btnWifiConnect.disabled = true;
            btnWifiConnect.textContent = dict.wifi_connecting || "Connecting...";
        }
        const res = await callBackend("connect_wifi", { ssid, password });
        if (btnWifiConnect) {
            btnWifiConnect.disabled = false;
            btnWifiConnect.textContent = dict.wifi_connect || "Connect";
        }
        if (res && res.status === "ok") {
            if (wifiConnectBar) wifiConnectBar.style.display = "none";
            if (wifiPassInput) wifiPassInput.value = "";
            if (offlineCard) offlineCard.classList.remove("selected");
            setupData.networkMode = "auto";
            await loadNetworkStatus();
        } else if (res && res.message) {
            alert(res.message);
        }
    }

    async function loadNetworkStatus() {
        if (!netStatusBox) return;
        const dict = getDict();
        netStatusBox.innerHTML = `
            <div class="net-row loading-row">
                <span class="net-spinner"></span>
                <span>${escapeHtml(dict.net_scanning || "Scanning...")}</span>
            </div>
        `;
        const [res, wifiRes] = await Promise.all([
            callBackend("get_network_status"),
            callBackend("scan_wifi")
        ]);
        if (res && res.status === "ok") {
            const ifaces = res.interfaces || [];
            if (res.has_internet && offlineCard) {
                offlineCard.classList.remove("selected");
                setupData.networkMode = "auto";
            }
            if (ifaces.length === 0) {
                netStatusBox.innerHTML = `
                    <div class="net-row">
                        <div class="net-info">
                            <span class="net-name">${escapeHtml(dict.net_no_active || "No Active Interface")}</span>
                            <span class="net-ip">${escapeHtml(dict.net_no_active_desc || "No connection detected")}</span>
                        </div>
                        <span class="net-status-badge disconnected">${escapeHtml(dict.net_offline_badge || "Offline")}</span>
                    </div>
                `;
            } else {
                let html = "";
                ifaces.forEach((iface) => {
                    const isConn = iface.connected;
                    const typeLabel = iface.type === "wifi" ? (dict.net_wifi_label || "Wi-Fi") : (dict.net_eth_label || "Ethernet");
                    const badgeClass = isConn ? "connected" : "disconnected";
                    const badgeText = isConn ? (dict.net_connected_badge || "Connected") : (dict.net_disconnected_badge || "No Connection");
                    const ipText = iface.ip ? `IP: ${escapeHtml(iface.ip)} (${escapeHtml(iface.name)})` : `Interface: ${escapeHtml(iface.name)}`;
                    html += `
                        <div class="net-row">
                            <div class="net-info">
                                <span class="net-name">${escapeHtml(typeLabel)}</span>
                                <span class="net-ip">${ipText}</span>
                            </div>
                            <span class="net-status-badge ${badgeClass}">${escapeHtml(badgeText)}</span>
                        </div>
                    `;
                });
                netStatusBox.innerHTML = html;
            }
        } else {
            netStatusBox.innerHTML = `
                <div class="net-row">
                    <div class="net-info">
                        <span class="net-name">${escapeHtml(dict.net_scan_error || "Scan Failed")}</span>
                        <span class="net-ip">${escapeHtml(dict.net_scan_error_desc || "Check hardware")}</span>
                    </div>
                    <span class="net-status-badge disconnected">${escapeHtml(dict.net_error_badge || "Error")}</span>
                </div>
            `;
        }

        if (wifiNetworksBox) {
            const nets = (wifiRes && wifiRes.status === "ok" && Array.isArray(wifiRes.networks)) ? wifiRes.networks : [];
            if (nets.length === 0) {
                wifiNetworksBox.style.display = "none";
                wifiNetworksBox.innerHTML = "";
            } else {
                wifiNetworksBox.style.display = "block";
                wifiNetworksBox.innerHTML = nets.map((n, idx) => {
                    const secLabel = n.open ? (dict.wifi_open || "Open") : (dict.wifi_secured || "Secured");
                    const badgeCls = n.connected ? "connected" : "disconnected";
                    const badgeTxt = n.connected ? (dict.net_connected_badge || "Connected") : `${n.signal}% · ${secLabel}`;
                    return `
                        <div class="wifi-row" data-wifi-idx="${idx}">
                            <span class="net-name">${escapeHtml(n.ssid)}</span>
                            <span class="net-status-badge ${badgeCls}">${escapeHtml(badgeTxt)}</span>
                        </div>
                    `;
                }).join("");

                Array.from(wifiNetworksBox.querySelectorAll(".wifi-row")).forEach((row) => {
                    row.addEventListener("click", () => {
                        const net = nets[Number(row.dataset.wifiIdx)];
                        if (!net || net.connected) return;
                        Array.from(wifiNetworksBox.querySelectorAll(".wifi-row")).forEach((r) => r.classList.remove("selected"));
                        row.classList.add("selected");
                        pendingWifiSsid = net.ssid;
                        if (net.open) {
                            if (wifiConnectBar) wifiConnectBar.style.display = "none";
                            doWifiConnect(net.ssid, "");
                        } else if (wifiConnectBar) {
                            wifiConnectBar.style.display = "flex";
                            if (wifiConnectSsid) wifiConnectSsid.textContent = net.ssid;
                            if (wifiPassInput) {
                                wifiPassInput.value = "";
                                wifiPassInput.focus();
                            }
                        }
                    });
                });
            }
        }
    }

    if (btnWifiConnect) {
        btnWifiConnect.addEventListener("click", () => {
            doWifiConnect(pendingWifiSsid, wifiPassInput ? wifiPassInput.value : "");
        });
    }

    if (wifiPassInput) {
        wifiPassInput.addEventListener("keydown", (e) => {
            if (e.key === "Enter") {
                e.preventDefault();
                e.stopImmediatePropagation();
                doWifiConnect(pendingWifiSsid, wifiPassInput.value);
            }
        });
    }

    if (btnRefreshNet) {
        btnRefreshNet.addEventListener("click", () => {
            loadNetworkStatus();
        });
    }

    if (offlineCard) {
        offlineCard.addEventListener("click", () => {
            offlineCard.classList.add("selected");
            setupData.networkMode = "offline";
        });
    }

    // ── 6. Slide 2: Kullanıcı Hesabı & Parola Kontrolleri ──────────────────
    const inFullname = document.getElementById("input-fullname");
    const inUsername = document.getElementById("input-username");
    const inHostname = document.getElementById("input-hostname");
    const inPass = document.getElementById("input-password");
    const inPassConfirm = document.getElementById("input-password-confirm");
    const inRootPass = document.getElementById("input-root-password");
    const inRootPassConfirm = document.getElementById("input-root-password-confirm");
    const passHint = document.getElementById("password-match-hint");
    const chkAdmin = document.getElementById("chk-admin");
    const chkAutologin = document.getElementById("chk-autologin");

    function slugifyUsername(raw) {
        const charMap = {
            "ç": "c", "Ç": "c", "ğ": "g", "Ğ": "g",
            "ı": "i", "I": "i", "İ": "i", "ö": "o", "Ö": "o",
            "ş": "s", "Ş": "s", "ü": "u", "Ü": "u", "ß": "ss"
        };
        const mapped = String(raw || "").replace(/[çÇğĞıIİöÖşŞüÜß]/g, (ch) => charMap[ch] || ch);
        return mapped
            .normalize("NFKD")
            .replace(/[\u0300-\u036f]/g, "")
            .trim()
            .toLowerCase()
            .replace(/\s+/g, "")
            .replace(/[^a-z0-9_-]/g, "")
            .replace(/^[^a-z_]+/, "")
            .slice(0, 32);
    }

    let usernameManuallyChanged = false;
    if (inUsername) {
        inUsername.addEventListener("input", () => {
            usernameManuallyChanged = true;
        });
    }
    if (inFullname) {
        inFullname.addEventListener("input", () => {
            if (!usernameManuallyChanged && inUsername) {
                const clean = slugifyUsername(inFullname.value);
                if (clean) inUsername.value = clean;
            }
        });
    }

    function validatePasswordMatch() {
        const p1 = inPass.value;
        const p2 = inPassConfirm.value;
        const dict = getDict();
        if (!p1 && !p2) {
            passHint.textContent = dict.hint_pass_set || "Parola belirleyin.";
            passHint.className = "field-hint";
            return true;
        }
        if (p1 === p2) {
            passHint.textContent = dict.hint_pass_match || "Parolalar eşleşiyor.";
            passHint.className = "field-hint";
            return true;
        } else {
            passHint.textContent = dict.hint_pass_mismatch || "Parolalar eşleşmiyor!";
            passHint.className = "field-hint error";
            return false;
        }
    }

    inPass.addEventListener("input", validatePasswordMatch);
    inPassConfirm.addEventListener("input", validatePasswordMatch);

    // ── 7. Slide 3: Masaüstü Kabuğu + Canlı Ön İzleme & Renk Modu ──────────
    const shellCards = Array.from(document.querySelectorAll(".shell-card"));
    const keybindCards = Array.from(document.querySelectorAll(".keybind-card"));

    function selectKeybindPreset(preset, isManual) {
        if (!KEYBIND_CHEATSHEETS[preset]) preset = "blazeos";
        if (isManual) keybindManuallyChosen = true;
        setupData.keybindPreset = preset;
        keybindCards.forEach((c) => {
            c.classList.toggle("selected", c.dataset.preset === preset);
        });
        renderKeybindCheatsheet(preset);
    }

    function selectShellCard(card) {
        shellCards.forEach((c) => c.classList.remove("selected"));
        card.classList.add("selected");
        const radio = card.querySelector('input[type="radio"]');
        if (radio) radio.checked = true;
        const engine = card.dataset.engine || "noctalia";
        setupData.layout = engine;
        renderShellPreview(engine);

        // Suggest Windows keybinds automatically for We10X unless user already chose manually
        if (!keybindManuallyChosen) {
            selectKeybindPreset(engine === "we10x" ? "windows" : "blazeos", false);
        }
    }

    shellCards.forEach((card) => {
        card.addEventListener("click", () => selectShellCard(card));
        card.addEventListener("mouseenter", () => {
            renderShellPreview(card.dataset.engine || "noctalia");
        });
        card.addEventListener("mouseleave", () => {
            renderShellPreview(setupData.layout);
        });
        card.addEventListener("keydown", (e) => {
            if (e.key === "Enter" || e.key === " ") {
                e.preventDefault();
                selectShellCard(card);
            }
        });
    });

    const appearanceCards = document.querySelectorAll(".appearance-card");
    appearanceCards.forEach((card) => {
        const applyAppearance = () => {
            appearanceCards.forEach((c) => c.classList.remove("selected"));
            card.classList.add("selected");
            const radio = card.querySelector('input[type="radio"]');
            if (radio) radio.checked = true;

            const mode = card.dataset.appearance;
            setupData.appearance = mode;

            if (mode === "light") {
                document.body.classList.remove("theme-dark");
                document.body.classList.add("theme-light");
            } else {
                document.body.classList.remove("theme-light");
                document.body.classList.add("theme-dark");
            }
        };
        card.addEventListener("click", applyAppearance);
        card.addEventListener("keydown", (e) => {
            if (e.key === "Enter" || e.key === " ") {
                e.preventDefault();
                applyAppearance();
            }
        });
    });

    // ── 7b. Slide 4: Klavye Kısayolları Hazır Seçenekleri ──────────────────
    keybindCards.forEach((card) => {
        const preset = card.dataset.preset || "blazeos";
        card.addEventListener("click", () => selectKeybindPreset(preset, true));
        card.addEventListener("mouseenter", () => renderKeybindCheatsheet(preset));
        card.addEventListener("mouseleave", () => renderKeybindCheatsheet(setupData.keybindPreset));
        card.addEventListener("keydown", (e) => {
            if (e.key === "Enter" || e.key === " ") {
                e.preventDefault();
                selectKeybindPreset(preset, true);
            }
        });
    });

    // Initialize previews on load
    renderShellPreview(setupData.layout);
    renderKeybindCheatsheet(setupData.keybindPreset);

    // ── 8. Navigation Controls (Geri / Devam Et) ───────────────────────────
    const stepDots = Array.from(document.querySelectorAll("#step-dots .step-dot"));

    function updateSlideUI() {
        document.querySelectorAll(".wizard-slide").forEach((slide, idx) => {
            slide.classList.toggle("active", idx === currentSlide);
        });

        stepDots.forEach((dot, idx) => {
            dot.classList.toggle("active", idx === currentSlide);
            dot.classList.toggle("done", idx < currentSlide);
        });

        if (currentSlide === 1) {
            loadNetworkStatus();
        }
        if (currentSlide === 3) {
            renderShellPreview(setupData.layout);
        }
        if (currentSlide === 4) {
            renderKeybindCheatsheet(setupData.keybindPreset);
        }

        btnBack.disabled = (currentSlide === 0 || currentSlide === totalSlides - 1);
        if (currentSlide < totalSlides - 1) {
            btnNext.onclick = null;
        }

        const dict = getDict();
        btnBack.textContent = dict.btn_back || "Geri";

        if (currentSlide === totalSlides - 2) {
            btnNext.textContent = dict.btn_finish || "Masaüstümü Hazırla";
            btnNext.disabled = false;
        } else if (currentSlide === totalSlides - 1) {
            btnNext.textContent = dict.btn_start || "Hazırlanıyor";
            btnNext.disabled = true;
        } else {
            btnNext.textContent = dict.btn_next || "Devam Et";
            btnNext.disabled = false;
        }
    }

    btnBack.addEventListener("click", () => {
        if (currentSlide > 0 && currentSlide < totalSlides - 1) {
            currentSlide--;
            updateSlideUI();
        }
    });

    btnNext.addEventListener("click", async () => {
        const dict = getDict();
        if (currentSlide === 2) {
            const u = inUsername.value.trim().toLowerCase();
            const fn = inFullname.value.trim() || (u ? u.charAt(0).toUpperCase() + u.slice(1) : "Blaze");
            const hn = (inHostname ? inHostname.value.trim().toLowerCase() : "blazeos") || "blazeos";
            const p = inPass.value;
            const pc = inPassConfirm.value;
            const rp = inRootPass ? inRootPass.value : "";
            const rpc = inRootPassConfirm ? inRootPassConfirm.value : "";

            if (!/^[a-z_][a-z0-9_-]{0,31}$/.test(u)) {
                alert(dict.alert_invalid_user || "Lütfen geçerli bir kullanıcı adı gir.");
                inUsername.focus();
                return;
            }
            if (!/^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/.test(hn)) {
                alert(dict.alert_invalid_host || "Geçerli bir bilgisayar adı girin (harf, rakam ve tire).");
                inHostname.focus();
                return;
            }
            if (!p) {
                alert(dict.alert_empty_pass || "Boş parola kullanılamaz.");
                inPass.focus();
                return;
            }
            if (p !== pc) {
                alert(dict.alert_pass_mismatch || "Girdiğiniz parolalar birbiriyle eşleşmiyor.");
                inPassConfirm.focus();
                return;
            }
            if (rp !== rpc) {
                alert(dict.alert_root_pass_mismatch || "Root parolaları eşleşmiyor.");
                inRootPassConfirm.focus();
                return;
            }

            setupData.fullname = fn;
            setupData.username = u;
            setupData.hostname = hn;
            setupData.password = p;
            setupData.rootPassword = rp;
            setupData.rootPasswordConfirm = rpc;
            setupData.isAdmin = chkAdmin.checked;
            setupData.autologin = chkAutologin.checked;
        }

        if (currentSlide < totalSlides - 2) {
            currentSlide++;
            updateSlideUI();
        } else if (currentSlide === totalSlides - 2) {
            const chkLegal = document.getElementById("chk-oobe-legal");
            if (chkLegal && !chkLegal.checked) {
                alert(dict.alert_legal_required || "Kurulumu tamamlamak için lisans ve gizlilik bildirimini onaylayın.");
                chkLegal.focus();
                return;
            }
            currentSlide++;
            updateSlideUI();
            await executeFinalSetup();
        }
    });

    window.addEventListener("keydown", (e) => {
        if (!isWizardActive) return;
        if (e.key === "Enter") {
            const active = document.activeElement;
            if (active && (active.classList.contains("shell-card") || active.classList.contains("keybind-card") || active.classList.contains("appearance-card"))) {
                return;
            }
            if (!btnNext.disabled && currentSlide < totalSlides - 1) {
                btnNext.click();
            }
        }
    });

    // ── 9. Backend Communication ──────────────────────────────────────────
    async function callBackend(action, data = {}) {
        try {
            const apiToken = new URLSearchParams(window.location.search).get("token") || "";
            const headers = { "Content-Type": "application/json" };
            if (apiToken) headers["X-Blaze-Token"] = apiToken;
            const res = await fetch("/api/action", {
                method: "POST",
                credentials: "same-origin",
                headers,
                body: JSON.stringify({ action, data })
            });
            const payload = await res.json().catch(() => ({}));
            if (!res.ok) throw new Error(payload.message || `HTTP ${res.status}`);
            return payload;
        } catch (err) {
            console.error(`[API-ERR] Action ${action} failed:`, err);
            return { status: "error", message: err.toString() };
        }
    }

    function setTaskStatus(taskId, status, text) {
        const row = document.getElementById(taskId);
        if (!row) return;
        const badge = row.querySelector(".progress-badge");
        const title = row.querySelector(".progress-title");

        const dict = getDict();
        badge.className = `progress-badge ${status}`;
        if (status === "done") {
            badge.textContent = dict.badge_done || "[TAMAMLANDI]";
        } else if (status === "active") {
            badge.textContent = dict.badge_active || "[İŞLENİYOR]";
        } else if (status === "error") {
            badge.textContent = dict.badge_error || "[HATA]";
        } else {
            badge.textContent = dict.badge_pending || "[BEKLİYOR]";
        }
        if (text) title.textContent = text;
    }

    let desktopStarting = false;

    async function executeFinalSetup() {
        btnBack.disabled = true;
        btnNext.disabled = true;
        const dict = getDict();

        ["task-keymap", "task-network", "task-user", "task-system", "task-appearance", "task-finalize"].forEach((id) => {
            setTaskStatus(id, "pending");
        });

        try {
            // 1. Task: Keymap & Locale
            setTaskStatus("task-keymap", "active", dict.task_keymap ? `${dict.task_keymap}...` : "Dil ve klavye düzeni işleniyor...");
            const keymapRes = await callBackend("set_keymap", { keymap: setupData.keymap, locale: setupData.locale });
            if (keymapRes.status !== "ok") {
                setTaskStatus("task-keymap", "error", keymapRes.message || "Klavye ayarlanamadı");
                throw new Error(keymapRes.message || "Klavye ayarlanamadı");
            }
            setTaskStatus("task-keymap", "done", dict.task_keymap ? `${dict.task_keymap} [OK]` : "Dil ve klavye düzeni uygulandı.");
            await new Promise((r) => setTimeout(r, 350));

            // 2. Task: Network
            setTaskStatus("task-network", "active", dict.task_network ? `${dict.task_network}...` : "Ağ bağlantısı kontrol ediliyor...");
            await callBackend("get_network_status", {});
            setTaskStatus("task-network", "done", dict.task_network ? `${dict.task_network} [OK]` : "Ağ doğrulandı.");
            await new Promise((r) => setTimeout(r, 350));

            // 3. Task: User Creation & Password
            setTaskStatus("task-user", "active", dict.task_user ? `${dict.task_user}...` : "Kullanıcı hesabı oluşturuluyor...");
            const userRes = await callBackend("create_user", {
                username: setupData.username,
                fullname: setupData.fullname,
                hostname: setupData.hostname,
                password: setupData.password,
                rootPassword: setupData.rootPassword,
                rootPasswordConfirm: setupData.rootPasswordConfirm,
                isAdmin: setupData.isAdmin
            });

            if (userRes.status === "error" || userRes.status !== "ok") {
                setTaskStatus("task-user", "error", `Hata: ${userRes.message}`);
                throw new Error(userRes.message || "Kullanıcı oluşturulamadı");
            }
            setTaskStatus("task-user", "done", `${setupData.username} [OK]`);
            await new Promise((r) => setTimeout(r, 350));

            // 4. Task: Appearance, Shell Engine & Keybind Preset
            const engineLabel = setupData.layout === "caelestia"
                ? "Caelestia"
                : (setupData.layout === "end4-pc"
                    ? "end4-pC"
                    : (setupData.layout === "ii-p3drovfx"
                        ? "ii-p3drovfx"
                        : (setupData.layout === "we10x" ? "We10X" : "Noctalia")));
            setTaskStatus("task-appearance", "active", dict.task_appearance ? `${dict.task_appearance}...` : "Masaüstü kabuğu yapılandırılıyor...");
            setTaskStatus("task-system", "active", dict.task_appearance ? `${dict.task_appearance}...` : "Masaüstü kabuğu yapılandırılıyor...");
            const appearanceRes = await callBackend("save_desktop_config", {
                username: setupData.username,
                layout: setupData.layout,
                keybind_preset: setupData.keybindPreset,
                theme: setupData.theme,
                appearance: setupData.appearance,
                keymap: setupData.keymap,
                acoustic: setupData.acousticFeedback
            });
            if (appearanceRes.status !== "ok") {
                setTaskStatus("task-appearance", "error", appearanceRes.message || "Masaüstü ayarlanamadı");
                setTaskStatus("task-system", "error", appearanceRes.message || "Masaüstü ayarlanamadı");
                throw new Error(appearanceRes.message || "Masaüstü ayarlanamadı");
            }
            const presetMeta = KEYBIND_CHEATSHEETS[setupData.keybindPreset];
            const presetTitle = presetMeta ? (dict[presetMeta.titleKey] || setupData.keybindPreset) : setupData.keybindPreset;
            setTaskStatus("task-appearance", "done", `${engineLabel} · ${presetTitle} (${setupData.appearance.toUpperCase()}) [OK]`);
            setTaskStatus("task-system", "done", `${engineLabel} · ${presetTitle} (${setupData.appearance.toUpperCase()}) [OK]`);
            await new Promise((r) => setTimeout(r, 350));

            // 5. Task: Finalize OOBE
            setTaskStatus("task-finalize", "active", dict.task_finalize ? `${dict.task_finalize}...` : "OOBE tamamlanıyor...");
            const finishRes = await callBackend("finish_setup", {
                username: setupData.username,
                fullname: setupData.fullname,
                hostname: setupData.hostname,
                autologin: setupData.autologin,
                layout: setupData.layout,
                keybind_preset: setupData.keybindPreset
            });
            if (finishRes.status !== "ok") {
                setTaskStatus("task-finalize", "error", finishRes.message || "Kurulum tamamlanamadı");
                throw new Error(finishRes.message || "Kurulum tamamlanamadı");
            }
            setTaskStatus("task-finalize", "done", "BlazeOS [READY]");
            await new Promise((r) => setTimeout(r, 600));

            const triggerStartDesktop = () => {
                if (desktopStarting) return;
                desktopStarting = true;
                btnNext.disabled = true;
                callBackend("start_desktop", {});
            };

            btnNext.textContent = dict.btn_launch_desktop || "Masaüstüne Geç";
            btnNext.disabled = false;
            btnNext.onclick = triggerStartDesktop;

            setTimeout(triggerStartDesktop, 1500);
        } catch (err) {
            console.error("[OOBE] executeFinalSetup error:", err);
            alert(`Hata:\n${err.message || err}`);
            btnBack.disabled = false;
            btnNext.disabled = false;
            btnNext.textContent = dict.btn_finish || "Tekrar Dene";
            btnNext.onclick = () => {
                if (currentSlide === totalSlides - 1) {
                    executeFinalSetup();
                }
            };
        }
    }
});
