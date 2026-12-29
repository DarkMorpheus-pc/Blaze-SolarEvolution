#!/usr/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Dracut module embedding BlazeOS Screen of Death (blaze-death-screen) and
# standalone BERP TUI (blaze-recovery) into initramfs so kernel/rootfs faults
# and Hard Reset wipes always land in BlazeOS's recovery guard instead of a
# locked sulogin prompt.

check() {
    [ -x /usr/bin/blaze-death-screen ] || return 1
    return 0
}

depends() {
    echo "btrfs"
    return 0
}

installkernel() {
    hostonly="" instmods squashfs overlay loop ext4 vfat btrfs
    hostonly="" instmods nvme ahci virtio_blk virtio_scsi virtio_pci virtio_mmio sd_mod usb_storage uas xhci_pci xhci_plat_hcd dwc3 ufshcd_core ufshcd_pltfrm mmc_block sdhci_pltfrm usbhid hid_generic
}

install() {
    inst_simple /usr/bin/blaze-death-screen /usr/bin/blaze-death-screen
    chmod 0755 "${initdir}/usr/bin/blaze-death-screen"

    if [ -x /usr/bin/blaze-recovery ]; then
        inst_multiple /usr/bin/blaze-recovery
    fi

    inst_multiple -o stty dd chvt clear reset sync reboot poweroff \
        btrfs findmnt lsblk blkid blockdev mount umount losetup kexec modprobe sulogin \
        sha256sum awk grep dirname mkdir

    # Ensure udev callouts referencing /sbin/blockdev (99-blaze-recovery-vault.rules) always resolve inside initramfs.
    if [ ! -e "${initdir}/sbin/blockdev" ]; then
        if [ -x /usr/bin/blockdev ]; then
            inst_simple /usr/bin/blockdev /sbin/blockdev
        elif [ -x /sbin/blockdev ]; then
            inst_simple /sbin/blockdev /sbin/blockdev
        fi
    fi

    for unit_dir in \
        "${initdir}/etc/systemd/system/emergency.service.d" \
        "${initdir}/etc/systemd/system/dracut-emergency.service.d" \
        "${initdir}/etc/systemd/system/rescue.service.d"; do
        mkdir -p "$unit_dir"
        cat > "${unit_dir}/99-blaze-death-screen.conf" <<'EOF'
[Unit]
Conflicts=plymouth-start.service plymouth-quit-wait.service

[Service]
ExecStartPre=-/usr/bin/plymouth --wait quit
ExecStartPre=-/usr/bin/chvt 1
ExecStart=
ExecStart=-/usr/bin/blaze-death-screen
StandardInput=tty-force
StandardOutput=tty
StandardError=tty
TTYPath=/dev/tty1
TTYReset=yes
TTYVHangup=yes
EOF
    done

    inst_hook emergency 00 "${moddir}/blaze-emergency-hook.sh"
    inst_hook pre-pivot 40 "${moddir}/blaze-fstab-device-timeout.sh"
    inst_hook pre-pivot 50 "${moddir}/blaze-bere-overlay-mount.sh"
}
