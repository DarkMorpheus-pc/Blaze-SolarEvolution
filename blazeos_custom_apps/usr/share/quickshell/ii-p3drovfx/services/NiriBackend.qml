pragma ComponentBehavior: Bound
import QtQuick
import Quickshell
import Quickshell.Io

Scope {
    id: root
    property var windowList: []
    property var workspaces: []
    property var workspaceById: ({})
    property var activeWorkspace: null
    property var monitors: []
    property var focusedMonitor: null

    function _runAction(args) {
        Quickshell.execDetached(["niri", "msg", "action"].concat(args));
    }

    function switchWorkspaceRelative(direction) {
        _runAction([direction === "next" ? "focus-workspace-down" : "focus-workspace-up"]);
    }

    function normalizeWindow(w) {
        const wsRaw = root.workspaceById?.[w.workspace_id];
        const wsIdx = wsRaw?.idx ?? w.workspace_id ?? 1;
        const monName = wsRaw?.output ?? "";
        const monObj = root.monitors.find(m => m.name === monName);
        const pos = w.layout?.pos_in_scrolling_layout ?? w.layout?.tile_pos_in_workspace_view ?? [0, 0];
        const sz = w.layout?.window_size ?? [0, 0];
        const width = sz[0] ?? 0;
        const height = sz[1] ?? 0;
        const monW = monObj?.width ?? 0;
        const monH = monObj?.height ?? 0;
        const isFullscreen = monW > 0 && monH > 0 && width >= monW && height >= monH;
        return {
            id: String(w.id),
            address: String(w.id),
            pid: w.pid ?? 0,
            title: w.title ?? "",
            appId: w.app_id ?? "",
            class: w.app_id ?? "",
            initialClass: w.app_id ?? "",
            workspaceId: wsIdx,
            rawWorkspaceId: w.workspace_id,
            workspace: {
                id: wsIdx,
                name: String(wsIdx)
            },
            monitor: monObj?.id ?? 0,
            monitorName: monName,
            floating: w.is_floating ?? false,
            pinned: false,
            focused: w.is_focused ?? false,
            at: [pos[0] ?? 0, pos[1] ?? 0],
            size: [width, height],
            width: width,
            height: height,
            fullscreen: isFullscreen
        };
    }

    function focusWindow(id) {
        if (id === undefined || id === null || String(id).length === 0)
            return;
        _runAction(["focus-window", "--id", String(id)]);
    }
    function closeWindow(id) {
        if (id === undefined || id === null || String(id).length === 0)
            return;
        _runAction(["close-window", "--id", String(id)]);
    }
    function switchWorkspace(id) {
        if (id === undefined || id === null || String(id).length === 0)
            return;
        _runAction(["focus-workspace", String(id)]);
    }
    function moveWindowToWorkspace(id, wsId) {
        if (wsId === undefined || wsId === null)
            return;
        if (id !== undefined && id !== null && String(id).length > 0)
            _runAction(["move-window-to-workspace", "--window-id", String(id), "--focus=false", String(wsId)]);
        else
            _runAction(["move-window-to-workspace", "--focus=false", String(wsId)]);
    }
    function toggleFloating(id) {
        if (id !== undefined && id !== null && String(id).length > 0)
            _runAction(["toggle-window-floating", "--id", String(id)]);
        else
            _runAction(["toggle-window-floating"]);
    }
    function toggleFullscreen(id) {
        if (id !== undefined && id !== null && String(id).length > 0)
            _runAction(["fullscreen-window", "--id", String(id)]);
        else
            _runAction(["fullscreen-window"]);
    }
    function toggleMaximize(id) {
        if (id !== undefined && id !== null && String(id).length > 0)
            _runAction(["focus-window", "--id", String(id)]);
        _runAction(["maximize-column"]);
    }
    function moveWindowDirection(dir, id) {
        if (id !== undefined && id !== null && String(id).length > 0)
            _runAction(["focus-window", "--id", String(id)]);
        const map = {
            "l": "move-column-left",
            "left": "move-column-left",
            "r": "move-column-right",
            "right": "move-column-right",
            "u": "move-window-up",
            "up": "move-window-up",
            "d": "move-window-down",
            "down": "move-window-down"
        };
        const act = map[String(dir ?? "").toLowerCase()];
        if (act)
            _runAction([act]);
    }
    function moveWindowToMonitor(dir, id) {
        if (id !== undefined && id !== null && String(id).length > 0)
            _runAction(["focus-window", "--id", String(id)]);
        const d = String(dir ?? "").toLowerCase();
        _runAction([d === "l" || d === "left" ? "move-window-to-monitor-left" : "move-window-to-monitor-right"]);
    }
    function focusMonitor(name) {
        if (!name)
            return;
        _runAction(["focus-monitor", String(name)]);
    }
    function switchKeyboardLayout(target) {
        const t = String(target ?? "next").trim();
        _runAction(["switch-layout", t.length > 0 ? t : "next"]);
    }
    function screenshot(mode) {
        const m = String(mode ?? "region").toLowerCase();
        if (m === "screen")
            _runAction(["screenshot-screen"]);
        else if (m === "window")
            _runAction(["screenshot-window"]);
        else
            _runAction(["screenshot"]);
    }

    function monitorFor(screen) {
        if (!screen) return null;
        return root.monitors.find(m => m.name === screen.name) ?? null;
    }

    function activeWorkspaceForMonitor(monitorName) {
        if (!monitorName) return null;
        return root.workspaces.find(ws => ws.output === monitorName && ws.is_active) ?? null;
    }

    function biggestWindowForWorkspace(wsId) {
        const wins = root.windowList.filter(w => (w.workspace?.id ?? w.workspaceId) === wsId);
        if (wins.length === 0) return null;
        return wins.reduce((a, b) => (a.width * a.height >= b.width * b.height ? a : b));
    }

    function fullscreenOnMonitor(monitorName) {
        const mon = root.monitors.find(m => m.name === monitorName);
        if (!mon || !mon.logical) return false;
        const ws = root.workspaces.find(w => w.output === monitorName && w.is_active);
        if (!ws) return false;
        const targetId = ws.idx ?? ws.id;
        return root.windowList.some(w => (w.workspace?.id ?? w.workspaceId) === targetId
            && w.width >= mon.logical.width
            && w.height >= mon.logical.height);
    }

    function monitorGeometry(screen) {
        const m = root.monitors.find(mm => mm.name === screen?.name);
        if (!m || !m.logical) return { x: 0, y: 0, scale: 1 };
        return { x: m.logical.x, y: m.logical.y, scale: m.logical.scale };
    }

    property var _rawWindows: []
    function _rebuildNormalizedWindows() {
        root.windowList = (root._rawWindows ?? []).map(root.normalizeWindow);
    }

    function _applyRawWorkspaces(raw) {
        let byRawId = {};
        const normalized = (raw ?? []).map(ws => {
            const logicalId = ws.idx ?? ws.id;
            const entry = {
                id: logicalId,
                rawId: ws.id,
                idx: ws.idx ?? ws.id,
                name: ws.name ?? String(logicalId),
                output: ws.output ?? "",
                monitor: ws.output ?? "",
                is_active: !!ws.is_active,
                is_focused: !!ws.is_focused,
                active: !!ws.is_active,
                tiledLayout: "scrolling"
            };
            byRawId[ws.id] = entry;
            return entry;
        });
        root.workspaces = normalized;
        root.workspaceById = byRawId;
        root.activeWorkspace = normalized.find(ws => ws.is_focused) ?? normalized.find(ws => ws.is_active) ?? null;
        root._syncMonitorActiveWorkspaces();
        root._rebuildNormalizedWindows();
    }

    function _handleEventLine(line) {
        const trimmed = line.trim();
        if (trimmed.length === 0)
            return;
        let ev;
        try {
            ev = JSON.parse(trimmed);
        } catch (e) {
            return;
        }
        if (ev.WorkspacesChanged) {
            root._applyRawWorkspaces(ev.WorkspacesChanged.workspaces ?? []);
        } else if (ev.WorkspaceActivated) {
            const actId = ev.WorkspaceActivated.id;
            const focused = !!ev.WorkspaceActivated.focused;
            const targetWs = root.workspaceById?.[actId];
            const targetOut = targetWs?.output ?? "";
            let byRawId = {};
            const updated = (root.workspaces ?? []).map(ws => {
                const copy = Object.assign({}, ws);
                if (targetOut && copy.output === targetOut)
                    copy.is_active = (copy.rawId === actId);
                if (focused)
                    copy.is_focused = (copy.rawId === actId);
                copy.active = copy.is_active;
                byRawId[copy.rawId] = copy;
                return copy;
            });
            root.workspaces = updated;
            root.workspaceById = byRawId;
            root.activeWorkspace = updated.find(ws => ws.is_focused) ?? updated.find(ws => ws.is_active) ?? null;
            root._syncMonitorActiveWorkspaces();
        } else if (ev.WindowsChanged) {
            root._rawWindows = ev.WindowsChanged.windows ?? [];
            root._rebuildNormalizedWindows();
        } else if (ev.WindowOpenedOrChanged) {
            const w = ev.WindowOpenedOrChanged.window;
            if (!w) return;
            const list = (root._rawWindows ?? []).slice();
            const idx = list.findIndex(item => item.id === w.id);
            if (w.is_focused) {
                for (let i = 0; i < list.length; i++)
                    if (list[i].is_focused)
                        list[i] = Object.assign({}, list[i], { is_focused: false });
            }
            if (idx >= 0) list[idx] = w;
            else list.push(w);
            root._rawWindows = list;
            root._rebuildNormalizedWindows();
        } else if (ev.WindowClosed) {
            const cid = ev.WindowClosed.id;
            root._rawWindows = (root._rawWindows ?? []).filter(item => item.id !== cid);
            root._rebuildNormalizedWindows();
        } else if (ev.WindowFocusChanged) {
            const fid = ev.WindowFocusChanged.id;
            root._rawWindows = (root._rawWindows ?? []).map(item =>
                Object.assign({}, item, { is_focused: item.id === fid })
            );
            root._rebuildNormalizedWindows();
        } else if (ev.WindowLayoutsChanged) {
            const changes = ev.WindowLayoutsChanged.changes ?? [];
            if (changes.length > 0) {
                const map = {};
                for (const pair of changes) {
                    if (Array.isArray(pair) && pair.length >= 2)
                        map[pair[0]] = pair[1];
                }
                root._rawWindows = (root._rawWindows ?? []).map(item =>
                    map[item.id] ? Object.assign({}, item, { layout: map[item.id] }) : item
                );
                root._rebuildNormalizedWindows();
            }
        } else if (ev.ConfigLoaded) {
            getOutputs.running = true;
        }
    }

    function updateAll() {
        getOutputs.running = true;
    }

    Component.onCompleted: {
        getOutputs.running = true;
        eventStream.running = true;
    }

    function _syncMonitorActiveWorkspaces() {
        if (!root.monitors || root.monitors.length === 0)
            return;
        const updated = root.monitors.map(m => {
            const activeWs = root.workspaces.find(ws => ws.output === m.name && ws.is_active);
            const copy = Object.assign({}, m);
            copy.activeWorkspace = activeWs ? { id: activeWs.id, name: activeWs.name } : m.activeWorkspace;
            return copy;
        });
        root.monitors = updated;
        root.focusedMonitor = root.monitors.find(m => root.workspaces.find(ws => ws.output === m.name && ws.is_focused)) ?? root.monitors[0] ?? null;
    }

    Process {
        id: getOutputs
        command: ["niri", "msg", "-j", "outputs"]
        stdout: StdioCollector {
            onStreamFinished: {
                try {
                    const raw = JSON.parse(text);
                    const names = Object.keys(raw);
                    root.monitors = names.map((name, idx) => {
                        const o = raw[name];
                        const activeWs = root.workspaces.find(ws => ws.output === name && ws.is_active);
                        return {
                            id: idx,
                            name: name,
                            make: o.make ?? "",
                            model: o.model ?? "",
                            width: o.logical?.width ?? 1920,
                            height: o.logical?.height ?? 1080,
                            scale: o.logical?.scale ?? 1,
                            current_mode: o.current_mode,
                            modes: o.modes,
                            logical: o.logical,
                            activeWorkspace: activeWs ? { id: activeWs.id, name: activeWs.name } : { id: 1, name: "1" },
                            specialWorkspace: { id: 0, name: "" }
                        };
                    });
                    root.focusedMonitor = root.monitors.find(m => root.workspaces.find(ws => ws.output === m.name && ws.is_focused)) ?? root.monitors[0] ?? null;
                } catch (e) { console.log("[NiriBackend] outputs parse error: " + e) }
            }
        }
    }

    Process {
        id: eventStream
        command: ["niri", "msg", "-j", "event-stream"]
        stdout: SplitParser {
            splitMarker: "\n"
            onRead: (line) => root._handleEventLine(line)
        }
        onExited: restartTimer.restart()
    }
    Timer { id: restartTimer; interval: 1000; onTriggered: eventStream.running = true }
}
