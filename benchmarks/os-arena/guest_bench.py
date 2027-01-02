#!/usr/bin/env python3
"""Standardized, distro-agnostic OS Arena benchmark & audit collector.

Runs identically inside any Linux VM (BlazeOS/Fedora, Pardus/Debian, CachyOS/Arch,
Ubuntu, Pop!_OS, Omarchy) using only Python 3 stdlib + universal Linux tools.
Outputs a single structured JSON report for fair apples-to-apples scoring.
"""
import hashlib
import json
import math
import multiprocessing as mp
import os
import platform
import re
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def run_cmd(cmd, timeout=60):
    try:
        p = subprocess.run(
            cmd,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            timeout=timeout,
            shell=isinstance(cmd, str),
        )
        return p.returncode, p.stdout.strip(), p.stderr.strip()
    except Exception as e:
        return -1, "", str(e)


def read_text(path):
    try:
        return Path(path).read_text(encoding="utf-8", errors="replace").strip()
    except Exception:
        return ""


def collect_stack():
    os_rel = {}
    for line in read_text("/etc/os-release").splitlines():
        if "=" in line and not line.startswith("#"):
            k, v = line.split("=", 1)
            os_rel[k.strip()] = v.strip().strip('"')

    _, kernel, _ = run_cmd(["uname", "-r"])
    _, glibc, _ = run_cmd("ldd --version | head -n 1")
    _, systemd_ver, _ = run_cmd("systemctl --version | head -n 1")
    _, fstype, _ = run_cmd(["findmnt", "-no", "FSTYPE", "/"])
    _, fsopts, _ = run_cmd(["findmnt", "-no", "OPTIONS", "/"])
    _, df_root, _ = run_cmd(["df", "-B1", "--output=size,used,avail,pcent", "/"])
    df_lines = df_root.splitlines()
    root_size = root_used = root_avail = 0
    if len(df_lines) >= 2:
        parts = df_lines[1].split()
        if len(parts) >= 3:
            root_size, root_used, root_avail = int(parts[0]), int(parts[1]), int(parts[2])

    pkg_mgr = "unknown"
    pkg_count = 0
    if shutil.which("rpm"):
        pkg_mgr = "dnf5/rpm" if shutil.which("dnf5") else "dnf/rpm"
        _, out, _ = run_cmd("rpm -qa | wc -l")
        pkg_count = int(out) if out.isdigit() else 0
    elif shutil.which("dpkg-query"):
        pkg_mgr = "apt/dpkg"
        _, out, _ = run_cmd("dpkg-query -f '.\\n' -W | wc -l")
        pkg_count = int(out) if out.isdigit() else 0
    elif shutil.which("pacman"):
        pkg_mgr = "pacman"
        _, out, _ = run_cmd("pacman -Q | wc -l")
        pkg_count = int(out) if out.isdigit() else 0

    _, mesa_ver, _ = run_cmd(
        "rpm -q --qf '%{VERSION}-%{RELEASE}' mesa-dri-drivers 2>/dev/null || "
        "dpkg-query -W -f='${Version}' mesa-libgallium 2>/dev/null || "
        "dpkg-query -W -f='${Version}' libgl1-mesa-dri 2>/dev/null || "
        "pacman -Q mesa 2>/dev/null | awk '{print $2}' || true"
    )
    _, pw_ver, _ = run_cmd("pipewire --version 2>/dev/null | tail -n 1 || true")
    _, gtk4_ver, _ = run_cmd(
        "rpm -q --qf '%{VERSION}' gtk4 2>/dev/null || "
        "dpkg-query -W -f='${Version}' libgtk-4-1 2>/dev/null || "
        "pacman -Q gtk4 2>/dev/null | awk '{print $2}' || true"
    )
    _, de_ver, _ = run_cmd(
        "niri --version 2>/dev/null || gnome-shell --version 2>/dev/null || "
        "Hyprland --version 2>/dev/null | head -n 1 || hyprland --version 2>/dev/null | head -n 1 || "
        "plasmashell --version 2>/dev/null | head -n 1 || kwin_wayland --version 2>/dev/null | head -n 1 || "
        "(command -v cosmic-comp >/dev/null && dpkg-query -W -f='COSMIC ${Version}' cosmic-session 2>/dev/null) || true"
    )
    _, flatpak_present, _ = run_cmd("command -v flatpak >/dev/null && flatpak --version || echo none")
    _, snap_present, _ = run_cmd("command -v snap >/dev/null && echo present || echo none")

    return {
        "pretty_name": os_rel.get("PRETTY_NAME", ""),
        "id": os_rel.get("ID", ""),
        "version_id": os_rel.get("VERSION_ID", ""),
        "kernel": kernel,
        "arch": platform.machine(),
        "glibc": glibc,
        "systemd": systemd_ver,
        "mesa": mesa_ver,
        "pipewire": pw_ver,
        "gtk4": gtk4_ver,
        "compositor_version": de_ver,
        "root_fstype": fstype,
        "root_mount_options": fsopts,
        "root_size_gib": round(root_size / (1024**3), 2),
        "root_used_gib": round(root_used / (1024**3), 2),
        "root_avail_gib": round(root_avail / (1024**3), 2),
        "package_manager": pkg_mgr,
        "package_count": pkg_count,
        "flatpak": flatpak_present,
        "snap": snap_present,
    }


def parse_systemd_secs(token):
    token = token.strip()
    m = re.match(r"^(?:(\d+)min\s+)?([\d.]+)(ms|s)$", token)
    if not m:
        return None
    mins = float(m.group(1) or 0)
    val = float(m.group(2))
    unit = m.group(3)
    if unit == "ms":
        val /= 1000.0
    return round(mins * 60.0 + val, 3)


def collect_boot():
    _, t_out, _ = run_cmd("systemd-analyze time")
    _, blame_out, _ = run_cmd("systemd-analyze blame | head -n 15")
    _, chain_out, _ = run_cmd("systemd-analyze critical-chain --no-pager | head -n 20")

    breakdown = {"raw": t_out}
    for key in ("firmware", "loader", "kernel", "initrd", "userspace"):
        m = re.search(rf"([\d.]+(?:ms|s)|\d+min\s+[\d.]+s)\s+\({key}\)", t_out)
        if m:
            breakdown[f"{key}_s"] = parse_systemd_secs(m.group(1))
    m_tot = re.search(r"=\s*([\d.]+(?:ms|s)|\d+min\s+[\d.]+s)", t_out)
    if m_tot:
        breakdown["total_s"] = parse_systemd_secs(m_tot.group(1))
    m_gui = re.search(r"graphical\.target reached after\s+([\d.]+(?:ms|s)|\d+min\s+[\d.]+s)", t_out)
    if m_gui:
        breakdown["graphical_target_s"] = parse_systemd_secs(m_gui.group(1))

    breakdown["top_blame"] = [l.strip() for l in blame_out.splitlines() if l.strip()][:12]
    breakdown["critical_chain"] = [l.rstrip() for l in chain_out.splitlines() if l.strip()][:15]
    return breakdown


def read_cpu_stat():
    line = read_text("/proc/stat").splitlines()[0]
    nums = [int(x) for x in line.split()[1:]]
    idle = nums[3] + (nums[4] if len(nums) > 4 else 0)
    total = sum(nums)
    return idle, total


def collect_memory_and_idle():
    # Measure 4s idle CPU usage cleanly
    i0, t0 = read_cpu_stat()
    time.sleep(4.0)
    i1, t1 = read_cpu_stat()
    idle_cpu_pct = round(100.0 * (1.0 - (i1 - i0) / max(1, (t1 - t0))), 2)

    mem = {}
    for line in read_text("/proc/meminfo").splitlines():
        if ":" in line:
            k, v = line.split(":", 1)
            m = re.match(r"\s*(\d+)", v)
            if m:
                mem[k.strip()] = int(m.group(1))  # KiB

    total_mib = round(mem.get("MemTotal", 0) / 1024.0, 1)
    avail_mib = round(mem.get("MemAvailable", 0) / 1024.0, 1)
    used_mib = round((mem.get("MemTotal", 0) - mem.get("MemAvailable", 0)) / 1024.0, 1)
    cached_mib = round((mem.get("Cached", 0) + mem.get("SReclaimable", 0)) / 1024.0, 1)
    slab_mib = round(mem.get("Slab", 0) / 1024.0, 1)
    swap_total_mib = round(mem.get("SwapTotal", 0) / 1024.0, 1)
    swap_used_mib = round((mem.get("SwapTotal", 0) - mem.get("SwapFree", 0)) / 1024.0, 1)

    _, swaps, _ = run_cmd("swapon --show --noheadings --bytes 2>/dev/null || true")
    _, proc_cnt, _ = run_cmd("ps -e --no-headers | wc -l")
    _, thr_cnt, _ = run_cmd("ps -eL --no-headers | wc -l")
    loadavg = read_text("/proc/loadavg")

    # Top RSS processes + compositor/shell breakdown via PSS from /proc/*/smaps_rollup
    top_procs = []
    shell_pss_kib = 0
    user_session_pss_kib = 0
    shell_keywords = (
        "niri", "quickshell", "qs", "solar-", "noctalia", "caelestia", "waybar", "swaybg",
        "hyprland", "hyprpaper", "hypridle", "hyprlock", "hyprsunset", "walker", "elephant",
        "mako", "swayosd", "uwsm", "greetd", "omarchy",
        "kwin_wayland", "plasmashell", "kded6", "ksmserver", "kglobalacceld", "org_kde_powerdevil",
        "plasmalogin", "cachyos-hello", "baloo_file", "xwaylandvideobridge", "kactivitymanagerd",
        "gnome-shell", "mutter", "gsd-", "gjs", "xdg-desktop-portal", "wireplumber",
        "pipewire", "evolution-", "tracker-", "localsearch", "tinydm", "gdm", "sddm",
        "cosmic-", "pop-launcher",
        "pardus-", "blaze-",
    )
    proc_list = []
    for p in Path("/proc").iterdir():
        if not p.name.isdigit():
            continue
        try:
            comm = (p / "comm").read_text(encoding="utf-8", errors="replace").strip()
            status = (p / "status").read_text(encoding="utf-8", errors="replace")
            uid = 0
            rss_kib = 0
            for ln in status.splitlines():
                if ln.startswith("Uid:"):
                    uid = int(ln.split()[1])
                elif ln.startswith("VmRSS:"):
                    rss_kib = int(ln.split()[1])
            pss_kib = rss_kib
            try:
                sr = (p / "smaps_rollup").read_text(encoding="utf-8", errors="replace")
                for ln in sr.splitlines():
                    if ln.startswith("Pss:"):
                        pss_kib = int(ln.split()[1])
                        break
            except Exception:
                pass
            if uid >= 1000:
                user_session_pss_kib += pss_kib
            if any(kw in comm.lower() for kw in shell_keywords):
                shell_pss_kib += pss_kib
            if rss_kib > 0:
                proc_list.append((pss_kib, rss_kib, int(p.name), uid, comm))
        except Exception:
            continue

    proc_list.sort(reverse=True)
    for pss_kib, rss_kib, pid, uid, comm in proc_list[:15]:
        top_procs.append({
            "comm": comm,
            "pid": pid,
            "uid": uid,
            "pss_mib": round(pss_kib / 1024.0, 1),
            "rss_mib": round(rss_kib / 1024.0, 1),
        })

    return {
        "mem_total_mib": total_mib,
        "mem_used_mib": used_mib,
        "mem_available_mib": avail_mib,
        "cached_mib": cached_mib,
        "slab_mib": slab_mib,
        "swap_total_mib": swap_total_mib,
        "swap_used_mib": swap_used_mib,
        "swaps": swaps.splitlines() if swaps else [],
        "user_session_pss_mib": round(user_session_pss_kib / 1024.0, 1),
        "desktop_shell_pss_mib": round(shell_pss_kib / 1024.0, 1),
        "process_count": int(proc_cnt) if proc_cnt.isdigit() else 0,
        "thread_count": int(thr_cnt) if thr_cnt.isdigit() else 0,
        "idle_cpu_pct": idle_cpu_pct,
        "loadavg": loadavg,
        "top_processes": top_procs,
    }


def _worker_cpu(n):
    # Deterministic pure-Python compute + SHA-256 workload
    h = hashlib.sha256(b"os-arena-seed")
    acc = 0
    for i in range(n):
        h.update(f"block-{i}".encode())
        acc += (i * 2654435761) & 0xFFFFFFFF
    return acc, h.hexdigest()[:8]


def _parse_openssl_8k(out):
    for line in out.splitlines():
        if "sha256" in line.lower() or "aes-256-gcm" in line.lower() or "evp" in line.lower():
            nums = re.findall(r"([\d.]+)k", line)
            if nums:
                # 16384-byte block (last column) in MiB/s
                return round(float(nums[-1]) / 1024.0, 2)
    return None


def collect_performance():
    res = {}

    # 1. Single-core Python CPU + SHA256
    t0 = time.perf_counter()
    _worker_cpu(250_000)
    res["py_cpu_single_s"] = round(time.perf_counter() - t0, 3)

    # 2. Multi-core (4 processes) Python CPU + SHA256
    t0 = time.perf_counter()
    with mp.Pool(4) as pool:
        pool.map(_worker_cpu, [250_000] * 4)
    res["py_cpu_multi4_s"] = round(time.perf_counter() - t0, 3)

    # 3. OpenSSL SHA-256 & AES-256-GCM (single & 4-core, 16 KiB blocks)
    if shutil.which("openssl"):
        _, o1, _ = run_cmd("openssl speed -seconds 3 -evp sha256 2>/dev/null", timeout=30)
        res["openssl_sha256_1c_mibs"] = _parse_openssl_8k(o1)
        _, o2, _ = run_cmd("openssl speed -multi 4 -seconds 3 -evp sha256 2>/dev/null", timeout=30)
        res["openssl_sha256_4c_mibs"] = _parse_openssl_8k(o2)
        _, o3, _ = run_cmd("openssl speed -multi 4 -seconds 3 -evp aes-256-gcm 2>/dev/null", timeout=30)
        res["openssl_aes256gcm_4c_mibs"] = _parse_openssl_8k(o3)

    # 4. Memory bandwidth (copy 8 x 64 MiB = 512 MiB)
    buf = bytearray(64 * 1024 * 1024)
    for i in range(0, len(buf), 4096):
        buf[i] = i & 0xFF
    t0 = time.perf_counter()
    for _ in range(8):
        dup = bytes(buf)
        _ = dup[-1]
    dt = max(1e-6, time.perf_counter() - t0)
    res["mem_copy_mibs"] = round((8 * 64.0) / dt, 1)
    del buf, dup

    # 5. Disk sequential write (256 MiB + fdatasync) & cold read (after drop_caches)
    with tempfile.TemporaryDirectory(prefix="os_arena_io_", dir="/var/tmp") as td:
        seq_file = Path(td) / "seq.bin"
        chunk = os.urandom(1024 * 1024)
        t0 = time.perf_counter()
        with open(seq_file, "wb") as f:
            for _ in range(256):
                f.write(chunk)
            f.flush()
            os.fdatasync(f.fileno())
        dt_w = max(1e-6, time.perf_counter() - t0)
        res["disk_seq_write_mibs"] = round(256.0 / dt_w, 1)

        # Drop page cache for honest cold sequential read
        try:
            Path("/proc/sys/vm/drop_caches").write_text("3\n")
        except Exception:
            pass
        t0 = time.perf_counter()
        with open(seq_file, "rb") as f:
            while f.read(1024 * 1024):
                pass
        dt_r = max(1e-6, time.perf_counter() - t0)
        res["disk_seq_read_mibs"] = round(256.0 / dt_r, 1)
        seq_file.unlink(missing_ok=True)

        # 6. Random 4K fsync latency + IOPS (1000 synced random 4K writes on 32 MiB file)
        rnd_file = Path(td) / "rnd.bin"
        with open(rnd_file, "wb") as f:
            f.truncate(32 * 1024 * 1024)
            os.fdatasync(f.fileno())
        blk = b"B" * 4096
        fd = os.open(str(rnd_file), os.O_RDWR)
        try:
            t0 = time.perf_counter()
            for i in range(1000):
                off = ((i * 7919) % 8192) * 4096
                os.pwrite(fd, blk, off)
                if (i & 3) == 3:
                    os.fdatasync(fd)
            os.fdatasync(fd)
            dt_rnd = max(1e-6, time.perf_counter() - t0)
            res["disk_rand4k_iops"] = round(1000.0 / dt_rnd, 1)
        finally:
            os.close(fd)
        rnd_file.unlink(missing_ok=True)

        # 7. SQLite transactional workload (5000 rows + 1000 indexed lookups + WAL)
        db_file = Path(td) / "bench.db"
        t0 = time.perf_counter()
        con = sqlite3.connect(str(db_file))
        con.execute("PRAGMA journal_mode=WAL")
        con.execute("PRAGMA synchronous=NORMAL")
        con.execute("CREATE TABLE items (id INTEGER PRIMARY KEY, k TEXT, v TEXT)")
        con.execute("CREATE INDEX idx_k ON items(k)")
        with con:
            con.executemany(
                "INSERT INTO items(k, v) VALUES (?, ?)",
                [(f"key-{i:06d}", f"payload-value-{i}" * 4) for i in range(5000)],
            )
        cur = con.cursor()
        hits = 0
        for i in range(0, 5000, 5):
            cur.execute("SELECT v FROM items WHERE k = ?", (f"key-{i:06d}",))
            if cur.fetchone():
                hits += 1
        con.execute("PRAGMA wal_checkpoint(TRUNCATE)")
        con.close()
        res["sqlite_txn_s"] = round(time.perf_counter() - t0, 3)
        res["sqlite_hits"] = hits

    # 8. Compression throughput (gzip & zstd on 32 MiB compressible text)
    sample = (b"BlazeOS vs Pardus 25.2 GNOME equal hardware Linux desktop benchmark line.\n" * 450000)
    with tempfile.TemporaryDirectory(prefix="os_arena_cmp_", dir="/var/tmp") as td:
        src = Path(td) / "sample.txt"
        src.write_bytes(sample)
        size_mib = len(sample) / (1024 * 1024)
        if shutil.which("gzip"):
            t0 = time.perf_counter()
            run_cmd(["gzip", "-c", str(src)], timeout=30)
            res["gzip_mibs"] = round(size_mib / max(1e-6, time.perf_counter() - t0), 1)
        if shutil.which("zstd"):
            t0 = time.perf_counter()
            run_cmd(["zstd", "-q", "-c", "-T4", str(src)], timeout=30)
            res["zstd_4t_mibs"] = round(size_mib / max(1e-6, time.perf_counter() - t0), 1)

    return res


def collect_security():
    sec = {}

    # MAC: SELinux & AppArmor
    _, sel_mode, _ = run_cmd("getenforce 2>/dev/null || echo unavailable")
    sec["selinux"] = sel_mode
    aa_enabled = read_text("/sys/module/apparmor/parameters/enabled")
    _, aa_out, _ = run_cmd("aa-status --json 2>/dev/null || aa-status 2>/dev/null | head -n 12 || true")
    sec["apparmor_enabled"] = aa_enabled
    sec["apparmor_summary"] = aa_out[:600]

    # Firewall
    _, fw_d, _ = run_cmd("systemctl is-active firewalld 2>/dev/null || true")
    _, ufw_s, _ = run_cmd("ufw status 2>/dev/null || true")
    _, nft_s, _ = run_cmd("nft list ruleset 2>/dev/null | wc -l || echo 0")
    sec["firewalld"] = fw_d or "not-installed"
    sec["ufw"] = ufw_s.splitlines()[0] if ufw_s else "not-installed"
    sec["nft_ruleset_lines"] = int(nft_s) if nft_s.isdigit() else 0

    # Listening sockets
    _, ss_out, _ = run_cmd("ss -tulnpH 2>/dev/null || true")
    ext_listeners = []
    all_listeners = []
    for ln in ss_out.splitlines():
        parts = ln.split()
        if len(parts) >= 5:
            local = parts[4]
            all_listeners.append(ln)
            if not (local.startswith("127.") or local.startswith("[::1]") or local.startswith("::1:")):
                ext_listeners.append(ln)
    sec["total_listening_sockets"] = len(all_listeners)
    sec["non_loopback_listeners"] = ext_listeners

    # Kernel hardening sysctls
    sysctl_keys = [
        "kernel.kptr_restrict",
        "kernel.dmesg_restrict",
        "kernel.yama.ptrace_scope",
        "kernel.unprivileged_bpf_disabled",
        "net.core.bpf_jit_harden",
        "kernel.randomize_va_space",
        "fs.protected_hardlinks",
        "fs.protected_symlinks",
        "fs.protected_fifos",
        "fs.protected_regular",
        "fs.suid_dumpable",
        "net.ipv4.conf.all.rp_filter",
        "net.ipv4.tcp_syncookies",
        "vm.mmap_min_addr",
    ]
    sysctls = {}
    for k in sysctl_keys:
        _, v, _ = run_cmd(["sysctl", "-n", k])
        sysctls[k] = v
    sec["sysctls"] = sysctls
    sec["kernel_lockdown"] = read_text("/sys/kernel/security/lockdown")

    # SUID/SGID surface
    _, suid_out, _ = run_cmd("find /usr/bin /usr/sbin /usr/libexec -xdev \\( -perm -4000 -o -perm -2000 \\) -type f 2>/dev/null | sort")
    suid_list = [x for x in suid_out.splitlines() if x.strip()]
    sec["suid_sgid_count"] = len(suid_list)
    sec["suid_sgid_sample"] = suid_list[:20]

    # Secure boot & disk encryption / snapshot capabilities
    _, sb, _ = run_cmd("mokutil --sb-state 2>/dev/null || true")
    sec["secure_boot"] = sb
    sec["has_btrfs_snapshots"] = shutil.which("btrfs") is not None and read_text("/proc/mounts").find(" btrfs ") != -1
    sec["has_blaze_bere"] = Path("/usr/bin/blaze-recovery").exists()
    sec["has_pardus_boot_repair"] = Path("/usr/bin/pardus-boot-repair").exists()
    _, pop_rec, _ = run_cmd("findmnt -no SOURCE /recovery 2>/dev/null || ls -d /recovery/casper* 2>/dev/null | head -n 1 || true")
    sec["has_pop_recovery"] = bool(pop_rec)

    return sec


def collect_stability():
    stab = {}
    _, failed, _ = run_cmd("systemctl --failed --no-legend --no-pager")
    failed_units = [l.strip() for l in failed.splitlines() if l.strip()]
    stab["failed_units_count"] = len(failed_units)
    stab["failed_units"] = failed_units

    _, jerr, _ = run_cmd("journalctl -b -p err..emerg --no-pager --output=short-monotonic 2>/dev/null")
    jerr_lines = [l for l in jerr.splitlines() if l.strip() and not l.startswith("-- ")]
    stab["journal_boot_errors_count"] = len(jerr_lines)
    stab["journal_boot_errors_sample"] = jerr_lines[:15]

    _, derr, _ = run_cmd("dmesg -l err,crit,alert,emerg 2>/dev/null || true")
    derr_lines = [l for l in derr.splitlines() if l.strip()]
    stab["dmesg_errors_count"] = len(derr_lines)
    stab["dmesg_errors_sample"] = derr_lines[:10]

    # Package DB integrity check
    if shutil.which("dnf5"):
        rc, out, _ = run_cmd("dnf5 check --dependencies 2>&1", timeout=60)
        stab["pkg_integrity_rc"] = rc
        stab["pkg_integrity_out"] = out[:400]
    elif shutil.which("dpkg"):
        rc1, out1, _ = run_cmd("dpkg --audit 2>&1", timeout=60)
        rc2, out2, _ = run_cmd("apt-get check 2>&1", timeout=60)
        stab["pkg_integrity_rc"] = rc1 or rc2
        stab["pkg_integrity_out"] = (out1 + "\n" + out2).strip()[:400]
    elif shutil.which("pacman"):
        rc, out, _ = run_cmd("pacman -Dk 2>&1", timeout=60)
        stab["pkg_integrity_rc"] = rc
        stab["pkg_integrity_out"] = out[:400]

    # Check whether Lynis is present and run quick audit if available
    if shutil.which("lynis"):
        _, lout, _ = run_cmd("lynis audit system --quick --no-colors 2>/dev/null", timeout=240)
        m_idx = re.search(r"Hardening index\s*:\s*(\d+)", lout)
        m_warn = re.search(r"Warnings\s*\((\d+)\)", lout)
        m_sugg = re.search(r"Suggestions\s*\((\d+)\)", lout)
        stab["lynis"] = {
            "hardening_index": int(m_idx.group(1)) if m_idx else None,
            "warnings": int(m_warn.group(1)) if m_warn else None,
            "suggestions": int(m_sugg.group(1)) if m_sugg else None,
        }
    return stab


def main():
    report = {
        "collected_at_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "stack": collect_stack(),
        "boot": collect_boot(),
        "memory_idle": collect_memory_and_idle(),
        "performance": collect_performance(),
        "security": collect_security(),
        "stability": collect_stability(),
    }
    print(json.dumps(report, indent=2, ensure_ascii=False))


if __name__ == "__main__":
    main()
