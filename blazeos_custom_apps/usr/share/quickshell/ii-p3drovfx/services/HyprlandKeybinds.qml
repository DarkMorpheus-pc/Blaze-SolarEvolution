pragma Singleton
pragma ComponentBehavior: Bound

import qs.modules.common
import qs.modules.common.functions
import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Hyprland

/**
 * A service that provides access to Hyprland keybinds.
 * Uses the `get_keybinds.py` script to parse comments in config files in a certain format and convert to JSON.
 */
Singleton {
    id: root
    property string keybindParserPath: FileUtils.trimFileProtocol(`${Directories.scriptPath}/hyprland/get_keybinds.py`)
    property string defaultKeybindConfigPath: FileUtils.trimFileProtocol(`${Directories.config}/hypr/hyprland/keybinds.lua`)
    property string userKeybindConfigPath: FileUtils.trimFileProtocol(`${Directories.config}/hypr/custom/keybinds.lua`)
    property var defaultKeybinds: WM.compositor === "niri" ? niriDefaultKeybinds() : ({"children": []})
    property var userKeybinds: ({"children": []})
    property var keybinds: ({
        children: [
            ...(defaultKeybinds.children ?? []),
            ...(userKeybinds.children ?? []),
        ]
    })

    function niriDefaultKeybinds() {
        return {
            children: [
                {
                    name: "SolarUI",
                    keybinds: [],
                    children: [
                        {
                            name: "SolarUI",
                            keybinds: [
                                { mods: ["Super"], key: "Space", comment: "Blaze Omnibar / Uygulama Başlatıcı", dispatcher: "solar", params: "launcher" },
                                { mods: ["Super"], key: "Return", comment: "Uçbirim (Terminal) Aç", dispatcher: "exec", params: "alacritty" },
                                { mods: ["Super"], key: "L", comment: "Ekranı Kilitle", dispatcher: "solar", params: "lock" },
                                { mods: ["Super"], key: "Shift+E", comment: "Oturum / Güç Menüsü", dispatcher: "solar", params: "session" },
                                { mods: ["Super"], key: "N", comment: "Denetim Merkezi / Sağ Panel", dispatcher: "solar", params: "sidebarRight" },
                                { mods: ["Super"], key: "S", comment: "SolarUI Ayarlarını Aç", dispatcher: "exec", params: "solar-shell settings" }
                            ],
                            children: []
                        },
                        {
                            name: "Window",
                            keybinds: [
                                { mods: ["Super"], key: "Q", comment: "Etkin Pencereyi Kapat", dispatcher: "niri", params: "close-window" },
                                { mods: ["Super"], key: "F", comment: "Sütunu Genişlet / Tam Ekran", dispatcher: "niri", params: "maximize-column" },
                                { mods: ["Super", "Shift"], key: "F", comment: "Gerçek Tam Ekran", dispatcher: "niri", params: "fullscreen-window" },
                                { mods: ["Super"], key: "V", comment: "Yüzer / Döşeli Pencere Değiştir", dispatcher: "niri", params: "toggle-window-floating" },
                                { mods: ["Super"], key: "Left / Right", comment: "Pencereler Arası Gezin", dispatcher: "niri", params: "focus-column-left" },
                                { mods: ["Super", "Shift"], key: "Left / Right", comment: "Pencereyi Sola / Sağa Taşı", dispatcher: "niri", params: "move-column-left" }
                            ],
                            children: []
                        },
                        {
                            name: "Workspaces",
                            keybinds: [
                                { mods: ["Super"], key: "1..9", comment: "Çalışma Alanına Geç", dispatcher: "niri", params: "focus-workspace 1" },
                                { mods: ["Super", "Shift"], key: "1..9", comment: "Pencereyi Çalışma Alanına Taşı", dispatcher: "niri", params: "move-window-to-workspace 1" },
                                { mods: ["Super"], key: "Tab", comment: "Genel Bakış (Overview)", dispatcher: "niri", params: "toggle-overview" }
                            ],
                            children: []
                        },
                        {
                            name: "Screenshot",
                            keybinds: [
                                { mods: [], key: "Print", comment: "Bölgesel Ekran Görüntüsü", dispatcher: "niri", params: "screenshot" },
                                { mods: ["Ctrl"], key: "Print", comment: "Tam Ekran Görüntüsü", dispatcher: "niri", params: "screenshot-screen" },
                                { mods: ["Alt"], key: "Print", comment: "Pencere Ekran Görüntüsü", dispatcher: "niri", params: "screenshot-window" }
                            ],
                            children: []
                        }
                    ]
                }
            ]
        };
    }

    function dispatchBinding(binding: var): bool {
        const dispatcher = String(binding?.dispatcher ?? "").trim();
        const params = String(binding?.params ?? "");
        if (dispatcher.length === 0)
            return false;

        if (WM.compositor === "niri") {
            if (dispatcher === "exec" && params.length > 0) {
                Quickshell.execDetached(["bash", "-c", params]);
                return true;
            }
            if (dispatcher === "niri" && params.length > 0) {
                Quickshell.execDetached(["niri", "msg", "action"].concat(params.split(/\s+/)));
                return true;
            }
            if (dispatcher === "solar") {
                if (params === "lock") Session.lock();
                else if (params === "session") GlobalStates.sessionOpen = !GlobalStates.sessionOpen;
                else if (params === "sidebarRight") GlobalStates.toggleRightSidebar();
                else if (params === "launcher") GlobalStates.toggleOverview();
                return true;
            }
            return false;
        }

        // The Lua API spells these dispatchers as expressions, and Hyprland's
        // Lua bind table exposes them as internal `__lua` callbacks. Rebuild
        // the public dispatcher expression so Search executes the original
        // command rather than attempting to invoke that internal callback.
        if (dispatcher === "global")
            Hyprland.dispatch(`hl.dsp.global(${JSON.stringify(params)})`);
        else if (dispatcher === "exec")
            Hyprland.dispatch(`hl.dsp.exec_cmd(${JSON.stringify(params)})`);
        else
            Hyprland.dispatch(`${dispatcher}${params.length > 0 ? " " + params : ""}`);
        return true;
    }

    Connections {
        target: Hyprland
        enabled: WM.compositor === "hyprland"

        function onRawEvent(event) {
            if (event.name == "configreloaded") {
                getDefaultKeybinds.running = true
                getUserKeybinds.running = true
            }
        }
    }

    Process {
        id: getDefaultKeybinds
        running: WM.compositor === "hyprland"
        command: [root.keybindParserPath, "--path", root.defaultKeybindConfigPath]
        
        stdout: SplitParser {
            onRead: data => {
                try {
                    root.defaultKeybinds = JSON.parse(data)
                } catch (e) {
                    console.error("[CheatsheetKeybinds] Error parsing keybinds:", e)
                }
            }
        }
    }

    Process {
        id: getUserKeybinds
        running: WM.compositor === "hyprland"
        command: [root.keybindParserPath, "--path", root.userKeybindConfigPath]
        
        stdout: SplitParser {
            onRead: data => {
                try {
                    root.userKeybinds = JSON.parse(data)
                } catch (e) {
                    console.error("[CheatsheetKeybinds] Error parsing keybinds:", e)
                }
            }
        }
    }
}
