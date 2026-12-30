"""Unit and integration tests for BlazeOS Twin-Lane (x86_64 + aarch64) update isolation."""
from __future__ import annotations

import glob
import hashlib
import importlib.machinery
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parent.parent
OVERLAY = ROOT / "blazeos_custom_apps"
PUBLISH_SH = ROOT / "packaging" / "publish-repo.sh"
BLAZE_GPG_KEY = ROOT / "packaging" / "keys" / "RPM-GPG-KEY-blaze"
NOTIFIER_PATH = OVERLAY / "usr" / "libexec" / "blazeos-update-notifier"
TRACKED_NOARCH_RPM = ROOT / "packages" / "adw-gtk3-theme-6.5-1.fc45.noarch.rpm"
TRACKED_X86_RPM = ROOT / "packages" / "htop-3.5.3-1.fc45.x86_64.rpm"


def _load_script_module(name: str, path: Path):
    loader = importlib.machinery.SourceFileLoader(name, str(path))
    spec = importlib.util.spec_from_loader(name, loader)
    assert spec is not None
    mod = importlib.util.module_from_spec(spec)
    loader.exec_module(mod)
    return mod


def _hash_tree(directory: Path) -> dict[str, str]:
    out: dict[str, str] = {}
    for p in sorted(directory.rglob("*")):
        if p.is_file():
            h = hashlib.sha256(p.read_bytes()).hexdigest()
            out[str(p.relative_to(directory))] = h
    return out


def _find_signed_rpm_fixture() -> tuple[Path, Path, Path] | None:
    """Return `(noarch_rpm, x86_64_rpm, gpg_key)` verified by real `rpm -K`."""
    out_repo = ROOT / "packaging" / "out" / "repo"
    if out_repo.is_dir() and BLAZE_GPG_KEY.is_file():
        noarchs = sorted(out_repo.glob("*.noarch.rpm"))
        x86s = sorted(out_repo.glob("*.x86_64.rpm"))
        if noarchs and x86s:
            return (noarchs[0], x86s[0], BLAZE_GPG_KEY)
    fedora_keys = sorted(glob.glob("/etc/pki/rpm-gpg/RPM-GPG-KEY-fedora-45*"))
    if fedora_keys and TRACKED_NOARCH_RPM.is_file() and TRACKED_X86_RPM.is_file():
        return (TRACKED_NOARCH_RPM, TRACKED_X86_RPM, Path(fedora_keys[0]))
    return None


def _build_dummy_rpm(base: Path, name: str, arch: str = "noarch") -> Path:
    topdir = base / f"rpmbuild_{name}_{arch}"
    for sub in ("BUILD", "RPMS", "SOURCES", "SPECS", "SRPMS"):
        (topdir / sub).mkdir(parents=True, exist_ok=True)
    spec = topdir / "SPECS" / f"{name}.spec"
    arch_line = "BuildArch: noarch\n" if arch == "noarch" else ""
    spec.write_text(
        f"Name: {name}\nVersion: 1.0\nRelease: 1\nSummary: test\nLicense: MIT\n"
        f"{arch_line}%description\ntest\n%files\n",
        encoding="utf-8",
    )
    cmd = ["rpmbuild", "--define", f"_topdir {topdir}", "-bb"]
    if arch != "noarch":
        cmd.extend(["--target", f"{arch}-linux"])
    cmd.append(str(spec))
    subprocess.run(cmd, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return next((topdir / "RPMS").rglob("*.rpm"))


def _make_ephemeral_gpg_and_sign(base: Path, label: str, rpms: list[Path]) -> Path:
    """Create an isolated temporary Ed25519 GPG key under `base`, sign `rpms`, return public key path."""
    gnupg = base / f"ephemeral_gpg_{label}"
    gnupg.mkdir(mode=0o700, parents=True, exist_ok=True)
    env = os.environ.copy()
    env["GNUPGHOME"] = str(gnupg)
    uid = f"Blaze CI Test {label} <ci-{label}@example.invalid>"
    try:
        subprocess.run(
            ["gpg", "--batch", "--passphrase", "", "--quick-generate-key", uid, "ed25519", "sign", "never"],
            env=env,
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        pub_key = base / f"RPM-GPG-KEY-ephemeral-{label}"
        pub_out = subprocess.run(
            ["gpg", "--armor", "--export", uid],
            env=env,
            check=True,
            capture_output=True,
        )
        pub_key.write_bytes(pub_out.stdout)
        for rpm_path in rpms:
            subprocess.run(
                [
                    "rpmsign",
                    "--define", f"_gpg_name {uid}",
                    "--define", f"_gpg_path {gnupg}",
                    "--addsign",
                    str(rpm_path),
                ],
                env=env,
                check=True,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
        return pub_key
    finally:
        if shutil.which("gpgconf"):
            subprocess.run(
                ["gpgconf", "--kill", "gpg-agent"],
                env=env,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )


def _seed_repodata(repo_dir: Path) -> None:
    (repo_dir / "repodata").mkdir(parents=True, exist_ok=True)
    (repo_dir / "repodata" / "repomd.xml").write_text("<repomd/>", encoding="utf-8")
    (repo_dir / "repodata" / "repomd.xml.asc").write_text("-----BEGIN PGP SIGNATURE-----\n", encoding="utf-8")


class TestArm64TwinLaneUpdates(unittest.TestCase):
    def test_blaze_repo_enforces_strict_single_basearch_url(self):
        for repo_path in (
            ROOT / "packaging" / "blaze.repo",
            OVERLAY / "usr" / "share" / "dnf5" / "repos.d" / "blaze.repo",
        ):
            txt = repo_path.read_text(encoding="utf-8")
            self.assertIn(
                "baseurl=https://darkmorpheus-pc.github.io/Blaze-SolarEvolution/repo/$basearch/\n",
                txt,
            )
            # Must NOT ship a fallback mirror to legacy flat `repo/` (breaks Twin-Lane isolation)
            self.assertNotIn("Blaze-SolarEvolution/repo/\n", txt)
            self.assertIn("gpgcheck=1", txt)
            self.assertIn("repo_gpgcheck=1", txt)

    def test_update_notifier_url_validation_and_cross_arch_isolation(self):
        notif = _load_script_module("blazeos_update_notifier_twin_lane", NOTIFIER_PATH)

        # Userinfo spoofing bypass must be rejected
        with self.assertRaises(ValueError):
            notif.validate_manifest_url("http://127.0.0.1:80@evil.example/channel.json", allow_local_test_url=True)
        with self.assertRaises(ValueError):
            notif.validate_manifest_url("https://user:pass@darkmorpheus-pc.github.io/repo/channel.json")

        self.assertEqual(notif.normalize_arch("arm64"), "aarch64")
        self.assertEqual(notif.normalize_arch("aarch64"), "aarch64")
        self.assertEqual(notif.normalize_arch("amd64"), "x86_64")
        self.assertEqual(notif.normalize_arch("x86_64"), "x86_64")

        self.assertEqual(
            notif.resolve_arch_manifest_urls(
                "https://darkmorpheus-pc.github.io/Blaze-SolarEvolution/repo/channel.json",
                target_arch="aarch64",
            ),
            [
                "https://darkmorpheus-pc.github.io/Blaze-SolarEvolution/repo/aarch64/channel.json",
                "https://darkmorpheus-pc.github.io/Blaze-SolarEvolution/repo/channel.json",
            ],
        )
        self.assertEqual(
            notif.resolve_arch_manifest_urls(
                "https://darkmorpheus-pc.github.io/Blaze-SolarEvolution/repo/$basearch/channel.json",
                target_arch="arm64",
            ),
            ["https://darkmorpheus-pc.github.io/Blaze-SolarEvolution/repo/aarch64/channel.json"],
        )

        # Unified multi-lane manifest: x86_64 has 5.14.5 + major upgrade 46, aarch64 stays on 5.14.4 + None
        unified = {
            "series": "5.14.5",
            "core_packages": ["blaze-release", "solarui"],
            "packages": {"blaze-release": "5.14.5-1.blaze", "solarui": "5.14.5-1.blaze"},
            "core_packages_by_arch": {
                "x86_64": ["blaze-release", "solarui"],
                "aarch64": ["blaze-release", "solarui"],
            },
            "packages_by_arch": {
                "x86_64": {"blaze-release": "5.14.5-1.blaze", "solarui": "5.14.5-1.blaze"},
                "aarch64": {"blaze-release": "5.14.4-1.blaze", "solarui": "5.14.4-1.blaze"},
            },
            "upgrade_target": {"series": "6.0", "target_releasever": "46", "ready": True, "notes": "x86"},
            "upgrade_target_by_arch": {
                "x86_64": {"series": "6.0", "target_releasever": "46", "ready": True, "notes": "x86"},
                "aarch64": None,
            },
        }
        installed = {"blaze-release": "5.14.4-1.blaze", "solarui": "5.14.4-1.blaze"}

        ev_x86 = notif.evaluate_updates(unified, installed, "45", target_arch="x86_64")
        self.assertTrue(ev_x86["has_updates"])
        self.assertEqual({u["name"] for u in ev_x86["upgrades"]}, {"blaze-release", "solarui"})
        self.assertIsNotNone(ev_x86["major_upgrade"])

        ev_arm = notif.evaluate_updates(unified, installed, "45", target_arch="aarch64")
        self.assertFalse(ev_arm["has_updates"])
        self.assertEqual(ev_arm["upgrades"], [])
        self.assertIsNone(ev_arm["major_upgrade"])

        # Dedicated lane manifest with mismatched arch must never trigger updates or major_upgrade
        arm_hotfix = {
            "series": "5.14.4",
            "arch": "aarch64",
            "core_packages": ["blaze-release", "solarui"],
            "packages": {"blaze-release": "5.14.4-2.blaze", "solarui": "5.14.4-2.blaze"},
            "upgrade_target": {"series": "6.0", "target_releasever": "46", "ready": True, "notes": "arm"},
        }
        ev_wrong = notif.evaluate_updates(arm_hotfix, installed, "45", target_arch="x86_64")
        self.assertFalse(ev_wrong["has_updates"])
        self.assertIsNone(ev_wrong["major_upgrade"])

        ev_right = notif.evaluate_updates(arm_hotfix, installed, "45", target_arch="aarch64")
        self.assertTrue(ev_right["has_updates"])
        self.assertIsNotNone(ev_right["major_upgrade"])

        # Legacy x86_64-only manifest without arch/packages_by_arch must not leak onto aarch64
        legacy_x86 = {
            "series": "5.14.5",
            "core_packages": ["blaze-release", "solarui"],
            "packages": {"blaze-release": "5.14.5-1.blaze", "solarui": "5.14.5-1.blaze"},
            "upgrade_target": {"series": "6.0", "target_releasever": "46", "ready": True, "notes": "x86"},
        }
        ev_legacy_arm = notif.evaluate_updates(legacy_x86, installed, "45", target_arch="aarch64")
        self.assertFalse(ev_legacy_arm["has_updates"])
        self.assertIsNone(ev_legacy_arm["major_upgrade"])

    def test_publish_repo_security_and_fail_closed_guards(self):
        if not shutil.which("rpm"):
            self.skipTest("rpm binary not available")

        with tempfile.TemporaryDirectory() as tmp_str:
            tmp = Path(tmp_str)

            # 1. Dangerous --stage-only / rejected
            res_root = subprocess.run(
                ["bash", str(PUBLISH_SH), "--stage-only", "/"],
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(res_root.returncode, 0)
            self.assertIn("refusing dangerous --stage-only", res_root.stderr)

            # 2. Cryptographic rpm -K rejects untrusted-key RPM against Blaze EdDSA key
            untrusted_dir = tmp / "untrusted"
            _seed_repodata(untrusted_dir)
            sample_rpm: Path | None = None
            sample_rpm_is_signed = False
            if TRACKED_NOARCH_RPM.is_file():
                sample_rpm = TRACKED_NOARCH_RPM
                sample_rpm_is_signed = True
            elif shutil.which("rpmbuild"):
                sample_rpm = _build_dummy_rpm(tmp, "dummy-untrusted", arch="noarch")
                if shutil.which("gpg") and shutil.which("rpmsign"):
                    _make_ephemeral_gpg_and_sign(tmp, "untrusted", [sample_rpm])
                    sample_rpm_is_signed = True
            else:
                self.skipTest("Neither tracked noarch RPM nor rpmbuild available")
            assert sample_rpm is not None
            shutil.copy2(sample_rpm, untrusted_dir / sample_rpm.name)
            res_untrusted = subprocess.run(
                [
                    "bash",
                    str(PUBLISH_SH),
                    "--arch",
                    "aarch64",
                    "--repo-dir",
                    str(untrusted_dir),
                    "--gpg-key",
                    str(BLAZE_GPG_KEY),
                    "--no-remote-fetch",
                    "--dry-run",
                ],
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(res_untrusted.returncode, 0)
            if sample_rpm_is_signed:
                self.assertIn("rpm -K signature verify failed", res_untrusted.stderr)
            else:
                self.assertIn("unsigned RPM", res_untrusted.stderr)

            # 3. --arch auto fails closed on noarch-only repo
            res_auto = subprocess.run(
                [
                    "bash",
                    str(PUBLISH_SH),
                    "--arch",
                    "auto",
                    "--repo-dir",
                    str(untrusted_dir),
                    "--gpg-key",
                    str(BLAZE_GPG_KEY),
                    "--no-remote-fetch",
                    "--dry-run",
                ],
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(res_auto.returncode, 0)
            self.assertIn("noarch-only", res_auto.stderr)

            # 4. >= 100 MiB file rejected (including non-RPM nested file)
            big_dir = tmp / "big"
            _seed_repodata(big_dir)
            shutil.copy2(sample_rpm, big_dir / sample_rpm.name)
            nested = big_dir / "nested"
            nested.mkdir()
            with open(nested / "oversize.bin", "wb") as fh:
                fh.truncate(104857600)
            res_big = subprocess.run(
                [
                    "bash",
                    str(PUBLISH_SH),
                    "--arch",
                    "aarch64",
                    "--repo-dir",
                    str(big_dir),
                    "--no-remote-fetch",
                    "--dry-run",
                ],
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(res_big.returncode, 0)
            self.assertIn("100 MiB", res_big.stderr)

            # 5. Unsigned RPM rejected (when rpmbuild is present)
            if shutil.which("rpmbuild"):
                topdir = tmp / "rpmbuild"
                for sub in ("BUILD", "RPMS", "SOURCES", "SPECS", "SRPMS"):
                    (topdir / sub).mkdir(parents=True)
                spec = topdir / "SPECS" / "unsigned-test.spec"
                spec.write_text(
                    "Name: unsigned-test\nVersion: 1.0\nRelease: 1\nSummary: test\nLicense: MIT\n"
                    "BuildArch: noarch\n%description\ntest\n%files\n",
                    encoding="utf-8",
                )
                subprocess.check_call(
                    ["rpmbuild", "--define", f"_topdir {topdir}", "-bb", str(spec)],
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                )
                unsigned_rpms = list((topdir / "RPMS").rglob("*.rpm"))
                self.assertTrue(unsigned_rpms)
                uns_dir = tmp / "unsigned_repo"
                _seed_repodata(uns_dir)
                shutil.copy2(unsigned_rpms[0], uns_dir / unsigned_rpms[0].name)
                res_uns = subprocess.run(
                    [
                        "bash",
                        str(PUBLISH_SH),
                        "--arch",
                        "x86_64",
                        "--repo-dir",
                        str(uns_dir),
                        "--no-remote-fetch",
                        "--dry-run",
                    ],
                    capture_output=True,
                    text=True,
                )
                self.assertNotEqual(res_uns.returncode, 0)
                self.assertIn("unsigned RPM", res_uns.stderr)

    def test_publish_repo_twin_lane_lifecycle_upgrade_isolation_and_migration(self):
        if not shutil.which("rpm"):
            self.skipTest("rpm binary not available")

        with tempfile.TemporaryDirectory() as tmp_str:
            tmp = Path(tmp_str)
            fixture = _find_signed_rpm_fixture()
            if fixture is not None:
                noarch_rpm, x86_rpm, gpg_key = fixture
            elif shutil.which("rpmbuild") and shutil.which("gpg") and shutil.which("rpmsign"):
                noarch_rpm = _build_dummy_rpm(tmp, "blaze-ci-noarch", arch="noarch")
                x86_rpm = _build_dummy_rpm(tmp, "blaze-ci-x86", arch="x86_64")
                gpg_key = _make_ephemeral_gpg_and_sign(tmp, "twinlane", [noarch_rpm, x86_rpm])
            else:
                self.skipTest("No locally signed RPM fixture and rpmbuild/gpg/rpmsign unavailable")
            x86_in = tmp / "in_x86_64"
            arm_in = tmp / "in_aarch64"
            stage1 = tmp / "stage1_x86"
            stage2 = tmp / "stage2_both"
            stage3 = tmp / "stage3_reverse_x86"
            legacy_flat = tmp / "legacy_flat"
            stage_migrated = tmp / "stage_migrated"

            for d in (x86_in, arm_in):
                _seed_repodata(d)
            shutil.copy2(noarch_rpm, x86_in / noarch_rpm.name)
            shutil.copy2(x86_rpm, x86_in / x86_rpm.name)
            shutil.copy2(noarch_rpm, arm_in / noarch_rpm.name)

            # 1. Cross-arch contamination guard: x86_64 RPM must be rejected from --arch aarch64
            bad_arm = tmp / "bad_arm"
            shutil.copytree(x86_in, bad_arm)
            bad_res = subprocess.run(
                [
                    "bash",
                    str(PUBLISH_SH),
                    "--arch",
                    "aarch64",
                    "--repo-dir",
                    str(bad_arm),
                    "--gpg-key",
                    str(gpg_key),
                    "--no-remote-fetch",
                    "--dry-run",
                ],
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(bad_res.returncode, 0)
            self.assertIn("cross-arch contamination", bad_res.stderr)

            # 2. Remote git ls-remote error MUST fail closed (never silently wipe sibling lane)
            env_bad_remote = os.environ.copy()
            env_bad_remote["BLAZE_REMOTE"] = "file:///nonexistent-blaze-remote-repo-test.git"
            res_remote_fail = subprocess.run(
                [
                    "bash",
                    str(PUBLISH_SH),
                    "--arch",
                    "aarch64",
                    "--repo-dir",
                    str(arm_in),
                    "--gpg-key",
                    str(gpg_key),
                    "--dry-run",
                ],
                env=env_bad_remote,
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(res_remote_fail.returncode, 0)
            self.assertIn("failed to query remote gh-pages branch", res_remote_fail.stderr)

            # 3. Publish x86_64 lane with active upgrade_target=46
            env_x86_upg = os.environ.copy()
            env_x86_upg["BLAZE_UPGRADE_TARGET_VER"] = "46"
            env_x86_upg["BLAZE_UPGRADE_READY"] = "true"
            res1 = subprocess.run(
                [
                    "bash",
                    str(PUBLISH_SH),
                    "--arch",
                    "x86_64",
                    "--repo-dir",
                    str(x86_in),
                    "--gpg-key",
                    str(gpg_key),
                    "--no-remote-fetch",
                    "--stage-only",
                    str(stage1),
                ],
                env=env_x86_upg,
                capture_output=True,
                text=True,
            )
            self.assertEqual(res1.returncode, 0, f"stdout={res1.stdout}\nstderr={res1.stderr}")
            x86_hashes_before = _hash_tree(stage1 / "repo" / "x86_64")
            legacy_x86_hash_before = hashlib.sha256((stage1 / "repo" / x86_rpm.name).read_bytes()).hexdigest()

            # 4. Publish aarch64 lane WITHOUT upgrade_target: x86_64 files AND x86_64 upgrade_target stay untouched!
            env_clean = {k: v for k, v in os.environ.items() if not k.startswith("BLAZE_UPGRADE_")}
            res2 = subprocess.run(
                [
                    "bash",
                    str(PUBLISH_SH),
                    "--arch",
                    "aarch64",
                    "--repo-dir",
                    str(arm_in),
                    "--gpg-key",
                    str(gpg_key),
                    "--prev-tree",
                    str(stage1),
                    "--stage-only",
                    str(stage2),
                ],
                env=env_clean,
                capture_output=True,
                text=True,
            )
            self.assertEqual(res2.returncode, 0, f"stdout={res2.stdout}\nstderr={res2.stderr}")
            self.assertEqual(x86_hashes_before, _hash_tree(stage2 / "repo" / "x86_64"))
            self.assertEqual(
                legacy_x86_hash_before,
                hashlib.sha256((stage2 / "repo" / x86_rpm.name).read_bytes()).hexdigest(),
            )
            root_chan = json.loads((stage2 / "repo" / "channel.json").read_text(encoding="utf-8"))
            self.assertIsNotNone(root_chan["upgrade_target"])
            self.assertEqual(root_chan["upgrade_target"]["target_releasever"], "46")
            self.assertEqual(root_chan["upgrade_target_by_arch"]["x86_64"]["target_releasever"], "46")
            self.assertIsNone(root_chan["upgrade_target_by_arch"]["aarch64"])

            # 5. Reverse publish (x86_64 publish seeded with stage2): aarch64 lane stays byte-identical!
            arm_hashes_before = _hash_tree(stage2 / "repo" / "aarch64")
            res3 = subprocess.run(
                [
                    "bash",
                    str(PUBLISH_SH),
                    "--arch",
                    "x86_64",
                    "--repo-dir",
                    str(x86_in),
                    "--gpg-key",
                    str(gpg_key),
                    "--prev-tree",
                    str(stage2),
                    "--stage-only",
                    str(stage3),
                ],
                env=env_clean,
                capture_output=True,
                text=True,
            )
            self.assertEqual(res3.returncode, 0, f"stdout={res3.stdout}\nstderr={res3.stderr}")
            self.assertEqual(arm_hashes_before, _hash_tree(stage3 / "repo" / "aarch64"))

            # 6. One-time legacy flat-to-Twin-Lane migration when publishing aarch64 against legacy flat repo/
            _seed_repodata(legacy_flat / "repo")
            shutil.copy2(x86_rpm, legacy_flat / "repo" / x86_rpm.name)
            shutil.copy2(noarch_rpm, legacy_flat / "repo" / noarch_rpm.name)
            (legacy_flat / "repo" / "channel.json").write_text(
                json.dumps({"series": "5.14.4", "repo_url": "https://darkmorpheus-pc.github.io/Blaze-SolarEvolution/repo/", "packages": {}}),
                encoding="utf-8",
            )
            res_mig = subprocess.run(
                [
                    "bash",
                    str(PUBLISH_SH),
                    "--arch",
                    "aarch64",
                    "--repo-dir",
                    str(arm_in),
                    "--gpg-key",
                    str(gpg_key),
                    "--prev-tree",
                    str(legacy_flat),
                    "--stage-only",
                    str(stage_migrated),
                ],
                env=env_clean,
                capture_output=True,
                text=True,
            )
            self.assertEqual(res_mig.returncode, 0, f"stdout={res_mig.stdout}\nstderr={res_mig.stderr}")
            mig_x86_chan = json.loads((stage_migrated / "repo" / "x86_64" / "channel.json").read_text(encoding="utf-8"))
            self.assertEqual(mig_x86_chan["arch"], "x86_64")
            self.assertTrue(mig_x86_chan["repo_url"].endswith("/repo/x86_64/"))
            self.assertTrue((stage_migrated / "repo" / "RPM-GPG-KEY-blaze").is_file())


if __name__ == "__main__":
    unittest.main()
