#!/usr/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Dracut pre-pivot hook: cap per-device wait timeout on installed boots so a
# corrupted /etc/fstab UUID fails into emergency.target + blaze-death-screen
# within ~20s instead of stalling under Plymouth for 45-90s.

cmdline="$(cat /proc/cmdline 2>/dev/null || true)"
case " $cmdline " in
    *" rd.live.image "*|*" systemd.unit=blaze-recovery-gui.target "*|*" systemd.unit=blaze-recovery.target "*)
        return 0 2>/dev/null || exit 0
        ;;
esac

if [ -f /sysroot/etc/fstab ]; then
    mkdir -p /run/systemd/system/device.d
    chmod 0755 /run/systemd/system/device.d
    cat > /run/systemd/system/device.d/99-blaze-device-timeout.conf <<'EOF'
[Unit]
JobRunningTimeoutSec=20s
EOF
    chmod 0644 /run/systemd/system/device.d/99-blaze-device-timeout.conf
fi
