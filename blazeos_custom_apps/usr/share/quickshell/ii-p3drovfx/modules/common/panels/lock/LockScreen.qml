pragma ComponentBehavior: Bound
import qs
import qs.services
import qs.modules.common
import qs.modules.common.functions
import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Wayland
import Quickshell.Hyprland

import Qt5Compat.GraphicalEffects

Scope {
    id: root

    // Ensure Idle service is always loaded so the idle inhibitor works in both panel families
    // (e.g. even when "Keep right sidebar loaded" is off in ii).
    Item {
        id: idleServiceAnchor
        property bool _ensureIdleLoaded: Idle.inhibit
    }

    required property Component lockSurface
    property alias context: lockContext
    property Component sessionLockSurface: WlSessionLockSurface {
        id: sessionLockSurface
        color: WM.compositor === "niri" ? (Appearance.colors.colLayer0Base ?? "#080b12") : "transparent"

        // Niri enforces strict ext-session-lock-v1 (no Hyprland session_lock_xray),
        // hiding all layer-shell surfaces underneath and painting solid red behind
        // transparent lock surfaces. Render the synced wallpaper and clock directly
        // inside WlSessionLockSurface when running on Niri.
        Loader {
            id: niriLockBackdropLoader
            anchors.fill: parent
            active: WM.compositor === "niri" && (lockSurfaceLoader.wasLockedOnce || GlobalStates.screenLocked)
            sourceComponent: Item {
                id: niriLockBackdrop
                anchors.fill: parent
                readonly property bool isAod: GlobalStates.screenLocked
                    && (Config.options?.oledSaver?.enable ?? true)
                    && (sessionLockSurface.screen?.name ?? "") !== ""
                    && GlobalStates.oledSaverMonitors.includes(sessionLockSurface.screen.name)
                readonly property string rawWallpaperPath: {
                    const useSep = Boolean(Config.options?.lock?.useSeparateWallpaper);
                    const lockWp = String(Config.options?.background?.lockscreenWallpaperPath ?? "").trim();
                    const deskWp = String(Config.options?.background?.wallpaperPath ?? "").trim();
                    const chosen = (useSep && lockWp.length > 0) ? lockWp : (deskWp.length > 0 ? deskWp : lockWp);
                    return FileUtils.trimFileProtocol(chosen);
                }
                readonly property string wallpaperUrl: rawWallpaperPath.length > 0 ? ("file://" + rawWallpaperPath) : ""
                property string pixelClockStyle: "classic"
                property string pixelClockCustomFont: ""
                property bool superWpActive: false
                property string superWpFramePath: ""
                property bool superWpDisableBlur: true

                function normalizePixelClockStyle(raw) {
                    const s = (raw || "classic").toString().trim().toLowerCase();
                    if (s === "dynamic" || s === "small" || s === "overlap" || s === "inflate" || s === "puff" || s === "liquid" || s === "frosted")
                        return s;
                    return "classic";
                }

                readonly property string solarStateDir: {
                    const xdg = (Quickshell.env("XDG_STATE_HOME") || "").trim();
                    if (xdg.length > 0)
                        return xdg + "/solar";
                    return (Quickshell.env("HOME") || "") + "/.local/state/solar";
                }

                readonly property string solarRuntimeDir: {
                    const xdg = (Quickshell.env("XDG_RUNTIME_DIR") || "").trim();
                    return (xdg.length > 0 ? xdg : "/run/user/1000") + "/solar";
                }

                FileView {
                    id: superWpLockStateView
                    path: niriLockBackdrop.solarRuntimeDir + "/superwallpaper-lock.json"
                    watchChanges: true
                    blockLoading: true
                    printErrors: false
                    onFileChanged: reload()
                    onLoaded: {
                        try {
                            const parsed = JSON.parse(text());
                            if (parsed && typeof parsed === "object" && parsed.active === true && typeof parsed.frame_path === "string" && parsed.frame_path.trim().length > 0) {
                                niriLockBackdrop.superWpActive = true;
                                niriLockBackdrop.superWpFramePath = parsed.frame_path.trim();
                                niriLockBackdrop.superWpDisableBlur = parsed.disable_blur !== false;
                            } else {
                                niriLockBackdrop.superWpActive = false;
                                niriLockBackdrop.superWpFramePath = "";
                                niriLockBackdrop.superWpDisableBlur = false;
                            }
                        } catch (e) {
                            niriLockBackdrop.superWpActive = false;
                            niriLockBackdrop.superWpFramePath = "";
                            niriLockBackdrop.superWpDisableBlur = false;
                        }
                    }
                    onLoadFailed: {
                        niriLockBackdrop.superWpActive = false;
                        niriLockBackdrop.superWpFramePath = "";
                        niriLockBackdrop.superWpDisableBlur = false;
                    }
                }

                // niriLockBackdropLoader stays alive after the first lock; force a fresh read
                // on every subsequent lock because atomic_write replaces the inode.
                Connections {
                    target: GlobalStates
                    function onScreenLockedChanged() {
                        if (GlobalStates.screenLocked)
                            superWpLockStateView.reload();
                    }
                }

                FileView {
                    id: lockClockStateView
                    path: niriLockBackdrop.solarStateDir + "/lock_clock.json"
                    watchChanges: true
                    onFileChanged: reload()
                    onLoaded: {
                        try {
                            const parsed = JSON.parse(text());
                            if (parsed && typeof parsed === "object") {
                                if (typeof parsed.style === "string")
                                    niriLockBackdrop.pixelClockStyle = niriLockBackdrop.normalizePixelClockStyle(parsed.style);
                                if (typeof parsed.customFont === "string")
                                    niriLockBackdrop.pixelClockCustomFont = parsed.customFont.trim();
                            }
                        } catch (e) {
                            niriLockBackdrop.pixelClockStyle = "classic";
                        }
                    }
                }

                Rectangle {
                    anchors.fill: parent
                    color: Appearance.colors.colLayer0Base ?? "#080b12"
                }

                Image {
                    id: niriLockBgImage
                    anchors.fill: parent
                    source: (niriLockBackdrop.superWpActive && niriLockBackdrop.superWpFramePath.length > 0)
                        ? ("file://" + niriLockBackdrop.superWpFramePath)
                        : niriLockBackdrop.wallpaperUrl
                    fillMode: Image.PreserveAspectCrop
                    asynchronous: false
                    cache: !niriLockBackdrop.superWpActive
                    smooth: true
                    visible: status === Image.Ready && !niriLockBackdrop.isAod
                }

                FastBlur {
                    anchors.fill: parent
                    source: niriLockBgImage
                    radius: Math.max(0, Math.min(64, Math.round(Config.options?.lock?.blur?.radius ?? 24)))
                    visible: niriLockBgImage.status === Image.Ready
                        && (Config.options?.lock?.blur?.enable ?? false)
                        && !niriLockBackdrop.isAod
                        && !(niriLockBackdrop.superWpActive && niriLockBackdrop.superWpDisableBlur)
                }

                Rectangle {
                    anchors.fill: parent
                    color: niriLockBackdrop.isAod
                        ? "#000000"
                        : (niriLockBackdrop.superWpActive ? Qt.rgba(0, 0, 0, 0.08) : Qt.rgba(0, 0, 0, 0.28))
                }

                Column {
                    anchors.horizontalCenter: parent.horizontalCenter
                    anchors.top: parent.top
                    anchors.topMargin: niriLockBackdrop.pixelClockStyle === "classic"
                        ? Math.round(parent.height * 0.14)
                        : Math.round(parent.height * 0.10)
                    spacing: 8
                    visible: !niriLockBackdrop.isAod

                    Loader {
                        id: iiPixelClockLoader
                        anchors.horizontalCenter: parent.horizontalCenter
                        active: niriLockBackdrop.pixelClockStyle !== "classic"
                        visible: active && status === Loader.Ready
                        source: "file:///usr/share/blazeos/clock-styles/BlazeClockFace.qml"
                        onLoaded: {
                            if (!item) return;
                            item.clockStyle = Qt.binding(() => niriLockBackdrop.pixelClockStyle);
                            item.hoursText = Qt.binding(() => DateTime.hours);
                            item.minutesText = Qt.binding(() => DateTime.minutes);
                            item.amPmText = Qt.binding(() => DateTime.use12HourClock
                                ? (DateTime.clock.date.getHours() >= 12 ? "PM" : "AM")
                                : "");
                            item.accentColor = Qt.binding(() => Appearance.colors.colPrimary ?? "#38BDF8");
                            item.aodMode = Qt.binding(() => niriLockBackdrop.isAod);
                            item.customFontPath = Qt.binding(() => niriLockBackdrop.pixelClockCustomFont);
                            item.backdropSourceItem = niriLockBgImage;
                            item.pixelScale = Qt.binding(() => {
                                const base = Math.max(0.70, Math.min(1.15, sessionLockSurface.height / 1080.0));
                                return (niriLockBackdrop.pixelClockStyle === "small" || niriLockBackdrop.pixelClockStyle === "liquid" || niriLockBackdrop.pixelClockStyle === "frosted") ? base : base * 0.88;
                            });
                        }
                    }

                    Text {
                        anchors.horizontalCenter: parent.horizontalCenter
                        visible: niriLockBackdrop.pixelClockStyle === "classic" || iiPixelClockLoader.status !== Loader.Ready
                        text: DateTime.time
                        font.family: Appearance.font.family.expressive ?? Appearance.font.family.main
                        font.pixelSize: Math.max(72, Math.round(sessionLockSurface.height * 0.115))
                        font.weight: Font.Bold
                        color: "#FFFFFF"
                        style: Text.Raised
                        styleColor: Qt.rgba(0, 0, 0, 0.45)
                        renderType: Text.CurveRendering
                        antialiasing: true
                    }

                    Text {
                        anchors.horizontalCenter: parent.horizontalCenter
                        text: DateTime.collapsedCalendarFormat
                        font.family: Appearance.font.family.main
                        font.pixelSize: Math.max(18, Math.round(sessionLockSurface.height * 0.024))
                        font.weight: Font.Medium
                        color: Qt.rgba(1, 1, 1, 0.9)
                        style: Text.Raised
                        styleColor: Qt.rgba(0, 0, 0, 0.45)
                    }
                }
            }
        }

        Loader {
            id: lockSurfaceLoader
            property bool wasLockedOnce: false
            active: wasLockedOnce || GlobalStates.screenLocked
            onActiveChanged: {
                if (active) wasLockedOnce = true;
            }
            visible: GlobalStates.screenLocked || opacity > 0.01
            anchors.fill: parent
            opacity: GlobalStates.screenLocked ? 1 : 0
            Behavior on opacity {
                animation: Appearance.animation.elementMoveFast.numberAnimation.createObject(this)
            }
            sourceComponent: root.lockSurface

            // The surface's own screen, for surfaces that ask (the ii lock keys its
            // Always On Display on it).
            Binding {
                target: lockSurfaceLoader.item !== null && lockSurfaceLoader.item.screenName !== undefined ? lockSurfaceLoader.item : null
                property: "screenName"
                value: sessionLockSurface.screen?.name ?? ""
            }
        }

        // Privacy shade: opaque cover shown *instantly* when locking for sleep, so the last
        // frame presented before suspend never shows the desktop mid-transition. Hidden again
        // (with a fade) on wake via the `lockFocus` hook, or on unlock as a fallback.
        Rectangle {
            anchors.fill: parent
            color: Appearance.colors.colLayer0Base
            visible: opacity > 0.01
            opacity: root.sleepShade ? 1 : 0
            Behavior on opacity {
                enabled: !root.sleepShade // instant on, animated off
                animation: Appearance.animation.elementMoveFast.numberAnimation.createObject(this)
            }
        }
    }

    // True between `lock sleep` (hypridle before_sleep_cmd) and wake/unlock
    property bool sleepShade: false
    function clearSleepShade(reason: string): void {
        if (!root.sleepShade)
            return;
        console.info(`[Lock] sleep shade lowered: ${reason}`);
        root.sleepShade = false;
    }

    // The wake hook is a compositor round trip that can go missing, and a shade left up is a
    // black screen over a lock that still takes input. Timers stop while the system sleeps and
    // the wall clock does not, so a tick that finds it far ahead means we just woke up.
    Timer {
        id: resumeWatch
        property real lastTick: 0
        interval: 1000
        repeat: true
        running: root.sleepShade
        onRunningChanged: lastTick = Date.now()
        onTriggered: {
            const now = Date.now();
            if (now - lastTick > 4000)
                root.clearSleepShade(`resume detected (${Math.round((now - lastTick) / 1000)} s gap)`);
            lastTick = now;
        }
    }

    // Second privacy shade, on the Overlay layer. The lock surface's first buffer can come in at
    // scale 1 on fractionally scaled outputs, covering only part of the screen; with
    // misc:session_lock_xray on (needed to show the background layer under the lock surface)
    // the live desktop would show through the rest. This window is mapped at the right scale
    // and is what xray reveals instead.
    Variants {
        id: shadeVariants
        model: Quickshell.screens
        PanelWindow {
            id: shadeWindow
            required property ShellScreen modelData
            screen: modelData
            visible: root.sleepShade || shadeRect.opacity > 0.01
            onBackingWindowVisibleChanged: root.tryCompleteSleepLock()
            color: "transparent"
            exclusionMode: ExclusionMode.Ignore
            WlrLayershell.layer: WlrLayer.Overlay
            WlrLayershell.namespace: "quickshell:sleepShade"
            WlrLayershell.keyboardFocus: WlrKeyboardFocus.None
            anchors {
                top: true
                bottom: true
                left: true
                right: true
            }
            mask: Region {}

            Rectangle {
                id: shadeRect
                anchors.fill: parent
                color: Appearance.colors.colLayer0Base
                opacity: root.sleepShade ? 1 : 0
                Behavior on opacity {
                    enabled: !root.sleepShade
                    animation: Appearance.animation.elementMoveFast.numberAnimation.createObject(this)
                }
            }
        }
    }

    Process {
        id: unlockKeyringProc
        onExited: (exitCode, exitStatus) => {
            KeyringStorage.fetchKeyringData();
        }
    }
    function unlockKeyring() {
        unlockKeyringProc.exec({
            environment: ({
                    "UNLOCK_PASSWORD": lockContext._remotePassword.length > 0 ? lockContext._remotePassword : lockContext.currentText
                }),
            command: ["bash", "-c", Quickshell.shellPath("scripts/keyring/unlock.sh")]
        });
    }

    // This stores all the information shared between the lock surfaces on each screen.
    // https://github.com/quickshell-mirror/quickshell-examples/tree/master/lockscreen
    LockContext {
        id: lockContext

        // Typing means the screen is awake, whatever happened to the wake hook
        onCurrentTextChanged: {
            if (lockContext.currentText.length > 0)
                root.clearSleepShade("typing");
        }

        Connections {
            target: GlobalStates
            function onScreenLockedChanged() {
                if (GlobalStates.screenLocked) {
                    if (GlobalStates.overlayOpen) {
                        GlobalStates.overlayOpen = false;
                    }
                    lockContext.reset();
                    lockContext.tryFingerUnlock();
                }
            }
        }

        onUnlocked: targetAction => {
            // Perform the target action if it's not just unlocking
            if (targetAction == LockContext.ActionEnum.Poweroff) {
                Session.poweroff();
                return;
            } else if (targetAction == LockContext.ActionEnum.Reboot) {
                Session.reboot();
                return;
            }

            // Unlock the keyring if configured to do so
            if (Config.options.lock.security.unlockKeyring)
                root.unlockKeyring(); // Async

            // Unlock the screen before exiting, or the compositor will display a
            // fallback lock you can't interact with.
            // Suppress workspace numbers before screenLocked changes so the
            // temporary lock workspace ID cannot flash during unlock.
            GlobalStates.workspaceRestoreInProgress = true;
            GlobalStates.screenLocked = false;
            root.clearSleepShade("unlock");

            // Reset
            lockContext.reset();

            // Post-unlock actions
            if (lockContext.alsoInhibitIdle) {
                lockContext.alsoInhibitIdle = false;
                Idle.toggleInhibit(true);
            }
        }
    }

    WlSessionLock {
        id: lock
        locked: GlobalStates.screenLocked
        surface: root.sessionLockSurface
        // logind's LockedHint is how anything outside the shell tells the session is locked.
        // `secure` rather than `locked`: true only once the compositor confirms every screen is
        // covered, false on unlock and when the compositor ends the lock itself.
        onSecureChanged: lockedHintProc.exec(["busctl", "--system", "call", "org.freedesktop.login1", "/org/freedesktop/login1/session/auto", "org.freedesktop.login1.Session", "SetLockedHint", "b", lock.secure ? "true" : "false"])
    }

    Process {
        id: lockedHintProc
        stderr: StdioCollector {
            onStreamFinished: {
                if (text.length > 0)
                    console.warn(`[Lock] could not set logind's LockedHint: ${text.trim()}`);
            }
        }
    }

    function lock(source) {
        GlobalStates.noteLock(source ?? "lock screen");
        if (WM.compositor !== "niri" && Config.options.lock.useHyprlock) {
            Quickshell.execDetached(["bash", "-c", "pidof hyprlock || hyprlock"]);
            return;
        }
        GlobalStates.screenLocked = true;
    }

    // Lock for suspend: no animations race the sleep, and the fingerprint prompt is
    // stopped in the same blocking call. Meant for hypridle's before_sleep_cmd.
    // The shade windows are raised first and the lock itself waits until they are mapped:
    // Wayland requests are handled in order, so the shade is presented before the session lock
    // and the workspace switch it triggers. Otherwise the windows vanish a frame or two before
    // the shade covers the wallpaper.
    property bool sleepLockPending: false
    function lockForSleep() {
        console.info("[Lock] sleep shade raised");
        root.sleepShade = true;
        // Latches the inhibit, so the deferred lock won't re-arm the reader
        lockContext.suspendFingerUnlock();
        root.sleepLockPending = true;
        sleepLockFailsafeTimer.restart();
        root.tryCompleteSleepLock();
    }
    function tryCompleteSleepLock() {
        if (!root.sleepLockPending)
            return;
        if (!shadeVariants.instances.every(w => w.backingWindowVisible))
            return;
        root.completeSleepLock();
    }
    function completeSleepLock() {
        sleepLockFailsafeTimer.stop();
        root.sleepLockPending = false;
        root.lock("before sleep (hypridle)");
    }
    Timer {
        id: sleepLockFailsafeTimer
        interval: 150
        onTriggered: root.completeSleepLock()
    }

    IpcHandler {
        target: "lock"

        function activate(): void {
            root.lock("IPC lock activate (Super+L, a script, KDE Connect run command)");
        }
        function isLocked(): bool {
            return GlobalStates.screenLocked || lock.secure;
        }
        function sleep(): void {
            root.lockForSleep();
        }
        function focus(): void {
            root.clearSleepShade("lock focus IPC");
            lockContext.shouldReFocus();
        }
        function fingerStop(): void {
            lockContext.suspendFingerUnlock();
        }
    }

    GlobalShortcut {
        name: "lock"
        description: "Locks the screen"

        onPressed: {
            root.lock("global shortcut quickshell:lock (hypridle lock_cmd after loginctl lock-session, or a keybind)");
        }
    }

    GlobalShortcut {
        name: "lockFingerStop"
        description: "Stops the lock screen's fingerprint prompt. Meant for hypridle's before_sleep_cmd:" + " suspending with a fingerprint operation in flight crashes some readers' drivers"

        onPressed: {
            lockContext.suspendFingerUnlock();
        }
    }

    GlobalShortcut {
        name: "lockFocus"
        description: "Re-focuses the lock screen. This is because Hyprland after waking up for whatever reason" + "decides to keyboard-unfocus the lock screen"

        onPressed: {
            root.clearSleepShade("lockFocus wake hook");
            lockContext.shouldReFocus();
        }
    }

    function initIfReady() {
        if (!Config.ready || !Persistent.ready)
            return;
        if (Config.options.lock.launchOnStartup && Persistent.isNewHyprlandInstance) {
            root.lock("launch on startup");
        } else {
            KeyringStorage.fetchKeyringData();
        }
    }

    Component.onCompleted: {
        GlobalStates.activeLockContext = lockContext;
        initIfReady();
    }
    Component.onDestruction: {
        if (GlobalStates.activeLockContext === lockContext)
            GlobalStates.activeLockContext = null;
    }

    Connections {
        target: Config
        function onReadyChanged() {
            root.initIfReady();
        }
    }
    Connections {
        target: Persistent
        function onReadyChanged() {
            root.initIfReady();
        }
    }
}
