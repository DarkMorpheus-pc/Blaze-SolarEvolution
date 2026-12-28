pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io

Singleton {
    id: root

    readonly property bool isNiri: Boolean(Quickshell.env("NIRI_SOCKET")) || (Quickshell.env("XDG_CURRENT_DESKTOP") ?? "").toLowerCase().includes("niri")
    property var workspaces: []
    property int activeWsId: 1
    property var windows: []
    property var activeWindow: null
    property var occupied: ({})
    readonly property string focusedOutput: {
        const ws = root.workspaces.find(w => w.is_focused);
        if (ws?.output)
            return ws.output;
        const win = root.activeWindow;
        if (win?.workspace_id !== null && win?.workspace_id !== undefined) {
            const wws = root.workspaces.find(w => w.id === win.workspace_id);
            if (wws?.output)
                return wws.output;
        }
        return "";
    }
    property var keyboardLayouts: []
    property int keyboardLayoutIndex: 0
    readonly property string kbLayout: {
        const name = String(keyboardLayouts?.[keyboardLayoutIndex] ?? "").trim();
        if (!name)
            return "??";
        const low = name.toLowerCase();
        if (low.startsWith("turkish") || low.startsWith("türkçe"))
            return "tr";
        if (low.startsWith("english (us)") || low === "english")
            return "us";
        if (low.startsWith("english (uk)"))
            return "gb";
        return name.slice(0, 2).toLowerCase();
    }

    function switchKeyboardLayout(target): void {
        if (!isNiri)
            return;
        Quickshell.execDetached(["niri", "msg", "action", "switch-layout", String(target ?? "next")]);
    }

    function focusWorkspace(idx: int): void {
        if (!isNiri)
            return;
        Quickshell.execDetached(["niri", "msg", "action", "focus-workspace", idx.toString()]);
    }

    function focusWorkspaceUp(): void {
        if (!isNiri)
            return;
        Quickshell.execDetached(["niri", "msg", "action", "focus-workspace-up"]);
    }

    function focusWorkspaceDown(): void {
        if (!isNiri)
            return;
        Quickshell.execDetached(["niri", "msg", "action", "focus-workspace-down"]);
    }

    function _updateState(): void {
        const occ = {};

        // Track occupancy from windows
        for (const win of root.windows) {
            if (win.workspace_id) {
                const wsObj = root.workspaces.find(w => w.id === win.workspace_id);
                const wsNum = wsObj?.idx ?? win.workspace_id;
                occ[wsNum] = true;
            }
        }

        // Also track occupancy and focus from workspaces array
        for (let i = 0; i < root.workspaces.length; i++) {
            const ws = root.workspaces[i];
            const wsNum = ws.idx ?? (i + 1);
            if (ws.active_window_id !== null && ws.active_window_id !== undefined)
                occ[wsNum] = true;
            if (ws.is_focused)
                root.activeWsId = wsNum;
        }

        root.occupied = occ;
        root.activeWindow = root.windows.find(w => w.is_focused) ?? null;
    }

    Process {
        id: eventStream

        command: ["niri", "msg", "-j", "event-stream"]
        running: root.isNiri

        stdout: SplitParser {
            splitMarker: "\n"
            onRead: line => {
                if (!line)
                    return;
                let event;
                try {
                    event = JSON.parse(line);
                } catch (e) {
                    return;
                }

                if (event.WorkspacesChanged) {
                    root.workspaces = event.WorkspacesChanged.workspaces;
                    root._updateState();
                } else if (event.WorkspaceActivated) {
                    const actId = event.WorkspaceActivated.id;
                    const focused = event.WorkspaceActivated.focused !== false;
                    const targetWs = root.workspaces.find(w => w.id === actId);
                    const targetOutput = targetWs?.output;
                    if (root.workspaces.length > 0) {
                        root.workspaces = root.workspaces.map(w => {
                            const sameOutput = targetOutput !== undefined && w.output === targetOutput;
                            const isTarget = w.id === actId;
                            return Object.assign({}, w, {
                                is_focused: focused ? isTarget : w.is_focused,
                                is_active: isTarget ? true : (sameOutput ? false : w.is_active)
                            });
                        });
                    }
                    if (targetWs?.idx)
                        root.activeWsId = targetWs.idx;
                    else if (actId)
                        root.activeWsId = actId;
                    root._updateState();
                } else if (event.WindowsChanged) {
                    root.windows = event.WindowsChanged.windows;
                    root._updateState();
                } else if (event.WindowOpenedOrChanged) {
                    const w = event.WindowOpenedOrChanged.window;
                    const updated = root.windows
                        .filter(win => win.id !== w.id)
                        .map(win => w.is_focused ? Object.assign({}, win, { is_focused: false }) : win);
                    updated.push(w);
                    root.windows = updated;
                    root._updateState();
                } else if (event.WindowClosed) {
                    root.windows = root.windows.filter(win => win.id !== event.WindowClosed.id);
                    root._updateState();
                } else if (event.WindowFocusChanged) {
                    const fid = event.WindowFocusChanged.id;
                    root.windows = root.windows.map(win => Object.assign({}, win, { is_focused: win.id === fid }));
                    root._updateState();
                } else if (event.KeyboardLayoutsChanged) {
                    const kl = event.KeyboardLayoutsChanged.keyboard_layouts;
                    root.keyboardLayouts = kl?.names ?? [];
                    root.keyboardLayoutIndex = kl?.current_idx ?? 0;
                } else if (event.KeyboardLayoutSwitched) {
                    root.keyboardLayoutIndex = event.KeyboardLayoutSwitched.idx ?? 0;
                }
            }
        }

        onExited: if (root.isNiri) restartTimer.start()
    }

    Timer {
        id: restartTimer

        interval: 1000
        onTriggered: if (root.isNiri) eventStream.running = true
    }
}
