import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
THEME_DIR = REPO_ROOT / "blazeos_custom_apps/usr/share/plymouth/themes/blazeos"
NYAN_DIR = THEME_DIR / "nyan"
SCRIPT_PATH = THEME_DIR / "blazeos.script"


def _scan_source(source: str, *, strip_comments: bool, strip_strings: bool) -> str:
    """Optionally strip C-style comments and double-quoted string literals."""
    out: list[str] = []
    i = 0
    n = len(source)
    while i < n:
        ch = source[i]
        nxt = source[i + 1] if i + 1 < n else ""
        if ch == "/" and nxt == "/":
            start = i
            i += 2
            while i < n and source[i] != "\n":
                i += 1
            if not strip_comments:
                out.append(source[start:i])
        elif ch == "/" and nxt == "*":
            start = i
            i += 2
            while i + 1 < n and not (source[i] == "*" and source[i + 1] == "/"):
                i += 1
            i += 2
            if not strip_comments:
                out.append(source[start:i])
        elif ch == '"':
            start = i
            i += 1
            while i < n:
                if source[i] == "\\" and i + 1 < n:
                    i += 2
                    continue
                if source[i] == '"':
                    i += 1
                    break
                i += 1
            out.append('""' if strip_strings else source[start:i])
        else:
            out.append(ch)
            i += 1
    return "".join(out)


def _find_matching_brace(source: str, brace_pos: int, label: str) -> int:
    """Return index of matching closing brace starting at an opening '{'."""
    depth = 0
    i = brace_pos
    n = len(source)
    in_string = False
    while i < n:
        ch = source[i]
        nxt = source[i + 1] if i + 1 < n else ""
        if in_string:
            if ch == "\\" and i + 1 < n:
                i += 2
                continue
            if ch == '"':
                in_string = False
            i += 1
            continue
        if ch == "/" and nxt == "/":
            while i < n and source[i] != "\n":
                i += 1
            continue
        if ch == "/" and nxt == "*":
            i += 2
            while i + 1 < n and not (source[i] == "*" and source[i + 1] == "/"):
                i += 1
            i += 2
            continue
        if ch == '"':
            in_string = True
            i += 1
            continue
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return i
        i += 1
    raise AssertionError(f"Unclosed brace in {label}")


def _extract_function_body(source: str, func_name: str) -> str:
    match = re.search(rf"\bfun\s+{re.escape(func_name)}\s*\([^)]*\)\s*\{{", source)
    if not match:
        raise AssertionError(f"Missing function definition for: {func_name}")
    open_pos = match.end() - 1
    close_pos = _find_matching_brace(source, open_pos, f"function {func_name}")
    return source[open_pos : close_pos + 1]


def _extract_top_level_code(source: str) -> str:
    """Return all code outside `fun ... { ... }` function definitions."""
    out: list[str] = []
    pos = 0
    for match in re.finditer(r"\bfun\s+[A-Za-z_]\w*\s*\([^)]*\)\s*\{", source):
        if match.start() < pos:
            continue
        out.append(source[pos : match.start()])
        close_pos = _find_matching_brace(source, match.end() - 1, match.group(0))
        pos = close_pos + 1
    out.append(source[pos:])
    return "\n".join(out)


class TestPlymouthEasterScript(unittest.TestCase):
    def test_script_handles_all_ipc_tokens_and_labels(self):
        src = SCRIPT_PATH.read_text(encoding="utf-8")
        for token in (
            "blazeos-easter:on",
            "blazeos-easter:off",
            "blazeos-theme:classic",
            "blazeos-theme:band",
            "blazeos-theme:obsidian",
            "blazeos-audio:on",
            "blazeos-audio:off",
            "Secured by Blaze",
            "Secured by Blaze the Cat",
            "[F2] Tema:",
            "[F3] Ses:",
            "C (Mavi Uzay)",
            "B (Mavi Şerit)",
            "A (Siyah Uzay)",
            "AÇIK",
            "KAPALI",
        ):
            self.assertIn(token, src, f"Missing token/copy in blazeos.script: {token}")

    def test_script_lazy_loads_nyan_assets_and_references_existing_files(self):
        src = SCRIPT_PATH.read_text(encoding="utf-8")

        # Normal top-level init and boot frame layout must NEVER eagerly load nyan assets.
        top_block = _scan_source(_extract_top_level_code(src), strip_comments=True, strip_strings=False)
        self.assertNotIn('Image("nyan/', top_block)
        self.assertNotIn("nyan/", top_block)
        boot_fn = _scan_source(_extract_function_body(src, "layout_boot_frame"), strip_comments=True, strip_strings=False)
        self.assertNotIn("nyan/", boot_fn)

        # Every literal Image("nyan/...") path referenced in script must exist on disk.
        literal_refs = set(re.findall(r'Image\("(nyan/[^"]+)"\)', src))
        self.assertEqual(
            literal_refs,
            {"nyan/scrim.png", "nyan/blue-px.png", "nyan/border-px.png"},
            f"Unexpected literal nyan asset set: {sorted(literal_refs)}",
        )
        for rel in literal_refs:
            self.assertTrue((THEME_DIR / rel).is_file(), f"Referenced asset missing: {rel}")

        # Verify dynamic tier/frame asset templates exist and resolve to real PNGs on disk.
        self.assertIn('"lo"', src)
        self.assertIn('"hi"', src)
        dynamic_templates = {
            "cat": (r'Image\("nyan/cat-"\s*\+\s*\w+\s*\+\s*"-"\s*\+\s*\w+\s*\+\s*"\.png"\)', range(6)),
            "star": (r'Image\("nyan/star-"\s*\+\s*\w+\s*\+\s*"-"\s*\+\s*\w+\s*\+\s*"\.png"\)', range(6)),
            "rainbow": (r'Image\("nyan/rainbow-"\s*\+\s*\w+\s*\+\s*"-"\s*\+\s*\w+\s*\+\s*"\.png"\)', range(2)),
        }
        resolved_nyan_files = set(literal_refs)
        for kind, (pattern, indices) in dynamic_templates.items():
            self.assertRegex(
                src,
                pattern,
                f"Missing dynamic Image('nyan/{kind}-...') loader in blazeos.script",
            )
            for tier in ("lo", "hi"):
                for idx in indices:
                    rel = f"nyan/{kind}-{tier}-{idx}.png"
                    self.assertTrue((THEME_DIR / rel).is_file(), f"Template asset missing: {rel}")
                    resolved_nyan_files.add(rel)

        self.assertRegex(
            src,
            r'Image\("nyan/banner-"\s*\+\s*\w+\s*\+\s*"\.png"\)',
            "Missing dynamic Image('nyan/banner-...') loader in blazeos.script",
        )
        for tier in ("lo", "hi"):
            rel = f"nyan/banner-{tier}.png"
            self.assertTrue((THEME_DIR / rel).is_file(), f"Template asset missing: {rel}")
            resolved_nyan_files.add(rel)

        # Ensure complete bidirectional correspondence with nyan/ directory (no stray PNGs).
        actual_nyan_files = {f"nyan/{p.name}" for p in NYAN_DIR.glob("*.png")}
        self.assertEqual(resolved_nyan_files, actual_nyan_files)

    def test_script_restores_black_bg_and_hides_easter_sprites_on_quit(self):
        src = SCRIPT_PATH.read_text(encoding="utf-8")
        quit_fn = _extract_function_body(src, "quit_callback")
        self.assertIn("hide_easter_sprites()", quit_fn)
        status_fn = _extract_function_body(src, "update_status_callback")
        self.assertIn("hide_easter_sprites()", status_fn)
        self.assertIn("Window.SetBackgroundTopColor(0.0, 0.0, 0.0)", src)
        self.assertIn("Window.SetBackgroundBottomColor(0.0, 0.0, 0.0)", src)
        self.assertTrue(
            "Window.SetBackgroundTopColor(15 / 255" in src or "0.0588" in src,
            "Theme C classic blue top background missing",
        )
        self.assertTrue(
            "Window.SetBackgroundBottomColor(15 / 255" in src or "0.0588" in src,
            "Theme C classic blue bottom background missing",
        )

    def test_script_preserves_callbacks_and_update_copy(self):
        src = SCRIPT_PATH.read_text(encoding="utf-8")
        for required in (
            "Plymouth.SetSystemUpdateFunction(system_update_callback)",
            "Plymouth.SetRefreshFunction(refresh_callback)",
            "Plymouth.SetDisplayNormalFunction(display_normal_callback)",
            "Plymouth.SetUpdateStatusFunction(update_status_callback)",
            "Plymouth.SetDisplayMessageFunction(display_message_callback)",
            "Plymouth.SetHideMessageFunction(hide_message_callback)",
            "Plymouth.SetQuitFunction(quit_callback)",
            "Plymouth.SetDisplayPasswordFunction(display_password_callback)",
            "Plymouth.SetDisplayQuestionFunction(display_question_callback)",
            "Evren güncelleniyor, daha da genişliyor…",
            "Lütfen bilgisayarınızı kapatmayın",
            'update_progress + "%"',
            'Image("logo-glow.png")',
        ):
            self.assertIn(required, src, f"Missing existing contract: {required}")

    def test_script_syntax_balance_geometry_constants_and_hygiene(self):
        src = SCRIPT_PATH.read_text(encoding="utf-8")
        self.assertNotIn("/home/", src)
        for ch in src:
            self.assertLess(ord(ch), 0x1F300, f"Unexpected emoji-range codepoint: {ch!r}")

        cleaned = _scan_source(src, strip_comments=True, strip_strings=True)
        pairs = {"{": "}", "(": ")", "[": "]"}
        stack: list[str] = []
        for idx, ch in enumerate(cleaned):
            if ch in pairs:
                stack.append(pairs[ch])
            elif ch in pairs.values():
                self.assertTrue(stack, f"Unmatched closing {ch!r} at stripped offset {idx}")
                expected = stack.pop()
                self.assertEqual(ch, expected, f"Mismatched {ch!r}, expected {expected!r}")
        self.assertEqual(stack, [], f"Unclosed delimiters remaining: {stack}")

        # Verify locked v2 parameters appear in script.
        self.assertIn("0.61803398875", src)
        self.assertIn("43758.5453", src)
        self.assertIn("26", src)
        self.assertIn("900", src)
        self.assertIn("920", src)
        self.assertIn("0.08", src)

    def test_script_shared_easter_globals_and_caching_guards(self):
        src = SCRIPT_PATH.read_text(encoding="utf-8")
        top_block = _extract_top_level_code(src)
        for shared_var in (
            "easter_active",
            "easter_was_active",
            "easter_theme",
            "easter_audio",
            "easter_loaded_tier",
            "easter_sprites_ready",
            "easter_stars_ready",
            "scrim_base_img",
            "blue_px_img",
            "border_px_img",
            "easter_band_bg",
            "easter_band_top",
            "easter_band_bot",
            "easter_scrim",
            "easter_banner",
            "easter_cat",
            "easter_hint",
            "easter_star_sprites",
            "easter_rainbow_tiles",
            "st_x0",
            "st_y0",
            "st_phase",
            "st_speed_mul",
            "easter_cat_imgs",
            "easter_star_imgs",
            "easter_rainbow_imgs",
            "easter_banner_img",
        ):
            self.assertRegex(
                top_block,
                rf"(?m)^\s*{re.escape(shared_var)}\s*=",
                f"Plymouth Script requires {shared_var} initialized at top level for global scope",
            )

        easter_fn = _extract_function_body(src, "layout_easter_update")
        self.assertIn("if (sw <= 0 || sh <= 0)", easter_fn)
        self.assertIn("Math.Int(easter_tick / 4)", easter_fn)
        self.assertIn("9 * cell_px", easter_fn)
        self.assertIn("Math.Int(step / 2) % 2", easter_fn)
        self.assertIn("if (sx < 0)", easter_fn)

        normal_fn = _extract_function_body(src, "layout_normal_update")
        self.assertIn("Secured by Blaze", normal_fn)
        self.assertNotIn("Secured by Blaze the Cat", normal_fn)
        self.assertIn("update_logo_image", normal_fn)


if __name__ == "__main__":
    unittest.main()
