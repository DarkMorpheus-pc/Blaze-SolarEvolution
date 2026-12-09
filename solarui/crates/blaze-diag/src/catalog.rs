//! Static deterministic v1 diagnostic rule catalog and bilingual (`TR`/`EN`) offline explanations.

use crate::error::DoctorError;
use crate::model::{DiagCategory, Lang, RuleExplanation};

struct RuleEntry {
    check_id: &'static str,
    category: DiagCategory,
    title_tr: &'static str,
    title_en: &'static str,
    measures_tr: &'static str,
    measures_en: &'static str,
    thresholds_tr: &'static [&'static str],
    thresholds_en: &'static [&'static str],
    impacts_tr: &'static [&'static str],
    impacts_en: &'static [&'static str],
    remediation_id: Option<&'static str>,
    autofix_tr: Option<&'static str>,
    autofix_en: Option<&'static str>,
    undo_tr: Option<&'static str>,
    undo_en: Option<&'static str>,
    manual_tr: &'static [&'static str],
    manual_en: &'static [&'static str],
}

const CATALOG: &[RuleEntry] = &[
    RuleEntry {
        check_id: "GEN-001",
        category: DiagCategory::Generations,
        title_tr: "Nesil defteri ve olay zinciri butunlugu",
        title_en: "Generation registry and hash-chain integrity",
        measures_tr: "/var/lib/blaze/generations/registry.json, manifest.json dosyalari ve SHA-256 hash-zincirli events.jsonl gunlugu dogrulanir.",
        measures_en: "Verifies /var/lib/blaze/generations/registry.json, generation manifests, and the SHA-256 hash-chained events.jsonl log.",
        thresholds_tr: &[
            "events.jsonl hash zinciri seq=1'den itibaren kesintisiz gecmeli",
            "active_good_id mevcut ve status='good' olmali",
        ],
        thresholds_en: &[
            "events.jsonl hash chain must verify unbroken from seq=1",
            "active_good_id must exist and have status='good'",
        ],
        impacts_tr: &["Bozuk defter otomatik rollback ve GC kararlarini durdurabilir."],
        impacts_en: &["A corrupt registry can halt automatic rollback and GC decisions."],
        remediation_id: None,
        autofix_tr: None,
        autofix_en: None,
        undo_tr: None,
        undo_en: None,
        manual_tr: &["blaze-gen status ve blaze-gen verify-events komutlariyla karantinaya alinan dosyalari inceleyin."],
        manual_en: &["Inspect quarantined metadata with `blaze-gen status` and `blaze-gen verify-events`."],
    },
    RuleEntry {
        check_id: "GEN-002",
        category: DiagCategory::Generations,
        title_tr: "Islem bayraklari ve layout_version tutarliligi",
        title_en: "Transaction flags and layout_version consistency",
        measures_tr: "Asili PENDING_TXN/STAGING/TRIAL nesilleri, active-transaction.json ve /etc/blazeos/layout_version uyumu denetlenir.",
        measures_en: "Checks for stuck PENDING_TXN/STAGING/TRIAL generations, stale active-transaction.json, and /etc/blazeos/layout_version consistency.",
        thresholds_tr: &[
            "Aktif guncelleme yokken active-transaction.json artigi bulunmamali",
            "active_good_id layout_version degeri /etc/blazeos/layout_version ile eslesmeli",
        ],
        thresholds_en: &[
            "No orphaned active-transaction.json when registry and bootloader are idle",
            "active_good_id layout_version must match /etc/blazeos/layout_version",
        ],
        impacts_tr: &["Yanlis layout_version eslesmesi rollback adaylarini devre disi birakir."],
        impacts_en: &["Mismatched layout_version disqualifies automatic rollback candidates."],
        remediation_id: Some("fix.clear_stale_active_txn"),
        autofix_tr: Some("Yalnizca nesil defteri ve bootloader idle durumdayken yetim active-transaction.json dosyasini yedekleyip kaldirir."),
        autofix_en: Some("Backs up and removes an orphaned active-transaction.json only when both registry and bootloader are idle."),
        undo_tr: Some("Kaldirilan active-transaction.json dosyasini SHA-256 yedeginden geri yukler."),
        undo_en: Some("Restores the removed active-transaction.json from its SHA-256 backup."),
        manual_tr: &["Aktif veya yarim kalmis islem varsa `blaze-bootctl status` ve `blaze-bootctl reconcile-boot` calistirin."],
        manual_en: &["Run `blaze-bootctl status` and `blaze-bootctl reconcile-boot` if a real interrupted transaction exists."],
    },
    RuleEntry {
        check_id: "STOR-001",
        category: DiagCategory::Storage,
        title_tr: "Btrfs kalici alt hacim duzeni ve fstab korumasi",
        title_en: "Btrfs persistent subvolume layout and fstab guard",
        measures_tr: "/var/log, /var/lib/blaze ve /var/lib/{flatpak,containers,libvirt} alt hacimlerinin mount durumu ve /etc/fstab icinde nofail yasagi kontrol edilir.",
        measures_en: "Validates mount status of persistent Btrfs subvolumes (/var/log, /var/lib/blaze, flatpak, containers, libvirt) and checks that /etc/fstab forbids nofail.",
        thresholds_tr: &[
            "layout_version=2 ise 5 kalici alt hacim ayri Btrfs alt hacmi olarak bagli olmali",
            "Kalici sistem alt hacimlerinde nofail secenegi yasak",
        ],
        thresholds_en: &[
            "When layout_version=2, all 5 persistent targets must be mounted on dedicated Btrfs subvolumes",
            "nofail option is forbidden on persistent subvolume mounts in /etc/fstab",
        ],
        impacts_tr: &["Alt hacim baglanmazsa loglar veya transaction kayitlari kok anlik goruntuye karisabilir."],
        impacts_en: &["Unmounted subvolumes cause logs or transaction ledgers to mix into root snapshots."],
        remediation_id: None,
        autofix_tr: None,
        autofix_en: None,
        undo_tr: None,
        undo_en: None,
        manual_tr: &["`blaze-layout preflight` ciktisini kontrol edip gerekirse `blaze-layout migrate --context manual` uygulayin."],
        manual_en: &["Inspect `blaze-layout preflight` and run `blaze-layout migrate` or fix `/etc/fstab` manually."],
    },
    RuleEntry {
        check_id: "STOR-002",
        category: DiagCategory::Storage,
        title_tr: "Depolama ve Btrfs metadata bos alan rezervi",
        title_en: "Storage data and Btrfs metadata space reserves",
        measures_tr: "Kok dosya sistemindeki kullanilabilir veri (5 GiB) ve Btrfs metadata/ayrilmamis alan (256 MiB) rezerv esikleri kontrol edilir.",
        measures_en: "Evaluates root filesystem available data headroom (5 GiB) and Btrfs metadata/unallocated space (256 MiB).",
        thresholds_tr: &[
            "Minimum kullanılabilir veri alani >= 5 GiB",
            "Btrfs metadata/unallocated bos alan >= 256 MiB",
        ],
        thresholds_en: &[
            "Minimum available data space >= 5 GiB",
            "Minimum Btrfs effective metadata/unallocated free >= 256 MiB",
        ],
        impacts_tr: &["Yetersiz alan yeni sistem guncellemesini reddeder veya ENOSPC olusturur."],
        impacts_en: &["Insufficient space blocks updates or causes Btrfs ENOSPC failures."],
        remediation_id: None,
        autofix_tr: None,
        autofix_en: None,
        undo_tr: None,
        undo_en: None,
        manual_tr: &["`blaze-bootctl gc` veya eski paket/konteyner onbellegini temizleyerek yer acin."],
        manual_en: &["Reclaim space via `blaze-bootctl gc` or clean unused container/package caches."],
    },
    RuleEntry {
        check_id: "BOOT-001",
        category: DiagCategory::Boot,
        title_tr: "Arsivlenmis cekirdek SHA-256 ve inode butunlugu",
        title_en: "Pinned kernel archive SHA-256 and inode parity",
        measures_tr: "/boot/blaze-generations/<gen>/ altindaki vmlinuz, initramfs ve boot-entry.conf dosyalarinin SHA-256 ozetleri dogrulanir.",
        measures_en: "Verifies SHA-256 digests and metadata parity for vmlinuz, initramfs, and boot-entry.conf under /boot/blaze-generations/<gen>/.",
        thresholds_tr: &[
            "GOOD ve TRIAL nesillerinin arsivlenmis vmlinuz/initramfs SHA-256 degeri birebir eslesmeli",
        ],
        thresholds_en: &[
            "Pinned vmlinuz and initramfs SHA-256 digests for retained GOOD/TRIAL generations must match artifacts.json",
        ],
        impacts_tr: &["Bozulan cekirdek arsivi geri alma sonrasinda sistemin acilmasini engeller."],
        impacts_en: &["Corrupt pinned artifacts prevent booting into a rolled-back generation."],
        remediation_id: Some("fix.repair_pinned_boot_artifacts"),
        autofix_tr: Some("Temiz bir donor dosya (/boot veya /lib/modules/<kver>/vmlinuz) eslestiginde SHA-256 dogrulanmis kopya ile onarir."),
        autofix_en: Some("Repairs damaged pinned artifacts via SHA-256 verified isolated copy when a clean donor matches."),
        undo_tr: Some("Islem oncesi yedeklenen arsiv dosyalarini ve artifacts.json dosyasini geri yukler."),
        undo_en: Some("Restores the pre-repair archived artifact files and artifacts.json from backup."),
        manual_tr: &["Temiz donor yoksa ilgili cekirdek paketini `dnf5 reinstall kernel-core` ile yeniden kurun."],
        manual_en: &["If no clean donor exists, reinstall the kernel package and re-pin generations."],
    },
    RuleEntry {
        check_id: "BOOT-002",
        category: DiagCategory::Boot,
        title_tr: "/boot BLS girdileri ve 250 MiB bos alan butcesi",
        title_en: "/boot BLS entry validity and 250 MiB space floor",
        measures_tr: "/boot/loader/entries/*.conf referanslari (linux/initrd dosyalari) ile /boot bolumunun 250 MiB + yeni cekirdek rezervi denetlenir.",
        measures_en: "Checks /boot/loader/entries/*.conf targets and evaluates /boot free space against the 250 MiB safety floor plus next-kernel budget.",
        thresholds_tr: &[
            "/boot bos alani >= 250 MiB taban + tahmini yeni cekirdek (~210 MiB)",
            "Her BLS girdisinin isaret ettigi vmlinuz/initramfs mevcut olmali",
        ],
        thresholds_en: &[
            "/boot available space >= 250 MiB safety floor plus next-kernel estimate",
            "Every BLS entry linux/initrd target must exist on /boot",
        ],
        impacts_tr: &["Kirik BLS girdisi acilista eksik dosya hatasina, dolu /boot ise dracut hatalarina yol acar."],
        impacts_en: &["Broken BLS entries cause boot failures; full /boot aborts kernel updates."],
        remediation_id: None,
        autofix_tr: None,
        autofix_en: None,
        undo_tr: None,
        undo_en: None,
        manual_tr: &["`blaze-bootctl gc` veya `blaze-bootctl sync-boot-entries` komutlarini calistirin."],
        manual_en: &["Run `blaze-bootctl gc` to free `/boot` space or regenerate entries with `blaze-bootctl sync-boot-entries`."],
    },
    RuleEntry {
        check_id: "DRV-001",
        category: DiagCategory::Drivers,
        title_tr: "Kritik akmods cekirdek modulleri ve Secure Boot MOK",
        title_en: "Critical akmods kernel modules and Secure Boot MOK state",
        measures_tr: "Calisan cekirdek ve kurulu cekirdek agaci icin kritik akmod modulleri (ornegin nvidia) ile Secure Boot MOK anahtar kaydi salt-okunur denetlenir.",
        measures_en: "Checks critical akmods kernel modules and Secure Boot MOK enrollment in read-only mode without building modules.",
        thresholds_tr: &[
            "Kritik olarak isaretli her akmod icin .ko/.ko.xz/.ko.zst modulu hedef cekirdekte mevcut olmali",
            "Secure Boot aciksa akmods public_key.der yuklu ve MOK kaydi gecmis olmali",
        ],
        thresholds_en: &[
            "Every critical akmod must have a built kernel module in /lib/modules/<kver>",
            "When Secure Boot is enabled, the akmods MOK public key must be enrolled",
        ],
        impacts_tr: &["Eksik ekran/surucu modulu veya MOK uyumsuzlugu siyah ekran ya da acilis hatasina neden olur."],
        impacts_en: &["Missing critical drivers or unenrolled MOK keys cause graphical session failures under Secure Boot."],
        remediation_id: None,
        autofix_tr: None,
        autofix_en: None,
        undo_tr: None,
        undo_en: None,
        manual_tr: &["`blaze-kernel-pin driver-gate --kernel <kver>` veya `mokutil --import /etc/pki/akmods/certs/public_key.der` ile dogrulayin."],
        manual_en: &["Run `blaze-kernel-pin driver-gate --kernel <kver>` or enroll `/etc/pki/akmods/certs/public_key.der` via `mokutil --import`."],
    },
    RuleEntry {
        check_id: "BLDR-001",
        category: DiagCategory::Bootloader,
        title_tr: "GRUB / Limine durumu ve geri sarma kanca hijyeni",
        title_en: "GRUB / Limine consistency and fallback script hygiene",
        measures_tr: "1024 baytlik grubenv blogu, 08_fallback_counting calisma bitleri, snapshot BLS girdileri ve Limine yapılandirma durumu denetlenir.",
        measures_en: "Verifies the 1024-byte grubenv block, 08_fallback_counting permissions, snapshot BLS entry sync, and Limine configuration integrity.",
        thresholds_tr: &[
            "grubenv varsa tam olarak 1024 bayt ve gecerli blok yapisinda olmali",
            "09_berp etkinken 08_fallback_counting calistirilabilir olmamali",
        ],
        thresholds_en: &[
            "grubenv must be exact 1024-byte valid GRUB environment block",
            "08_fallback_counting must remain non-executable when 09_berp is active",
        ],
        impacts_tr: &["Cakisan fallback betigi veya eksik BLS girdisi otomatik rollback secimini bozar."],
        impacts_en: &["Conflicting fallback scripts or missing snapshot entries break automatic rollback."],
        remediation_id: Some("fix.sync_bootloader_state"),
        autofix_tr: Some("08_fallback_counting iznini 0644'e ceker ve `blaze-bootctl sync-boot-entries` calistirir."),
        autofix_en: Some("Sets 08_fallback_counting to mode 0644 and runs `blaze-bootctl sync-boot-entries`."),
        undo_tr: Some("Onceki 08_fallback_counting iznini ve onceki BLS anlik goruntu girdilerini geri yukler."),
        undo_en: Some("Restores prior 08_fallback_counting permissions and previous snapshot BLS entries."),
        manual_tr: &["`blaze-bootctl grub-sync` veya `blaze-bootctl limine-sync` ile onyukleyiciyi esitleyin."],
        manual_en: &["Run `blaze-bootctl grub-sync` or `blaze-bootctl limine-sync`."],
    },
    RuleEntry {
        check_id: "SVC-001",
        category: DiagCategory::Services,
        title_tr: "Basarisiz systemd sistem servisleri",
        title_en: "Failed systemd system units",
        measures_tr: "`systemctl --failed --no-legend --no-pager --plain` ciktisiyla aktif sistemde basarisiz birimleri tarar.",
        measures_en: "Queries `systemctl --failed --no-legend --no-pager --plain` on live systemd boots for failed units.",
        thresholds_tr: &[
            "0 basarisiz systemd sistem birimi",
        ],
        thresholds_en: &[
            "Zero failed systemd units",
        ],
        impacts_tr: &["Coken kritik sistem servisleri oturum veya ag acilisini bozabilir."],
        impacts_en: &["Failed critical system units can prevent login, networking, or health blessing."],
        remediation_id: None,
        autofix_tr: None,
        autofix_en: None,
        undo_tr: None,
        undo_en: None,
        manual_tr: &["`systemctl status <birim>` ve `journalctl -u <birim> -b` ciktilarini inceleyin."],
        manual_en: &["Inspect `systemctl status <unit>` and `journalctl -u <unit> -b`."],
    },
    RuleEntry {
        check_id: "SVC-002",
        category: DiagCategory::Services,
        title_tr: "Tier 1 System Health zorunlu saglik kapisi",
        title_en: "Tier 1 System Health required gate",
        measures_tr: "/usr/lib/blaze/health-check/required.d (ve /etc override/masklari) salt-okunur degerlendirilir (rapor yazmadan).",
        measures_en: "Evaluates /usr/lib/blaze/health-check/required.d with /etc overrides and /dev/null masks without mutating state.",
        thresholds_tr: &[
            "Tum zorunlu required.d saglik kapisi betikleri basarili gecmeli",
        ],
        thresholds_en: &[
            "All required Tier 1 health-check scripts must pass",
        ],
        impacts_tr: &["Zorunlu saglik kapisi basarisizligi TRIAL neslin GOOD ilan edilmesini engeller."],
        impacts_en: &["Required health gate failures prevent TRIAL generations from being marked GOOD."],
        remediation_id: None,
        autofix_tr: None,
        autofix_en: None,
        undo_tr: None,
        undo_en: None,
        manual_tr: &["`/usr/libexec/blazeos-system-health --required-only --dry-run` komutunu calistirarak detaylari gorun."],
        manual_en: &["Inspect details via `/usr/libexec/blazeos-system-health --required-only --dry-run`."],
    },
    RuleEntry {
        check_id: "PKG-001",
        category: DiagCategory::Packages,
        title_tr: "Birinci taraf kritik paket rpm -V butunlugu",
        title_en: "First-party critical package rpm -V integrity",
        measures_tr: "Kurulu birinci taraf BlazeOS/SolarUI paketlerinde `rpm -V` ile ikili dosya ve birim sapmalarini denetler (%config disi).",
        measures_en: "Runs `rpm -V` across installed BlazeOS/SolarUI packages, separating non-%config binary/unit drift from config edits.",
        thresholds_tr: &[
            "Ikili dosyalarda, libexec betiklerinde ve systemd birimlerinde beklenmeyen checksum/izin/boyut sapmasi olmamali",
        ],
        thresholds_en: &[
            "No unexpected digest/size/mode drift on binaries, libexec helpers, or systemd units",
        ],
        impacts_tr: &["Eksik veya degistirilmis paket ikilileri guncelleme ve kurtarma araclarini bozabilir."],
        impacts_en: &["Missing or modified package binaries break reliability and recovery tools."],
        remediation_id: None,
        autofix_tr: None,
        autofix_en: None,
        undo_tr: None,
        undo_en: None,
        manual_tr: &["Etkilenen paketi `dnf5 reinstall <paket>` ile onarin."],
        manual_en: &["Reinstall affected packages via `dnf5 reinstall <package>`."],
    },
    RuleEntry {
        check_id: "PKG-002",
        category: DiagCategory::Packages,
        title_tr: "Yarim kalmis veya kirik DNF5 offline /system-update baglantisi",
        title_en: "Stale or dangling DNF5 offline /system-update symlink",
        measures_tr: "/system-update sembolik baglantisini ve /usr/lib/sysimage/libdnf5/offline/offline-transaction-state.toml varligini kontrol eder.",
        measures_en: "Inspects /system-update via lstat and checks DNF5 offline transaction metadata consistency.",
        thresholds_tr: &[
            "/system-update baglantisi gecerli bir DNF5 offline islemine isaret etmeli veya hic bulunmamali",
        ],
        thresholds_en: &[
            "/system-update must either correspond to a valid staged DNF5 offline transaction or be absent",
        ],
        impacts_tr: &["Kirik /system-update baglantisi bir sonraki acilisi gereksiz offline-update hedefine yonlendirebilir."],
        impacts_en: &["A dangling /system-update symlink can mislead systemd offline-update target detection on boot."],
        remediation_id: Some("fix.clear_stale_system_update_link"),
        autofix_tr: Some("Hedef islem kaydi olmayan kirik/yetim /system-update sembolik bagini yedekleyip kaldirir."),
        autofix_en: Some("Records the symlink target and removes an orphaned/dangling /system-update symlink."),
        undo_tr: Some("Kaldirilan /system-update sembolik baglantisini tam hedefiyle geri olusturur."),
        undo_en: Some("Recreates the removed /system-update symlink with its exact recorded target."),
        manual_tr: &["`ls -la /system-update` ve `dnf5 offline status` ciktilarini dogrulayin."],
        manual_en: &["Check `ls -la /system-update` and `dnf5 offline status`."],
    },
    RuleEntry {
        check_id: "PKG-003",
        category: DiagCategory::Packages,
        title_tr: "Katmanli yapilandirma sozdizimi ve bekleyen goc adimlari",
        title_en: "Layered config syntax and pending configuration migrations",
        measures_tr: "3 katmanli TOML yapilandirmasini (`inspect_layers`) ve `blaze-config-migrate` defteri ile bekleyen numarali goc adimlarini denetler.",
        measures_en: "Checks 3-tier layered TOML configs and `blaze-config-migrate` hash-chained ledger / pending numbered steps.",
        thresholds_tr: &[
            "Tum .toml katman dosyalari gecerli ve sembolik bag olmayan duzenli dosya olmali",
            "Goc olay zinciri gecerli olmali ve bekleyen zorunlu sistem goc adimi kalmamali",
        ],
        thresholds_en: &[
            "All layered .toml files must parse cleanly as regular non-symlink files",
            "Migration ledger events.jsonl must verify and no pending system migrations should remain",
        ],
        impacts_tr: &["Sozdizimi hatasi SolarUI acilisinda varsayilanlara dusulmesine yol acar; bekleyen gocler eski yapilandirmayi birakir."],
        impacts_en: &["Malformed TOML drops back to defaults; pending migrations leave legacy system config keys behind."],
        remediation_id: Some("fix.apply_pending_config_migrations"),
        autofix_tr: Some("Gecerli katmanlarda bekleyen sistem `blaze-config-migrate` adimlarini SHA-256 yedekli uygular."),
        autofix_en: Some("Applies pending system `blaze-config-migrate` steps with SHA-256 pre-image backups."),
        undo_tr: Some("Bu islemde uygulanan `blaze-config-migrate` adimlarini ters sirayla geri sarar."),
        undo_en: Some("Rolls back the applied `blaze-config-migrate` steps in reverse order."),
        manual_tr: &["Sozdizimi hatasi varsa `blaze-config-migrate layers --json` ile hatali TOML dosyasini duzeltin."],
        manual_en: &["If a TOML syntax error is reported, inspect `blaze-config-migrate layers --json` and fix the file."],
    },
    RuleEntry {
        check_id: "SES-001",
        category: DiagCategory::Session,
        title_tr: "Kullanici last_good_config izin ve checksum butunlugu",
        title_en: "Per-user last_good_config permissions and checksum integrity",
        measures_tr: "$XDG_STATE_HOME/blazeos/last_good_config ve broken_config dizin izinlerini (0700), sembolik bag yoklugunu ve metadata.json SHA-256 ozetlerini denetler.",
        measures_en: "Verifies user-owned 0700/0600 permissions, non-symlink files, and metadata.json SHA-256 digests under last_good_config.",
        thresholds_tr: &[
            "last_good_config ve broken_config dizinleri 0700, icindeki dosyalar grup/diger erisimsiz (0600) olmali",
            "metadata.json SHA-256 ozetleri dosyalarla eslesmeli",
        ],
        thresholds_en: &[
            "last_good_config and broken_config directories must be mode 0700 with private files (0600)",
            "metadata.json SHA-256 digests must match promoted files",
        ],
        impacts_tr: &["Gevsek izinler oturum kurtarma verilerini acar; checksum bozulmasi son iyi ayara donusu engeller."],
        impacts_en: &["Permissive modes expose session recovery state; digest mismatches invalidate last-good fallback."],
        remediation_id: Some("fix.repair_session_state_permissions"),
        autofix_tr: Some("Dizin izinlerini 0700 ve duzenli dosya izinlerini 0600 seviyesine ceker."),
        autofix_en: Some("Tightens last_good_config/broken_config directory modes to 0700 and file modes to 0600."),
        undo_tr: Some("Degistirilen dizin ve dosya izinlerini onceki mod degerlerine geri dondurur."),
        undo_en: Some("Restores previous permission modes on updated session state directories and files."),
        manual_tr: &["Gecmis checksum bozuksa `blazeos-session-diagnose` veya `solar-session` ile gecerli Niri ayariyla yenileyin."],
        manual_en: &["If checksums drifted, validate user Niri config and re-promote `last_good_config` via `solar-session`."],
    },
    RuleEntry {
        check_id: "SES-002",
        category: DiagCategory::Session,
        title_tr: "Uzun omurlu <defunct> zombi surec taramasi",
        title_en: "Long-lived <defunct> zombie process scan",
        measures_tr: "/proc/<pid>/stat durumunu ('Z') ve surec baslangic yasini tarayarak waitpid bekleyen zombileri saptar.",
        measures_en: "Scans /proc/<pid>/stat for state 'Z' and zombie lifetime to detect parents leaking child processes.",
        thresholds_tr: &[
            "Yas >= 5 saniye olan zombi surec sayisi = 0 (20+ zombide FAIL)",
        ],
        thresholds_en: &[
            "Zero zombies aged >= 5 seconds (FAIL at >= 20 long-lived zombies)",
        ],
        impacts_tr: &["Sizan alt surecler bellek/PID tablosunu kirletir ve kapatma gecikmesine yol acar."],
        impacts_en: &["Leaked child processes clutter the process table and delay session teardown."],
        remediation_id: None,
        autofix_tr: None,
        autofix_en: None,
        undo_tr: None,
        undo_en: None,
        manual_tr: &["Raporlanan `ppid` ebeveyn surecini inceleyip temiz yeniden baslatin (otomatik kill uygulanmaz)."],
        manual_en: &["Inspect the reported parent PID (`ppid`) cleanly; `blaze-doctor` never kills arbitrary parent processes."],
    },
];

fn to_explanation(entry: &RuleEntry, lang: Lang) -> RuleExplanation {
    let pick_slice = |tr: &[&str], en: &[&str]| -> Vec<String> {
        let src = match lang {
            Lang::Tr => tr,
            Lang::En => en,
        };
        src.iter().map(|s| (*s).to_owned()).collect()
    };

    RuleExplanation {
        check_id: entry.check_id.to_owned(),
        category: entry.category,
        lang: lang.code().to_owned(),
        title: lang.pick(entry.title_tr, entry.title_en),
        what_it_measures: lang.pick(entry.measures_tr, entry.measures_en),
        thresholds: pick_slice(entry.thresholds_tr, entry.thresholds_en),
        possible_impacts: pick_slice(entry.impacts_tr, entry.impacts_en),
        remediation_id: entry.remediation_id.map(str::to_owned),
        safe_autofix: entry.remediation_id.is_some(),
        autofix_behavior: match (entry.autofix_tr, entry.autofix_en) {
            (Some(tr), Some(en)) => Some(lang.pick(tr, en)),
            _ => None,
        },
        undo_behavior: match (entry.undo_tr, entry.undo_en) {
            (Some(tr), Some(en)) => Some(lang.pick(tr, en)),
            _ => None,
        },
        manual_guidance: pick_slice(entry.manual_tr, entry.manual_en),
    }
}

/// Returns offline explanation for a specific rule ID (case-insensitive).
pub fn explain_rule(check_id: &str, lang: Lang) -> Result<RuleExplanation, DoctorError> {
    let normalized = check_id.trim().to_ascii_uppercase();
    let entry = CATALOG
        .iter()
        .find(|e| e.check_id == normalized)
        .ok_or_else(|| DoctorError::UnknownCheckId(check_id.trim().to_owned()))?;
    Ok(to_explanation(entry, lang))
}

/// Lists all registered deterministic v1 rules in stable catalog order.
pub fn list_rules(lang: Lang) -> Vec<RuleExplanation> {
    CATALOG.iter().map(|e| to_explanation(e, lang)).collect()
}

/// Checks whether a rule ID exists and has a whitelisted safe autofix.
pub fn lookup_remediation_id(check_id: &str) -> Result<Option<&'static str>, DoctorError> {
    let normalized = check_id.trim().to_ascii_uppercase();
    let entry = CATALOG
        .iter()
        .find(|e| e.check_id == normalized)
        .ok_or_else(|| DoctorError::UnknownCheckId(check_id.trim().to_owned()))?;
    Ok(entry.remediation_id)
}
