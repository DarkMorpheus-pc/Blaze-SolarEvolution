import QtQuick
import Quickshell
import Quickshell.Io
import Caelestia
import Caelestia.Config
import Caelestia.I18n
import Caelestia.State
import qs.services

Scope {
    id: root

    function applyGameMode(): void {
        Hypr.extras.applyOptions(GlobalConfig.utilities.gameMode.options);
    }

    property bool _prevDndState: false

    function syncState(enableDisable: bool): void {
        if (RuntimeState.gameMode) {
            if (NiriService.isNiri) {
                if (enableDisable) {
                    root._prevDndState = PersistentState.doNotDisturb;
                    PersistentState.doNotDisturb = true;
                }
                Quickshell.execDetached(["bash", "-c", "command -v powerprofilesctl >/dev/null && powerprofilesctl set performance || true"]);
            } else {
                root.applyGameMode();
            }
            if (GlobalConfig.utilities.toasts.gameModeChanged)
                Toaster.toast(Tr.tr("Game mode enabled"), NiriService.isNiri ? Tr.tr("Performance power profile and Do Not Disturb active") : Tr.tr("Disabled Hyprland animations, blur, gaps and shadows"), "gamepad");
        } else if (enableDisable) {
            if (NiriService.isNiri) {
                PersistentState.doNotDisturb = root._prevDndState;
                Quickshell.execDetached(["bash", "-c", "command -v powerprofilesctl >/dev/null && powerprofilesctl set balanced || true"]);
            } else {
                Hypr.extras.message("reload");
            }
            if (GlobalConfig.utilities.toasts.gameModeChanged)
                Toaster.toast(Tr.tr("Game mode disabled"), NiriService.isNiri ? Tr.tr("Balanced power profile and notifications restored") : Tr.tr("Hyprland settings restored"), "gamepad");
        }
    }

    Component.onCompleted: syncState(false)

    Connections {
        function onGameModeChanged(): void {
            root.syncState(true);
        }

        target: RuntimeState
    }

    Connections {
        function onConfigReloaded(): void {
            if (RuntimeState.gameMode && !NiriService.isNiri)
                root.applyGameMode();
        }

        target: Hypr
    }

    IpcHandler {
        function isEnabled(): bool {
            return RuntimeState.gameMode;
        }

        function toggle(): void {
            RuntimeState.gameMode = !RuntimeState.gameMode;
        }

        function enable(): void {
            RuntimeState.gameMode = true;
        }

        function disable(): void {
            RuntimeState.gameMode = false;
        }

        target: "gameMode"
    }
}
