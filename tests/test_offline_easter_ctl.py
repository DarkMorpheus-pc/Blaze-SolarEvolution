import importlib.machinery
import importlib.util
import os
import random
import re
import signal
import struct
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

REPO_ROOT = Path(__file__).resolve().parent.parent
CTL_PATH = REPO_ROOT / "blazeos_custom_apps/usr/libexec/blazeos-offline-easter-ctl"
OFFLINE_SCRIPT = REPO_ROOT / "blazeos_custom_apps/usr/libexec/blazeos-offline-update"
DEV_PATH_RE = re.compile(r"/ho" + r"me/[A-Za-z0-9._-]+")


def _load_ctl():
    loader = importlib.machinery.SourceFileLoader("easter_ctl", str(CTL_PATH))
    spec = importlib.util.spec_from_loader("easter_ctl", loader)
    mod = importlib.util.module_from_spec(spec)
    loader.exec_module(mod)
    return mod


class DummyAudio:
    def __init__(self, succeed=True):
        self.playing = False
        self.starts = 0
        self.stops = 0
        self.succeed = succeed

    def start(self):
        self.starts += 1
        self.playing = self.succeed
        return self.succeed

    def stop(self):
        self.stops += 1
        self.playing = False


class TestOfflineEasterCtl(unittest.TestCase):
    def test_config_fallback_and_initial_roll(self):
        ctl = _load_ctl()
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            self.assertEqual(ctl.load_config(tmp_path / "missing.conf"), ("auto", 20))

            bad = tmp_path / "bad.conf"
            bad.write_text(
                "[easter-eggs]\nnyan_update=nope\nchance_percent=999\n",
                encoding="utf-8",
            )
            self.assertEqual(ctl.load_config(bad), ("auto", 20))

            for bad_chance in ("0", "-5", "abc", "101", "999999999999999999999999999"):
                bad_c = tmp_path / f"bad-{bad_chance}.conf"
                bad_c.write_text(
                    f"[easter-eggs]\nnyan_update=always\nchance_percent={bad_chance}\n",
                    encoding="utf-8",
                )
                self.assertEqual(ctl.load_config(bad_c), ("always", 20))

            malformed = tmp_path / "malformed.conf"
            malformed.write_bytes(b"\xff\xfe[broken\nnot_ini_at_all\n")
            self.assertEqual(ctl.load_config(malformed), ("auto", 20))

            no_section = tmp_path / "nosection.conf"
            no_section.write_text("nyan_update=always\nchance_percent=50\n", encoding="utf-8")
            self.assertEqual(ctl.load_config(no_section), ("auto", 20))

            valid_off = tmp_path / "off.conf"
            valid_off.write_text("[easter-eggs]\nnyan_update=off\nchance_percent=100\n", encoding="utf-8")
            self.assertEqual(ctl.load_config(valid_off), ("off", 100))

        self.assertIs(ctl.decide_initial_active("always", 20, random.Random(0)), True)
        self.assertIs(ctl.decide_initial_active("off", 100, random.Random(0)), False)
        hits = sum(ctl.decide_initial_active("auto", 20, random.Random(s)) for s in range(1000))
        self.assertTrue(150 <= hits <= 250, f"Expected ~200 hits, got {hits}")
        bad_roll_hits = sum(
            ctl.decide_initial_active("auto", 999, random.Random(s)) for s in range(1000)
        )
        self.assertTrue(150 <= bad_roll_hits <= 250, f"Expected ~200 hits on bad chance, got {bad_roll_hits}")

    def test_f2_f3_ignored_when_off_and_nyan_toggles_and_stops_audio(self):
        ctl = _load_ctl()
        events, audio = [], DummyAudio()
        c = ctl.EasterEggController(initial_active=False, emitter=events.append, audio=audio)
        events.clear()

        # F2 (60) and F3 (61) must be strict no-ops while OFF
        c.handle_key(60, 1)
        c.handle_key(61, 1)
        self.assertEqual(events, [])
        self.assertFalse(audio.playing)
        self.assertEqual(audio.starts, 0)

        # Type 'nyan' (49, 21, 30, 49) -> activates Theme C, audio still OFF
        for code in (49, 21, 30, 49):
            c.handle_key(code, 1)
        self.assertIn("blazeos-easter:on", events)
        self.assertIn("blazeos-theme:classic", events)
        self.assertFalse(audio.playing)

        # F2 cycles classic -> band -> obsidian -> classic
        events.clear()
        c.handle_key(60, 1)
        self.assertEqual(events, ["blazeos-theme:band"])
        c.handle_key(60, 1)
        self.assertEqual(events[-1], "blazeos-theme:obsidian")
        c.handle_key(60, 1)
        self.assertEqual(events[-1], "blazeos-theme:classic")

        # F3 toggles audio ON, then F3 toggles audio OFF
        events.clear()
        c.handle_key(61, 1)
        self.assertTrue(audio.playing)
        self.assertEqual(events, ["blazeos-audio:on"])
        events.clear()
        c.handle_key(61, 1)
        self.assertFalse(audio.playing)
        self.assertEqual(events, ["blazeos-audio:off"])

        # F3 toggles audio ON, then 'nyan' OFF must immediately stop audio
        events.clear()
        c.handle_key(61, 1)
        self.assertTrue(audio.playing)
        self.assertEqual(events, ["blazeos-audio:on"])
        events.clear()
        for code in (49, 21, 30, 49):
            c.handle_key(code, 1)
        self.assertFalse(audio.playing)
        self.assertIn("blazeos-audio:off", events)
        self.assertIn("blazeos-easter:off", events)

    def test_key_release_and_repeat_ignored_and_audio_failure_stays_off(self):
        ctl = _load_ctl()
        events, audio = [], DummyAudio(succeed=False)
        c = ctl.EasterEggController(initial_active=False, emitter=events.append, audio=audio)
        events.clear()

        # Key release (0) and repeat (2) for 'nyan' must not activate
        for val in (0, 2):
            for code in (49, 21, 30, 49):
                c.handle_key(code, val)
        self.assertEqual(events, [])

        # Interleaved non-nyan key (e.g. X=45) resets sequence
        for code in (49, 21, 45, 30, 49):
            c.handle_key(code, 1)
        self.assertEqual(events, [])

        # Activate cleanly with key press (1)
        for code in (49, 21, 30, 49):
            c.handle_key(code, 1)
        self.assertIn("blazeos-easter:on", events)
        events.clear()

        # F2/F3 key release and repeat must be ignored
        c.handle_key(60, 0)
        c.handle_key(60, 2)
        c.handle_key(61, 0)
        c.handle_key(61, 2)
        self.assertEqual(events, [])

        # F3 when audio backend fails must NOT emit blazeos-audio:on
        c.handle_key(61, 1)
        self.assertEqual(audio.starts, 1)
        self.assertFalse(audio.playing)
        self.assertNotIn("blazeos-audio:on", events)

    def test_initial_active_true_and_shutdown_cleanup(self):
        ctl = _load_ctl()
        events, audio = [], DummyAudio()
        c = ctl.EasterEggController(initial_active=True, emitter=events.append, audio=audio)
        self.assertIn("blazeos-easter:on", events)
        self.assertIn("blazeos-theme:classic", events)
        self.assertIn("blazeos-audio:off", events)
        self.assertFalse(audio.playing)

        events.clear()
        c.handle_key(61, 1)
        self.assertTrue(audio.playing)
        self.assertEqual(events, ["blazeos-audio:on"])

        events.clear()
        c.shutdown()
        self.assertFalse(audio.playing)
        self.assertIn("blazeos-audio:off", events)
        self.assertIn("blazeos-easter:off", events)

        # Second shutdown is safe and idempotent
        events.clear()
        c.shutdown()
        self.assertEqual(events, [])

    def test_parse_input_event_and_keyboard_discovery(self):
        ctl = _load_ctl()
        raw = struct.pack("llHHI", 100, 200, 1, 61, 1)
        self.assertEqual(ctl.parse_input_event(raw), (1, 61, 1))
        self.assertIsNone(ctl.parse_input_event(b"short"))
        self.assertIsNone(ctl.parse_input_event(raw + b"\x00"))

        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            sys_input = tmp_path / "sys_input"
            dev_input = tmp_path / "dev_input"
            sys_input.mkdir()
            dev_input.mkdir()

            # Valid keyboard device (EV_KEY bit 1 set, KEY_N/Y/A/F2/F3 bits all set in word 0)
            kbd_caps = sys_input / "event3" / "device" / "capabilities"
            kbd_caps.mkdir(parents=True)
            (kbd_caps / "ev").write_text("120013\n", encoding="utf-8")
            (kbd_caps / "key").write_text("fffffffffffffffe\n", encoding="utf-8")
            (dev_input / "event3").write_bytes(b"")

            # Mouse device (BTN_LEFT only in upper words, word 0 is 0)
            mouse_caps = sys_input / "event10" / "device" / "capabilities"
            mouse_caps.mkdir(parents=True)
            (mouse_caps / "ev").write_text("7\n", encoding="utf-8")
            (mouse_caps / "key").write_text("70000 0 0 0 0\n", encoding="utf-8")
            (dev_input / "event10").write_bytes(b"")

            # AVRCP remote (has F2/F3 bits 60/61 but lacks KEY_N/Y/A)
            avrcp_caps = sys_input / "event28" / "device" / "capabilities"
            avrcp_caps.mkdir(parents=True)
            (avrcp_caps / "ev").write_text("3\n", encoding="utf-8")
            (avrcp_caps / "key").write_text("f810000010000ffc\n", encoding="utf-8")
            (dev_input / "event28").write_bytes(b"")

            found = ctl.discover_keyboard_devices(sys_input_root=sys_input, dev_input_root=dev_input)
            self.assertEqual(found, [dev_input / "event3"])

    def test_alsa_audio_player_device_selection_process_group_and_sigkill_escalation(self):
        ctl = _load_ctl()
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            bin_dir = tmp_path / "bin"
            snd_dir = tmp_path / "snd"
            bin_dir.mkdir()
            snd_dir.mkdir()
            (snd_dir / "pcmC1D0p").write_bytes(b"")
            ogg = tmp_path / "nyan-cat.ogg"
            ogg.write_bytes(b"OggS")
            log_file = tmp_path / "calls.log"

            # Fake ffmpeg ignoring SIGTERM to test SIGKILL escalation across shared process group
            fake_ffmpeg = bin_dir / "ffmpeg"
            fake_ffmpeg.write_text(
                "#!/bin/sh\n"
                "trap '' TERM\n"
                f"echo \"ffmpeg:$*\" >> {str(log_file)!r}\n"
                "sleep 30\n",
                encoding="utf-8",
            )
            fake_ffmpeg.chmod(0o755)

            fake_aplay = bin_dir / "aplay"
            fake_aplay.write_text(
                "#!/bin/sh\n"
                "if [ \"$1\" = \"-l\" ]; then\n"
                "  echo 'card 0: NVidia [HDA NVidia], device 3: HDMI 0 [HDMI 0]'\n"
                "  echo 'card 1: Intel [HDA Intel], device 0: ALC289 Analog [ALC289 Analog]'\n"
                "  exit 0\n"
                "fi\n"
                f"echo \"aplay:$*\" >> {str(log_file)!r}\n"
                "sleep 30\n",
                encoding="utf-8",
            )
            fake_aplay.chmod(0o755)

            fake_amixer = bin_dir / "amixer"
            fake_amixer.write_text(
                f"#!/bin/sh\necho \"amixer:$*\" >> {str(log_file)!r}\nexit 0\n",
                encoding="utf-8",
            )
            fake_amixer.chmod(0o755)

            with mock.patch.dict(os.environ, {"PATH": f"{bin_dir}:{os.environ.get('PATH', '')}"}):
                player = ctl.AlsaAudioPlayer(ogg, snd_dir=snd_dir)
                self.assertIs(player.start(), True)
                ff_pid = player._ffmpeg_proc.pid
                ap_pid = player._aplay_proc.pid
                self.assertEqual(os.getpgid(ff_pid), os.getpgid(ap_pid))
                self.assertNotEqual(os.getpgid(ff_pid), os.getpgid(0))
                player.stop()

            for pid in (ff_pid, ap_pid):
                with self.assertRaises(ProcessLookupError):
                    os.kill(pid, 0)

            logged = log_file.read_text(encoding="utf-8")
            self.assertIn("amixer:-q -c 1 sset Master 65%", logged)
            self.assertIn("amixer:-q -c 1 sset Master unmute", logged)
            self.assertIn("aplay:-q -D plughw:1,0", logged)

    def test_playback_probe_and_mixer_force_c_locale_and_deprioritize_digital(self):
        ctl = _load_ctl()
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            bin_dir = tmp_path / "bin"
            snd_dir = tmp_path / "snd"
            bin_dir.mkdir()
            snd_dir.mkdir()
            log_file = tmp_path / "env.log"

            fake_aplay = bin_dir / "aplay"
            fake_aplay.write_text(
                "#!/bin/sh\n"
                f"echo \"aplay:LC_ALL=$LC_ALL:LANG=$LANG:$*\" >> {str(log_file)!r}\n"
                "if [ \"$LC_ALL\" != \"C\" ] || [ \"$LANG\" != \"C\" ]; then\n"
                "  echo 'Karte 0: Intel [HDA Intel], Gerät 0: ALC289 Digital [ALC289 Digital]'\n"
                "  echo 'Karte 0: Intel [HDA Intel], Gerät 1: ALC289 Analog [ALC289 Analog]'\n"
                "  exit 0\n"
                "fi\n"
                "echo 'card 0: Intel [HDA Intel], device 0: ALC289 Digital [ALC289 Digital]'\n"
                "echo 'card 0: Intel [HDA Intel], device 1: ALC289 Analog [ALC289 Analog]'\n"
                "exit 0\n",
                encoding="utf-8",
            )
            fake_aplay.chmod(0o755)

            fake_amixer = bin_dir / "amixer"
            fake_amixer.write_text(
                "#!/bin/sh\n"
                f"echo \"amixer:LC_ALL=$LC_ALL:LANG=$LANG:$*\" >> {str(log_file)!r}\n"
                "exit 0\n",
                encoding="utf-8",
            )
            fake_amixer.chmod(0o755)

            with mock.patch.dict(
                os.environ,
                {
                    "PATH": f"{bin_dir}:{os.environ.get('PATH', '')}",
                    "LC_ALL": "de_DE.UTF-8",
                    "LANG": "de_DE.UTF-8",
                },
            ):
                player = ctl.AlsaAudioPlayer(tmp_path / "nyan-cat.ogg", snd_dir=snd_dir)
                card, device = player._select_playback_device(str(fake_aplay))
                self.assertEqual((card, device), ("0", "plughw:0,1"))
                player._unmute_mixer(card)

            lines = log_file.read_text(encoding="utf-8").splitlines()
            aplay_lines = [line for line in lines if line.startswith("aplay:")]
            amixer_lines = [line for line in lines if line.startswith("amixer:")]
            self.assertEqual(len(aplay_lines), 1)
            self.assertTrue(aplay_lines[0].startswith("aplay:LC_ALL=C:LANG=C:-l"))
            self.assertEqual(len(amixer_lines), 8)
            self.assertTrue(all(line.startswith("amixer:LC_ALL=C:LANG=C:-q -c 0 ") for line in amixer_lines))

    def test_run_event_loop_decodes_fifo_evdev_and_handles_eof_and_sigterm(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            sys_input = tmp_path / "sys_input"
            dev_input = tmp_path / "dev_input"
            caps = sys_input / "event0" / "device" / "capabilities"
            caps.mkdir(parents=True)
            dev_input.mkdir()
            (caps / "ev").write_text("120013\n", encoding="utf-8")
            (caps / "key").write_text("fffffffffffffffe\n", encoding="utf-8")

            fifo = dev_input / "event0"
            os.mkfifo(fifo)
            events_file = tmp_path / "events.txt"
            ready_file = tmp_path / "ready"

            driver = (
                "import importlib.machinery, importlib.util\n"
                "from pathlib import Path\n"
                f"loader = importlib.machinery.SourceFileLoader('easter_ctl', {str(CTL_PATH)!r})\n"
                "spec = importlib.util.spec_from_loader('easter_ctl', loader)\n"
                "ctl = importlib.util.module_from_spec(spec)\n"
                "loader.exec_module(ctl)\n"
                f"out = Path({str(events_file)!r})\n"
                "def emit(tok):\n"
                "    with out.open('a', encoding='utf-8') as fh:\n"
                "        fh.write(tok + '\\n')\n"
                "class FakeAudio:\n"
                "    def start(self): return True\n"
                "    def stop(self): emit('audio-stopped')\n"
                "ctrl = ctl.EasterEggController(False, emit, FakeAudio())\n"
                f"Path({str(ready_file)!r}).write_text('1', encoding='utf-8')\n"
                f"ctl.run_event_loop(ctrl, Path({str(sys_input)!r}), Path({str(dev_input)!r}))\n"
            )

            rw_fd = os.open(str(fifo), os.O_RDWR | os.O_NONBLOCK)
            proc = subprocess.Popen(
                [sys.executable, "-c", driver],
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            )
            try:
                for _ in range(40):
                    if ready_file.exists():
                        break
                    time.sleep(0.05)
                self.assertTrue(ready_file.exists(), "Child event loop did not become ready")
                time.sleep(0.1)

                # Send 'nyan', F2, F3, then close FIFO writer (EOF)
                for code in (49, 21, 30, 49, 60, 61):
                    os.write(rw_fd, struct.pack("llHHI", 1, 0, 1, code, 1))
                time.sleep(0.1)
                os.close(rw_fd)
                rw_fd = -1
                time.sleep(0.1)

                proc.send_signal(signal.SIGTERM)
                out, err = proc.communicate(timeout=3.0)
                self.assertEqual(proc.returncode, 0, f"rc={proc.returncode}, stderr={err!r}")
                self.assertEqual(err, b"")
                self.assertEqual(out, b"")
            finally:
                if rw_fd >= 0:
                    os.close(rw_fd)
                if proc.poll() is None:
                    proc.kill()
                    proc.wait()

            emitted = events_file.read_text(encoding="utf-8").splitlines()
            self.assertIn("blazeos-easter:on", emitted)
            self.assertIn("blazeos-theme:band", emitted)
            self.assertIn("blazeos-audio:on", emitted)
            self.assertIn("audio-stopped", emitted)
            self.assertIn("blazeos-audio:off", emitted)
            self.assertIn("blazeos-easter:off", emitted)

    def test_missing_hardware_graceful_and_sigterm_exit(self):
        ctl = _load_ctl()
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            player = ctl.AlsaAudioPlayer(tmp_path / "missing.ogg")
            self.assertIs(player.start(), False)
            player.stop()

            ogg_stub = tmp_path / "stub.ogg"
            ogg_stub.write_bytes(b"OggS")
            player_no_snd = ctl.AlsaAudioPlayer(ogg_stub, snd_dir=tmp_path / "no_snd")
            self.assertIs(player_no_snd.start(), False)
            player_no_snd.stop()

            conf = tmp_path / "easter.conf"
            conf.write_text("[easter-eggs]\nnyan_update=off\nchance_percent=20\n", encoding="utf-8")

            proc = subprocess.Popen(
                [sys.executable, str(CTL_PATH), "--config", str(conf), "--audio", str(tmp_path / "missing.ogg")],
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            )
            try:
                time.sleep(0.15)
                self.assertIsNone(proc.poll(), "Controller exited prematurely instead of waiting cleanly")
                proc.send_signal(signal.SIGTERM)
                out, err = proc.communicate(timeout=3.0)
                self.assertEqual(proc.returncode, 0, f"Unexpected rc={proc.returncode}, stderr={err!r}")
                self.assertEqual(err, b"")
                self.assertEqual(out, b"")
            finally:
                if proc.poll() is None:
                    proc.kill()
                    proc.wait()

    def test_offline_update_script_hooks_controller_and_traps_cleanup(self):
        text = OFFLINE_SCRIPT.read_text(encoding="utf-8")
        self.assertIn("/usr/libexec/blazeos-offline-easter-ctl", text)
        self.assertIn("trap ", text)
        self.assertIn("cleanup_easter_ctl", text)
        self.assertIsNone(DEV_PATH_RE.search(text))
        chk = subprocess.run(["bash", "-n", str(OFFLINE_SCRIPT)], capture_output=True, text=True)
        self.assertEqual(chk.returncode, 0, chk.stderr)

        ctl_text = CTL_PATH.read_text(encoding="utf-8")
        self.assertIsNone(DEV_PATH_RE.search(ctl_text))
        self.assertIsNone(DEV_PATH_RE.search(Path(__file__).read_text(encoding="utf-8")))

    def test_offline_update_cleanup_trap_kills_ctl_and_preserves_dnf_status(self):
        text = OFFLINE_SCRIPT.read_text(encoding="utf-8")
        self.assertIn("cleanup_easter_ctl()", text)
        start = text.index("cleanup_easter_ctl()")
        end = text.index("\n}", start) + 2
        fn_def = text[start:end]

        with tempfile.TemporaryDirectory() as tmp:
            pid_file = Path(tmp) / "child.pid"
            harness = (
                "set -uo pipefail\n"
                "EASTER_CTL_PID=''\n"
                f"{fn_def}\n"
                "trap 'cleanup_easter_ctl EXIT' EXIT\n"
                "trap 'cleanup_easter_ctl TERM' TERM\n"
                "trap 'cleanup_easter_ctl INT' INT\n"
                "sleep 30 &\n"
                "EASTER_CTL_PID=$!\n"
                f"printf '%s\\n' \"$EASTER_CTL_PID\" > {str(pid_file)!r}\n"
                "dnf_status=42\n"
                "exit \"$dnf_status\"\n"
            )
            res = subprocess.run(["bash", "-c", harness], capture_output=True, text=True, timeout=5)
            self.assertEqual(res.returncode, 42, f"Expected preserved exit 42, got {res.returncode}: {res.stderr}")
            child_pid = int(pid_file.read_text(encoding="utf-8").strip())
            alive = True
            for _ in range(10):
                try:
                    os.kill(child_pid, 0)
                    time.sleep(0.05)
                except ProcessLookupError:
                    alive = False
                    break
            self.assertFalse(alive, f"Background child {child_pid} survived cleanup_easter_ctl")

    def test_three_tier_layered_config_precedence(self):
        ctl = _load_ctl()
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            vendor = root / "usr_share/easter-eggs.conf"
            etc_main = root / "etc/easter-eggs.conf"
            dropin_dir = root / "etc/easter-eggs.conf.d"
            vendor.parent.mkdir(parents=True)
            etc_main.parent.mkdir(parents=True)
            dropin_dir.mkdir(parents=True)

            vendor.write_text("[easter-eggs]\nnyan_update=auto\nchance_percent=20\n", encoding="utf-8")
            etc_main.write_text("[easter-eggs]\nnyan_update=always\n", encoding="utf-8")
            (dropin_dir / "10-rate.conf").write_text("[easter-eggs]\nchance_percent=75\n", encoding="utf-8")
            (dropin_dir / "20-off.conf.rpmnew").write_text("[easter-eggs]\nnyan_update=off\n", encoding="utf-8")
            (dropin_dir / ".hidden.conf").write_text("[easter-eggs]\nnyan_update=off\n", encoding="utf-8")

            with mock.patch.object(ctl, "DEFAULT_VENDOR_CONFIG_PATH", vendor), \
                 mock.patch.object(ctl, "DEFAULT_CONFIG_PATH", etc_main), \
                 mock.patch.object(ctl, "DEFAULT_CONFIG_DROPIN_DIR", dropin_dir):
                self.assertEqual(ctl.load_config(etc_main), ("always", 75))


if __name__ == "__main__":
    unittest.main()
