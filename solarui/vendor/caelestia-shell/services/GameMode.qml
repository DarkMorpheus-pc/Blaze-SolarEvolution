pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io
import Caelestia
import Caelestia.Config
import qs.services

Singleton {
    id: root

    property alias enabled: props.enabled

    function setDynamicConfs(): void {
        Hypr.extras.applyOptions({
            "animations:enabled": 0,
            "decoration:shadow:enabled": 0,
            "decoration:blur:enabled": 0,
            "general:gaps_in": 0,
            "general:gaps_out": 0,
            "general:border_size": 1,
            "decoration:rounding": 0,
            "general:allow_tearing": 1
        });
    }

    property bool _prevDndState: false

    onEnabledChanged: {
        if (enabled) {
            if (NiriService.isNiri) {
                root._prevDndState = Notifs.dnd;
                Notifs.dnd = true;
                Quickshell.execDetached(["bash", "-c", "command -v powerprofilesctl >/dev/null && powerprofilesctl set performance || true"]);
            } else {
                setDynamicConfs();
            }
            if (GlobalConfig.utilities.toasts.gameModeChanged)
                Toaster.toast(qsTr("Game mode enabled"), NiriService.isNiri ? qsTr("Performance power profile and Do Not Disturb active") : qsTr("Disabled Hyprland animations, blur, gaps and shadows"), "gamepad");
        } else {
            if (NiriService.isNiri) {
                Notifs.dnd = root._prevDndState;
                Quickshell.execDetached(["bash", "-c", "command -v powerprofilesctl >/dev/null && powerprofilesctl set balanced || true"]);
            } else {
                Hypr.extras.message("reload");
            }
            if (GlobalConfig.utilities.toasts.gameModeChanged)
                Toaster.toast(qsTr("Game mode disabled"), NiriService.isNiri ? qsTr("Balanced power profile and notifications restored") : qsTr("Hyprland settings restored"), "gamepad");
        }
    }

    PersistentProperties {
        id: props

        property bool enabled: NiriService.isNiri ? false : (Hypr.options["animations:enabled"] === 0) // qmllint disable missing-property

        reloadableId: "gameMode"
    }

    Connections {
        enabled: !NiriService.isNiri
        function onConfigReloaded(): void {
            if (props.enabled)
                root.setDynamicConfs();
        }

        target: Hypr
    }

    IpcHandler {
        function isEnabled(): bool {
            return props.enabled;
        }

        function toggle(): void {
            props.enabled = !props.enabled;
        }

        function enable(): void {
            props.enabled = true;
        }

        function disable(): void {
            props.enabled = false;
        }

        target: "gameMode"
    }
}
