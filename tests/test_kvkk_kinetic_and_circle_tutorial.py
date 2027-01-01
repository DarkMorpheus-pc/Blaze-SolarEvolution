import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OVERLAY = ROOT / "blazeos_custom_apps"
SHELL_SRC = ROOT / "solarui/crates/solar-shell/src"
COMMON_SRC = ROOT / "solarui/crates/solar-common/src"


class TestKvkkKineticAndCircleTutorial(unittest.TestCase):
    def test_circle_to_search_defaults_off_in_config_and_vendor_defaults(self):
        cfg_rs = (COMMON_SRC / "config.rs").read_text(encoding="utf-8")
        mp_idx = cfg_rs.index("pub struct MagicPointerConfig")
        mp_block = cfg_rs[mp_idx : mp_idx + 1800]
        self.assertIn("enabled: false,", mp_block)
        self.assertNotIn('#[serde(default = "default_true")]\n    pub enabled: bool,', mp_block)

        vendor_cfg = (OVERLAY / "usr/share/solarui/defaults/config.toml").read_text(encoding="utf-8")
        self.assertIn("[magic_pointer]", vendor_cfg)
        self.assertIn("enabled = false", vendor_cfg)

    def test_kvkk_panel_uses_blaze_kinetic_design_language_and_features(self):
        ai_priv = (SHELL_SRC / "ai_privacy.rs").read_text(encoding="utf-8")
        for marker in (
            "generate_ai_privacy_kinetic_css",
            "dot_matrix_solar_emblem",
            "dot_matrix_wordmark",
            "ai-kvkk-spec-strip",
            "ai-kvkk-scope-card",
            "ai-kvkk-prefs-bar",
            "record_ai_privacy_consent_with_prefs",
            "launch_ai_privacy_dialog_standalone",
        ):
            self.assertIn(marker, ai_priv, f"Missing Blaze Kinetic KVKK marker: {marker}")
        self.assertNotIn("rgba(15, 19, 28, 0.96)", ai_priv)
        self.assertNotIn("rgba(30, 41, 59, 0.56)", ai_priv)

    def test_circle_to_search_tutorial_assets_and_settings_integration(self):
        webm = OVERLAY / "usr/share/solarui/tutorials/circle-to-search-shake.webm"
        poster = OVERLAY / "usr/share/solarui/tutorials/circle-to-search-shake.jpg"
        self.assertTrue(webm.is_file() and webm.stat().st_size > 20_000, "Tutorial WebM video missing or empty")
        self.assertTrue(poster.is_file() and poster.stat().st_size > 5_000, "Tutorial poster JPEG missing or empty")

        sys_rs = (SHELL_SRC / "settings_v2/pages/system.rs").read_text(encoding="utf-8")
        for marker in (
            "CIRCLE_TUTORIAL_VIDEO_PATH",
            "build_circle_to_search_tutorial_widget",
            "MediaFile::for_filename",
            "sync_magic_pointer_daemon_state",
            "open_ai_privacy_notice_modal",
        ):
            self.assertIn(marker, sys_rs, f"Missing Settings v2 marker: {marker}")

        legacy_rs = (SHELL_SRC / "settings_gui.rs").read_text(encoding="utf-8")
        self.assertIn("build_circle_to_search_tutorial_widget", legacy_rs)


if __name__ == "__main__":
    unittest.main()
