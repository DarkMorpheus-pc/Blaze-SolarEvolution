pragma ComponentBehavior: Bound

import QtQuick
import Quickshell.Io
import Caelestia
import Caelestia.Config
import Caelestia.I18n
import qs.services

// TODO: handle this better later

Item {
    id: model

    property alias visibleModel: visibleModel
    property string activeLabel: ""
    property int activeIndex: -1
    property var _xkbMap: ({})
    property bool _notifiedLimit: false

    function _niriShortCode(name) {
        const s = String(name ?? "").trim();
        const lower = s.toLowerCase();
        if (lower.startsWith("turkish") || lower.startsWith("türkçe"))
            return "TR";
        if (lower.startsWith("english (us)") || lower === "english")
            return "US";
        if (lower.startsWith("english (uk)"))
            return "GB";
        if (lower.startsWith("german") || lower.startsWith("deutsch"))
            return "DE";
        if (lower.startsWith("french") || lower.startsWith("français"))
            return "FR";
        if (lower.startsWith("spanish") || lower.startsWith("español"))
            return "ES";
        if (lower.startsWith("russian"))
            return "RU";
        if (lower.startsWith("japanese"))
            return "JP";
        if (lower.startsWith("korean"))
            return "KR";
        return s.slice(0, 2).toUpperCase() || "??";
    }

    function _applyNiriLayouts(names, currentIdx) {
        layoutsModel.clear();
        const list = Array.isArray(names) ? names : [];
        for (let i = 0; i < list.length; i++) {
            const name = String(list[i] ?? "").trim();
            const code = _niriShortCode(name);
            layoutsModel.append({
                layoutIndex: i,
                token: code.toLowerCase(),
                label: Tr.trCtx("%1 - %2", "keyboard layout code and name").arg(code).arg(name || code)
            });
        }
        model.activeIndex = (currentIdx >= 0 && currentIdx < layoutsModel.count) ? currentIdx : -1;
        model.activeLabel = (model.activeIndex >= 0) ? layoutsModel.get(model.activeIndex).label : "";
        _rebuildVisible();
    }

    function start() {
        if (NiriService.isNiri) {
            niriKbQuery.running = true;
            if (NiriService.keyboardLayouts && NiriService.keyboardLayouts.length > 0)
                _applyNiriLayouts(NiriService.keyboardLayouts, NiriService.keyboardLayoutIndex);
            return;
        }
        xkbXmlBase.running = true;
        getKbLayoutOpt.running = true;
    }

    function refresh() {
        _notifiedLimit = false;
        if (NiriService.isNiri) {
            niriKbQuery.running = true;
            return;
        }
        getKbLayoutOpt.running = true;
    }

    function switchTo(idx) {
        if (NiriService.isNiri) {
            NiriService.switchKeyboardLayout(String(idx));
            return;
        }
        switchProc.command = ["hyprctl", "switchxkblayout", "all", String(idx)];
        switchProc.running = true;
    }

    Connections {
        target: NiriService
        enabled: NiriService.isNiri
        function onKeyboardLayoutsChanged() {
            model._applyNiriLayouts(NiriService.keyboardLayouts, NiriService.keyboardLayoutIndex);
        }
        function onKeyboardLayoutIndexChanged() {
            model._applyNiriLayouts(NiriService.keyboardLayouts, NiriService.keyboardLayoutIndex);
        }
    }

    Process {
        id: niriKbQuery
        command: ["niri", "msg", "-j", "keyboard-layouts"]
        stdout: StdioCollector {
            onStreamFinished: {
                try {
                    const kl = JSON.parse(text);
                    const names = kl?.names ?? [];
                    const idx = kl?.current_idx ?? 0;
                    if (names.length > 0) {
                        NiriService.keyboardLayouts = names;
                        NiriService.keyboardLayoutIndex = idx;
                        model._applyNiriLayouts(names, idx);
                    }
                } catch (e) {}
            }
        }
    }

    function _buildXmlMap(xml) {
        const map = {};

        const re = /<name>\s*([^<]+?)\s*<\/name>[\s\S]*?<description>\s*([^<]+?)\s*<\/description>/g;

        let m;
        while ((m = re.exec(xml)) !== null) {
            const code = (m[1] || "").trim();
            const desc = (m[2] || "").trim();
            if (!code || !desc)
                continue;
            map[code] = _short(desc);
        }

        if (Object.keys(map).length === 0)
            return;

        _xkbMap = map;

        if (layoutsModel.count > 0) {
            const tmp = [];
            for (let i = 0; i < layoutsModel.count; i++) {
                const it = layoutsModel.get(i);
                tmp.push({
                    layoutIndex: it.layoutIndex,
                    token: it.token,
                    label: _pretty(it.token)
                });
            }
            layoutsModel.clear();
            tmp.forEach(t => layoutsModel.append(t));
            fetchActiveLayouts.running = true;
        }
    }

    function _short(desc) {
        const m = desc.match(/^(.*)\((.*)\)$/);
        if (!m)
            return desc;
        const lang = m[1].trim();
        const region = m[2].trim();
        const code = (region.split(/[,\s-]/)[0] || region).slice(0, 2).toUpperCase();
        // TRANSLATORS: %1 = language, %2 = layout code
        return Tr.trCtx("%1 (%2)", "keyboard layout language and code").arg(lang).arg(code);
    }

    function _setLayouts(raw) {
        const parts = raw.split(",").map(s => s.trim()).filter(Boolean);
        layoutsModel.clear();

        const seen = new Set();
        let idx = 0;

        for (const p of parts) {
            if (seen.has(p))
                continue;
            seen.add(p);
            layoutsModel.append({
                layoutIndex: idx,
                token: p,
                label: _pretty(p)
            });
            idx++;
        }
    }

    function _rebuildVisible() {
        visibleModel.clear();

        let arr = [];
        for (let i = 0; i < layoutsModel.count; i++)
            arr.push(layoutsModel.get(i));

        arr = arr.filter(i => i.layoutIndex !== activeIndex);
        arr.forEach(i => visibleModel.append(i));

        if (!GlobalConfig.utilities.toasts.kbLimit)
            return;

        if (layoutsModel.count > 4) {
            Toaster.toast(Tr.tr("Keyboard layout limit"), Tr.tr("XKB supports only 4 layouts at a time"), "warning");
        }
    }

    function _pretty(token) {
        const code = token.replace(/\(.*\)$/, "").trim();
        if (_xkbMap[code])
            // TRANSLATORS: %1 = layout code, %2 = layout name
            return Tr.trCtx("%1 - %2", "keyboard layout code and name").arg(code.toUpperCase()).arg(_xkbMap[code]);
        // TRANSLATORS: %1 = layout code, %2 = layout name
        return Tr.trCtx("%1 - %2", "keyboard layout code and name").arg(code.toUpperCase()).arg(code);
    }

    visible: false

    ListModel {
        id: visibleModel
    }

    ListModel {
        id: layoutsModel
    }

    Process {
        id: xkbXmlBase

        command: ["xmllint", "--xpath", "//layout/configItem[name and description]", "/usr/share/X11/xkb/rules/base.xml"]
        stdout: StdioCollector {
            onStreamFinished: model._buildXmlMap(text)
        }
        onExited: exitCode => {
            if (exitCode !== 0)
                xkbXmlEvdev.running = true;
        }
    }

    Process {
        id: xkbXmlEvdev

        command: ["xmllint", "--xpath", "//layout/configItem[name and description]", "/usr/share/X11/xkb/rules/evdev.xml"]
        stdout: StdioCollector {
            onStreamFinished: model._buildXmlMap(text)
        }
    }

    Process {
        id: getKbLayoutOpt

        command: ["hyprctl", "-j", "getoption", "input:kb_layout"]
        stdout: StdioCollector {
            onStreamFinished: {
                try {
                    const j = JSON.parse(text);
                    const raw = (j?.str || j?.value || "").toString().trim();
                    if (raw.length) {
                        model._setLayouts(raw);
                        fetchActiveLayouts.running = true;
                        return;
                    }
                } catch (e) {}
                fetchLayoutsFromDevices.running = true;
            }
        }
    }

    Process {
        id: fetchLayoutsFromDevices

        command: ["hyprctl", "-j", "devices"]
        stdout: StdioCollector {
            onStreamFinished: {
                try {
                    const dev = JSON.parse(text);
                    const kb = dev?.keyboards?.find(k => k.main) || dev?.keyboards?.[0];
                    const raw = (kb?.layout || "").trim();
                    if (raw.length)
                        model._setLayouts(raw);
                } catch (e) {}
                fetchActiveLayouts.running = true;
            }
        }
    }

    Process {
        id: fetchActiveLayouts

        command: ["hyprctl", "-j", "devices"]
        stdout: StdioCollector {
            onStreamFinished: {
                try {
                    const dev = JSON.parse(text);
                    const kb = dev?.keyboards?.find(k => k.main) || dev?.keyboards?.[0];
                    const idx = kb?.active_layout_index ?? -1;

                    model.activeIndex = idx >= 0 ? idx : -1;
                    model.activeLabel = (idx >= 0 && idx < layoutsModel.count) ? layoutsModel.get(idx).label : "";
                } catch (e) {
                    model.activeIndex = -1;
                    model.activeLabel = "";
                }

                model._rebuildVisible();
            }
        }
    }

    Process {
        id: switchProc

        onExited: fetchActiveLayouts.running = true
    }
}
