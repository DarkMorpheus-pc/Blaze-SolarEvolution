use std::fs;
use std::os::unix::fs::symlink;
use std::process::Command;

use blaze_config_migrate::{
    apply, plan, reset_user, rollback_step, rollback_to, status, verify_events, MigrateError,
    MigrateOptions, MigrationScope, PlannedStepState,
};
use solar_common::config::SolarConfig;
use solar_common::layered::{LayeredConfigPaths, LAYERED_SCHEMA_HEADER};
use tempfile::TempDir;

#[test]
fn system_migrations_apply_idempotently_and_rollback_cleanly() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    // Seed legacy system files before migrations.
    fs::create_dir_all(root.join("etc/xdg")).unwrap();
    fs::write(
        root.join("etc/xdg/mimeapps.list"),
        "[Default Applications]\ntext/plain=org.gnome.TextEditor.desktop\n",
    )
    .unwrap();

    fs::create_dir_all(root.join("etc/sddm.conf.d")).unwrap();
    let orig_sddm = "[Theme]\nCurrent=maldives\n#CursorTheme=breeze\n";
    fs::write(root.join("etc/sddm.conf"), orig_sddm).unwrap();
    let orig_blaze_sddm = "[Wayland]\nCompositorCommand=weston --shell=kiosk\n";
    fs::write(root.join("etc/sddm.conf.d/10-blaze-theme.conf"), orig_blaze_sddm).unwrap();

    fs::create_dir_all(root.join("etc/plymouth")).unwrap();
    let orig_ply = "[Daemon]\nTheme=blazeos\nShowDelay=0\n";
    fs::write(root.join("etc/plymouth/plymouthd.conf"), orig_ply).unwrap();

    fs::create_dir_all(root.join("etc/dconf/db/local.d")).unwrap();
    fs::create_dir_all(root.join("usr/share/icons/Colloid-Grey-Dark")).unwrap();
    fs::write(
        root.join("usr/share/icons/Colloid-Grey-Dark/index.theme"),
        "[Icon Theme]\n",
    )
    .unwrap();
    let orig_dconf = "[org/gnome/desktop/interface]\nicon-theme='Papirus-Dark'\n";
    fs::write(root.join("etc/dconf/db/local.d/00-blaze-theme"), orig_dconf).unwrap();

    fs::create_dir_all(root.join("etc/dnf/protected.d")).unwrap();
    let orig_prot = "gnome-shell\n";
    fs::write(root.join("etc/dnf/protected.d/fedora-workstation.conf"), orig_prot).unwrap();

    let orig_fstab = "UUID=aaaa /\tbtrfs\tsubvol=root,relatime,compress=zstd:1\t0 0\n";
    fs::write(root.join("etc/fstab"), orig_fstab).unwrap();

    fs::create_dir_all(root.join("etc/sysctl.d")).unwrap();
    let orig_sysctl = "# BlazeOS Kernel and Virtual Memory Tuning (SolarEvolution 5.15.4)\nkernel.kptr_restrict = 1\n";
    fs::write(
        root.join("etc/sysctl.d/99-blaze-optimization.conf"),
        orig_sysctl,
    )
    .unwrap();

    let opts = MigrateOptions {
        scope: MigrationScope::System,
        target_root: root.to_path_buf(),
        user_config_root: None,
        state_dir: None,
    };

    let planned = plan(&opts).unwrap();
    assert_eq!(planned.len(), 7);
    assert!(planned
        .iter()
        .all(|p| p.state == PlannedStepState::PendingMutation));

    // Dry-run leaves target files untouched.
    let dry = apply(&opts, None, true).unwrap();
    assert_eq!(dry.applied.len(), 7);
    assert_eq!(fs::read_to_string(root.join("etc/sddm.conf")).unwrap(), orig_sddm);

    // Apply up to step 3 first, then apply remaining steps.
    let first_half = apply(&opts, Some("3"), false).unwrap();
    assert_eq!(first_half.applied.len(), 3);
    assert!(fs::read_to_string(root.join("etc/xdg/mimeapps.list"))
        .unwrap()
        .contains("inode/directory=org.gnome.Nautilus.desktop"));
    assert!(fs::read_to_string(root.join("etc/sddm.conf"))
        .unwrap()
        .contains("Current=pixie"));
    assert!(fs::read_to_string(root.join("etc/plymouth/plymouthd.conf"))
        .unwrap()
        .contains("UseSimpledrm=0"));
    assert!(root.join("etc/dnf/protected.d/fedora-workstation.conf").exists());

    let second_half = apply(&opts, None, false).unwrap();
    assert_eq!(second_half.applied.len(), 4);
    assert_eq!(second_half.already_recorded.len(), 3);
    assert!(fs::read_to_string(root.join("etc/dconf/db/local.d/00-blaze-theme"))
        .unwrap()
        .contains("icon-theme='Colloid-Grey-Dark'"));
    assert!(!root.join("etc/dnf/protected.d/fedora-workstation.conf").exists());
    assert!(fs::read_to_string(root.join("etc/fstab"))
        .unwrap()
        .contains("subvol=root,noatime,compress=zstd:1"));
    assert!(fs::read_to_string(root.join("etc/sysctl.d/99-blaze-optimization.conf"))
        .unwrap()
        .contains("kernel.kptr_restrict = 2"));

    // Idempotent second full apply creates zero extra events.
    let v1 = verify_events(&opts).unwrap();
    assert!(v1.valid);
    assert_eq!(v1.event_count, 7);
    let noop = apply(&opts, None, false).unwrap();
    assert!(noop.applied.is_empty());
    assert_eq!(noop.already_recorded.len(), 7);
    assert_eq!(verify_events(&opts).unwrap().event_count, 7);

    // Single-step rollback of 0007 restores 99-blaze-optimization.conf cleanly.
    let rb7 = rollback_step(&opts, "0007_sysctl_516_hardening", false).unwrap();
    assert_eq!(rb7.rolled_back, vec!["0007_sysctl_516_hardening"]);
    assert_eq!(
        fs::read_to_string(root.join("etc/sysctl.d/99-blaze-optimization.conf")).unwrap(),
        orig_sysctl
    );

    // Full rollback --to 0 restores every migrated file byte-for-byte.
    let rb_all = rollback_to(&opts, "0", false).unwrap();
    assert_eq!(rb_all.rolled_back.len(), 6);
    assert_eq!(fs::read_to_string(root.join("etc/fstab")).unwrap(), orig_fstab);
    assert_eq!(
        fs::read_to_string(root.join("etc/dnf/protected.d/fedora-workstation.conf")).unwrap(),
        orig_prot
    );
    assert_eq!(fs::read_to_string(root.join("etc/sddm.conf")).unwrap(), orig_sddm);
    assert_eq!(
        fs::read_to_string(root.join("etc/sddm.conf.d/10-blaze-theme.conf")).unwrap(),
        orig_blaze_sddm
    );
    assert_eq!(
        fs::read_to_string(root.join("etc/plymouth/plymouthd.conf")).unwrap(),
        orig_ply
    );
    assert_eq!(
        fs::read_to_string(root.join("etc/dconf/db/local.d/00-blaze-theme")).unwrap(),
        orig_dconf
    );
    assert!(verify_events(&opts).unwrap().valid);
    assert_eq!(status(&opts).unwrap().applied_steps.len(), 0);
}

#[test]
fn user_migrations_compact_monolithic_toml_preserve_system_layer_and_reject_symlinks() {
    let tmp = TempDir::new().unwrap();
    let sys_root = tmp.path().join("sys");
    let user_cfg = tmp.path().join("user_cfg");
    let state_dir = tmp.path().join("user_state/migrations");

    fs::create_dir_all(sys_root.join("etc/solarui")).unwrap();
    fs::write(
        sys_root.join("etc/solarui/config.toml"),
        "[display]\nscale = 1.5\n",
    )
    .unwrap();

    // Monolithic old user config matching defaults except taskbar.enabled = true.
    let mut old_cfg = SolarConfig::default();
    old_cfg.taskbar.enabled = true;
    fs::create_dir_all(user_cfg.join("solarui")).unwrap();
    fs::write(
        user_cfg.join("solarui/config.toml"),
        toml::to_string_pretty(&old_cfg).unwrap(),
    )
    .unwrap();

    fs::create_dir_all(user_cfg.join("xdg-desktop-portal")).unwrap();
    fs::write(
        user_cfg.join("xdg-desktop-portal/solarui-portals.conf"),
        "[preferred]\ndefault=gtk;\norg.freedesktop.impl.portal.Wallpaper=gtk;\n",
    )
    .unwrap();

    let opts = MigrateOptions {
        scope: MigrationScope::User,
        target_root: sys_root.clone(),
        user_config_root: Some(user_cfg.clone()),
        state_dir: Some(state_dir.clone()),
    };

    let rep = apply(&opts, None, false).unwrap();
    assert_eq!(rep.applied.len(), 2);

    let compacted = fs::read_to_string(user_cfg.join("solarui/config.toml")).unwrap();
    assert!(compacted.starts_with(LAYERED_SCHEMA_HEADER));
    assert!(compacted.contains("enabled = true"));
    assert!(!compacted.contains("scale = 1.5"));

    let portal = fs::read_to_string(user_cfg.join("xdg-desktop-portal/solarui-portals.conf")).unwrap();
    assert!(portal.contains("org.freedesktop.impl.portal.Wallpaper=blazeos;gtk;"));

    // Resetting user layer leaves system layer (display.scale = 1.5) active!
    reset_user(&opts, false).unwrap();
    let layered = LayeredConfigPaths::with_roots(&sys_root, &user_cfg);
    let eff = SolarConfig::try_load_layered(&layered).unwrap();
    assert!(!eff.taskbar.enabled);
    assert!((eff.display.scale - 1.5).abs() < 1e-6);

    // Symlink in user config root is refused before modifying external file.
    let outside = tmp.path().join("outside-secret.conf");
    fs::write(&outside, "org.freedesktop.impl.portal.Wallpaper=gtk;\n").unwrap();
    fs::remove_file(user_cfg.join("xdg-desktop-portal/solarui-portals.conf")).unwrap();
    symlink(
        &outside,
        user_cfg.join("xdg-desktop-portal/solarui-portals.conf"),
    )
    .unwrap();
    let rb = rollback_to(&opts, "0", false);
    assert!(matches!(rb, Err(MigrateError::UnsafePath(_))));
    assert_eq!(
        fs::read_to_string(&outside).unwrap(),
        "org.freedesktop.impl.portal.Wallpaper=gtk;\n"
    );
}

#[test]
fn tampered_events_chain_aborts_before_mutation_and_binary_cli_works() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    fs::create_dir_all(root.join("etc/xdg")).unwrap();
    fs::write(
        root.join("etc/xdg/mimeapps.list"),
        "[Default Applications]\ntext/plain=a.desktop\n",
    )
    .unwrap();

    let bin = env!("CARGO_BIN_EXE_blaze-config-migrate");
    let out = Command::new(bin)
        .args(["--scope", "system", "--target-root"])
        .arg(root)
        .args(["--json", "apply"])
        .output()
        .unwrap();
    assert!(out.status.success(), "stderr={}", String::from_utf8_lossy(&out.stderr));

    // Tamper with events.jsonl and confirm exit code 4 (AUDIT_TAMPERED) before any mutation.
    let events_path = root.join("var/lib/blaze/migrations/events.jsonl");
    let raw = fs::read_to_string(&events_path).unwrap();
    fs::write(&events_path, raw.replace("APPLIED", "TAMPERED")).unwrap();

    let out_bad = Command::new(bin)
        .args(["--scope", "system", "--target-root"])
        .arg(root)
        .args(["rollback", "--to", "0"])
        .output()
        .unwrap();
    assert_eq!(out_bad.status.code(), Some(4));
}

#[test]
fn intermediate_directory_symlink_is_rejected_and_reset_user_uses_user_state_by_default() {
    let tmp = TempDir::new().unwrap();
    let xdg_cfg = tmp.path().join("cfg");
    let xdg_state = tmp.path().join("state");
    let outside_dir = tmp.path().join("outside_dir");
    fs::create_dir_all(&xdg_cfg).unwrap();
    fs::create_dir_all(&xdg_state).unwrap();
    fs::create_dir_all(&outside_dir).unwrap();
    fs::write(
        outside_dir.join("solarui-portals.conf"),
        "org.freedesktop.impl.portal.Wallpaper=gtk;\n",
    )
    .unwrap();

    // Intermediate directory symlink inside $XDG_CONFIG_HOME must be rejected!
    symlink(&outside_dir, xdg_cfg.join("xdg-desktop-portal")).unwrap();
    let user_opts = MigrateOptions {
        scope: MigrationScope::User,
        target_root: tmp.path().to_path_buf(),
        user_config_root: Some(xdg_cfg.clone()),
        state_dir: Some(xdg_state.join("blazeos/migrations")),
    };
    let err = plan(&user_opts).unwrap_err();
    assert!(matches!(err, MigrateError::UnsafePath(_)));
    assert_eq!(
        fs::read_to_string(outside_dir.join("solarui-portals.conf")).unwrap(),
        "org.freedesktop.impl.portal.Wallpaper=gtk;\n"
    );

    // Invoking `blaze-config-migrate reset-user` WITHOUT `--scope` or `--state-dir`
    // must use XDG_STATE_HOME/blazeos/migrations, never /var/lib/blaze/migrations.
    fs::create_dir_all(xdg_cfg.join("solarui")).unwrap();
    fs::write(
        xdg_cfg.join("solarui/config.toml"),
        "[taskbar]\nenabled = true\n",
    )
    .unwrap();
    let bin = env!("CARGO_BIN_EXE_blaze-config-migrate");
    let out = Command::new(bin)
        .env("XDG_CONFIG_HOME", &xdg_cfg)
        .env("XDG_STATE_HOME", &xdg_state)
        .args(["--target-root"])
        .arg(tmp.path())
        .args(["--json", "reset-user"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "reset-user failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(xdg_state.join("blazeos/migrations/events.jsonl").is_file());
    assert!(!tmp.path().join("var/lib/blaze/migrations").exists());
    let reset_txt = fs::read_to_string(xdg_cfg.join("solarui/config.toml")).unwrap();
    assert!(reset_txt.starts_with(LAYERED_SCHEMA_HEADER));

    // Reject explicit `--scope system reset-user`.
    let bad = Command::new(bin)
        .args(["--scope", "system", "reset-user"])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));
}
