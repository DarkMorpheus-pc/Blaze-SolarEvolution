#!/usr/bin/env python3
"""Real socket-level regression tests for Principal QA & Red Team Security Audit (5.10.3)."""
import http.client
import importlib.machinery
import importlib.util
import json
import os
import subprocess
import sys
import threading
import unittest
from pathlib import Path

sys.dont_write_bytecode = True

ROOT = Path(__file__).resolve().parents[1]
OVERLAY = ROOT / "blazeos_custom_apps"


def _load_script_module(name: str, path: Path):
    loader = importlib.machinery.SourceFileLoader(name, str(path))
    spec = importlib.util.spec_from_loader(loader.name, loader)
    mod = importlib.util.module_from_spec(spec)
    loader.exec_module(mod)
    return mod


class TestBerpRecoverySecurity(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.mod = _load_script_module("berp_recovery_gui_mod", OVERLAY / "usr/bin/berp-recovery-gui")
        cls.srv = cls.mod.ReusableHTTPServer(("127.0.0.1", 0), cls.mod.RecoveryAPIHandler)
        cls.port = cls.srv.server_port
        cls.thread = threading.Thread(target=cls.srv.serve_forever, daemon=True)
        cls.thread.start()

    @classmethod
    def tearDownClass(cls):
        cls.srv.shutdown()
        cls.srv.server_close()

    def _req(self, method, path, body=None, headers=None):
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
        try:
            hdrs = dict(headers or {})
            conn.request(method, path, body=body, headers=hdrs)
            resp = conn.getresponse()
            raw = resp.read().decode("utf-8", errors="replace")
            return resp.status, dict(resp.getheaders()), raw
        finally:
            conn.close()

    def test_berp_001_bootstrap_requires_cookie_and_single_use_nonce_303(self):
        # 1. Unauthenticated /api/bootstrap MUST fail closed (403) even from same UID
        st, _, _ = self._req("GET", "/api/bootstrap")
        self.assertEqual(st, 403)

        # 2. Wrong boot nonce MUST NOT issue session cookie
        st, hdrs, _ = self._req("GET", "/index.html?boot=wrong-nonce")
        self.assertEqual(st, 200)
        self.assertNotIn("berp_session=", hdrs.get("Set-Cookie", ""))

        # 3. Valid single-use BOOT_NONCE from file:// trampoline (two-hop cross-site navigate -> 303 -> /index.html)
        st, hdrs, _ = self._req(
            "GET",
            f"/index.html?boot={self.mod.BOOT_NONCE}",
            headers={"Sec-Fetch-Site": "cross-site", "Sec-Fetch-Mode": "navigate", "Sec-Fetch-Dest": "document"},
        )
        self.assertEqual(st, 303)
        self.assertEqual(hdrs.get("Location"), "/index.html")
        sc = hdrs.get("Set-Cookie", "")
        self.assertIn(f"berp_session={self.mod.API_TOKEN}", sc)
        self.assertIn("HttpOnly", sc)
        self.assertIn("SameSite=Strict", sc)

        # Hop 2 (Chromium/Epiphany retains Sec-Fetch-Site: cross-site and withholds SameSite=Strict Cookie per RFC 6265bis)
        # MUST succeed ONCE without Cookie to serve static /index.html (zero secrets)
        st_hop2, hdrs_hop2, _ = self._req(
            "GET",
            "/index.html",
            headers={
                "Sec-Fetch-Site": "cross-site",
                "Sec-Fetch-Mode": "navigate",
                "Sec-Fetch-Dest": "document",
            },
        )
        self.assertEqual(st_hop2, 200)
        self.assertNotIn("berp_session=", hdrs_hop2.get("Set-Cookie", ""))

        # Hop 3 (subsequent cross-site GET /index.html or /index.html?boot=anything after consumption) MUST be 403
        for replay_path in ("/index.html", "/index.html?boot=anything"):
            st_hop3, _, _ = self._req(
                "GET",
                replay_path,
                headers={
                    "Sec-Fetch-Site": "cross-site",
                    "Sec-Fetch-Mode": "navigate",
                    "Sec-Fetch-Dest": "document",
                },
            )
            self.assertEqual(st_hop3, 403, f"post-boot cross-site {replay_path} must be 403")

        # 4. Replaying the same BOOT_NONCE MUST NOT issue cookie a second time
        st2, hdrs2, _ = self._req("GET", f"/index.html?boot={self.mod.BOOT_NONCE}")
        self.assertEqual(st2, 200)
        self.assertNotIn("berp_session=", hdrs2.get("Set-Cookie", ""))

        # 5. Authenticated /api/bootstrap with session cookie succeeds
        st3, _, raw3 = self._req("GET", "/api/bootstrap", headers={"Cookie": f"berp_session={self.mod.API_TOKEN}"})
        self.assertEqual(st3, 200)
        data3 = json.loads(raw3)
        self.assertEqual(data3["token"], self.mod.API_TOKEN)

        # 6. Cross-origin Origin header rejected even with valid token
        st4, _, _ = self._req(
            "POST",
            "/api/exec",
            body=b'{"command":"id"}',
            headers={
                "Content-Type": "application/json",
                "X-BERP-Token": self.mod.API_TOKEN,
                "Origin": "https://evil.example",
            },
        )
        self.assertEqual(st4, 403)

        # 7. Sec-Fetch-Site: cross-site rejected on /api/* and non-boot /index.html and cross-site subresource
        for path, extra in [
            ("/api/telemetry", {"X-BERP-Token": self.mod.API_TOKEN, "Sec-Fetch-Site": "cross-site"}),
            ("/index.html", {"Sec-Fetch-Site": "cross-site"}),
            ("/index.html?boot=anything", {"Sec-Fetch-Site": "cross-site", "Sec-Fetch-Mode": "no-cors", "Sec-Fetch-Dest": "image"}),
        ]:
            st_cs, _, _ = self._req("GET", path, headers=extra)
            self.assertEqual(st_cs, 403, f"cross-site must be rejected on {path}")

        # 8. Mutating endpoint via GET rejected with 405; HEAD on /api/* rejected with 405; cross-origin HEAD rejected with 403
        st_get_exec, _, _ = self._req("GET", "/api/exec", headers={"X-BERP-Token": self.mod.API_TOKEN})
        self.assertEqual(st_get_exec, 405)
        st_head_api, _, _ = self._req("HEAD", "/api/telemetry", headers={"X-BERP-Token": self.mod.API_TOKEN})
        self.assertEqual(st_head_api, 405)
        st_head_evil, _, _ = self._req("HEAD", "/index.html", headers={"Origin": "https://evil.example"})
        self.assertEqual(st_head_evil, 403)

    def test_berp_content_length_and_exec_validation(self):
        for cl, expected in [("notanumber", 400), ("-5", 400), (str(2 * 1024 * 1024), 413)]:
            conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
            try:
                conn.putrequest("POST", "/api/exec")
                conn.putheader("Host", f"127.0.0.1:{self.port}")
                conn.putheader("X-BERP-Token", self.mod.API_TOKEN)
                conn.putheader("Content-Length", cl)
                conn.endheaders()
                resp = conn.getresponse()
                self.assertEqual(resp.status, expected)
            finally:
                conn.close()

        st, _, _ = self._req(
            "POST",
            "/api/exec",
            body=json.dumps({"command": ["id"]}).encode(),
            headers={"Content-Type": "application/json", "X-BERP-Token": self.mod.API_TOKEN},
        )
        self.assertIn(st, (400, 401))

    def test_berp_peer_uid_rejects_orphaned_uid0_inode0_and_non_loopback(self):
        self.assertIsNone(self.mod._get_loopback_peer_uid(("192.168.1.5", 12345), self.port))
        self.assertIsNone(self.mod._get_loopback_peer_uid(None, self.port))
        # Orphaned FIN_WAIT1 (04) / FIN_WAIT2 (05) or inode=0 sockets report uid=0 via sock_i_uid(sk); MUST fail closed!
        orphan_lines = [
            "   0: 0100007F:C350 0100007F:C047 04 00000000:00000000 00:00000000 00000000     0        0 0 1 00000000",
            "   1: 0100007F:C351 0100007F:C047 05 00000000:00000000 00:00000000 00000000     0        0 0 1 00000000",
            "   2: 0100007F:C352 0100007F:C047 01 00000000:00000000 00:00000000 00000000     0        0 0 1 00000000",
        ]
        self.assertIsNone(self.mod._parse_loopback_peer_uid_from_proc_tcp(orphan_lines, "0100007F:C350", "0100007F:C047"))
        self.assertIsNone(self.mod._parse_loopback_peer_uid_from_proc_tcp(orphan_lines, "0100007F:C351", "0100007F:C047"))
        self.assertIsNone(self.mod._parse_loopback_peer_uid_from_proc_tcp(orphan_lines, "0100007F:C352", "0100007F:C047"))
        # Active ESTABLISHED (01) with real non-zero inode succeeds with exact UID
        valid_lines = [
            "   3: 0100007F:C353 0100007F:C047 01 00000000:00000000 00:00000000 00000000  1000        0 987654 1 00000000",
        ]
        self.assertEqual(self.mod._parse_loopback_peer_uid_from_proc_tcp(valid_lines, "0100007F:C353", "0100007F:C047"), 1000)

    def test_berp_i18n_bridge_no_mutation_loop_and_threaded_server(self):
        import http.server
        # 1. Server MUST be ThreadingHTTPServer with daemon_threads=True so slow disk/dracut calls never freeze UI telemetry/tabs
        self.assertTrue(
            issubclass(self.mod.ReusableHTTPServer, http.server.ThreadingHTTPServer),
            "ReusableHTTPServer must inherit from ThreadingHTTPServer",
        )
        self.assertTrue(getattr(self.mod.ReusableHTTPServer, "daemon_threads", False))

        # 2. Execute _BERE_I18N_BRIDGE_JS in Node against a WHATWG-faithful MutationObserver where ANY
        #    textContent setter (even assigning the same string) queues a childList microtask.
        #    Before the fix, this enters an infinite microtask loop and pegs CPU at 100%.
        bridge_js = self.mod._BERE_I18N_BRIDGE_JS
        harness = r"""
const bridgeCode = process.env.BRIDGE_JS;
let microtaskCallbacks = 0;
let textAssignments = 0;
let activeObserver = null;

function makeEl(id, tag, text) {
  let _text = text || "";
  const attrs = {};
  const el = {
    id, tagName: tag, className: "", style: {}, title: "", placeholder: "",
    children: [],
    hasAttribute: (k) => Object.prototype.hasOwnProperty.call(attrs, k),
    getAttribute: (k) => attrs[k] || null,
    setAttribute: (k, v) => { attrs[k] = String(v); },
    appendChild: (c) => { el.children.push(c); return c; },
    addEventListener: () => {},
    get textContent() { return _text; },
    set textContent(v) {
      textAssignments++;
      _text = String(v);
      // Per WHATWG DOM spec, setting textContent replaces child Text nodes -> always fires childList mutation!
      if (activeObserver && activeObserver._connected) {
        activeObserver._pending.push({ type: "childList", target: el });
        if (!activeObserver._scheduled) {
          activeObserver._scheduled = true;
          queueMicrotask(() => {
            if (!activeObserver || !activeObserver._connected) return;
            const recs = activeObserver._pending.splice(0);
            activeObserver._scheduled = false;
            if (recs.length === 0) return;
            microtaskCallbacks++;
            if (microtaskCallbacks > 25) {
              console.error("INFINITE_MUTATION_LOOP callbacks=" + microtaskCallbacks + " assigns=" + textAssignments);
              process.exit(2);
            }
            activeObserver._cb(recs, activeObserver);
          });
        }
      }
    },
  };
  return el;
}

const byId = {};
const lockRow = makeEl("", "DIV", "");
const topBtn = makeEl("btn-lang-toggle", "BUTTON", "TR");
const sampleHeading = makeEl("h2-test", "H2", "BERE güvenlik kilidi");
byId["btn-lang-toggle"] = topBtn;
const allEls = [topBtn, sampleHeading];

global.window = global;
global.currentLang = "en";
global.apiCall = async () => ({ status: "ok" });
global.sessionStorage = { setItem: () => {}, getItem: () => null };
global.MutationObserver = class {
  constructor(cb) { this._cb = cb; this._connected = false; this._pending = []; this._scheduled = false; }
  observe() { this._connected = true; activeObserver = this; }
  disconnect() { this._connected = false; this._pending = []; this._scheduled = false; }
  takeRecords() { return this._pending.splice(0); }
};
const domListeners = [];
global.document = {
  body: makeEl("body", "BODY", ""),
  getElementById: (id) => byId[id] || null,
  querySelector: (sel) => sel === "#bere-lock-overlay .lock-brand-row" ? lockRow : null,
  querySelectorAll: (sel) => sel.includes("h2") ? allEls : [],
  createElement: (tag) => {
    const e = makeEl("", tag.toUpperCase(), "");
    return new Proxy(e, {
      set(t, k, v) {
        t[k] = v;
        if (k === "id" && v) { byId[v] = t; allEls.push(t); }
        return true;
      }
    });
  },
  addEventListener: (ev, fn) => { if (ev === "DOMContentLoaded") domListeners.push(fn); },
};

eval(bridgeCode);
for (const fn of domListeners) fn();
// Simulate app.js updating a text node (e.g. clock/telemetry/auth_status) after observer attaches
sampleHeading.textContent = "BERE güvenlik kilidi";

setTimeout(() => {
  if (microtaskCallbacks > 5) {
    console.error("EXCESSIVE_MUTATIONS=" + microtaskCallbacks);
    process.exit(3);
  }
  if (sampleHeading.textContent !== "BERE Security Lock") {
    console.error("TRANSLATION_BROKEN=" + sampleHeading.textContent);
    process.exit(4);
  }
  console.log("BRIDGE_OK callbacks=" + microtaskCallbacks + " assigns=" + textAssignments);
  process.exit(0);
}, 150);
"""
        env = dict(os.environ, BRIDGE_JS=bridge_js)
        proc = subprocess.run(["node", "-e", harness], env=env, capture_output=True, text=True, timeout=10)
        self.assertEqual(proc.returncode, 0, f"BERE i18n bridge failed/looped:\nSTDOUT: {proc.stdout}\nSTDERR: {proc.stderr}")
        self.assertIn("BRIDGE_OK", proc.stdout)

        # 3. Real concurrent ThreadingHTTPServer requests + backend lock presence
        for lock_attr in (
            "_TMPDIR_LOCK",
            "_TARGET_MOUNT_LOCK",
            "_VAULT_MOUNT_LOCK",
            "_BTRFS_TOP_LOCK",
            "_USB_MOUNT_LOCK",
            "_ISO_STORE_MOUNT_LOCK",
            "_CHROOT_LOCK",
            "ISO_PULL_LOCK",
        ):
            self.assertTrue(hasattr(self.mod, lock_attr), f"Missing concurrency lock {lock_attr}")

        results = []
        errors = []
        def _worker():
            try:
                st_c, _, _ = self._req("GET", "/api/lang", headers={"X-BERP-Token": self.mod.API_TOKEN})
                results.append(st_c)
            except Exception as ex:
                errors.append(ex)
        threads = [threading.Thread(target=_worker) for _ in range(6)]
        for t in threads:
            t.start()
        for t in threads:
            t.join(timeout=5)
        self.assertEqual(errors, [])
        self.assertEqual(results, [200] * 6)

        # 4. Behavioral Node test: ensureApiToken() deduplicates concurrent calls AND retries cleanly after transient failure
        app_js = (OVERLAY / "usr/share/berp-recovery/app.js").read_text(encoding="utf-8")
        m_fn = app_js.index("let cachedApiToken")
        m_end = app_js.index("let cachedAuthRequired")
        token_snippet = app_js[m_fn:m_end]
        token_harness = r"""
global.window = { location: { search: "" } };
let fetchCount = 0;
let failFirst = true;
global.fetch = async () => {
  fetchCount++;
  await new Promise(r => setTimeout(r, 20));
  if (failFirst) { failFirst = false; throw new Error("transient"); }
  return { ok: true, json: async () => ({ token: "tok-123" }) };
};
""" + token_snippet + r"""
(async () => {
  const [a, b, c] = await Promise.all([ensureApiToken(), ensureApiToken(), ensureApiToken()]);
  if (fetchCount !== 1 || a !== "" || b !== "" || c !== "") {
    console.error("BAD_FIRST_BATCH", { fetchCount, a, b, c });
    process.exit(2);
  }
  const [d, e] = await Promise.all([ensureApiToken(), ensureApiToken()]);
  if (fetchCount !== 2 || d !== "tok-123" || e !== "tok-123") {
    console.error("BAD_RETRY_BATCH", { fetchCount, d, e });
    process.exit(3);
  }
  const f = await ensureApiToken();
  if (fetchCount !== 2 || f !== "tok-123") {
    console.error("BAD_CACHED", { fetchCount, f });
    process.exit(4);
  }
  console.log("SINGLE_FLIGHT_OK fetchCount=" + fetchCount);
})();
"""
        proc2 = subprocess.run(["node", "-e", token_harness], capture_output=True, text=True, timeout=10)
        self.assertEqual(proc2.returncode, 0, f"ensureApiToken test failed:\n{proc2.stdout}\n{proc2.stderr}")
        self.assertIn("SINGLE_FLIGHT_OK", proc2.stdout)


class TestOobeSetupSecurity(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.mod = _load_script_module("blaze_setup_mod", OVERLAY / "usr/bin/blaze-setup")
        cls.srv = cls.mod.ReusableHTTPServer(("127.0.0.1", 0), cls.mod.SetupAPIHandler)
        cls.port = cls.srv.server_port
        cls.thread = threading.Thread(target=cls.srv.serve_forever, daemon=True)
        cls.thread.start()

    @classmethod
    def tearDownClass(cls):
        cls.srv.shutdown()
        cls.srv.server_close()

    def _req(self, method, path, body=None, headers=None):
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
        try:
            hdrs = dict(headers or {})
            conn.request(method, path, body=body, headers=hdrs)
            resp = conn.getresponse()
            raw = resp.read().decode("utf-8", errors="replace")
            return resp.status, dict(resp.getheaders()), raw
        finally:
            conn.close()

    def test_oobe_003_single_use_boot_nonce_303_and_origin_guards(self):
        # Unauthenticated GET /index.html MUST NOT set session cookie
        st, hdrs, _ = self._req("GET", "/index.html")
        self.assertEqual(st, 200)
        self.assertNotIn("blz_setup_session=", hdrs.get("Set-Cookie", ""))

        # Valid single-use BOOT_NONCE sets cookie once + 303 redirect to /index.html
        st2, hdrs2, _ = self._req("GET", f"/index.html?boot={self.mod.BOOT_NONCE}")
        self.assertEqual(st2, 303)
        self.assertEqual(hdrs2.get("Location"), "/index.html")
        self.assertIn(f"blz_setup_session={self.mod.API_TOKEN}", hdrs2.get("Set-Cookie", ""))

        # Replay of same BOOT_NONCE MUST NOT set cookie
        st3, hdrs3, _ = self._req("GET", f"/index.html?boot={self.mod.BOOT_NONCE}")
        self.assertEqual(st3, 200)
        self.assertNotIn("blz_setup_session=", hdrs3.get("Set-Cookie", ""))

        # Cross-origin POST and cross-origin HEAD rejected with 403
        st_co, _, _ = self._req(
            "POST",
            "/api/action",
            body=b'{"action":"get_network_status"}',
            headers={
                "Content-Type": "application/json",
                "X-Blaze-Token": self.mod.API_TOKEN,
                "Origin": "https://evil.example",
            },
        )
        self.assertEqual(st_co, 403)
        st_head, _, _ = self._req("HEAD", "/index.html", headers={"Origin": "https://evil.example"})
        self.assertEqual(st_head, 403)

        # Orphaned socket uid=0 inode=0 fails closed
        orphan_lines = [
            "   0: 0100007F:C350 0100007F:C046 04 00000000:00000000 00:00000000 00000000     0        0 0 1 00000000",
        ]
        self.assertIsNone(self.mod._parse_loopback_peer_uid_from_proc_tcp(orphan_lines, "0100007F:C350", "0100007F:C046"))

    def test_oobe_001_chpasswd_newline_nul_and_root_confirm_mismatch_blocked(self):
        for bad_pw in ["Valid1!\nroot:HIJACKED", "Valid1!\rroot:HIJACKED", "Valid1!\x00extra", ["not", "str"], "A" * 300]:
            st, _, raw = self._req(
                "POST",
                "/api/action",
                body=json.dumps({
                    "action": "create_user",
                    "data": {"username": "qablock", "hostname": "qahost", "password": bad_pw},
                }).encode(),
                headers={"Content-Type": "application/json", "X-Blaze-Token": self.mod.API_TOKEN},
            )
            self.assertEqual(st, 200)
            self.assertEqual(json.loads(raw)["status"], "error", f"password {bad_pw!r} was not blocked!")

        # rootPassword newline injection AND empty rootPassword with non-empty rootPasswordConfirm mismatch
        for rp, rpc in [
            ("Root1!\nvictim:HIJACKED", "Root1!\nvictim:HIJACKED"),
            ("", "NonEmptyMismatch"),
        ]:
            st, _, raw = self._req(
                "POST",
                "/api/action",
                body=json.dumps({
                    "action": "create_user",
                    "data": {
                        "username": "qablock",
                        "hostname": "qahost",
                        "password": "GoodUserPass1!",
                        "rootPassword": rp,
                        "rootPasswordConfirm": rpc,
                    },
                }).encode(),
                headers={"Content-Type": "application/json", "X-Blaze-Token": self.mod.API_TOKEN},
            )
            self.assertEqual(st, 200)
            self.assertEqual(json.loads(raw)["status"], "error")

    def test_oobe_004_content_length_and_play_sound_validation(self):
        for cl, expected in [("notanumber", 400), ("-1", 400), (str(2 * 1024 * 1024), 413)]:
            conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
            try:
                conn.putrequest("POST", "/api/action")
                conn.putheader("Host", f"127.0.0.1:{self.port}")
                conn.putheader("X-Blaze-Token", self.mod.API_TOKEN)
                conn.putheader("Content-Length", cl)
                conn.endheaders()
                resp = conn.getresponse()
                self.assertEqual(resp.status, expected)
            finally:
                conn.close()

        for bad_snd in [["--help"], "--evil", "../etc/passwd", "a" * 100]:
            st, _, raw = self._req(
                "POST",
                "/api/action",
                body=json.dumps({"action": "play_sound", "data": {"sound": bad_snd}}).encode(),
                headers={"Content-Type": "application/json", "X-Blaze-Token": self.mod.API_TOKEN},
            )
            self.assertEqual(st, 200)
            self.assertEqual(json.loads(raw)["status"], "error")

    def test_oobe_002_ii_p3drovfx_and_firefox_fallback_prefs(self):
        html_src = (OVERLAY / "usr/share/blaze-setup/index.html").read_text(encoding="utf-8")
        js = (OVERLAY / "usr/share/blaze-setup/app.js").read_text(encoding="utf-8")
        backend = (OVERLAY / "usr/bin/blaze-setup").read_text(encoding="utf-8")
        berp_src = (OVERLAY / "usr/bin/berp-recovery-gui").read_text(encoding="utf-8")
        self.assertIn('data-engine="ii-p3drovfx"', html_src)
        self.assertIn('value="ii-p3drovfx"', html_src)
        self.assertIn("shell_ii_desc", js)
        self.assertIn('"ii-p3drovfx"', backend)
        self.assertIn('["solar-shell", "sound", snd]', backend)
        self.assertIn('browser.startup.firstrunSkipsHomepage", false', backend)
        self.assertIn('browser.startup.firstrunSkipsHomepage", false', berp_src)
        self.assertIn('browser.startup.homepage_override.mstone", "ignore"', berp_src)
        self.assertNotIn('"--new-window"', backend)
        self.assertNotIn('"--new-window"', berp_src)


class TestSystemHardeningAndMetadata(unittest.TestCase):
    def test_os_002_systemd_preset_enables_core_blaze_units(self):
        preset = (OVERLAY / "etc/systemd/system-preset/00-blazeos.preset").read_text(encoding="utf-8")
        for unit in (
            "blazeos-identity-guard.service",
            "blazeos-bere-vault-refresh.service",
            "blaze-recovery-gui.service",
            "blaze-recovery.service",
            "blaze-sentinel.service",
            "sddm.service",
        ):
            self.assertIn(f"enable {unit}", preset)

    def test_svc_001_blaze_sentinel_hardening_and_state_dir(self):
        unit = (OVERLAY / "etc/systemd/system/blaze-sentinel.service").read_text(encoding="utf-8")
        for directive in (
            "NoNewPrivileges=yes",
            "PrivateTmp=yes",
            "ProtectHome=yes",
            "ProtectSystem=strict",
            "StateDirectory=blaze",
            "StateDirectoryMode=0700",
            "UnsetEnvironment=HOME",
            "ProtectKernelModules=yes",
            "MemoryDenyWriteExecute=yes",
        ):
            self.assertIn(directive, unit)

    def test_svc_002_akrep_systemd_sandbox_hardening(self):
        akrepd = (OVERLAY / "usr/lib/systemd/system/akrepd.service").read_text(encoding="utf-8")
        for directive in (
            "NoNewPrivileges=yes",
            "PrivateTmp=yes",
            "PrivateDevices=yes",
            "PrivateNetwork=yes",
            "DevicePolicy=closed",
            "ProtectSystem=strict",
            "ProtectHome=yes",
            "ProtectProc=invisible",
            "ProtectKernelTunables=yes",
            "ProtectKernelLogs=yes",
            "ProtectClock=yes",
            "ProtectHostname=yes",
            "LockPersonality=yes",
            "MemoryDenyWriteExecute=yes",
            "RestrictRealtime=yes",
            "RestrictSUIDSGID=yes",
            "RestrictNamespaces=yes",
            "RestrictAddressFamilies=AF_UNIX",
            "CapabilityBoundingSet=",
            "SystemCallArchitectures=native",
            "SystemCallErrorNumber=EPERM",
            "SystemCallFilter=@system-service",
            "UMask=0077",
        ):
            self.assertIn(directive, akrepd)
        self.assertNotIn("@resources", akrepd)

        privd = (OVERLAY / "usr/lib/systemd/system/akrep-privd.service").read_text(encoding="utf-8")
        for directive in (
            "ProtectControlGroups=yes",
            "ProtectKernelModules=yes",
            "ProtectKernelLogs=yes",
            "ProtectClock=yes",
            "ProtectHostname=yes",
            "LockPersonality=yes",
            "RestrictRealtime=yes",
            "RestrictNamespaces=yes",
            "RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6 AF_NETLINK",
            "SystemCallArchitectures=native",
            "SystemCallErrorNumber=EPERM",
            "SystemCallFilter=@system-service @mount",
            "CapabilityBoundingSet=CAP_DAC_OVERRIDE CAP_DAC_READ_SEARCH CAP_CHOWN CAP_FOWNER CAP_FSETID CAP_SETUID CAP_SETGID CAP_SETFCAP CAP_MAC_ADMIN CAP_MAC_OVERRIDE CAP_SYS_ADMIN CAP_AUDIT_WRITE CAP_KILL CAP_NET_ADMIN",
            "StateDirectory=akrep",
            "StateDirectoryMode=0700",
            "CacheDirectory=akrep",
            "UMask=0022",
        ):
            self.assertIn(directive, privd)
        # Must NOT block SELinux transitions, dnf5 /usr writes, or quarantine /home access
        self.assertNotIn("ProtectSystem=strict", privd)
        self.assertNotIn("ProtectHome=yes", privd)
        self.assertNotIn("MemoryDenyWriteExecute=yes", privd)

    def test_ctrl_001_notif_001_and_berp_cli_001_versions(self):
        ctrl = (OVERLAY / "usr/bin/blazeos-control").read_text(encoding="utf-8")
        notif = (OVERLAY / "usr/libexec/blazeos-update-notifier").read_text(encoding="utf-8")
        self.assertIn("/etc/os-release", ctrl)
        self.assertIn("GLib.markup_escape_text(DISTRO_NAME)", ctrl)
        self.assertNotIn("5.05.1", ctrl)
        self.assertIn("/etc/os-release", notif)
        self.assertNotIn("BlazeHouse-Notifier/5.05.1", notif)
        p = subprocess.run([str(OVERLAY / "usr/bin/blaze-recovery"), "--version"], capture_output=True, text=True, timeout=10)
        self.assertEqual(p.returncode, 0)
        self.assertIn("5.15.0", p.stdout)


    def test_5110_blazemotion_universestudio_and_cyber_integration_hardening(self):
        """5.11.0 integration invariants: BlazeMotion Live-ISO guard & SolarUI Niri includes,
        UniverseStudio & BlazeMotion zero-home-path stripped binaries, and Cyber QEMU bridge."""
        import ast
        import os

        svc = (OVERLAY / "usr/lib/systemd/user/blaze-motiond.service").read_text(encoding="utf-8")
        self.assertIn("ExecStart=/usr/bin/blaze-motiond", svc)
        self.assertIn("ConditionPathExists=!/run/initramfs/live", svc)
        wants_link = OVERLAY / "usr/lib/systemd/user/graphical-session.target.wants/blaze-motiond.service"
        self.assertTrue(wants_link.is_symlink(), "blaze-motiond.service wants symlink missing")
        self.assertEqual(os.readlink(wants_link), "../blaze-motiond.service")

        bm_kdl = (OVERLAY / "etc/solarui/blaze-motion.kdl").read_text(encoding="utf-8")
        self.assertIn("allow-inhibiting=false", bm_kdl)
        self.assertIn('"blazectl"', bm_kdl)
        for rel in (
            "etc/solarui/niri.kdl",
            "etc/skel/.config/solarui/niri.kdl",
            "etc/skel/.config/niri/config.kdl",
            "usr/share/solarui/niri.kdl",
            "usr/share/solarui/defaults/niri.kdl",
        ):
            txt = (OVERLAY / rel).read_text(encoding="utf-8")
            self.assertIn('include optional=true "blaze-motion.kdl"', txt, rel)
            self.assertNotIn('include optional=true "/etc/solarui/blaze-motion.kdl"', txt, rel)
        data_niri = (ROOT / "solarui/data/niri.kdl").read_text(encoding="utf-8")
        self.assertIn('include optional=true "blaze-motion.kdl"', data_niri)
        self.assertNotIn('include optional=true "/etc/solarui/blaze-motion.kdl"', data_niri)
        we10x = (ROOT / "solarui/crates/solar-shell/src/we10x_profile.rs").read_text(encoding="utf-8")
        self.assertIn('include optional=true "blaze-motion.kdl"', we10x)
        self.assertNotIn('include optional=true "/etc/solarui/blaze-motion.kdl"', we10x)

        session_ready = (OVERLAY / "usr/libexec/blazeos-wayland-session-ready").read_text(encoding="utf-8")
        self.assertIn("blaze-motion-kdl-seeded", session_ready)
        self.assertIn("systemctl --user restart blaze-motiond.service", session_ready)
        self.assertIn("[ ! -d /run/initramfs/live ]", session_ready)

        cpe_xml = (OVERLAY / "usr/share/blazeos/scap/blazeos-solarevolution-fedora45-cpe.xml").read_text(encoding="utf-8")
        self.assertIn("cpe:/o:blazeos:solarevolution:5.12.1", cpe_xml)
        self.assertIn("cpe:/o:blazeos:solarevolution:5.11.1", cpe_xml)
        self.assertIn("cpe:/o:blazeos:solarevolution:5.11.0", cpe_xml)
        self.assertIn("cpe:/o:blazeos:solarevolution:5.10.4", cpe_xml)
        scap_py = (OVERLAY / "usr/bin/blazeos-scap-adapt").read_text(encoding="utf-8")
        self.assertIn("cpe:/o:blazeos:solarevolution:5.12.1", scap_py)
        self.assertIn("cpe:/o:blazeos:solarevolution:5.11.1", scap_py)
        self.assertIn("cpe:/o:blazeos:solarevolution:5.11.0", scap_py)
        self.assertIn("cpe:/o:blazeos:solarevolution:5.10.4", scap_py)

        bridge_path = OVERLAY / "usr/libexec/blaze-cyber-qemu-bridge"
        bridge_src = bridge_path.read_text(encoding="utf-8")
        ast.parse(bridge_src, filename=str(bridge_path))
        self.assertNotIn("/home/darkmorpheus", bridge_src)

        for spec_name in ("blaze-motion.spec", "universe-motion-studio.spec"):
            spec_p = ROOT / "packaging/specs" / spec_name
            self.assertTrue(spec_p.is_file(), f"Missing RPM spec: {spec_name}")

        for bin_name in (
            "blaze-motion",
            "blaze-motiond",
            "blaze-capture",
            "blazectl",
            "universe-motion-studio",
            "solar-shell",
            "solar-settings",
            "blaze-recovery",
            "portadora",
        ):
            bp = OVERLAY / "usr/bin" / bin_name
            self.assertTrue(bp.is_file(), f"Missing integrated binary: {bp}")
            raw = bp.read_bytes()
            self.assertTrue(raw.startswith(b"\x7fELF"), f"{bin_name} is not an ELF binary")
            self.assertNotIn(b"/home/darkmorpheus", raw, f"Developer home path leaked in {bin_name}")

    def test_5121_bsm_portadora_macos_integration(self):
        """5.12.1 integration invariants: BSM (Portadora macOS) binaries, symlinks,
        Niri window rules, session seeding, rootless guard, and packaging manifest sync."""
        import json
        import os

        for bin_name in ("bsm", "bsmd", "bsmlaunch"):
            bp = OVERLAY / "usr/bin" / bin_name
            self.assertTrue(bp.is_file(), f"Missing BSM binary: {bp}")
            raw = bp.read_bytes()
            self.assertTrue(raw.startswith(b"\x7fELF"), f"{bin_name} is not an ELF binary")
            self.assertNotIn(b"/home/darkmorpheus", raw, f"Developer home path leaked in {bin_name}")

        for sym_name in ("blaze-bsm", "blaze-bsm-fullscreen", "bsm-compositor"):
            sp = OVERLAY / "usr/bin" / sym_name
            self.assertTrue(sp.is_symlink(), f"Expected symlink for {sp}")
            self.assertEqual(os.readlink(sp), "solar-shell")

        bsm_kdl = OVERLAY / "etc/solarui/blaze-bsm.kdl"
        self.assertTrue(bsm_kdl.is_file(), "Missing /etc/solarui/blaze-bsm.kdl")
        for rel in (
            "etc/solarui/niri.kdl",
            "etc/skel/.config/solarui/niri.kdl",
            "etc/skel/.config/niri/config.kdl",
            "usr/share/solarui/niri.kdl",
            "usr/share/solarui/defaults/niri.kdl",
        ):
            txt = (OVERLAY / rel).read_text(encoding="utf-8")
            self.assertIn('include optional=true "blaze-bsm.kdl"', txt, rel)
        self.assertIn(
            'include optional=true "blaze-bsm.kdl"',
            (ROOT / "solarui/data/niri.kdl").read_text(encoding="utf-8"),
        )
        self.assertIn(
            'include optional=true "blaze-bsm.kdl"',
            (ROOT / "solarui/crates/solar-shell/src/we10x_profile.rs").read_text(encoding="utf-8"),
        )

        session_ready = (OVERLAY / "usr/libexec/blazeos-wayland-session-ready").read_text(encoding="utf-8")
        self.assertIn("blaze-bsm-kdl-seeded", session_ready)

        for rel in (
            "usr/lib/systemd/user/bsmd.service",
            "usr/share/applications/blaze-bsm.desktop",
            "usr/share/applications/blaze-bsm-fullscreen.desktop",
            "usr/share/applications/blaze-bsm-installer.desktop",
            "usr/share/icons/hicolor/512x512/apps/blaze-bsm.png",
        ):
            self.assertTrue((OVERLAY / rel).is_file(), f"Missing BSM overlay asset: {rel}")

        bsm_lib = (ROOT / "solarui/crates/blaze-bsm/src/lib.rs").read_text(encoding="utf-8")
        self.assertIn("ROOT_EXECUTION_BLOCKED", bsm_lib)

        pkgs = {p["name"]: p for p in json.loads((ROOT / "packaging/packages.json").read_text(encoding="utf-8"))}
        solarui_files = set(pkgs["solarui"]["files"])
        spec_txt = (ROOT / "packaging/specs/solarui.spec").read_text(encoding="utf-8")
        for expected in (
            "/usr/bin/bsm",
            "/usr/bin/bsmd",
            "/usr/bin/bsmlaunch",
            "/usr/bin/blaze-bsm",
            "/usr/bin/blaze-bsm-fullscreen",
            "/usr/bin/bsm-compositor",
            "/etc/solarui/blaze-bsm.kdl",
            "/usr/lib/systemd/user/bsmd.service",
            "/usr/share/applications/blaze-bsm.desktop",
            "/usr/share/applications/blaze-bsm-fullscreen.desktop",
            "/usr/share/applications/blaze-bsm-installer.desktop",
            "/usr/share/icons/hicolor/512x512/apps/blaze-bsm.png",
            "/usr/libexec/blaze-bsm-webui",
            "/usr/share/blaze-bsm-ui",
        ):
            self.assertIn(expected, solarui_files, f"packages.json solarui missing {expected}")
            self.assertIn(expected, spec_txt, f"solarui.spec missing {expected}")

    def test_bsm_macos_webui_integration_and_security(self):
        """BSM macOS Sequoia/Tahoe WebUI bundle, solar-shell launcher, token auth, and rootless guard."""
        import http.client
        import importlib.machinery
        import importlib.util
        import json
        import os
        import sys
        import threading
        from http.server import ThreadingHTTPServer

        webui = OVERLAY / "usr/libexec/blaze-bsm-webui"
        self.assertTrue(webui.is_file(), "Missing blaze-bsm-webui")
        self.assertTrue(os.access(webui, os.X_OK), "blaze-bsm-webui must be executable")
        webui_src = webui.read_text(encoding="utf-8")
        self.assertIn("ROOT_EXECUTION_BLOCKED", webui_src)
        self.assertNotIn("/home/darkmorpheus", webui_src)

        ui_dir = OVERLAY / "usr/share/blaze-bsm-ui"
        self.assertTrue((ui_dir / "index.html").is_file(), "Missing blaze-bsm-ui/index.html")
        js_files = list((ui_dir / "assets").glob("*.js"))
        self.assertTrue(js_files, "Missing built JS bundle in blaze-bsm-ui/assets")
        for f in js_files:
            self.assertNotIn(b"/home/darkmorpheus", f.read_bytes())

        bsm_gui_rs = (ROOT / "solarui/crates/solar-shell/src/bsm_gui.rs").read_text(encoding="utf-8")
        self.assertIn("blaze-bsm-webui", bsm_gui_rs)

        prev_dont_write = sys.dont_write_bytecode
        sys.dont_write_bytecode = True
        try:
            loader = importlib.machinery.SourceFileLoader("blaze_bsm_webui_mod", str(webui))
            spec = importlib.util.spec_from_loader("blaze_bsm_webui_mod", loader)
            mod = importlib.util.module_from_spec(spec)
            loader.exec_module(mod)
        finally:
            sys.dont_write_bytecode = prev_dont_write

        token = "test-bsm-token-12345"
        boot_nonce = "test-boot-nonce-abc"
        srv = ThreadingHTTPServer(
            ("127.0.0.1", 0),
            mod.make_handler(ui_dir, token, "general", boot_nonce=boot_nonce),
        )
        srv.daemon_threads = True
        port = srv.server_address[1]
        t = threading.Thread(target=srv.serve_forever, daemon=True)
        t.start()
        try:
            conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
            conn.request("GET", "/api/state")
            r_unauth = conn.getresponse()
            r_unauth.read()
            self.assertEqual(r_unauth.status, 401)

            # Missing boot nonce must be rejected (403)
            conn.request("GET", "/api/bootstrap")
            r_no_nonce = conn.getresponse()
            r_no_nonce.read()
            self.assertEqual(r_no_nonce.status, 403)

            # Valid single-use boot nonce succeeds once (200), replay fails (403)
            conn.request("GET", f"/api/bootstrap?boot={boot_nonce}")
            r_boot = conn.getresponse()
            boot_data = json.loads(r_boot.read().decode("utf-8"))
            self.assertEqual(r_boot.status, 200)
            self.assertEqual(boot_data["token"], token)

            conn.request("GET", f"/api/bootstrap?boot={boot_nonce}")
            r_replay = conn.getresponse()
            r_replay.read()
            self.assertEqual(r_replay.status, 403)

            conn.request(
                "POST",
                "/api/action",
                body=json.dumps({"action": "doctor_rescan"}),
                headers={"Content-Type": "application/json", "X-BSM-Token": "wrong"},
            )
            r_bad_tok = conn.getresponse()
            r_bad_tok.read()
            self.assertEqual(r_bad_tok.status, 401)

            conn.request(
                "POST",
                "/api/action",
                body=json.dumps({"action": "doctor_rescan"}),
                headers={"Content-Type": "application/json", "X-BSM-Token": token},
            )
            r_ok = conn.getresponse()
            ok_data = json.loads(r_ok.read().decode("utf-8"))
            self.assertEqual(r_ok.status, 200)
            self.assertTrue(ok_data.get("ok"))
            self.assertIsInstance(ok_data["state"]["doctorChecks"], list)
            conn.close()
        finally:
            srv.shutdown()
            srv.server_close()

    def test_portadora_aur_webui_integration_and_security(self):
        """Pure-Rust Portadora AUR Bridge WebUI ELF, vector logo, launcher, token/cookie auth, SSRF guard, and rootless guard."""
        import http.client
        import json
        import os
        import subprocess
        import tempfile

        webui = OVERLAY / "usr/libexec/blaze-portadora-webui"
        self.assertTrue(webui.is_file(), "Missing blaze-portadora-webui")
        self.assertTrue(os.access(webui, os.X_OK), "blaze-portadora-webui must be executable")
        webui_bytes = webui.read_bytes()
        self.assertTrue(webui_bytes.startswith(b"\x7fELF"), "blaze-portadora-webui must be a compiled pure-Rust ELF binary")
        self.assertIn(b"ROOT_EXECUTION_BLOCKED", webui_bytes)
        self.assertNotIn(b"/home/darkmorpheus", webui_bytes)

        webui_rs = (ROOT / "solarui/crates/solar-shell/src/bin/blaze_portadora_webui.rs").read_text(encoding="utf-8")
        self.assertIn("ROOT_EXECUTION_BLOCKED", webui_rs)
        self.assertIn("is_allowed_media_url", webui_rs)
        self.assertNotIn("/home/darkmorpheus", webui_rs)

        ui_dir = OVERLAY / "usr/share/blaze-portadora-ui"
        self.assertTrue((ui_dir / "index.html").is_file(), "Missing blaze-portadora-ui/index.html")
        self.assertTrue((ui_dir / "assets/portadora-logo.svg").is_file(), "Missing vector portadora-logo.svg")
        self.assertTrue((ui_dir / "assets/portadora-logo.png").is_file(), "Missing portadora-logo.png")
        self.assertTrue(
            (OVERLAY / "usr/share/icons/hicolor/512x512/apps/blaze-portadora.png").is_file(),
            "Missing hicolor 512x512 blaze-portadora.png",
        )
        self.assertFalse(
            (OVERLAY / "usr/share/icons/hicolor/scalable/apps/blaze-portadora.svg").exists(),
            "Legacy blaze-portadora.svg should be removed in favor of 512x512 PNG",
        )
        js_files = list((ui_dir / "assets").glob("*.js"))
        self.assertTrue(js_files, "Missing built JS bundle in blaze-portadora-ui/assets")
        for f in js_files:
            self.assertNotIn(b"/home/darkmorpheus", f.read_bytes())
            self.assertNotIn(b"darkmorpheus", f.read_bytes())

        portadora_gui_rs = (ROOT / "solarui/crates/solar-shell/src/portadora_gui.rs").read_text(encoding="utf-8")
        self.assertIn("blaze-portadora-webui", portadora_gui_rs)

        with tempfile.TemporaryDirectory(prefix="portadora-webui-test-") as tmpdir:
            env = os.environ.copy()
            env["BLAZE_PORTADORA_UI_DIR"] = str(ui_dir)
            env["XDG_CONFIG_HOME"] = tmpdir
            env["XDG_CACHE_HOME"] = os.path.join(tmpdir, "cache")
            proc = subprocess.Popen(
                [str(webui), "--headless-api", "--port", "0"],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                env=env,
            )
            try:
                assert proc.stdout is not None
                first_line = proc.stdout.readline().strip()
                if not first_line:
                    err_out = proc.stderr.read() if proc.stderr else ""
                    self.fail(f"Pure-Rust blaze-portadora-webui failed to start: {err_out}")
                info = json.loads(first_line)
                port = int(info["port"])
                boot_nonce = str(info["boot_nonce"])

                def _req(method, path, body=None, headers=None):
                    c = http.client.HTTPConnection("127.0.0.1", port, timeout=15)
                    try:
                        c.request(method, path, body=body, headers=headers or {})
                        resp = c.getresponse()
                        data = resp.read()
                        return resp.status, dict(resp.getheaders()), data
                    finally:
                        c.close()

                # Unauthenticated API call rejected (401)
                st_unauth, _, _ = _req("GET", "/api/installed")
                self.assertEqual(st_unauth, 401)

                # Unauthenticated media proxy call rejected (401)
                st_m_unauth, _, _ = _req("GET", "/api/media?url=https%3A%2F%2Fdl.flathub.org%2Fmedia%2Fa.png")
                self.assertEqual(st_m_unauth, 401)

                # Bootstrap without nonce rejected (403)
                st_no_nonce, _, _ = _req("GET", "/api/bootstrap")
                self.assertEqual(st_no_nonce, 403)

                # Valid single-use boot nonce succeeds once (200) + issues HttpOnly cookie, replay fails (403)
                st_boot, hdr_boot, raw_boot = _req("GET", f"/api/bootstrap?boot={boot_nonce}")
                set_cookie = hdr_boot.get("Set-Cookie") or hdr_boot.get("set-cookie") or ""
                boot_data = json.loads(raw_boot.decode("utf-8"))
                self.assertEqual(st_boot, 200)
                token = str(boot_data["token"])
                self.assertTrue(len(token) >= 32)
                self.assertIn("portadora_sid=", set_cookie)
                self.assertIn("HttpOnly", set_cookie)

                st_replay, _, _ = _req("GET", f"/api/bootstrap?boot={boot_nonce}")
                self.assertEqual(st_replay, 403)

                # Invalid package name rejected cleanly (400)
                st_bad_pkg, _, _ = _req("GET", "/api/aur/inspect?name=../../etc/passwd", headers={"X-Portadora-Token": token})
                self.assertEqual(st_bad_pkg, 400)

                # SSRF / non-allowlisted /api/media rejected cleanly (400)
                st_ssrf, _, _ = _req(
                    "GET",
                    "/api/media?url=https%3A%2F%2F127.0.0.1%2Fsecret.png",
                    headers={"X-Portadora-Token": token},
                )
                self.assertEqual(st_ssrf, 400)

                # Curl glob injection on allowlisted host rejected cleanly (400)
                st_glob, _, _ = _req(
                    "GET",
                    "/api/media?url=https%3A%2F%2Fdl.flathub.org%2Fmedia%2F%7Ba%2Cb%7D.png",
                    headers={"Cookie": f"portadora_sid={token}"},
                )
                self.assertEqual(st_glob, 400)

                # Cookie-only auth with cross-site Sec-Fetch-Site rejected (401)
                st_xsfs, _, _ = _req(
                    "GET",
                    "/api/media?url=https%3A%2F%2Fdl.flathub.org%2Fmedia%2Fa.png",
                    headers={"Cookie": f"portadora_sid={token}", "Sec-Fetch-Site": "cross-site"},
                )
                self.assertEqual(st_xsfs, 401)

                # Cross-origin Origin header rejected (403)
                st_xorig, _, _ = _req("GET", "/api/bootstrap", headers={"Origin": "https://evil.example"})
                self.assertEqual(st_xorig, 403)

                # Wrong loopback port Origin rejected (403)
                st_xport, _, _ = _req("GET", "/api/bootstrap", headers={"Origin": f"http://127.0.0.1:{port + 1}"})
                self.assertEqual(st_xport, 403)

                # POST /api/action bad token rejected (401)
                st_bad_tok, _, _ = _req(
                    "POST",
                    "/api/action",
                    body=json.dumps({"action": "set_theme", "payload": {"theme": "dark"}}),
                    headers={"Content-Type": "application/json", "X-Portadora-Token": "wrong"},
                )
                self.assertEqual(st_bad_tok, 401)

                # POST /api/action oversized Content-Length rejected (413)
                st_big, _, _ = _req(
                    "POST",
                    "/api/action",
                    body=b"",
                    headers={
                        "Content-Type": "application/json",
                        "X-Portadora-Token": token,
                        "Content-Length": str(2 * 1024 * 1024),
                    },
                )
                self.assertEqual(st_big, 413)

                # Real doctor endpoint returns structured checks directly from in-process Rust crate
                st_doc, _, raw_doc = _req("GET", "/api/doctor", headers={"X-Portadora-Token": token})
                doc_data = json.loads(raw_doc.decode("utf-8"))
                self.assertEqual(st_doc, 200)
                self.assertIsInstance(doc_data.get("checks"), list)
                self.assertTrue(len(doc_data["checks"]) > 0)
            finally:
                proc.terminate()
                try:
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait(timeout=5)


class TestM2M3SecurityAndParityRegressions(unittest.TestCase):
    def test_cpe_xml_notes_validity_and_scap_adapt_xxe_rejection(self):
        import tempfile
        import xml.etree.ElementTree as ET

        cpe_path = OVERLAY / "usr/share/blazeos/scap/blazeos-solarevolution-fedora45-cpe.xml"
        tree = ET.parse(cpe_path)
        root = tree.getroot()
        cpe_ns = "http://cpe.mitre.org/dictionary/2.0"
        notes_elems = root.findall(f".//{{{cpe_ns}}}notes")
        self.assertTrue(len(notes_elems) > 0, "Expected CPE <notes> elements")
        for notes in notes_elems:
            self.assertEqual((notes.text or "").strip(), "", "<notes> must wrap text inside <note> child elements")
            children = notes.findall(f"{{{cpe_ns}}}note")
            self.assertTrue(len(children) >= 1, "<notes> must contain at least one <note> element")

        scap_mod = _load_script_module("blazeos_scap_adapt_mod", OVERLAY / "usr/bin/blazeos-scap-adapt")
        # Valid CPE XML parses cleanly through _safe_parse_xml
        parsed = scap_mod._safe_parse_xml(cpe_path)
        self.assertIsNotNone(parsed.getroot())

        # XXE / DOCTYPE payload MUST be rejected
        xxe_payload = '<?xml version="1.0"?><!DOCTYPE foo [<!ENTITY xxe SYSTEM "file:///etc/passwd">]><root>&xxe;</root>'
        with tempfile.NamedTemporaryFile("w", suffix=".xml", delete=False, encoding="utf-8") as tf:
            tf.write(xxe_payload)
            bad_path = Path(tf.name)
        try:
            with self.assertRaises(Exception):
                scap_mod._safe_parse_xml(bad_path)
        finally:
            bad_path.unlink(missing_ok=True)

    def test_systemd_sentinel_recovery_gui_hardening_and_setup_mkdtemp(self):
        sentinel_unit = (OVERLAY / "etc/systemd/system/blaze-sentinel.service").read_text(encoding="utf-8")
        for directive in (
            "PrivateNetwork=yes",
            "DevicePolicy=closed",
            "ProtectKernelLogs=yes",
            "ProtectHostname=yes",
            "ProtectProc=invisible",
            "RestrictNamespaces=yes",
            "RestrictAddressFamilies=AF_UNIX",
            "CapabilityBoundingSet=CAP_DAC_READ_SEARCH CAP_SYS_PTRACE",
            "RemoveIPC=yes",
            "KeyringMode=private",
            "IPAddressDeny=any",
            "UMask=0077",
            "SystemCallErrorNumber=EPERM",
            "SystemCallFilter=@system-service",
        ):
            self.assertIn(directive, sentinel_unit)

        gui_unit = (OVERLAY / "etc/systemd/system/blaze-recovery-gui.service").read_text(encoding="utf-8")
        for directive in (
            "ProtectClock=yes",
            "LockPersonality=yes",
            "RestrictRealtime=yes",
            "RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6 AF_NETLINK",
            "SystemCallArchitectures=native",
            "KeyringMode=private",
            "UMask=0077",
            "CapabilityBoundingSet=~CAP_SYS_TIME",
            "SystemCallFilter=~@obsolete @cpu-emulation @debug",
        ):
            self.assertIn(directive, gui_unit)

        setup_src = (OVERLAY / "usr/bin/blaze-setup").read_text(encoding="utf-8")
        self.assertIn('tempfile.mkdtemp(prefix=f"blaze-setup-{os.getuid()}-")', setup_src)
        self.assertIn("os.chmod(rt_base, 0o700)", setup_src)
        self.assertNotIn('f"/tmp/blaze-setup-{os.getuid()}"', setup_src)

    def test_bere_u1_tty1_timeout_and_u3_unconditional_grub_fallback(self):
        import tempfile

        for rel in (
            "etc/systemd/system/emergency.service.d/override.conf",
            "etc/systemd/system/rescue.service.d/override.conf",
            "usr/lib/dracut/modules.d/99blaze-bere/module-setup.sh",
        ):
            txt = (OVERLAY / rel).read_text(encoding="utf-8")
            for needle in (
                "Conflicts=plymouth-start.service plymouth-quit-wait.service",
                "ExecStartPre=-/usr/bin/plymouth --wait quit",
                "ExecStartPre=-/usr/bin/chvt 1",
                "StandardOutput=tty",
                "StandardError=tty",
                "TTYPath=/dev/tty1",
                "TTYReset=yes",
                "TTYVHangup=yes",
            ):
                self.assertIn(needle, txt, f"{rel} missing {needle}")

        timeout_hook = OVERLAY / "usr/lib/dracut/modules.d/99blaze-bere/blaze-fstab-device-timeout.sh"
        self.assertTrue(timeout_hook.is_file())
        self.assertTrue(os.access(timeout_hook, os.X_OK))
        hook_txt = timeout_hook.read_text(encoding="utf-8")
        self.assertIn("rd.live.image", hook_txt)
        self.assertIn("JobRunningTimeoutSec=20s", hook_txt)
        self.assertIn("/run/systemd/system/device.d/99-blaze-device-timeout.conf", hook_txt)
        mod_setup = (OVERLAY / "usr/lib/dracut/modules.d/99blaze-bere/module-setup.sh").read_text(encoding="utf-8")
        self.assertIn('inst_hook pre-pivot 40 "${moddir}/blaze-fstab-device-timeout.sh"', mod_setup)

        death_screen = (OVERLAY / "usr/bin/blaze-death-screen").read_text(encoding="utf-8")
        self.assertIn("systemctl is-active --quiet local-fs.target", death_screen)
        self.assertIn("systemctl is-failed --quiet local-fs.target", death_screen)

        prov_vault = (OVERLAY / "usr/libexec/blazeos-provision-bere-vault").read_text(encoding="utf-8")
        self.assertIn("sync_efi_grub_fallback_stub()", prov_vault)
        self.assertIn('sync_efi_grub_fallback_stub ""', prov_vault)
        self.assertIn('sync_efi_grub_fallback_stub "$SYSROOT"', prov_vault)

        for rel in (
            "boot/efi/EFI/fedora/grub.cfg",
            "usr/share/blazeos/grub-efi-stub.cfg",
            "usr/bin/gen_grub_cfgstub",
        ):
            txt = (OVERLAY / rel).read_text(encoding="utf-8")
            self.assertNotIn("elif search --no-floppy --file --set=bere_dev /BLAZE_RECOVERY_VAULT.json", txt, rel)
            self.assertIn("if search --no-floppy --file --set=bere_dev /BLAZE_RECOVERY_VAULT.json; then", txt, rel)

        # Verify gen_grub_cfgstub writes unconditional BLAZE_REC fallback in both UUID and fallback branches
        gen_stub_src = (OVERLAY / "usr/bin/gen_grub_cfgstub").read_text(encoding="utf-8")
        self.assertEqual(gen_stub_src.count("if search --no-floppy --file --set=bere_dev /BLAZE_RECOVERY_VAULT.json; then"), 2)
        self.assertNotIn("elif search --no-floppy --file --set=bere_dev", gen_stub_src)
        with tempfile.TemporaryDirectory(prefix="grub-stub-test-") as td:
            grub_home = Path(td) / "boot/grub2"
            efi_home = Path(td) / "boot/efi/EFI/fedora"
            grub_home.mkdir(parents=True)
            efi_home.mkdir(parents=True)
            proc = subprocess.run(
                [str(OVERLAY / "usr/bin/gen_grub_cfgstub"), str(grub_home), str(efi_home)],
                capture_output=True,
                text=True,
                timeout=10,
            )
            self.assertEqual(proc.returncode, 0, proc.stderr)
            self.assertTrue((efi_home / "grub.cfg").is_file())

    def test_end4_color_schemes_theme_lock_and_ii_app_category_grid(self):
        import re
        import tempfile

        end4_dir = OVERLAY / "usr/share/quickshell/end4-pC"
        qml_txt = (end4_dir / "services/ColorSchemes.qml").read_text(encoding="utf-8")
        self.assertIn("import QtQuick.Dialogs", qml_txt)
        self.assertIn("FileDialog {", qml_txt)
        self.assertIn("schemeFileDialog", qml_txt)
        self.assertNotIn("kdialog", qml_txt)

        matugen_toml = end4_dir / "scripts/colors/matugen-shell.toml"
        end4_tpl = end4_dir / "scripts/colors/templates/colors.json"
        ii_tpl = OVERLAY / "usr/share/quickshell/ii-p3drovfx/scripts/colors/templates/colors.json"
        self.assertTrue(matugen_toml.is_file())
        self.assertTrue(end4_tpl.is_file())
        self.assertTrue(ii_tpl.is_file())
        tpl_data = json.loads(end4_tpl.read_text(encoding="utf-8"))
        for key in ("primary", "on_primary", "surface", "on_surface", "background", "error"):
            self.assertIn(key, tpl_data)

        # Sandbox run of named_scheme.py --list and --shell-only with SOLARUI_THEME_LOCK=1 and no ~/.config/matugen
        named_py = end4_dir / "scripts/colors/named_scheme.py"
        with tempfile.TemporaryDirectory(prefix="end4-scheme-test-") as td:
            env = dict(
                os.environ,
                HOME=td,
                XDG_CONFIG_HOME=os.path.join(td, "config"),
                XDG_DATA_HOME=os.path.join(td, "data"),
                XDG_STATE_HOME=os.path.join(td, "state"),
                SOLARUI_THEME_LOCK="1",
                PYTHONDONTWRITEBYTECODE="1",
            )
            p_list = subprocess.run(
                ["python3", str(named_py), "--list"],
                env=env,
                capture_output=True,
                text=True,
                timeout=10,
            )
            self.assertEqual(p_list.returncode, 0, p_list.stderr)
            schemes = json.loads(p_list.stdout)
            self.assertIn("catppuccin", schemes)

            out_scss = Path(env["XDG_STATE_HOME"]) / "quickshell/user/generated/material_colors.scss"
            out_cache = Path(env["XDG_STATE_HOME"]) / "quickshell/user/generated/color.txt"
            p_apply = subprocess.run(
                [
                    "python3",
                    str(named_py),
                    "--scheme",
                    "catppuccin",
                    "--mode",
                    "dark",
                    "--scss",
                    str(out_scss),
                    "--cache",
                    str(out_cache),
                    "--shell-only",
                ],
                env=env,
                capture_output=True,
                text=True,
                timeout=10,
            )
            self.assertEqual(p_apply.returncode, 0, p_apply.stderr)
            colors_json = Path(env["XDG_STATE_HOME"]) / "quickshell/user/generated/colors.json"
            self.assertTrue(colors_json.is_file())
            rendered = json.loads(colors_json.read_text(encoding="utf-8"))
            self.assertIn("primary", rendered)
            self.assertRegex(rendered["primary"], r"^#[0-9a-fA-F]{6}$")
            self.assertTrue(out_scss.is_file())
            self.assertTrue(out_cache.is_file())
            # Theme lock MUST NOT mutate KDE color schemes
            self.assertFalse((Path(env["XDG_DATA_HOME"]) / "color-schemes").exists())

        switchwall_txt = (end4_dir / "scripts/colors/switchwall.sh").read_text(encoding="utf-8")
        apply_fn = switchwall_txt.split("apply_named_scheme() {", 1)[1].split("\n}", 1)[0]
        self.assertIn("--shell-only", apply_fn)
        self.assertIn("ensure_shell_config_file", switchwall_txt)
        self.assertNotIn("return 0", apply_fn)

        app_grid = (
            OVERLAY / "usr/share/quickshell/ii-p3drovfx/modules/waffle/startMenu/startPage/AppCategoryGrid.qml"
        ).read_text(encoding="utf-8")
        self.assertEqual(len(re.findall(r"\bid:\s*root\b", app_grid)), 1)
        self.assertIn("id: smallGridButtonRoot", app_grid)

    def test_ai_motion_soul_temperature_os_version_and_blaze_diag_invariants(self):
        blazeai_rs = (ROOT / "solarui/crates/solar-shell/src/blazeai.rs").read_text(encoding="utf-8")
        self.assertNotIn("BlazeOS SolarEvolution 5.09.3", blazeai_rs)
        self.assertIn("pub fn detect_blaze_os_pretty_name()", blazeai_rs)
        self.assertIn("BlazeOS SolarEvolution 5.15.0", blazeai_rs)
        self.assertIn("pub fn persona_temperature(", blazeai_rs)
        self.assertIn("let temp = persona_temperature(cfg);", blazeai_rs)
        self.assertGreaterEqual(blazeai_rs.count('"temperature": temp'), 3)
        self.assertIn("execute_subagent_route_with_brain_dir", blazeai_rs)
        self.assertIn("build_character_drift_anchor", blazeai_rs)

        subagent_rs = (ROOT / "solarui/crates/solar-shell/src/subagent_router.rs").read_text(encoding="utf-8")
        self.assertIn("pub fn execute_subagent_route_with_brain_dir(", subagent_rs)
        self.assertIn("fn ensure_drift_anchor_context(", subagent_rs)

        proactive_rs = (ROOT / "solarui/crates/solar-shell/src/proactive_ai.rs").read_text(encoding="utf-8")
        self.assertIn("pub fn compose_proactive_greeting(", proactive_rs)
        for char_name in ("Persephone", "Koz", "Solar", "Stolas", "Kivilcim", "Sis"):
            self.assertIn(f"CompanionCharacter::{char_name}", proactive_rs)

        digest_rs = (ROOT / "solarui/crates/solar-shell/src/ai_digest.rs").read_text(encoding="utf-8")
        self.assertIn("fn ai_endpoint_is_reachable(", digest_rs)
        self.assertIn("effective_ai_base_url", digest_rs)

        live_rs = (ROOT / "solarui/crates/solar-shell/src/live_companion.rs").read_text(encoding="utf-8")
        self.assertIn("ensure_character_seeded", live_rs)

        diag_rs = (ROOT / "solarui/crates/blaze-diag/src/checks.rs").read_text(encoding="utf-8")
        self.assertIn("liveinst.desktop", diag_rs)
        self.assertIn("/etc/systemd/system/multi-user.target.wants/blazeos-postinstall.service", diag_rs)
        self.assertIn("postinstall_cleaned", diag_rs)
        self.assertIn("unprivileged_skipped", diag_rs)


if __name__ == "__main__":
    unittest.main()
