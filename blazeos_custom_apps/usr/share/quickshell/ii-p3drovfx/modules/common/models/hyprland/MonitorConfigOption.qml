pragma ComponentBehavior: Bound
import QtQml
import QtQuick
import Quickshell.Io
import qs.modules.common
import qs.services
import "../"

NestableObject {
    id: root
    property var monitors: []
    property var profiles: []
    readonly property int activeMonitorCount: monitors ? monitors.filter(m => m && !m.disabled).length : 0
    readonly property string hyprmonDescScript: `${Directories.scriptPath}/hyprland/hyprmon_use_desc.py`

    Component.onCompleted: {
        Qt.callLater(() => {
            fetchProc.running = true;
            if (WM.compositor !== "niri")
                reloadProfiles();
        });
    }

    function reloadProfiles() {
        if (WM.compositor === "niri") {
            root.profiles = [];
            return;
        }
        profilesProc.running = true;
    }

    function updateMonitor(index, changes) {
        if (changes && changes.disabled === true) {
            const activeCount = root.monitors.filter(m => m && !m.disabled).length;
            if (root.monitors[index] && !root.monitors[index].disabled && activeCount <= 1) {
                console.warn("[MonitorConfigOption] Blocked attempt to disable the only active monitor");
                return;
            }
        }
        let m = root.monitors.slice();
        m[index] = Object.assign({}, m[index], changes);
        root.monitors = m;
    }

    Timer {
        id: debounceSaveTimer
        interval: 150
        repeat: false
        onTriggered: {
            root.doSave();
        }
    }

    function save() {
        debounceSaveTimer.restart();
    }

    function doSave() {
        if (saveProc.running) {
            // If the process is still running, try again shortly
            debounceSaveTimer.start();
            return;
        }

        if (root.monitors.length === 0)
            return;
        if (root.monitors.some(m => !m.name))
            return;

        const activeCount = root.monitors.filter(m => m && !m.disabled).length;
        if (activeCount === 0) {
            console.warn("[MonitorConfigOption] Blocked saving profile with no active monitors");
            return;
        }

        // The phone as a monitor is not hyprmon's: its output lives only while the phone
        // streams. Changes to it go to PhoneScreenService, which applies them live.
        const phone = root.monitors.find(m => m && m.name === PhoneScreenService.headlessName);
        if (phone)
            PhoneScreenService.adjust(phone);

        if (WM.compositor === "niri") {
            const cmds = [];
            const q = s => "'" + String(s).replace(/'/g, "'\\''") + "'";
            for (const m of root.monitors) {
                if (!m || !m.name)
                    continue;
                if (m.disabled) {
                    cmds.push(`niri msg output ${q(m.name)} off`);
                    continue;
                }
                cmds.push(`niri msg output ${q(m.name)} on`);
                if (m.width > 0 && m.height > 0) {
                    const hz = Number(m.refreshRate || 60).toFixed(3);
                    cmds.push(`niri msg output ${q(m.name)} mode ${q(m.width + "x" + m.height + "@" + hz)} || niri msg output ${q(m.name)} mode ${q(m.width + "x" + m.height)}`);
                }
                if (m.scale && Number(m.scale) > 0)
                    cmds.push(`niri msg output ${q(m.name)} scale ${Number(m.scale).toFixed(2)}`);
                cmds.push(`niri msg output ${q(m.name)} position set ${Math.round(m.x || 0)} ${Math.round(m.y || 0)}`);
            }
            saveProc.command = ["bash", "-c", cmds.join("; ")];
            saveProc.running = true;
            return;
        }

        const jsonStr = buildProfileJson("__quickshell_live__");

        saveProc.command = [
            "bash",
            "-c",
            "mkdir -p ~/.config/hyprmon/profiles && printf '%s\\n' \"$1\" > ~/.config/hyprmon/profiles/__quickshell_live__.json && hyprmon -profile __quickshell_live__ && python3 \"$2\" && { mkdir -p ~/.config/hypr/hyprmon_backups && mv ~/.config/hypr/*.bak.* ~/.config/hypr/hyprmon_backups/ 2>/dev/null || true; ls -t ~/.config/hypr/hyprmon_backups/*.bak.* 2>/dev/null | tail -n +21 | xargs rm -f 2>/dev/null || true; }",
            "--",
            jsonStr,
            root.hyprmonDescScript
        ];
        saveProc.running = true;
    }

    function applyMonitor(m) {
        root.save();
    }

    function applyAndSave(index) {
        root.save();
    }

    function logicalWidth(m) {
        const scale = (m && m.scale) ? m.scale : 1;
        const w = (m.transform === 1 || m.transform === 3) ? m.height : m.width;
        return Math.round(w / scale);
    }

    function logicalHeight(m) {
        const scale = (m && m.scale) ? m.scale : 1;
        const h = (m.transform === 1 || m.transform === 3) ? m.width : m.height;
        return Math.round(h / scale);
    }

    function applyProfile(name) {
        applyProfileProc.command = [
            "bash",
            "-c",
            "hyprmon -profile \"$1\" && python3 \"$2\" && { mkdir -p ~/.config/hypr/hyprmon_backups && mv ~/.config/hypr/*.bak.* ~/.config/hypr/hyprmon_backups/ 2>/dev/null || true; ls -t ~/.config/hypr/hyprmon_backups/*.bak.* 2>/dev/null | tail -n +21 | xargs rm -f 2>/dev/null || true; }",
            "--",
            name,
            root.hyprmonDescScript
        ];
        applyProfileProc.running = true;
    }

    function deleteProfile(name) {
        deleteProfileProc.command = ["bash", "-c", "rm -f ~/.config/hyprmon/profiles/\"$1\".json", "--", name];
        deleteProfileProc.running = true;
    }

    function saveProfile(name) {
        if (!name)
            return;
        const jsonStr = buildProfileJson(name);
        saveProfileProc.command = ["bash", "-c", "mkdir -p ~/.config/hyprmon/profiles && cat << 'EOF' > ~/.config/hyprmon/profiles/\"$1\".json\n$2\nEOF", "--", name, jsonStr];
        saveProfileProc.running = true;
    }

    Process {
        id: fetchProc
        command: WM.compositor === "niri" ? ["niri", "msg", "-j", "outputs"] : ["hyprctl", "monitors", "all", "-j"]
        stdout: StdioCollector {
            onStreamFinished: {
                try {
                    const parsed = JSON.parse(text);
                    if (WM.compositor === "niri" && parsed && !Array.isArray(parsed)) {
                        const tMap = { "Normal": 0, "90": 1, "180": 2, "270": 3, "Flipped": 4, "Flipped90": 5, "Flipped180": 6, "Flipped270": 7 };
                        root.monitors = Object.keys(parsed).map(name => {
                            const o = parsed[name] || {};
                            const modesRaw = Array.isArray(o.modes) ? o.modes : [];
                            const curIdx = typeof o.current_mode === "number" ? o.current_mode : 0;
                            const curModeObj = modesRaw[curIdx] || modesRaw[0] || { width: o.logical?.width ?? 1920, height: o.logical?.height ?? 1080, refresh_rate: 60000 };
                            const hz = Number(((curModeObj.refresh_rate || 60000) / 1000.0).toFixed(2));
                            const current = `${curModeObj.width}x${curModeObj.height}@${hz.toFixed(2)}Hz`;
                            const modes = modesRaw.map(md => `${md.width}x${md.height}@${((md.refresh_rate || 60000) / 1000.0).toFixed(2)}Hz`);
                            return {
                                name: name,
                                description: `${o.make || ""} ${o.model || name}`.trim(),
                                make: o.make || "",
                                model: o.model || "",
                                serial: o.serial || "",
                                width: curModeObj.width || 1920,
                                height: curModeObj.height || 1080,
                                refreshRate: hz,
                                x: o.logical?.x ?? 0,
                                y: o.logical?.y ?? 0,
                                scale: o.logical?.scale ?? 1.0,
                                transform: tMap[String(o.logical?.transform ?? "Normal")] ?? 0,
                                disabled: !o.logical,
                                availableModes: modes.includes(current) ? modes : [current].concat(modes),
                                currentMode: current,
                                mirrorOf: "none",
                                bitDepth: 8,
                                colorManagementPreset: "srgb",
                                sdrBrightness: 1.0,
                                sdrSaturation: 1.0,
                                vrr: o.vrr_enabled ? 1 : 0
                            };
                        });
                        return;
                    }
                    root.monitors = parsed.map(m => {
                        // A custom mode (a headless output's, like the phone as a monitor)
                        // is not among the modes the output lists: offer it too.
                        const current = `${m.width}x${m.height}@${m.refreshRate.toFixed(2)}Hz`;
                        const modes = m.availableModes ?? [];
                        return {
                                name: m.name,
                                description: m.description,
                                make: m.make || "",
                                model: m.model || "",
                                serial: m.serial || "",
                                width: m.width,
                                height: m.height,
                                refreshRate: m.refreshRate,
                                x: m.x,
                                y: m.y,
                                scale: m.scale,
                                transform: (m.transform !== undefined && m.transform !== null) ? m.transform : 0,
                                disabled: m.disabled,
                                availableModes: modes.includes(current) ? modes : [current].concat(modes),
                                currentMode: current,
                                mirrorOf: m.mirrorOf || "none",
                                bitDepth: (m.currentFormat && m.currentFormat.indexOf("2101010") !== -1) ? 10 : 8,
                                colorManagementPreset: m.colorManagementPreset || "srgb",
                                sdrBrightness: m.sdrBrightness !== undefined ? m.sdrBrightness : 1.0,
                                sdrSaturation: m.sdrSaturation !== undefined ? m.sdrSaturation : 1.0,
                                vrr: m.vrr ? 1 : 0
                            };
                    });
                } catch (e) {
                    console.log("[MonitorConfigOption] Error:", e);
                }
            }
        }
    }

    Process {
        id: applyProc
    }
    Process {
        id: saveProc
        onRunningChanged: if (!running) {
            delayFetchTimer.restart();
        }
    }
    Process {
        id: reloadProc
        command: ["hyprctl", "reload"]
    }

    Process {
        id: profilesProc
        command: ["hyprmon", "-list-profiles"]
        stdout: StdioCollector {
            onStreamFinished: {
                try {
                    let lines = text.trim().split("\n").filter(l => l.length > 0);
                    let plist = lines.map(line => {
                        let isA = line.endsWith(" *");
                        let name = isA ? line.substring(0, line.length - 2) : line;
                        return {
                            name: name,
                            isActive: isA
                        };
                    }).filter(p => p.name !== "__quickshell_live__");
                    root.profiles = plist;
                } catch (e) {
                    console.log("[MonitorConfigOption] Error profiles:", e);
                }
            }
        }
    }

    Timer {
        id: delayFetchTimer
        interval: 200
        repeat: false
        onTriggered: {
            fetchProc.running = true;
            reloadProfiles();
        }
    }

    Process {
        id: applyProfileProc
        onRunningChanged: if (!running) {
            delayFetchTimer.restart();
        }
    }

    Process {
        id: deleteProfileProc
        onRunningChanged: if (!running) {
            reloadProfiles();
        }
    }

    function reloadFromHyprland() {
        Quickshell.execDetached(["hyprctl", "reload"]);
        // delay fetching so hyprctl reload has time to apply
        delayFetchTimer.restart();
    }

    function buildHardwareId(m) {
        const make = (m && m.make ? String(m.make) : "").trim();
        const model = (m && m.model ? String(m.model) : "").trim();
        const serial = (m && m.serial ? String(m.serial) : "").trim();
        if (!make && !model)
            return "";
        return serial ? `${make}/${model}/${serial}` : `${make}/${model}`;
    }

    function buildProfileJson(name) {
        const profile = {
            name: name,
            monitors: root.monitors.filter(m => m.name !== PhoneScreenService.headlessName).map(m => {
                const hardwareId = buildHardwareId(m);
                const entry = {
                    name: m.name,
                    make: m.make || "",
                    model: m.model || m.description || "",
                    serial: m.serial || "",
                    PxW: m.width,
                    PxH: m.height,
                    Hz: m.refreshRate,
                    Scale: m.scale,
                    X: m.x,
                    Y: m.y,
                    Active: !m.disabled,
                    BitDepth: m.bitDepth || 8,
                    ColorMode: m.colorManagementPreset || "srgb",
                    SDRBrightness: m.sdrBrightness !== undefined ? m.sdrBrightness : 1.0,
                    SDRSaturation: m.sdrSaturation !== undefined ? m.sdrSaturation : 1.0,
                    VRR: m.vrr || 0,
                    Transform: m.transform || 0,
                    IsMirrored: m.mirrorOf && m.mirrorOf !== "none",
                    MirrorSource: m.mirrorOf && m.mirrorOf !== "none" ? m.mirrorOf : ""
                };
                if (hardwareId)
                    entry.hardware_id = hardwareId;
                return entry;
            }),
            created_at: new Date().toISOString(),
            updated_at: new Date().toISOString()
        };
        return JSON.stringify(profile, null, 2);
    }

    function saveToHyprland() {
        if (saveToHyprlandProc.running)
            return;
        if (root.monitors.length === 0 || root.monitors.some(m => !m.name))
            return;

        const activeCount = root.monitors.filter(m => m && !m.disabled).length;
        if (activeCount === 0) {
            console.warn("[MonitorConfigOption] Blocked saving profile with no active monitors");
            return;
        }

        const liveJson = buildProfileJson("__quickshell_live__");
        const defaultJson = buildProfileJson("default");

        saveToHyprlandProc.command = [
            "bash",
            "-c",
            "mkdir -p ~/.config/hyprmon/profiles && printf '%s\\n' \"$1\" > ~/.config/hyprmon/profiles/__quickshell_live__.json && printf '%s\\n' \"$2\" > ~/.config/hyprmon/profiles/default.json && hyprmon -profile default && python3 \"$3\" && { mkdir -p ~/.config/hypr/hyprmon_backups && mv ~/.config/hypr/*.bak.* ~/.config/hypr/hyprmon_backups/ 2>/dev/null || true; ls -t ~/.config/hypr/hyprmon_backups/*.bak.* 2>/dev/null | tail -n +21 | xargs rm -f 2>/dev/null || true; } && notify-send 'Monitors' 'Saved permanently to Hyprland via Hyprmon!' -t 3000",
            "--",
            liveJson,
            defaultJson,
            root.hyprmonDescScript
        ];
        saveToHyprlandProc.running = true;
    }

    Process {
        id: saveToHyprlandProc
        onRunningChanged: if (!running) {
            reloadProfiles();
            delayFetchTimer.restart();
        }
    }

    Process {
        id: saveProfileProc
        onRunningChanged: if (!running) {
            reloadProfiles();
        }
    }
}
