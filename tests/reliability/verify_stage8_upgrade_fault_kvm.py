#!/usr/bin/env python3
"""Master Sprint 1 Stage 8 Dual-Firmware QEMU Upgrade & Fault Injection Suite.

Exercises BOTH Legacy BIOS (SeaBIOS -> GRUB2 i386-pc) AND UEFI OVMF (OVMF -> BOOTX64.EFI GRUB2)
without `-kernel` bypass on all target boots:
  - Golden N-1 disk (`layout_version=1`, RPMs 5.05.0-1, dual BIOS+UEFI bootloaders)
  - T8:  Disk headroom preflight rejection (/boot < 250 MiB, Btrfs < 5 GiB) -> exit 3
  - T1a: Mid-download power cut during `blazeos-update prepare` -> clean recovery
  - T6:  Real HTTP repo + `dnf5 upgrade --offline` + `/usr/libexec/blazeos-offline-update`
         (`v1 -> v2` subvolume migration, `/home` & custom Niri/Flatpak/log preservation) -> `GOOD`
  - T4:  UID 1000 Tier 2 Session Health (`niri.kdl` recovery without touching `grubenv`/`GenerationStore`)
  - PerfBudget: Installed desktop budget (`<= 550 MB` PSS, `<= 5%` CPU, `<= 10` bg procs, `0` zombies, PSI)
  - T1b: Mid-RPM `%post` power cut during `dnf5 offline _execute` (`blaze_txn=pending`) -> fallback snapshot rollback
  - T1c: Post-transaction truncated initramfs power cut (`blaze_txn=pending`) -> pinned kernel + fallback rollback
  - T3:  Real RPM `akmod-failtest` + `critical-akmods.d/failtest.conf` Driver Gate block (`exit 5`) -> old kernel held
  - T2:  Early-failing new kernel `TRIAL(2)` exhaustion (`2 -> 1 -> 0`) -> pinned old kernel + fallback rollback
  - T5:  Real `blaze-broken-akrep` RPM breaks `akrepd.service` -> `required.d` fails `TRIAL(2)` -> rollback to `GOOD`
  - T9:  Second failure on `post_rollback_guard_gen` -> `exit 7` (`BERE`) auto-boot via real BIOS & UEFI GRUB2
"""
from __future__ import annotations

import argparse
import gzip
import hashlib
import io
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import time

REPO_ROOT = Path(__file__).resolve().parents[2]
OVERLAY_DIR = REPO_ROOT / "blazeos_custom_apps"
RELEASE_DIR = REPO_ROOT / "solarui" / "target" / "release"
QEMU_IMAGE = os.environ.get("BLAZE_QEMU_IMAGE", "localhost/blaze-f45-qemu:latest")

RUST_BINS = [
    RELEASE_DIR / "blaze-gen",
    RELEASE_DIR / "blaze-layout",
    RELEASE_DIR / "blaze-kernel-pin",
    RELEASE_DIR / "blaze-bootctl",
    RELEASE_DIR / "blaze-recovery",
    RELEASE_DIR / "solar-session",
]

HOST_TOOLS = [
    "/usr/bin/awk",
    "/usr/bin/basename",
    "/usr/bin/bash",
    "/usr/bin/blkid",
    "/usr/bin/btrfs",
    "/usr/bin/cat",
    "/usr/bin/chmod",
    "/usr/bin/chown",
    "/usr/bin/chroot",
    "/usr/bin/cmp",
    "/usr/bin/cp",
    "/usr/bin/cpio",
    "/usr/bin/cut",
    "/usr/bin/date",
    "/usr/bin/dd",
    "/usr/bin/df",
    "/usr/bin/dirname",
    "/usr/bin/dnf5",
    "/usr/bin/env",
    "/usr/bin/fallocate",
    "/usr/bin/find",
    "/usr/bin/findmnt",
    "/usr/bin/flock",
    "/usr/bin/free",
    "/usr/bin/grep",
    "/usr/bin/grub2-bios-setup",
    "/usr/bin/grub2-editenv",
    "/usr/bin/grub2-install",
    "/usr/bin/grub2-mkconfig",
    "/usr/bin/grub2-mkrelpath",
    "/usr/bin/grub2-probe",
    "/usr/bin/grub2-script-check",
    "/usr/bin/grubby",
    "/usr/bin/gzip",
    "/usr/bin/head",
    "/usr/bin/id",
    "/usr/bin/insmod",
    "/usr/bin/ip",
    "/usr/bin/kill",
    "/usr/bin/ln",
    "/usr/bin/ls",
    "/usr/bin/lsblk",
    "/usr/bin/mkdir",
    "/usr/bin/mkfs.btrfs",
    "/usr/bin/mkfs.ext4",
    "/usr/bin/mkfs.vfat",
    "/usr/bin/mktemp",
    "/usr/bin/modinfo",
    "/usr/bin/mount",
    "/usr/bin/mountpoint",
    "/usr/bin/mv",
    "/usr/bin/niri",
    "/usr/bin/pkill",
    "/usr/bin/ps",
    "/usr/bin/python3",
    "/usr/bin/python3.15",
    "/usr/bin/readlink",
    "/usr/bin/realpath",
    "/usr/bin/rm",
    "/usr/bin/rmdir",
    "/usr/bin/rpm",
    "/usr/bin/rpmdb",
    "/usr/bin/rpmkeys",
    "/usr/bin/rpmlua",
    "/usr/bin/rpmsort",
    "/usr/bin/sed",
    "/usr/bin/seq",
    "/usr/bin/sfdisk",
    "/usr/bin/sh",
    "/usr/bin/sha256sum",
    "/usr/bin/sleep",
    "/usr/bin/sort",
    "/usr/bin/stat",
    "/usr/bin/stdbuf",
    "/usr/bin/switch_root",
    "/usr/bin/sync",
    "/usr/bin/tail",
    "/usr/bin/tar",
    "/usr/bin/tee",
    "/usr/bin/test",
    "/usr/bin/tr",
    "/usr/bin/touch",
    "/usr/bin/umount",
    "/usr/bin/uname",
    "/usr/bin/wc",
    "/usr/libexec/coreutils/libstdbuf.so",
]


def detect_host_kernel() -> tuple[str, Path]:
    rel = os.uname().release
    cand = Path(f"/boot/vmlinuz-{rel}")
    if cand.is_file() and os.access(cand, os.R_OK):
        return rel, cand
    for p in sorted(Path("/boot").glob("vmlinuz-*"), reverse=True):
        if "rescue" not in p.name and os.access(p, os.R_OK):
            return p.name.removeprefix("vmlinuz-"), p
    raise RuntimeError("No readable /boot/vmlinuz-* kernel found on host")


def resolve_shared_libs(binaries: list[Path]) -> list[Path]:
    ldd_re = re.compile(r"(?:/[^\s=>]+)")
    seen: set[Path] = set()
    libs: dict[str, Path] = {}
    queue = [b for b in binaries if b.exists()]
    while queue:
        b = queue.pop(0)
        if b in seen:
            continue
        seen.add(b)
        res = subprocess.run(["ldd", str(b)], capture_output=True, text=True, check=False)
        for tok in ldd_re.findall(res.stdout):
            p = Path(tok)
            if not p.exists():
                continue
            libs[str(p)] = p
            real_p = p.resolve()
            if real_p != p and real_p.exists():
                libs[str(real_p)] = real_p
                queue.append(real_p)
    return sorted(libs.values(), key=str)


def copy_with_symlinks(stage: Path, host_path: Path) -> None:
    real_path = host_path.resolve()
    real_dst = stage / str(real_path).lstrip("/")
    real_dst.parent.mkdir(parents=True, exist_ok=True)
    if real_path.is_file() and not real_dst.exists():
        shutil.copy2(real_path, real_dst)
    dst = stage / str(host_path).lstrip("/")
    if dst.exists() or dst.is_symlink():
        return
    if host_path.is_symlink():
        dst.parent.mkdir(parents=True, exist_ok=True)
        os.symlink(os.readlink(host_path), dst)


def copy_tree_clean(src: Path, dst: Path, *, ignore_names: set[str] | None = None) -> None:
    ignore = ignore_names or {"__pycache__", "test", "idlelib", "tkinter"}
    shutil.copytree(
        src,
        dst,
        symlinks=True,
        dirs_exist_ok=True,
        ignore=lambda _d, names: [n for n in names if n in ignore],
    )


def init_stage_dirs(stage: Path) -> None:
    for d in (
        "usr/bin",
        "usr/libexec",
        "usr/lib/blaze/health-check/required.d",
        "usr/lib/blaze/health-check/wanted.d",
        "usr/lib/blaze/stage8",
        "usr/lib/rpm",
        "usr/lib64",
        "usr/share/grub",
        "usr/share/wayland-sessions",
        "etc/solarui",
        "etc/sddm",
        "dev",
        "proc",
        "sys",
        "tmp",
        "run",
        "opt/kmods",
    ):
        (stage / d).mkdir(parents=True, exist_ok=True)
    if not (stage / "usr/sbin").exists() and not (stage / "usr/sbin").is_symlink():
        os.symlink("bin", stage / "usr/sbin")
    for link_name, target in (
        ("bin", "usr/bin"),
        ("sbin", "usr/sbin"),
        ("lib", "usr/lib"),
        ("lib64", "usr/lib64"),
    ):
        lp = stage / link_name
        if not lp.exists() and not lp.is_symlink():
            os.symlink(target, lp)


def build_newc_cpio(stage: Path, out_cpio_gz: Path) -> None:
    entries: list[Path] = []
    for root, dirs, files in os.walk(stage, followlinks=False):
        rpath = Path(root)
        for name in sorted(dirs) + sorted(files):
            entries.append(rpath / name)

    buf = io.BytesIO()
    ino = 100
    for path in entries:
        rel = str(path.relative_to(stage)).encode("utf-8")
        st = os.lstat(path)
        mode = st.st_mode
        nlink = 2 if stat.S_ISDIR(mode) else 1
        payload = b""
        if stat.S_ISLNK(mode):
            payload = os.readlink(path).encode("utf-8")
        elif stat.S_ISREG(mode):
            payload = path.read_bytes()
        size = len(payload)
        name_bytes = rel + b"\x00"
        header = (
            f"070701{ino:08X}{mode:08X}{0:08X}{0:08X}{nlink:08X}{0:08X}"
            f"{size:08X}{0:08X}{0:08X}{0:08X}{0:08X}{len(name_bytes):08X}{0:08X}"
        ).encode("ascii")
        buf.write(header)
        buf.write(name_bytes)
        while buf.tell() % 4 != 0:
            buf.write(b"\x00")
        if payload:
            buf.write(payload)
            while buf.tell() % 4 != 0:
                buf.write(b"\x00")
        ino += 1

    trailer = b"TRAILER!!\x00"
    header = (
        f"070701{ino:08X}{0:08X}{0:08X}{0:08X}{1:08X}{0:08X}"
        f"{0:08X}{0:08X}{0:08X}{0:08X}{0:08X}{len(trailer):08X}{0:08X}"
    ).encode("ascii")
    buf.write(header)
    buf.write(trailer)
    while buf.tell() % 4 != 0:
        buf.write(b"\x00")

    with gzip.open(out_cpio_gz, "wb", compresslevel=1) as gz:
        gz.write(buf.getvalue())


def build_rpm_package(
    topdir: Path,
    *,
    name: str,
    version: str,
    release: str,
    summary: str,
    install_body: str,
    files_list: list[str],
    post_body: str = "",
    posttrans_body: str = "",
    provides_list: list[str] | None = None,
) -> Path:
    specs = topdir / "SPECS"
    specs.mkdir(parents=True, exist_ok=True)
    spec_path = specs / f"{name}-{version}-{release}.spec"
    files_block = "\n".join(files_list)
    post_sec = f"%post\n{post_body}\n" if post_body else ""
    posttrans_sec = f"%posttrans\n{posttrans_body}\n" if posttrans_body else ""
    prov_sec = "".join(f"Provides: {p}\n" for p in (provides_list or []))
    spec_text = (
        "%global debug_package %{nil}\n"
        "%global _build_id_links none\n"
        f"Name: {name}\n"
        f"Version: {version}\n"
        f"Release: {release}\n"
        f"Summary: {summary}\n"
        "License: GPL-3.0-or-later\n"
        "BuildArch: noarch\n"
        f"{prov_sec}"
        "%description\n"
        f"{summary}\n"
        "%install\n"
        f"{install_body}\n"
        f"{post_sec}"
        f"{posttrans_sec}"
        "%files\n"
        f"{files_block}\n"
    )
    spec_path.write_text(spec_text, encoding="utf-8")
    subprocess.run(
        ["rpmbuild", "--define", f"_topdir {topdir}", "-bb", str(spec_path)],
        check=True,
        capture_output=True,
        text=True,
    )
    rpm_out = topdir / "RPMS/noarch" / f"{name}-{version}-{release}.noarch.rpm"
    if not rpm_out.is_file():
        raise FileNotFoundError(f"Expected RPM not built: {rpm_out}")
    return rpm_out


def _xml_esc(s: str) -> str:
    return (
        s.replace("&", "&amp;")
        .replace("<", "&lt;")
        .replace(">", "&gt;")
        .replace('"', "&quot;")
        .replace("'", "&apos;")
    )


def index_rpm_repo(repo_dir: Path, rpm_paths: list[Path]) -> None:
    """Writes RPM-MD repodata/ for `rpm_paths` inside `repo_dir` without host createrepo_c."""
    repo_dir.mkdir(parents=True, exist_ok=True)
    repodata = repo_dir / "repodata"
    repodata.mkdir(parents=True, exist_ok=True)

    primary_pkgs: list[str] = []
    filelists_pkgs: list[str] = []
    other_pkgs: list[str] = []

    qf = "%{NAME}|%{ARCH}|%{EPOCHNUM}|%{VERSION}|%{RELEASE}|%{SUMMARY}|%{DESCRIPTION}|%{SIZE}|%{BUILDTIME}|%{SOURCERPM}"
    for src in rpm_paths:
        dst = repo_dir / src.name
        shutil.copy2(src, dst)
        raw_bytes = dst.read_bytes()
        sha = hashlib.sha256(raw_bytes).hexdigest()
        sz = len(raw_bytes)
        meta = subprocess.check_output(["rpm", "-qp", "--qf", qf, str(dst)], text=True).split("|")
        nm, ar, ep, vr, rl, sm, ds, isz, bt, sr = meta
        flist = [
            f
            for f in subprocess.check_output(["rpm", "-qpl", str(dst)], text=True).splitlines()
            if f.strip()
        ]
        primary_pkgs.append(
            f'<package type="rpm"><name>{_xml_esc(nm)}</name><arch>{_xml_esc(ar)}</arch>'
            f'<version epoch="{_xml_esc(ep)}" ver="{_xml_esc(vr)}" rel="{_xml_esc(rl)}"/>'
            f'<checksum type="sha256" pkgid="YES">{sha}</checksum>'
            f'<summary>{_xml_esc(sm)}</summary><description>{_xml_esc(ds)}</description>'
            f'<packager>BlazeOS</packager><url>https://blazeos.com.tr</url>'
            f'<time file="{bt}" build="{bt}"/>'
            f'<size package="{sz}" installed="{isz}" archive="{isz}"/>'
            f'<location href="{_xml_esc(dst.name)}"/>'
            f'<format><rpm:license>GPL-3.0-or-later</rpm:license><rpm:vendor>BlazeOS</rpm:vendor>'
            f'<rpm:group>Unspecified</rpm:group><rpm:buildhost>localhost</rpm:buildhost>'
            f'<rpm:sourcerpm>{_xml_esc(sr)}</rpm:sourcerpm>'
            f'<rpm:provides><rpm:entry name="{_xml_esc(nm)}" flags="EQ" epoch="{_xml_esc(ep)}" ver="{_xml_esc(vr)}" rel="{_xml_esc(rl)}"/></rpm:provides>'
            f'</format></package>'
        )
        file_tags = "".join(f"<file>{_xml_esc(fp)}</file>" for fp in flist)
        filelists_pkgs.append(
            f'<package pkgid="{sha}" name="{_xml_esc(nm)}" arch="{_xml_esc(ar)}">'
            f'<version epoch="{_xml_esc(ep)}" ver="{_xml_esc(vr)}" rel="{_xml_esc(rl)}"/>'
            f"{file_tags}</package>"
        )
        other_pkgs.append(
            f'<package pkgid="{sha}" name="{_xml_esc(nm)}" arch="{_xml_esc(ar)}">'
            f'<version epoch="{_xml_esc(ep)}" ver="{_xml_esc(vr)}" rel="{_xml_esc(rl)}"/>'
            "</package>"
        )

    count = len(rpm_paths)
    blobs = {
        "primary": (
            '<?xml version="1.0" encoding="UTF-8"?>\n'
            f'<metadata xmlns="http://linux.duke.edu/metadata/common" xmlns:rpm="http://linux.duke.edu/metadata/rpm" packages="{count}">\n'
            + "\n".join(primary_pkgs)
            + "\n</metadata>\n"
        ).encode("utf-8"),
        "filelists": (
            '<?xml version="1.0" encoding="UTF-8"?>\n'
            f'<filelists xmlns="http://linux.duke.edu/metadata/filelists" packages="{count}">\n'
            + "\n".join(filelists_pkgs)
            + "\n</filelists>\n"
        ).encode("utf-8"),
        "other": (
            '<?xml version="1.0" encoding="UTF-8"?>\n'
            f'<otherdata xmlns="http://linux.duke.edu/metadata/other" packages="{count}">\n'
            + "\n".join(other_pkgs)
            + "\n</otherdata>\n"
        ).encode("utf-8"),
    }

    data_entries: list[str] = []
    for dtype, raw in blobs.items():
        open_sha = hashlib.sha256(raw).hexdigest()
        gz_bytes = gzip.compress(raw)
        gz_sha = hashlib.sha256(gz_bytes).hexdigest()
        fname = f"{gz_sha}-{dtype}.xml.gz"
        (repodata / fname).write_bytes(gz_bytes)
        data_entries.append(
            f'  <data type="{dtype}">\n'
            f'    <checksum type="sha256">{gz_sha}</checksum>\n'
            f'    <open-checksum type="sha256">{open_sha}</open-checksum>\n'
            f'    <location href="repodata/{fname}"/>\n'
            f'    <timestamp>1796700000</timestamp>\n'
            f'    <size>{len(gz_bytes)}</size>\n'
            f'    <open-size>{len(raw)}</open-size>\n'
            "  </data>"
        )

    repomd = (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<repomd xmlns="http://linux.duke.edu/metadata/repo">\n'
        "  <revision>1796700000</revision>\n"
        + "\n".join(data_entries)
        + "\n</repomd>\n"
    )
    (repodata / "repomd.xml").write_text(repomd, encoding="utf-8")


def build_stage8_rpms(work: Path, base_kver: str) -> tuple[Path, Path]:
    """Builds all N-1 baseline and T1b/T1c/T3/T5/T6 repository RPMs."""
    rpm_top = work / "rpm_top"
    base_dir = work / "base_rpms"
    repos_dir = work / "repos"
    base_dir.mkdir(parents=True, exist_ok=True)
    repos_dir.mkdir(parents=True, exist_ok=True)

    # N-1 baseline packages
    rel_n1 = build_rpm_package(
        rpm_top,
        name="blaze-core-release",
        version="5.05.0",
        release="1",
        summary="BlazeOS N-1 release baseline",
        install_body=(
            "mkdir -p %{buildroot}/etc\n"
            "printf 'Blaze SolarEvolution 5.05.0 (N-1)\\n' > %{buildroot}/etc/blaze-release\n"
        ),
        files_list=["/etc/blaze-release"],
    )
    app_n1 = build_rpm_package(
        rpm_top,
        name="blaze-app-payload",
        version="5.05.0",
        release="1",
        summary="BlazeOS N-1 payload",
        install_body=(
            "mkdir -p %{buildroot}/usr/share/blaze-stage8\n"
            "printf 'payload=5.05.0-1\\n' > %{buildroot}/usr/share/blaze-stage8/payload.txt\n"
        ),
        files_list=["/usr/share/blaze-stage8/payload.txt"],
    )
    shutil.copy2(rel_n1, base_dir / rel_n1.name)
    shutil.copy2(app_n1, base_dir / app_n1.name)

    sysprov = build_rpm_package(
        rpm_top,
        name="blaze-stage8-sysprov",
        version="1.0",
        release="1",
        summary="Virtual /bin/sh provider for synthetic rpmdb",
        install_body=(
            "mkdir -p %{buildroot}/usr/share/blaze-stage8\n"
            "printf 'sh-provider\\n' > %{buildroot}/usr/share/blaze-stage8/sysprov.txt\n"
        ),
        files_list=["/usr/share/blaze-stage8/sysprov.txt"],
        provides_list=["/bin/sh", "/usr/bin/sh", "/bin/bash", "/usr/bin/bash"],
    )
    shutil.copy2(sysprov, base_dir / sysprov.name)

    # Benign N-1 baseline versions so `dnf5 upgrade --offline` upgrades T1b/T1c/T3/T5 packages
    for b_name, b_ver, b_file in (
        ("blaze-midcut-pkg", "1.0", "midcut.txt"),
        ("blaze-posttrans-cut", "1.0", "posttrans.txt"),
        ("akmod-failtest", "0.9", "akmod-failtest.txt"),
        ("blaze-kernel-failtest", "7.3.0", "kernel-failtest.txt"),
        ("blaze-broken-akrep", "1.0", "akrep.txt"),
    ):
        base_pkg = build_rpm_package(
            rpm_top,
            name=b_name,
            version=b_ver,
            release="1",
            summary=f"BlazeOS N-1 baseline for {b_name}",
            install_body=(
                "mkdir -p %{buildroot}/usr/share/blaze-stage8\n"
                f"printf '{b_name}={b_ver}-1\\n' > %{{buildroot}}/usr/share/blaze-stage8/{b_file}\n"
            ),
            files_list=[f"/usr/share/blaze-stage8/{b_file}"],
        )
        shutil.copy2(base_pkg, base_dir / base_pkg.name)

    # N target upgrade packages (for T6 + T1a)
    rel_n = build_rpm_package(
        rpm_top,
        name="blaze-core-release",
        version="5.05.1",
        release="1",
        summary="BlazeOS N upgraded release",
        install_body=(
            "mkdir -p %{buildroot}/etc\n"
            "printf 'Blaze SolarEvolution 5.05.1 (N)\\n' > %{buildroot}/etc/blaze-release\n"
        ),
        files_list=["/etc/blaze-release"],
    )
    app_n = build_rpm_package(
        rpm_top,
        name="blaze-app-payload",
        version="5.05.1",
        release="1",
        summary="BlazeOS N payload (~256 KiB blob for download-cut test)",
        install_body=(
            "mkdir -p %{buildroot}/usr/share/blaze-stage8\n"
            "printf 'payload=5.05.1-1\\n' > %{buildroot}/usr/share/blaze-stage8/payload.txt\n"
            "dd if=/dev/urandom of=%{buildroot}/usr/share/blaze-stage8/blob.bin bs=1024 count=256 status=none\n"
        ),
        files_list=[
            "/usr/share/blaze-stage8/payload.txt",
            "/usr/share/blaze-stage8/blob.bin",
        ],
    )
    index_rpm_repo(repos_dir / "repo_t6", [rel_n, app_n])

    # T1b: Mid-RPM %post power cut while blaze_txn=pending
    midcut_rpm = build_rpm_package(
        rpm_top,
        name="blaze-midcut-pkg",
        version="2.0",
        release="1",
        summary="Simulated power cut in RPM %post",
        install_body=(
            "mkdir -p %{buildroot}/etc\n"
            "printf 'CORRUPT_T1B_PARTIAL_ROOT\\n' > %{buildroot}/etc/corrupt-t1b\n"
        ),
        post_body=(
            "printf 'T1B_POWER_CUT_NOW\\n' > /dev/ttyS0 2>/dev/null || printf 'T1B_POWER_CUT_NOW\\n' > /dev/console 2>/dev/null || :\n"
            "sync\n"
            "echo 1 > /proc/sys/kernel/sysrq 2>/dev/null || :\n"
            "echo o > /proc/sysrq-trigger 2>/dev/null || :\n"
            "while :; do :; done\n"
        ),
        files_list=["/etc/corrupt-t1b"],
    )
    index_rpm_repo(repos_dir / "repo_t1b", [midcut_rpm])

    # T1c: Post-transaction scriptlet / dracut interrupted power cut
    posttrans_rpm = build_rpm_package(
        rpm_top,
        name="blaze-posttrans-cut",
        version="2.0",
        release="1",
        summary="Simulated power cut in %posttrans / dracut",
        install_body=(
            "mkdir -p %{buildroot}/etc\n"
            "printf 'CORRUPT_T1C_POSTTRANS_ROOT\\n' > %{buildroot}/etc/corrupt-t1c\n"
        ),
        posttrans_body=(
            "printf 'TRUNCATED_DRACUT_BYTES' > /boot/initramfs-incomplete.img\n"
            "printf 'T1C_POWER_CUT_NOW\\n' > /dev/ttyS0 2>/dev/null || printf 'T1C_POWER_CUT_NOW\\n' > /dev/console 2>/dev/null || :\n"
            "sync\n"
            "echo 1 > /proc/sys/kernel/sysrq 2>/dev/null || :\n"
            "echo o > /proc/sysrq-trigger 2>/dev/null || :\n"
            "while :; do :; done\n"
        ),
        files_list=["/etc/corrupt-t1c"],
    )
    index_rpm_repo(repos_dir / "repo_t1c", [posttrans_rpm])

    # T3: Failed critical akmod + newer kernel RPM
    fail_kver = "7.3.99-999.failtest.fc45.x86_64"
    akmod_fail = build_rpm_package(
        rpm_top,
        name="akmod-failtest",
        version="1.0",
        release="1",
        summary="Fake failing critical akmod package for T3",
        install_body=(
            "mkdir -p %{buildroot}/usr/src/akmods %{buildroot}/etc/blazeos/critical-akmods.d\n"
            "printf '1.0\\n' > %{buildroot}/usr/src/akmods/failtest-kmod.latest\n"
            "printf 'failtest\\n' > %{buildroot}/etc/blazeos/critical-akmods.d/failtest.conf\n"
        ),
        files_list=[
            "/usr/src/akmods/failtest-kmod.latest",
            "/etc/blazeos/critical-akmods.d/failtest.conf",
        ],
    )
    kern_fail = build_rpm_package(
        rpm_top,
        name="blaze-kernel-failtest",
        version="7.3.99",
        release="1",
        summary="New kernel staged with failing critical akmod",
        install_body=(
            f"mkdir -p %{{buildroot}}/boot/loader/entries %{{buildroot}}/usr/lib/modules/{fail_kver}\n"
            f"printf 'FAILTEST_VMLINUZ\\n' > %{{buildroot}}/boot/vmlinuz-{fail_kver}\n"
            f"printf 'FAILTEST_INITRAMFS\\n' > %{{buildroot}}/boot/initramfs-{fail_kver}.img\n"
            f"printf '' > %{{buildroot}}/usr/lib/modules/{fail_kver}/modules.dep\n"
            f"cat > %{{buildroot}}/boot/loader/entries/11112222333344445555666677778888-{fail_kver}.conf << 'BLS'\n"
            f"title BlazeOS FailKernel ({fail_kver})\n"
            f"version {fail_kver}\n"
            f"id 11112222333344445555666677778888-{fail_kver}\n"
            f"linux /vmlinuz-{fail_kver}\n"
            f"initrd /initramfs-{fail_kver}.img\n"
            "options root=LABEL=BLAZE_ROOT rw console=ttyS0 rootflags=subvol=root\n"
            "BLS\n"
        ),
        files_list=[
            f"/boot/vmlinuz-{fail_kver}",
            f"/boot/initramfs-{fail_kver}.img",
            f"/usr/lib/modules/{fail_kver}/modules.dep",
            f"/boot/loader/entries/11112222333344445555666677778888-{fail_kver}.conf",
        ],
    )
    index_rpm_repo(repos_dir / "repo_t3", [akmod_fail, kern_fail])

    # T5: Update breaks akrepd.service causing Tier 1 System Health required.d failure
    broken_akrep = build_rpm_package(
        rpm_top,
        name="blaze-broken-akrep",
        version="2.0",
        release="1",
        summary="Breaks akrepd.service health check for T5",
        install_body=(
            "mkdir -p %{buildroot}/etc/blazeos\n"
            "printf '1\\n' > %{buildroot}/etc/blazeos/force-akrep-fail\n"
        ),
        files_list=["/etc/blazeos/force-akrep-fail"],
    )
    index_rpm_repo(repos_dir / "repo_t5", [broken_akrep])

    return base_dir, repos_dir


GRUB_00_HEADER = r"""#!/usr/bin/sh
cat << 'EOF'
function load_video {
  true
}
set pager=0
serial --unit=0 --speed=115200
terminal_input serial console
terminal_output serial console
if [ -f ${config_directory}/grubenv ]; then
  load_env -f ${config_directory}/grubenv
elif [ -s $prefix/grubenv ]; then
  load_env
fi
if [ "${next_entry}" ]; then
  set default="${next_entry}"
  set next_entry=
  save_env next_entry
  set boot_once=true
elif [ -n "${saved_entry}" ]; then
  set default="${saved_entry}"
else
  set default="0"
fi
set timeout=0
EOF
"""

GRUB_10_LINUX = r"""#!/usr/bin/sh
BOOT_UUID=$(grub2-probe --target=fs_uuid /boot 2>/dev/null || blkid -s UUID -o value "$(findmnt -no SOURCE /boot 2>/dev/null)" 2>/dev/null || true)
cat << EOF
if [ -n "${BOOT_UUID}" ]; then
  insmod part_gpt
  insmod ext2
  insmod search_fs_uuid
  search --no-floppy --fs-uuid --set=root ${BOOT_UUID}
fi
insmod blscfg
blscfg
EOF
"""

GRUB_10_RESET = r"""#!/usr/bin/sh
cat << 'EOF'
set boot_success=0
save_env boot_success
EOF
"""

GRUB_99_BERP_TEST = r"""#!/usr/bin/sh
BOOT_UUID=$(grub2-probe --target=fs_uuid /boot 2>/dev/null || blkid -s UUID -o value "$(findmnt -no SOURCE /boot 2>/dev/null)" 2>/dev/null || true)
cat << EOF
menuentry "BlazeOS Recovery Environment (BERE - Powered by BERP)" --id bere-gui {
  insmod gzio
  insmod part_gpt
  insmod ext2
  search --no-floppy --fs-uuid --set=root ${BOOT_UUID}
  linux /vmlinuz-__KVER__ root=LABEL=BLAZE_ROOT ro console=ttyS0 rootflags=subvol=root systemd.unit=blaze-recovery-gui.target
  initrd /initramfs-__KVER__.img
}
EOF
"""

MOCK_SYSTEMCTL = r"""#!/usr/bin/bash
STATE_DIR="${BLAZE_MOCK_SYSTEMD_DIR:-/run/mock-systemd}"
if [ "${1:-}" = "--no-block" ] && [ "${2:-}" = "reboot" ]; then
    touch /run/reboot-requested
    exit 0
fi
if [ "${1:-}" = "is-active" ]; then
    shift
    [ "${1:-}" = "--quiet" ] && shift
    unit="${1:-}"
    if [ "$unit" = "akrepd.service" ] && [ -f /etc/blazeos/force-akrep-fail ]; then
        exit 1
    fi
    [ -f "$STATE_DIR/$unit" ] || exit 1
    st=$(awk -F= '$1=="ActiveState"{print $2}' "$STATE_DIR/$unit")
    [ "$st" = "active" ]
    exit $?
fi
if [ "${1:-}" = "get-default" ]; then
    cat "$STATE_DIR/default-target" 2>/dev/null || echo "graphical.target"
    exit 0
fi
if [ "${1:-}" = "show" ]; then
    prop=""
    shift
    while [ $# -gt 0 ]; do
        case "$1" in
            -p) prop="$2"; shift 2 ;;
            --value) shift ;;
            -*) shift ;;
            *) unit="$1"; shift ;;
        esac
    done
    if [ "$unit" = "akrepd.service" ] && [ -f /etc/blazeos/force-akrep-fail ]; then
        case "$prop" in
            LoadState) echo "loaded" ;;
            UnitFileState) echo "enabled" ;;
            ActiveState) echo "failed" ;;
            SubState) echo "failed" ;;
        esac
        exit 0
    fi
    f="$STATE_DIR/${unit}"
    if [ ! -f "$f" ]; then
        [ "$prop" = "LoadState" ] && echo "not-found" || true
        exit 0
    fi
    awk -F= -v k="$prop" '$1==k{print $2; exit}' "$f"
    exit 0
fi
exit 0
"""

MOCK_AKMODS = r"""#!/usr/bin/bash
# Mock akmods compiler gate for QEMU hardware-independent testing.
# Intentionally fails for `failtest` (T3) without building `.ko` under /lib/modules.
set -euo pipefail
kver=""
kmod=""
while [ $# -gt 0 ]; do
    case "$1" in
        --kernels) kver="$2"; shift 2 ;;
        --akmod) kmod="$2"; shift 2 ;;
        *) shift ;;
    esac
done
if [ "$kmod" = "failtest" ]; then
    echo "Building module failtest against ${kver}: ABI compile error!" >&2
    exit 1
fi
exit 0
"""

COMPOSITOR_WRAP_NIRI = r"""#!/usr/bin/bash
REAL_NIRI="/usr/bin/niri.real"
[ -x "$REAL_NIRI" ] || REAL_NIRI="/usr/bin/niri"
if [ "${1:-}" = "validate" ]; then
    exec "$REAL_NIRI" "$@"
fi
if [ "${1:-}" = "--session" ]; then
    sleep "${MOCK_NIRI_RUN_SECS:-0.25}"
    exit 0
fi
exec "$REAL_NIRI" "$@"
"""

PANIC_INIT = r"""#!/usr/bin/bash
export PATH=/usr/bin:/bin
mkdir -p /proc
mount -t proc proc /proc 2>/dev/null || true
echo "MOCK_KERNEL_EARLY_FAIL_REBOOT"
sync 2>/dev/null || true
echo 1 > /proc/sys/kernel/sysrq 2>/dev/null || true
echo b > /proc/sysrq-trigger 2>/dev/null || true
while :; do :; done
"""

BUILDER_INIT = r"""#!/usr/bin/bash
set -euo pipefail
export PATH=/usr/bin:/usr/sbin:/bin:/sbin

echo "STAGE8_BUILDER_START"
trap 'rc=$?; echo "STAGE8_BUILDER_FAIL line=$LINENO rc=$rc" >&2; sync; echo 1 > /proc/sys/kernel/sysrq; echo o > /proc/sysrq-trigger; while :; do :; done' ERR

mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
trap 'rc=$?; echo "STAGE8_INITRD_FAIL line=$LINENO rc=$rc" >&2; sync; echo 1 > /proc/sys/kernel/sysrq; echo o > /proc/sysrq-trigger; while :; do :; done' ERR
ln -sfn /proc/self/fd /dev/fd
mkdir -p /run /tmp /target /mnt/top /mnt/payload

insmod /opt/kmods/fat.ko >/dev/null 2>&1 || true
insmod /opt/kmods/vfat.ko >/dev/null 2>&1 || true

sfdisk --quiet /dev/vda << 'SFDISK'
label: gpt
size=2M, type=21686148-6449-6E6F-744E-656564454649
size=128M, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B
size=768M, type=0FC63DAF-8483-4772-8E79-3D69D8477DE4
type=0FC63DAF-8483-4772-8E79-3D69D8477DE4
SFDISK
while [ ! -b /dev/vda4 ]; do :; done

mkfs.vfat -F32 -n BLAZE_ESP /dev/vda2 >/dev/null
mkfs.ext4 -q -F -L BLAZE_BOOT /dev/vda3
mkfs.btrfs -q -f -L BLAZE_ROOT /dev/vda4

# Legacy N-1 layout_version=1 ONLY creates root and home subvolumes!
mount /dev/vda4 /mnt/top
btrfs subvolume create /mnt/top/root >/dev/null
btrfs subvolume create /mnt/top/home >/dev/null
umount /mnt/top

mount -o subvol=root,compress=zstd:1 /dev/vda4 /target
mount -o ro /dev/vdb /mnt/payload
cp -a --no-preserve=ownership /mnt/payload/. /target/
umount /mnt/payload
chown -R 0:0 /target

mkdir -p /target/{boot,home,dev,proc,sys,tmp,run,var/log,var/lib/blaze,var/lib/flatpak,var/lib/containers,var/lib/libvirt,var/cache,etc/blazeos,etc/blazeos/critical-akmods.d,etc/default,etc/grub.d,etc/rpm,etc/dnf/repos.d,etc/dnf/vars,usr/share/dnf5/vars.d,etc/solarui,etc/sddm,usr/libexec,usr/lib/blaze,usr/lib/rpm,usr/share/grub,usr/share/wayland-sessions,opt/stage8}
mount /dev/vda3 /target/boot
mkdir -p /target/boot/efi /target/boot/grub2/x86_64-efi /target/boot/loader/entries
mount -t vfat /dev/vda2 /target/boot/efi
mount -o subvol=home /dev/vda4 /target/home
mkdir -p /target/usr/lib/sysimage/rpm /target/var/lib/rpm /target/var/cache/libdnf5 /target/var/lib/dnf /target/etc/yum.repos.d
chmod 0755 /target/var/lib/blaze
chmod 1777 /target/tmp

printf '11112222333344445555666677778888\n' > /target/etc/machine-id
printf 'root:x:0:0:root:/root:/bin/bash\ntestuser:x:1000:1000:testuser:/home/testuser:/bin/bash\n' > /target/etc/passwd
printf 'root:x:0:\ntestuser:x:1000:\n' > /target/etc/group
printf '1\n' > /target/etc/blazeos/layout_version
printf 'NAME=BlazeOS\nVERSION_ID=45\n' > /target/etc/os-release
printf 'current_releasever=45\n' > /target/etc/blazeos/update-channel.conf
printf '45\n' > /target/etc/dnf/vars/releasever
printf '45\n' > /target/usr/share/dnf5/vars.d/releasever
printf '%%_pkgverify_level digest\n' > /target/etc/rpm/macros.verify
printf 'LABEL=BLAZE_ROOT / btrfs subvol=root,compress=zstd:1 0 0\nLABEL=BLAZE_BOOT /boot ext4 defaults 0 2\nLABEL=BLAZE_ROOT /home btrfs subvol=home,compress=zstd:1 0 0\n' > /target/etc/fstab
printf 'GRUB_TIMEOUT=0\nGRUB_DEFAULT=saved\nGRUB_ENABLE_BLSCFG=true\nGRUB_TERMINAL_INPUT=console\nGRUB_TERMINAL_OUTPUT="serial console"\n' > /target/etc/default/grub
printf 'root=LABEL=BLAZE_ROOT ro console=ttyS0 rootflags=subvol=root\n' > /target/etc/kernel-cmdline-seed

# Pre-upgrade persistent user data, custom Niri/SolarUI config, logs, and Flatpak marker
mkdir -p /target/home/testuser/Documents /target/home/testuser/.config/solarui /target/home/testuser/.config/niri /target/home/testuser/.local/share/solarui
printf 'IMPORTANT_USER_DOCUMENT_42\n' > /target/home/testuser/Documents/kullanici-verisi.txt
cat > /target/home/testuser/.config/solarui/niri.kdl << 'UKDL'
// pre-upgrade custom healthy config
hotkey-overlay {
    skip-at-startup
}
binds {
    Mod+Return { spawn "alacritty"; }
}
UKDL
cat > /target/home/testuser/.config/solarui/config.toml << 'UTOML'
[taskbar]
enabled = true
UTOML
ln -sfn ../solarui/niri.kdl /target/home/testuser/.config/niri/config.kdl
chown -R 1000:1000 /target/home/testuser
printf 'PRE_UPGRADE_LOG_ENTRY\n' > /target/var/log/pre-upgrade.log
printf 'FLATPAK_RUNTIME_KEEP\n' > /target/var/lib/flatpak/runtime-marker
printf 'CONTAINER_LAYER_KEEP\n' > /target/var/lib/containers/layer-marker
printf 'LIBVIRT_NVRAM_KEEP\n' > /target/var/lib/libvirt/nvram-marker

# Install baseline N-1 RPMs into target rpmdb
mount --bind /dev /target/dev
mount --bind /proc /target/proc
mount --bind /sys /target/sys
mount -t tmpfs tmpfs /target/run

chroot /target rpm --initdb
for r in /target/opt/stage8-base-rpms/*.rpm; do
    rb="/opt/stage8-base-rpms/$(basename "$r")"
    chroot /target rpm -ivh --nosignature --nodeps "$rb" >/dev/null
done
[ "$(chroot /target rpm -q blaze-core-release)" = "blaze-core-release-5.05.0-1.noarch" ]

# Install vmlinuz + initramfs (shared __KVER__) + BLS entry + DUAL BIOS/UEFI GRUB2
cp -f /opt/stage8-boot/vmlinuz-host /target/boot/vmlinuz-__KVER__
cp -f /opt/stage8-boot/guest-initramfs.img /target/boot/initramfs-__KVER__.img
mkdir -p "/target/usr/lib/modules/__KVER__"
touch "/target/usr/lib/modules/__KVER__/modules.dep"

cat > /target/boot/loader/entries/11112222333344445555666677778888-__KVER__.conf << 'BLS1'
title BlazeOS (__KVER__)
version __KVER__
id 11112222333344445555666677778888-__KVER__
linux /vmlinuz-__KVER__
initrd /initramfs-__KVER__.img
options root=LABEL=BLAZE_ROOT rw console=ttyS0 rootflags=subvol=root
BLS1

# Legacy BIOS GRUB2 i386-pc MBR + UEFI BOOTX64.EFI on ESP reading BLAZE_BOOT/grub2
grub2-install --target=i386-pc --boot-directory=/target/boot /dev/vda >/dev/null
cp -a /target/usr/lib/grub/x86_64-efi/. /target/boot/grub2/x86_64-efi/
mkdir -p /target/boot/efi/EFI/BOOT
cp -f /opt/stage8-boot/BOOTX64.EFI /target/boot/efi/EFI/BOOT/BOOTX64.EFI

grub2-editenv /target/boot/grub2/grubenv create
grub2-editenv /target/boot/grub2/grubenv set boot_counter=0 boot_success=1 blaze_txn=idle boot_tries=0 saved_entry="11112222333344445555666677778888-__KVER__"
chroot /target grub2-mkconfig -o /boot/grub2/grub.cfg >/tmp/mkcfg.log 2>&1 || { cat /tmp/mkcfg.log >&2; false; }
grub2-script-check /target/boot/grub2/grub.cfg

echo "GOLDEN_PROVISIONED_OK"
sync
umount /target/run /target/sys /target/proc /target/dev /target/home /target/boot/efi /target/boot /target
sync
echo 1 > /proc/sys/kernel/sysrq
echo o > /proc/sysrq-trigger
while :; do :; done
"""

GUEST_DISK_INIT = r"""#!/usr/bin/bash
set -euo pipefail
export PATH=/usr/bin:/usr/sbin:/bin:/sbin

mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
trap 'rc=$?; echo "STAGE8_INITRD_FAIL line=$LINENO rc=$rc" >&2; sync; echo 1 > /proc/sys/kernel/sysrq; echo o > /proc/sysrq-trigger; while :; do :; done' ERR
ln -sfn /proc/self/fd /dev/fd
mount -t tmpfs tmpfs /run
mkdir -p /sysroot /tmp /boot

CMDLINE=$(cat /proc/cmdline)
echo "[GUEST] cmdline=$CMDLINE"

if echo "$CMDLINE" | grep -q 'systemd.unit=blaze-recovery-gui.target'; then
    echo "BERE_RECOVERY_BOOTED"
    mount /dev/vda3 /boot
    grub2-editenv /boot/grub2/grubenv list
    FW_TAG=$([ -d /sys/firmware/efi ] && echo UEFI || echo BIOS)
    echo "T9_PASS_${FW_TAG}"
    echo "STAGE8_${FW_TAG}_T5T9_PASS"
    umount /boot
    sync
    echo 1 > /proc/sys/kernel/sysrq
    echo o > /proc/sysrq-trigger
    while :; do :; done
fi

ROOTFLAGS="subvol=root"
MOUNT_MODE="rw"
for tok in $CMDLINE; do
    case "$tok" in
        rootflags=*) ROOTFLAGS="${tok#rootflags=}" ;;
        ro) MOUNT_MODE="ro" ;;
        rw) MOUNT_MODE="rw" ;;
    esac
done

mount -o "${MOUNT_MODE},${ROOTFLAGS},compress=zstd:1" /dev/vda4 /sysroot
mount -o rw /dev/vda3 /sysroot/boot
mount -o rw,subvol=home /dev/vda4 /sysroot/home
if grep -q 'var-lib-blaze' /sysroot/etc/fstab 2>/dev/null; then
    mount -o rw,subvol=var-log /dev/vda4 /sysroot/var/log
    mount -o rw,subvol=var-lib-blaze /dev/vda4 /sysroot/var/lib/blaze
    mount -o rw,subvol=var-lib-flatpak /dev/vda4 /sysroot/var/lib/flatpak
    mount -o rw,subvol=var-lib-containers /dev/vda4 /sysroot/var/lib/containers
    mount -o rw,subvol=var-lib-libvirt /dev/vda4 /sysroot/var/lib/libvirt
fi

cat << 'STAGE8_EXEC' > /run/stage8-exec
#!/usr/bin/bash
set -euo pipefail
export PATH=/usr/bin:/usr/sbin:/bin:/sbin

poweroff_clean() {
    sync
    umount /tmp /var/lib/libvirt /var/lib/containers /var/lib/flatpak \
           /var/lib/blaze /var/log /home /boot 2>/dev/null || true
    mount -o remount,ro / 2>/dev/null || true
    sync
    echo 1 > /proc/sys/kernel/sysrq
    echo o > /proc/sysrq-trigger
    while :; do :; done
}

reboot_clean() {
    sync
    umount /tmp /var/lib/libvirt /var/lib/containers /var/lib/flatpak \
           /var/lib/blaze /var/log /home /boot 2>/dev/null || true
    mount -o remount,ro / 2>/dev/null || true
    sync
    echo 1 > /proc/sys/kernel/sysrq
    echo b > /proc/sysrq-trigger
    while :; do :; done
}

guest_fail() {
    echo "STAGE8_GUEST_FAIL: fw=${FW_TAG:-?} phase=${PHASE:-early} msg=$*" >&2
    poweroff_clean
}

on_guest_err() {
    local rc=$?
    echo "STAGE8_GUEST_FAIL: fw=${FW_TAG:-?} phase=${PHASE:-early} line=$1 rc=$rc" >&2
    poweroff_clean
}
trap 'on_guest_err $LINENO' ERR

ip link set lo up 2>/dev/null || true
mount -t tmpfs tmpfs /tmp
chmod 1777 /tmp
ln -sfn /proc/self/fd /dev/fd

CMDLINE=$(cat /proc/cmdline)
FW_TAG=$([ -d /sys/firmware/efi ] && echo UEFI || echo BIOS)
PHASE_FILE="/boot/stage8-phase"
PHASE=$(cat "$PHASE_FILE" 2>/dev/null || echo "unset")
echo "[GUEST] fw=${FW_TAG} phase=${PHASE}"

setup_mock_systemd() {
    local akrep_override="${1:-active}"
    mkdir -p /run/systemd/system /run/mock-systemd
    printf 'graphical.target\n' > /run/mock-systemd/default-target
    for u in graphical.target display-manager.service sddm.service dbus-broker.service systemd-logind.service NetworkManager.service; do
        printf 'LoadState=loaded\nActiveState=active\nSubState=running\n' > "/run/mock-systemd/$u"
    done
    printf 'LoadState=loaded\nActiveState=inactive\nSubState=dead\nResult=success\n' > /run/mock-systemd/polkit.service
    printf 'LoadState=loaded\nUnitFileState=enabled\nActiveState=%s\nSubState=%s\n' \
        "$akrep_override" "$([ "$akrep_override" = "active" ] && echo running || echo failed)" \
        > /run/mock-systemd/akrepd.service
}

point_local_repo() {
    local repo_name="$1"
    local port="$2"
    mkdir -p /etc/yum.repos.d
    cat > /etc/yum.repos.d/stage8.repo << REPO
[stage8]
name=Stage 8 Test Repo (${repo_name})
baseurl=http://127.0.0.1:${port}/
enabled=1
gpgcheck=0
REPO
}

start_repo_http() {
    local repo_dir="$1"
    local port="$2"
    local throttle="${3:-0}"
    rm -f /tmp/http.ready
    python3 - "$repo_dir" "$port" "$throttle" >/tmp/http.log 2>&1 << 'PYSRV' &
import http.server, os, socketserver, sys, time
repo_dir, port, throttle = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
os.chdir(repo_dir)
class Handler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *args): pass
    def copyfile(self, source, outputfile):
        if throttle <= 0:
            return super().copyfile(source, outputfile)
        while True:
            chunk = source.read(2048)
            if not chunk: break
            outputfile.write(chunk)
            outputfile.flush()
            time.sleep(0.08)
class ReuseTCP(socketserver.TCPServer):
    allow_reuse_address = True
with ReuseTCP(("127.0.0.1", port), Handler) as httpd:
    open("/tmp/http.ready", "w").close()
    httpd.serve_forever()
PYSRV
    HTTP_PID=$!
    for _ in $(seq 1 50); do
        [ -f /tmp/http.ready ] && return 0
        sleep 0.1
    done
    cat /tmp/http.log 2>/dev/null || true
    guest_fail "start_repo_http(${port}) did not become ready"
}

stop_repo_http() {
    if [ -n "${HTTP_PID:-}" ]; then
        kill "$HTTP_PID" 2>/dev/null || true
        wait "$HTTP_PID" 2>/dev/null || true
        HTTP_PID=""
    fi
}

case "$PHASE" in
    branch0_t8)
        echo "  [GUEST] === T8: Low-space preflight rejection (/boot & Btrfs root) ==="
        AVAIL_BOOT_MB=$(df -Pm /boot | awk 'NR==2{print int($4)}')
        FILL_BOOT_MB=$((AVAIL_BOOT_MB - 120))
        if [ "$FILL_BOOT_MB" -gt 10 ]; then
            fallocate -l "${FILL_BOOT_MB}M" /boot/.ballast_boot
        fi
        RC_T8A=0
        blaze-bootctl --btrfs-device /dev/vda4 --json txn-begin --no-auto-migrate >/tmp/t8a.out 2>&1 || RC_T8A=$?
        rm -f /boot/.ballast_boot
        [ "$RC_T8A" -eq 3 ] || { cat /tmp/t8a.out; guest_fail "T8 /boot low space expected exit 3 got $RC_T8A"; }

        AVAIL_BTRFS_MB=$(df -Pm / | awk 'NR==2{print int($4)}')
        FILL_BTRFS_MB=$((AVAIL_BTRFS_MB - 2048))
        if [ "$FILL_BTRFS_MB" -gt 100 ]; then
            fallocate -l "${FILL_BTRFS_MB}M" /.ballast_root
        fi
        RC_T8B=0
        blaze-bootctl --btrfs-device /dev/vda4 --json txn-begin --no-auto-migrate >/tmp/t8b.out 2>&1 || RC_T8B=$?
        rm -f /.ballast_root
        [ "$RC_T8B" -eq 3 ] || { cat /tmp/t8b.out; guest_fail "T8 Btrfs low space expected exit 3 got $RC_T8B"; }
        echo "T8_PASS_${FW_TAG}"
        poweroff_clean
        ;;

    branch1_t1a)
        echo "  [GUEST] === T1a: Mid-download power cut during blazeos-update prepare ==="
        point_local_repo repo_t6 18081
        start_repo_http /opt/stage8-repos/repo_t6 18081 1
        /usr/libexec/blazeos-update prepare >/tmp/prep_cut.log 2>&1 &
        sleep 0.5
        echo "branch1_after_t1a_cut" > "$PHASE_FILE"
        sync
        echo "T1A_CUT_ARMED_${FW_TAG}"
        echo 1 > /proc/sys/kernel/sysrq
        echo o > /proc/sysrq-trigger
        while :; do :; done
        ;;

    branch1_after_t1a_cut)
        echo "  [GUEST] Verifying T1a post-cut integrity & launching T6 N-1 -> N offline upgrade ==="
        [ "$(rpm -q blaze-core-release)" = "blaze-core-release-5.05.0-1.noarch" ] \
            || guest_fail "T1a changed RPM before offline-update!"
        blaze-bootctl --btrfs-device /dev/vda4 --json status | grep -q '"blaze_txn": "idle"'
        echo "T1A_PASS_${FW_TAG}"
        setup_mock_systemd active
        /usr/libexec/blazeos-system-health >/dev/null

        rm -rf /var/cache/libdnf5/* /usr/lib/sysimage/libdnf5/offline/* 2>/dev/null || true
        point_local_repo repo_t6 18082
        start_repo_http /opt/stage8-repos/repo_t6 18082 0
        /usr/libexec/blazeos-update prepare >/tmp/t6_prep.log 2>&1
        stop_repo_http
        /usr/libexec/blazeos-update reboot >/tmp/offline_reboot.log 2>&1 || true
        if [ ! -L /system-update ]; then
            cat /tmp/*_prep.log /tmp/offline_reboot.log 2>/dev/null || true
            guest_fail "T6 /system-update symlink missing after offline reboot"
        fi
        echo "branch1_t6_offline_exec" > "$PHASE_FILE"
        reboot_clean
        ;;

    branch1_t6_offline_exec)
        echo "  [GUEST] Running real /usr/libexec/blazeos-offline-update for T6 (v1->v2 migration + dnf5 + txn-commit) ==="
        setup_mock_systemd active
        /usr/libexec/blazeos-offline-update >/tmp/t6_exec.log 2>&1 || {
            echo "--- /tmp/t6_exec.log ---"
            cat /tmp/t6_exec.log || true
            echo "--- blaze-layout preflight ---"
            blaze-layout --target-root / --json preflight 2>&1 || true
            echo "--- blaze-bootctl status ---"
            blaze-bootctl --json status 2>&1 || true
            echo "--- blaze-bootctl txn-begin ---"
            blaze-bootctl --json txn-begin --reason dnf-offline-upgrade --tries 2 2>&1 || true
            guest_fail "T6 offline-update failed"
        }
        [ "$(tr -d '[:space:]' < /etc/blazeos/layout_version)" = "2" ] || guest_fail "T6 did not migrate layout_version to 2"
        echo "branch1_t6_verify_good" > "$PHASE_FILE"
        reboot_clean
        ;;

    branch1_t6_verify_good)
        echo "  [GUEST] Verifying T6 post-upgrade state, T4 Session Health, and Performance Budget ==="
        setup_mock_systemd active
        blaze-bootctl --btrfs-device /dev/vda4 --json reconcile-boot --once-per-boot >/tmp/t6_rec.json
        grep -q '"outcome": "trial_attempt_recorded"' /tmp/t6_rec.json
        /usr/libexec/blazeos-system-health --json >/tmp/t6_bless.json
        grep -q '"required_passed": true' /tmp/t6_bless.json
        grub2-editenv /boot/grub2/grubenv list | grep -q '^boot_success=1$'
        BOOT_SEC=$(awk '{print $1}' /proc/uptime)

        [ "$(rpm -q blaze-core-release)" = "blaze-core-release-5.05.1-1.noarch" ]
        [ "$(rpm -q blaze-app-payload)" = "blaze-app-payload-5.05.1-1.noarch" ]
        grep -q 'IMPORTANT_USER_DOCUMENT_42' /home/testuser/Documents/kullanici-verisi.txt
        grep -q 'pre-upgrade custom healthy config' /home/testuser/.config/solarui/niri.kdl
        grep -q 'PRE_UPGRADE_LOG_ENTRY' /var/log/pre-upgrade.log
        grep -q 'FLATPAK_RUNTIME_KEEP' /var/lib/flatpak/runtime-marker
        grep -q 'CONTAINER_LAYER_KEEP' /var/lib/containers/layer-marker
        grep -q 'LIBVIRT_NVRAM_KEEP' /var/lib/libvirt/nvram-marker
        echo "T6_PASS_${FW_TAG}"

        BEFORE_GRUB=$(sha256sum /boot/grub2/grubenv | awk '{print $1}')
        BEFORE_EV=$(wc -l < /var/lib/blaze/generations/events.jsonl)
        mv -f /usr/bin/niri /usr/bin/niri.real
        mkdir -p /opt/mock-niri-path
        cp -f /opt/stage8-guest/compositor-wrap-niri /opt/mock-niri-path/niri
        chmod 0755 /opt/mock-niri-path/niri

        chroot --userspec=1000:1000 / /usr/bin/env -i \
            HOME=/home/testuser PATH=/opt/mock-niri-path:/usr/bin:/bin \
            XDG_RUNTIME_DIR=/tmp BLAZE_SESSION_CRASH_WINDOW_MS=80 MOCK_NIRI_RUN_SECS=0.20 \
            /usr/bin/solar-session >/tmp/t4_ok.log 2>&1

        printf 'layout { BROKEN_T4_SYNTAX !!! }\n' > /home/testuser/.config/solarui/niri.kdl
        chown 1000:1000 /home/testuser/.config/solarui/niri.kdl
        chroot --userspec=1000:1000 / /usr/bin/env -i \
            HOME=/home/testuser PATH=/opt/mock-niri-path:/usr/bin:/bin \
            XDG_RUNTIME_DIR=/tmp BLAZE_SESSION_CRASH_WINDOW_MS=80 MOCK_NIRI_RUN_SECS=0.20 \
            /usr/bin/solar-session >/tmp/t4_rec.log 2>&1

        grep -q 'pre-upgrade custom healthy config' /home/testuser/.config/solarui/niri.kdl
        grep -q '"root_rollback_triggered": false' /home/testuser/.local/state/blazeos/session-recovery.json
        [ "$BEFORE_GRUB" = "$(sha256sum /boot/grub2/grubenv | awk '{print $1}')" ]
        [ "$BEFORE_EV" = "$(wc -l < /var/lib/blaze/generations/events.jsonl)" ]
        mv -f /usr/bin/niri.real /usr/bin/niri
        echo "T4_PASS_${FW_TAG}"

        python3 /usr/lib/blaze/stage8/performance_budget.py \
            --mode installed-guest-probe --greeter-secs "$BOOT_SEC" --desktop-secs "$BOOT_SEC" --json >/tmp/perf.json \
            || { cat /tmp/perf.json; guest_fail "Performance budget exceeded"; }
        grep -q '"passed": true' /tmp/perf.json
        echo "PERF_BUDGET_PASS_${FW_TAG}"
        echo "BRANCH1_PASS_${FW_TAG}"
        poweroff_clean
        ;;

    branch2_t1b_prep)
        echo "  [GUEST] === T1b: Prepare blaze-midcut-pkg RPM ==="
        rm -rf /var/cache/libdnf5/* /usr/lib/sysimage/libdnf5/offline/* 2>/dev/null || true
        point_local_repo repo_t1b 18083
        start_repo_http /opt/stage8-repos/repo_t1b 18083 0
        /usr/libexec/blazeos-update prepare >/tmp/t1b_prep.log 2>&1 || { cat /tmp/t1b_prep.log /tmp/http.log 2>/dev/null || true; guest_fail "T1b prepare failed"; }
        stop_repo_http
        /usr/libexec/blazeos-update reboot >/tmp/offline_reboot.log 2>&1 || true
        echo "branch2_t1b_cut" > "$PHASE_FILE"
        reboot_clean
        ;;

    branch2_t1b_cut)
        echo "  [GUEST] T1b executing blazeos-offline-update -> expects sudden power cut inside %post ==="
        setup_mock_systemd active
        echo "branch2_t1b_snapshot_boot" > "$PHASE_FILE"
        /usr/libexec/blazeos-offline-update || guest_fail "T1b %post did not power cut!"
        guest_fail "T1b fell past offline-update unexpectedly"
        ;;

    branch2_t1b_snapshot_boot)
        echo "  [GUEST] T1b GRUB selected fallback ro snapshot -> reconcile-boot swaps root back ==="
        echo "$CMDLINE" | grep -q 'blaze-snapshots/' || guest_fail "T1b expected ro snapshot boot, got $CMDLINE"
        R1B=$(blaze-bootctl --btrfs-device /dev/vda4 --json reconcile-boot --once-per-boot)
        echo "$R1B" | grep -q '"outcome": "rolled_back_power_cut"'
        echo "branch2_t1b_verify_clean" > "$PHASE_FILE"
        reboot_clean
        ;;

    branch2_t1b_verify_clean)
        echo "  [GUEST] T1b clean root verified -> seeding T1c posttrans power cut ==="
        [ ! -e /etc/corrupt-t1b ] || guest_fail "T1b /etc/corrupt-t1b survived rollback"
        setup_mock_systemd active
        /usr/libexec/blazeos-system-health >/dev/null
        echo "T1B_PASS_${FW_TAG}"

        rm -rf /var/cache/libdnf5/* /usr/lib/sysimage/libdnf5/offline/* 2>/dev/null || true
        point_local_repo repo_t1c 18084
        start_repo_http /opt/stage8-repos/repo_t1c 18084 0
        /usr/libexec/blazeos-update prepare >/tmp/t1c_prep.log 2>&1 || { cat /tmp/t1c_prep.log /tmp/http.log 2>/dev/null || true; guest_fail "T1c prepare failed"; }
        stop_repo_http
        /usr/libexec/blazeos-update reboot >/tmp/offline_reboot.log 2>&1 || true
        echo "branch2_t1c_cut" > "$PHASE_FILE"
        reboot_clean
        ;;

    branch2_t1c_cut)
        echo "  [GUEST] T1c executing blazeos-offline-update -> expects %posttrans dracut power cut ==="
        setup_mock_systemd active
        echo "branch2_t1c_snapshot_boot" > "$PHASE_FILE"
        /usr/libexec/blazeos-offline-update || guest_fail "T1c %posttrans did not power cut!"
        guest_fail "T1c fell past offline-update unexpectedly"
        ;;

    branch2_t1c_snapshot_boot)
        echo "  [GUEST] T1c GRUB booted fallback snapshot + pinned kernel ==="
        echo "$CMDLINE" | grep -q 'blaze-snapshots/' || guest_fail "T1c expected snapshot boot, got $CMDLINE"
        R1C=$(blaze-bootctl --btrfs-device /dev/vda4 --json reconcile-boot --once-per-boot)
        echo "$R1C" | grep -q '"outcome": "rolled_back_power_cut"'
        echo "branch2_t1c_verify_clean" > "$PHASE_FILE"
        reboot_clean
        ;;

    branch2_t1c_verify_clean)
        [ ! -e /etc/corrupt-t1c ] || guest_fail "T1c /etc/corrupt-t1c survived rollback"
        rm -f /boot/initramfs-incomplete.img
        setup_mock_systemd active
        /usr/libexec/blazeos-system-health >/dev/null
        echo "T1C_PASS_${FW_TAG}"
        echo "STAGE8_${FW_TAG}_T1BC_PASS"
        poweroff_clean
        ;;

    branch3_t3_prep)
        echo "  [GUEST] === T3: Real akmod-failtest + failing kernel upgrade over HTTP ==="
        rm -rf /var/cache/libdnf5/* /usr/lib/sysimage/libdnf5/offline/* 2>/dev/null || true
        point_local_repo repo_t3 18085
        start_repo_http /opt/stage8-repos/repo_t3 18085 0
        /usr/libexec/blazeos-update prepare >/tmp/t3_prep.log 2>&1 || { cat /tmp/t3_prep.log /tmp/http.log 2>/dev/null || true; guest_fail "T3 prepare failed"; }
        stop_repo_http
        /usr/libexec/blazeos-update reboot >/tmp/offline_reboot.log 2>&1 || true
        echo "branch3_t3_offline" > "$PHASE_FILE"
        reboot_clean
        ;;

    branch3_t3_offline)
        echo "  [GUEST] T3 offline-update executes RPMs and runs Kernel/Driver Gate ==="
        setup_mock_systemd active
        /usr/libexec/blazeos-offline-update >/tmp/t3_exec.log 2>&1 || { cat /tmp/t3_exec.log; guest_fail "T3 offline-update error"; }
        [ -f /var/lib/blaze/driver-gate-alert.json ] || guest_fail "T3 driver-gate-alert.json missing"
        grep -q '7.3.99-999.failtest.fc45.x86_64' /var/lib/blaze/driver-gate-alert.json
        echo "branch3_t3_verify_boot" > "$PHASE_FILE"
        reboot_clean
        ;;

    branch3_t3_verify_boot)
        echo "  [GUEST] T3 checking booted kernel stays on previous working __KVER__ ==="
        echo "$CMDLINE" | grep -q 'vmlinuz-__KVER__' || guest_fail "T3 failed to hold __KVER__! cmdline=$CMDLINE"
        ! echo "$CMDLINE" | grep -q 'failtest'
        setup_mock_systemd active
        /usr/libexec/blazeos-system-health >/dev/null
        echo "T3_PASS_${FW_TAG}"
        echo "STAGE8_${FW_TAG}_T3_PASS"
        poweroff_clean
        ;;

    branch4_t2_arm)
        echo "  [GUEST] === T2: Broken kernel / initramfs TRIAL(2) -> automatic rollback ==="
        blaze-bootctl --btrfs-device /dev/vda4 --json txn-begin --id gen-t2-panic >/dev/null
        K_PANIC="7.3.98-200.panic.fc45.x86_64"
        cp -f /boot/vmlinuz-__KVER__ "/boot/vmlinuz-${K_PANIC}"
        cp -f /opt/stage8-guest/panic-initramfs.img "/boot/initramfs-${K_PANIC}.img"
        mkdir -p "/usr/lib/modules/${K_PANIC}"
        cat > "/boot/loader/entries/11112222333344445555666677778888-${K_PANIC}.conf" << BLSP
title Blaze Panic Kernel (${K_PANIC})
version ${K_PANIC}
id 11112222333344445555666677778888-${K_PANIC}
linux /vmlinuz-${K_PANIC}
initrd /initramfs-${K_PANIC}.img
options root=LABEL=BLAZE_ROOT rw console=ttyS0 rootflags=subvol=root
BLSP
        blaze-bootctl --btrfs-device /dev/vda4 --json txn-commit --gen gen-t2-panic --kernel "${K_PANIC}" --no-driver-gate >/dev/null
        echo "branch4_t2_snap_boot" > "$PHASE_FILE"
        reboot_clean
        ;;

    branch4_t2_snap_boot)
        echo "  [GUEST] T2 GRUB exhausted 2->1->0 tries & auto-booted fallback snapshot + pinned __KVER__ ==="
        echo "$CMDLINE" | grep -q 'blaze-snapshots/' || guest_fail "T2 expected snapshot boot, got $CMDLINE"
        echo "$CMDLINE" | grep -q 'vmlinuz-__KVER__' || guest_fail "T2 expected pinned __KVER__, got $CMDLINE"
        R2=$(blaze-bootctl --btrfs-device /dev/vda4 --json reconcile-boot --once-per-boot)
        echo "$R2" | grep -q '"outcome": "rolled_back_trial_exhausted"'
        echo "branch4_t2_restored" > "$PHASE_FILE"
        reboot_clean
        ;;

    branch4_t2_restored)
        echo "$CMDLINE" | grep -q 'subvol=root'
        setup_mock_systemd active
        /usr/libexec/blazeos-system-health >/dev/null
        blaze-gen --root /var/lib/blaze/generations --json show gen-t2-panic | grep -q '"status": "bad"'
        echo "T2_PASS_${FW_TAG}"
        echo "STAGE8_${FW_TAG}_T2_PASS"
        poweroff_clean
        ;;

    branch5_t5_prep)
        echo "  [GUEST] === T5 -> T9: Broken akrepd RPM -> TRIAL(2) rollback -> second fault BERE ==="
        rm -rf /var/cache/libdnf5/* /usr/lib/sysimage/libdnf5/offline/* 2>/dev/null || true
        point_local_repo repo_t5 18086
        start_repo_http /opt/stage8-repos/repo_t5 18086 0
        /usr/libexec/blazeos-update prepare >/tmp/t5_prep.log 2>&1 || { cat /tmp/t5_prep.log /tmp/http.log 2>/dev/null || true; guest_fail "T5 prepare failed"; }
        stop_repo_http
        /usr/libexec/blazeos-update reboot >/tmp/offline_reboot.log 2>&1 || true
        echo "branch5_t5_offline" > "$PHASE_FILE"
        reboot_clean
        ;;

    branch5_t5_offline)
        setup_mock_systemd active
        BLAZE_OFFLINE_BOOT_TRIES=2 /usr/libexec/blazeos-offline-update >/tmp/t5_exec.log 2>&1 || { cat /tmp/t5_exec.log; guest_fail "T5 offline-update failed"; }
        [ -f /etc/blazeos/force-akrep-fail ]
        echo "branch5_t5_trial1" > "$PHASE_FILE"
        reboot_clean
        ;;

    branch5_t5_trial1)
        setup_mock_systemd active
        blaze-bootctl --btrfs-device /dev/vda4 --json reconcile-boot --once-per-boot >/dev/null
        HRC1=0
        /usr/libexec/blazeos-system-health >/tmp/t5_h1.log 2>&1 || HRC1=$?
        [ "$HRC1" -eq 8 ] || guest_fail "T5 Boot 1 expected rc=8 got $HRC1"
        echo "branch5_t5_trial2" > "$PHASE_FILE"
        reboot_clean
        ;;

    branch5_t5_trial2)
        setup_mock_systemd active
        blaze-bootctl --btrfs-device /dev/vda4 --json reconcile-boot --once-per-boot >/dev/null
        HRC2=0
        /usr/libexec/blazeos-system-health >/tmp/t5_h2.log 2>&1 || HRC2=$?
        [ "$HRC2" -eq 8 ] || guest_fail "T5 Boot 2 expected rc=8 got $HRC2"
        echo "branch5_t5_snap_rollback" > "$PHASE_FILE"
        reboot_clean
        ;;

    branch5_t5_snap_rollback)
        echo "$CMDLINE" | grep -q 'blaze-snapshots/' || guest_fail "T5 expected fallback snapshot boot, got $CMDLINE"
        R5=$(blaze-bootctl --btrfs-device /dev/vda4 --json reconcile-boot --once-per-boot)
        echo "$R5" | grep -q '"outcome": "rolled_back_trial_exhausted"'
        echo "branch5_t9_second_fault" > "$PHASE_FILE"
        reboot_clean
        ;;

    branch5_t9_second_fault)
        [ ! -e /etc/blazeos/force-akrep-fail ] || guest_fail "T5 broken akrep marker survived rollback!"
        echo "T5_PASS_${FW_TAG}"
        RC_T9=0
        blaze-bootctl --btrfs-device /dev/vda4 --json reconcile-boot --once-per-boot --fail "post_rollback_fault_t9" >/tmp/t9.out 2>&1 || RC_T9=$?
        [ "$RC_T9" -eq 7 ] || { cat /tmp/t9.out; guest_fail "T9 expected exit 7 BERE escalation got $RC_T9"; }
        reboot_clean
        ;;

    *)
        guest_fail "unknown stage8 phase '$PHASE'"
        ;;
esac
STAGE8_EXEC
chmod 0755 /run/stage8-exec
exec /usr/bin/switch_root /sysroot /usr/bin/bash /run/stage8-exec
""".replace("__KVER__", "__KVER__")


def qcow2_cmd(tmp_dir: Path, args: list[str]) -> None:
    cmd = [
        "podman",
        "run",
        "--rm",
        "--security-opt",
        "label=disable",
        "-v",
        f"{tmp_dir}:{tmp_dir}:Z",
        QEMU_IMAGE,
        "qemu-img",
        *args,
    ]
    subprocess.run(cmd, check=True, capture_output=True, text=True)


def run_qemu(qemu_args: list[str], tmp_dir: Path, *, timeout: int = 180) -> str:
    cmd = [
        "podman",
        "run",
        "--rm",
        "--privileged",
        "--security-opt",
        "label=disable",
        "-v",
        f"{tmp_dir}:{tmp_dir}:Z",
        QEMU_IMAGE,
        "qemu-system-x86_64",
        "-m",
        "1024",
        "-smp",
        "2",
        "-cpu",
        "host",
        "-machine",
        "q35,accel=kvm",
        "-nographic",
        "-no-user-config",
        *qemu_args,
    ]
    try:
        res = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout, check=False)
    except subprocess.TimeoutExpired as exc:
        out_txt = exc.stdout.decode("utf-8", errors="replace") if isinstance(exc.stdout, bytes) else (exc.stdout or "")
        err_txt = exc.stderr.decode("utf-8", errors="replace") if isinstance(exc.stderr, bytes) else (exc.stderr or "")
        combined = out_txt + ("\n---STDERR---\n" + err_txt if err_txt.strip() else "")
        raise RuntimeError(f"QEMU timed out after {timeout}s:\n{combined[-4000:]}") from exc
    combined = (res.stdout or "") + ("\n---STDERR---\n" + res.stderr if res.stderr.strip() else "")
    if res.returncode != 0:
        raise RuntimeError(f"QEMU failed (rc={res.returncode}):\n{combined[-4000:]}")
    return combined


def prepare_ovmf_vars(out_vars: Path) -> None:
    res = subprocess.run(
        ["podman", "run", "--rm", QEMU_IMAGE, "cat", "/usr/share/edk2/ovmf/OVMF_VARS.fd"],
        capture_output=True,
        check=True,
    )
    out_vars.write_bytes(res.stdout)


def build_uefi_grub_efi(out_efi: Path) -> None:
    early = out_efi.parent / "early.cfg"
    early.write_text(
        "search --no-floppy --label --set=root BLAZE_BOOT\n"
        "set prefix=($root)/grub2\n"
        "export prefix\n"
        "configfile ($root)/grub2/grub.cfg\n",
        encoding="utf-8",
    )
    subprocess.run(
        [
            "grub2-mkimage",
            "-O",
            "x86_64-efi",
            "-o",
            str(out_efi),
            "-c",
            str(early),
            "-p",
            "/EFI/BOOT",
            "part_gpt",
            "fat",
            "ext2",
            "btrfs",
            "normal",
            "configfile",
            "search",
            "search_fs_uuid",
            "search_label",
            "blscfg",
            "loadenv",
            "linux",
            "efi_gop",
            "serial",
            "terminal",
            "reboot",
            "halt",
            "test",
            "echo",
            "sleep",
            "gzio",
        ],
        check=True,
        capture_output=True,
        text=True,
    )
    early.unlink(missing_ok=True)


def install_kmods(stage: Path, kver: str) -> None:
    kmod_dir = stage / "opt/kmods"
    kmod_dir.mkdir(parents=True, exist_ok=True)
    for mod, sub in (("fat", "fs/fat"), ("vfat", "fs/fat")):
        for cand, compressed in (
            (Path(f"/usr/lib/modules/{kver}/kernel/{sub}/{mod}.ko.xz"), True),
            (Path(f"/usr/lib/modules/{kver}/kernel/{sub}/{mod}.ko"), False),
        ):
            if cand.is_file():
                import lzma

                dst = kmod_dir / f"{mod}.ko"
                dst.write_bytes(lzma.decompress(cand.read_bytes()) if compressed else cand.read_bytes())
                break


def set_overlay_phase(work: Path, disk_qcow2: Path, guest_kver: str, phase: str) -> None:
    """Sets `/boot/stage8-phase` cleanly offline without host root via one-shot micro-boot or helper."""
    # Attach disk briefly using tiny helper initrd that updates /boot/stage8-phase
    setter_dir = work / f"setter_{phase}"
    if not (work / f"setter_{phase}.img").is_file():
        init_stage_dirs(setter_dir)
        tools = [
            Path(t)
            for t in (
                "/usr/bin/bash",
                "/usr/bin/mkdir",
                "/usr/bin/mount",
                "/usr/bin/umount",
                "/usr/bin/sync",
                "/usr/bin/chmod",
            )
        ]
        for tp in tools:
            copy_with_symlinks(setter_dir, tp)
        for lib in resolve_shared_libs(tools):
            copy_with_symlinks(setter_dir, lib)
        (setter_dir / "init").write_text(
            "#!/usr/bin/bash\n"
            "set -euo pipefail\nexport PATH=/usr/bin:/bin\n"
            "mount -t proc proc /proc\nmount -t sysfs sysfs /sys\nmount -t devtmpfs devtmpfs /dev\n"
            "while [ ! -b /dev/vda3 ]; do :; done\n"
            "mkdir -p /mnt/boot\nmount /dev/vda3 /mnt/boot\n"
            f"printf '{phase}\\n' > /mnt/boot/stage8-phase\n"
            "sync\numount /mnt/boot\nsync\n"
            "echo SETTER_OK\n"
            "echo 1 > /proc/sys/kernel/sysrq\necho o > /proc/sysrq-trigger\nwhile :; do :; done\n",
            encoding="utf-8",
        )
        (setter_dir / "init").chmod(0o755)
        build_newc_cpio(setter_dir, work / f"setter_{phase}.img")

    out_s = run_qemu(
        [
            "-kernel",
            str(work / "vmlinuz"),
            "-initrd",
            str(work / f"setter_{phase}.img"),
            "-append",
            "console=ttyS0 panic=1 rdinit=/init quiet",
            "-drive",
            f"file={disk_qcow2},if=virtio,format=qcow2",
            "-no-reboot",
        ],
        work,
        timeout=30,
    )
    assert "SETTER_OK" in out_s, f"set_overlay_phase({phase}) failed:\n{out_s[-2000:]}"


def build_payload_ext4(
    work: Path,
    *,
    kver: str,
    panic_img: Path,
    base_rpms_dir: Path,
    repos_dir: Path,
) -> Path:
    pdir = work / "payload_tree"
    init_stage_dirs(pdir)
    host_bins = [Path(p) for p in HOST_TOOLS if Path(p).exists()]
    py_dynload = list(Path("/usr/lib64/python3.15/lib-dynload").glob("*.so"))
    dnf_plugs = list(Path("/usr/lib64/dnf5/plugins").glob("*.so")) + list(Path("/usr/lib64/libdnf5/plugins").glob("*.so"))
    libs = resolve_shared_libs(host_bins + list(RUST_BINS) + py_dynload + dnf_plugs)

    for p in host_bins + libs:
        copy_with_symlinks(pdir, p)
    for b in RUST_BINS:
        dst = pdir / "usr/bin" / b.name
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(b, dst)
        dst.chmod(0o755)

    for src_dir, rel_dst in (
        (Path("/usr/lib/rpm"), "usr/lib/rpm"),
        (Path("/usr/lib64/dnf5"), "usr/lib64/dnf5"),
        (Path("/usr/lib64/libdnf5"), "usr/lib64/libdnf5"),
        (Path("/usr/lib/python3.15"), "usr/lib/python3.15"),
        (Path("/usr/lib64/python3.15"), "usr/lib64/python3.15"),
        (Path("/usr/lib/grub/i386-pc"), "usr/lib/grub/i386-pc"),
        (Path("/usr/lib/grub/x86_64-efi"), "usr/lib/grub/x86_64-efi"),
        (Path("/usr/share/grub"), "usr/share/grub"),
    ):
        if src_dir.exists():
            copy_tree_clean(src_dir, pdir / rel_dst)

    sysd_dir = pdir / "usr/lib/systemd/system"
    wants_dir = sysd_dir / "system-update.target.wants"
    wants_dir.mkdir(parents=True, exist_ok=True)
    for u in ("dnf5-offline-transaction.service", "dnf5-offline-transaction-cleanup.service"):
        src_u = Path("/usr/lib/systemd/system") / u
        if src_u.is_file():
            shutil.copy2(src_u, sysd_dir / u)
    link_u = wants_dir / "dnf5-offline-transaction.service"
    if not link_u.exists() and not link_u.is_symlink():
        os.symlink("../dnf5-offline-transaction.service", link_u)

    # BlazeOS overlay scripts, units, configs & budget evaluator
    for rel in (
        "usr/libexec/blazeos-update",
        "usr/libexec/blazeos-offline-update",
        "usr/libexec/blazeos-offline-progress-filter",
        "usr/libexec/blazeos-system-health",
        "usr/bin/blaze-snapshot",
        "etc/grub.d/09_berp",
    ):
        dst = pdir / rel
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(OVERLAY_DIR / rel, dst)
        dst.chmod(0o755)

    for sub in ("required.d", "wanted.d"):
        for src in (OVERLAY_DIR / "usr/lib/blaze/health-check" / sub).iterdir():
            dst = pdir / "usr/lib/blaze/health-check" / sub / src.name
            shutil.copy2(src, dst)
            dst.chmod(0o755)

    for rel in ("etc/solarui/niri.kdl", "etc/sddm/niri.kdl", "usr/share/wayland-sessions/solarui.desktop"):
        shutil.copy2(OVERLAY_DIR / rel, pdir / rel)

    (pdir / "etc/grub.d/00_header").write_text(GRUB_00_HEADER, encoding="utf-8")
    (pdir / "etc/grub.d/10_linux").write_text(GRUB_10_LINUX, encoding="utf-8")
    (pdir / "etc/grub.d/10_reset_boot_success").write_text(GRUB_10_RESET, encoding="utf-8")
    (pdir / "etc/grub.d/99_berp").write_text(GRUB_99_BERP_TEST.replace("__KVER__", kver), encoding="utf-8")
    for fn in ("00_header", "10_linux", "10_reset_boot_success", "99_berp"):
        (pdir / "etc/grub.d" / fn).chmod(0o755)

    (pdir / "usr/bin/systemctl").write_text(MOCK_SYSTEMCTL, encoding="utf-8")
    (pdir / "usr/bin/systemctl").chmod(0o755)
    (pdir / "usr/bin/akmods").write_text(MOCK_AKMODS, encoding="utf-8")
    (pdir / "usr/bin/akmods").chmod(0o755)

    shutil.copy2(
        REPO_ROOT / "tests/reliability/performance_budget.py",
        pdir / "usr/lib/blaze/stage8/performance_budget.py",
    )
    (pdir / "usr/lib/blaze/stage8/performance_budget.py").chmod(0o755)

    gdir = pdir / "opt/stage8-guest"
    gdir.mkdir(parents=True, exist_ok=True)
    shutil.copy2(panic_img, gdir / "panic-initramfs.img")
    (gdir / "compositor-wrap-niri").write_text(COMPOSITOR_WRAP_NIRI, encoding="utf-8")
    (gdir / "compositor-wrap-niri").chmod(0o755)

    shutil.copytree(base_rpms_dir, pdir / "opt/stage8-base-rpms", dirs_exist_ok=True)
    shutil.copytree(repos_dir, pdir / "opt/stage8-repos", dirs_exist_ok=True)

    payload_img = work / "tools-payload.ext4"
    subprocess.run(["truncate", "-s", "512M", str(payload_img)], check=True)
    subprocess.run(["mkfs.ext4", "-q", "-F", "-m", "1", "-d", str(pdir), str(payload_img)], check=True)
    return payload_img


def run_firmware_matrix(work: Path, golden_qcow2: Path, fw: str, kver: str) -> None:
    tag = fw.upper()
    print(f"\n================ Stage 8 Matrix: {tag} =================", flush=True)

    def fw_qemu_args(disk: Path, vars_file: Path | None) -> list[str]:
        if fw == "bios":
            return ["-drive", f"file={disk},if=virtio,format=qcow2", "-boot", "order=c"]
        assert vars_file is not None
        return [
            "-drive",
            "if=pflash,format=raw,readonly=on,file=/usr/share/edk2/ovmf/OVMF_CODE.fd",
            "-drive",
            f"if=pflash,format=raw,file={vars_file}",
            "-drive",
            f"file={disk},if=virtio,format=qcow2",
            "-boot",
            "order=c",
        ]

    # Branch 0: T8 (Disk headroom preflight in dedicated overlay so ballast chunks don't starve Branch 1)
    t8_disk = work / f"branch0-t8-{fw}.qcow2"
    qcow2_cmd(work, ["create", "-f", "qcow2", "-b", str(golden_qcow2), "-F", "qcow2", str(t8_disk)])
    t8_vars = work / f"ovmf-vars-t8-{fw}.fd"
    if fw == "uefi":
        prepare_ovmf_vars(t8_vars)
    set_overlay_phase(work, t8_disk, kver, "branch0_t8")
    out_t8 = run_qemu(fw_qemu_args(t8_disk, t8_vars if fw == "uefi" else None), work, timeout=180)
    assert f"T8_PASS_{tag}" in out_t8, f"Missing T8_PASS_{tag}:\n{out_t8[-3000:]}"
    print(f"  -> {tag} Branch 0 (T8 Disk Headroom Preflight) PASSED", flush=True)

    # Branch 1: T1a + T6 (v1->v2 HTTP DNF5 upgrade) + T4 + Installed PerfBudget
    b1_disk = work / f"branch1-{fw}.qcow2"
    qcow2_cmd(work, ["create", "-f", "qcow2", "-b", str(golden_qcow2), "-F", "qcow2", str(b1_disk)])
    b1_vars = work / f"ovmf-vars-b1-{fw}.fd"
    if fw == "uefi":
        prepare_ovmf_vars(b1_vars)
    set_overlay_phase(work, b1_disk, kver, "branch1_t1a")

    out_b1_1 = run_qemu(fw_qemu_args(b1_disk, b1_vars if fw == "uefi" else None), work, timeout=180)
    assert f"T1A_CUT_ARMED_{tag}" in out_b1_1, f"Missing T1A_CUT_ARMED_{tag}:\n{out_b1_1[-3000:]}"

    out_b1_2 = run_qemu(fw_qemu_args(b1_disk, b1_vars if fw == "uefi" else None), work, timeout=240)
    for m in (
        f"T1A_PASS_{tag}",
        f"T6_PASS_{tag}",
        f"T4_PASS_{tag}",
        f"PERF_BUDGET_PASS_{tag}",
        f"BRANCH1_PASS_{tag}",
    ):
        assert m in out_b1_2, f"Missing {m}:\n{out_b1_2[-3500:]}"
    print(f"  -> {tag} Branch 1 (T1a, T6 N-1->N, T4, PerfBudget) PASSED", flush=True)

    # Branch 2 (T1b + T1c power cuts): 3 QEMU runs because sysrq-o powers off QEMU on each cut!
    b2_disk = work / f"branch2-t1bc-{fw}.qcow2"
    qcow2_cmd(work, ["create", "-f", "qcow2", "-b", str(b1_disk), "-F", "qcow2", str(b2_disk)])
    b2_vars = work / f"ovmf-vars-b2-{fw}.fd"
    if fw == "uefi":
        prepare_ovmf_vars(b2_vars)
    set_overlay_phase(work, b2_disk, kver, "branch2_t1b_prep")
    out_b2_1 = run_qemu(fw_qemu_args(b2_disk, b2_vars if fw == "uefi" else None), work, timeout=180)
    assert "T1B_POWER_CUT_NOW" in out_b2_1, f"{tag} T1b failed to trigger power cut:\n{out_b2_1[-3000:]}"

    out_b2_2 = run_qemu(fw_qemu_args(b2_disk, b2_vars if fw == "uefi" else None), work, timeout=180)
    for m in (f"T1B_PASS_{tag}", "T1C_POWER_CUT_NOW"):
        assert m in out_b2_2, f"{tag} T1b verify / T1c cut failed (missing {m}):\n{out_b2_2[-3000:]}"

    out_b2_3 = run_qemu(fw_qemu_args(b2_disk, b2_vars if fw == "uefi" else None), work, timeout=180)
    for m in (f"T1C_PASS_{tag}", f"STAGE8_{tag}_T1BC_PASS"):
        assert m in out_b2_3, f"{tag} T1c recovery failed (missing {m}):\n{out_b2_3[-3000:]}"
    print(f"  -> {tag} Branch 2 (T1b + T1c Power Cuts) PASSED", flush=True)

    # Derive remaining fault-injection overlays directly from upgraded b1_disk!
    for label, phase, marker_prefix in (
        ("T3 Driver Gate Hold", "branch3_t3_prep", f"STAGE8_{tag}_T3_PASS"),
        ("T2 Broken Kernel Rollback", "branch4_t2_arm", f"STAGE8_{tag}_T2_PASS"),
        ("T5 Service Fail + T9 BERE", "branch5_t5_prep", f"STAGE8_{tag}_T5T9_PASS"),
    ):
        ov_disk = work / f"{phase}-{fw}.qcow2"
        qcow2_cmd(work, ["create", "-f", "qcow2", "-b", str(b1_disk), "-F", "qcow2", str(ov_disk)])
        ov_vars = work / f"ovmf-vars-{phase}-{fw}.fd"
        if fw == "uefi":
            prepare_ovmf_vars(ov_vars)
        set_overlay_phase(work, ov_disk, kver, phase)
        out = run_qemu(fw_qemu_args(ov_disk, ov_vars if fw == "uefi" else None), work, timeout=240)
        assert marker_prefix in out, f"{tag} {label} failed (missing {marker_prefix}):\n{out[-3500:]}"
        print(f"  -> {tag} {label} PASSED ({marker_prefix})", flush=True)

    print(f"STAGE8_{tag}_ALL_PASS", flush=True)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Sprint 1 Stage 8 Dual-Firmware Upgrade & Fault Injection Suite")
    parser.add_argument("--firmware", choices=["bios", "uefi", "both"], default="both")
    args = parser.parse_args(argv)

    if not Path("/dev/kvm").exists():
        print("FATAL: /dev/kvm is required for Stage 8 KVM verification", file=sys.stderr)
        return 1
    for b in RUST_BINS:
        if not b.is_file():
            print(f"FATAL: Missing release binary {b}; run cargo build --release first", file=sys.stderr)
            return 1

    t0 = time.monotonic()
    kver, kpath = detect_host_kernel()
    print(f"Using kernel: {kpath} ({kver})", flush=True)

    with tempfile.TemporaryDirectory(prefix="blaze-stage8-kvm-") as td:
        work = Path(td)
        work_kernel = work / "vmlinuz"
        shutil.copy2(kpath, work_kernel)

        # Build panic initramfs (T2)
        pstage = work / "panic_stage"
        init_stage_dirs(pstage)
        ptools = [
            Path("/usr/bin/bash"),
            Path("/usr/bin/mkdir"),
            Path("/usr/bin/mount"),
            Path("/usr/bin/sync"),
            Path("/usr/bin/sleep"),
        ]
        for tp in ptools:
            copy_with_symlinks(pstage, tp)
        for lib in resolve_shared_libs(ptools):
            copy_with_symlinks(pstage, lib)
        (pstage / "init").write_text(PANIC_INIT, encoding="utf-8")
        (pstage / "init").chmod(0o755)
        panic_img = work / "panic-initramfs.img"
        build_newc_cpio(pstage, panic_img)

        # Build compact guest initramfs
        gstage = work / "guest_stage"
        init_stage_dirs(gstage)
        gtools = [
            Path(t)
            for t in (
                "/usr/bin/awk",
                "/usr/bin/bash",
                "/usr/bin/btrfs",
                "/usr/bin/cat",
                "/usr/bin/chmod",
                "/usr/bin/chown",
                "/usr/bin/chroot",
                "/usr/bin/cp",
                "/usr/bin/df",
                "/usr/bin/env",
                "/usr/bin/fallocate",
                "/usr/bin/grep",
                "/usr/bin/grub2-editenv",
                "/usr/bin/ip",
                "/usr/bin/kill",
                "/usr/bin/ln",
                "/usr/bin/mkdir",
                "/usr/bin/mount",
                "/usr/bin/mountpoint",
                "/usr/bin/mv",
                "/usr/bin/rm",
                "/usr/bin/sha256sum",
                "/usr/bin/sleep",
                "/usr/bin/switch_root",
                "/usr/bin/sync",
                "/usr/bin/tr",
                "/usr/bin/umount",
                "/usr/bin/wc",
            )
            if Path(t).exists()
        ]
        for tp in gtools:
            copy_with_symlinks(gstage, tp)
        for lib in resolve_shared_libs(gtools):
            copy_with_symlinks(gstage, lib)
        (gstage / "init").write_text(GUEST_DISK_INIT.replace("__KVER__", kver), encoding="utf-8")
        (gstage / "init").chmod(0o755)
        guest_img = work / "guest-initramfs.img"
        build_newc_cpio(gstage, guest_img)

        # Build Stage 8 RPM packages + pure-Python RPM-MD repos + ext4 payload disk
        base_rpms_dir, repos_dir = build_stage8_rpms(work, kver)
        payload_ext4 = build_payload_ext4(
            work,
            kver=kver,
            panic_img=panic_img,
            base_rpms_dir=base_rpms_dir,
            repos_dir=repos_dir,
        )

        # Build builder initramfs to provision hybrid GPT golden N-1 disk
        bstage = work / "builder_stage"
        init_stage_dirs(bstage)
        btools = [Path(t) for t in HOST_TOOLS if Path(t).exists()]
        for tp in btools:
            copy_with_symlinks(bstage, tp)
        for lib in resolve_shared_libs(btools):
            copy_with_symlinks(bstage, lib)
        install_kmods(bstage, kver)
        shutil.copytree(Path("/usr/lib/grub/i386-pc"), bstage / "usr/lib/grub/i386-pc", dirs_exist_ok=True)
        for p in Path("/usr/share/grub").iterdir():
            if p.is_file():
                shutil.copy2(p, bstage / "usr/share/grub" / p.name)
        s8boot = bstage / "opt/stage8-boot"
        s8boot.mkdir(parents=True, exist_ok=True)
        shutil.copy2(kpath, s8boot / "vmlinuz-host")
        shutil.copy2(guest_img, s8boot / "guest-initramfs.img")
        build_uefi_grub_efi(s8boot / "BOOTX64.EFI")
        (bstage / "init").write_text(BUILDER_INIT.replace("__KVER__", kver), encoding="utf-8")
        (bstage / "init").chmod(0o755)
        builder_img = work / "builder-initramfs.img"
        build_newc_cpio(bstage, builder_img)

        # Provision golden N-1 QCOW2 disk (14 GiB) with both Legacy BIOS + UEFI GRUB2
        golden_qcow2 = work / "golden-nminus1.qcow2"
        qcow2_cmd(work, ["create", "-f", "qcow2", str(golden_qcow2), "14G"])
        print("Phase 0: Provisioning Golden N-1 (layout_version=1, BIOS + UEFI GRUB2)...", flush=True)
        out_p0 = run_qemu(
            [
                "-kernel",
                str(work_kernel),
                "-initrd",
                str(builder_img),
                "-append",
                "console=ttyS0 panic=1 rdinit=/init",
                "-drive",
                f"file={golden_qcow2},if=virtio,format=qcow2",
                "-drive",
                f"file={payload_ext4},if=virtio,format=raw,readonly=on",
                "-no-reboot",
            ],
            work,
            timeout=120,
        )
        assert "GOLDEN_PROVISIONED_OK" in out_p0, f"Golden provisioning failed:\n{out_p0[-3500:]}"
        print("  -> GOLDEN_PROVISIONED_OK", flush=True)

        firmwares = ["bios", "uefi"] if args.firmware == "both" else [args.firmware]
        for fw in firmwares:
            run_firmware_matrix(work, golden_qcow2, fw, kver)

        dt = time.monotonic() - t0
        print(f"\nSTAGE8_UPGRADE_FAULT_KVM_ALL_PASS (firmwares={firmwares}, elapsed={dt:.1f}s)", flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
