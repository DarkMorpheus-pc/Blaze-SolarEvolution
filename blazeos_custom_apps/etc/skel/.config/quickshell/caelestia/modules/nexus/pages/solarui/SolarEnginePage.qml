import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Io
import qs.components
import qs.services
import qs.modules.nexus.common
import Caelestia.Config
import Caelestia.I18n

PageBase {
    id: root
    
    title: Tr.tr("SolarUI Engine")
    
    // We can use a Process to check current engine status
    property string currentEngine: "noctalia"
    property bool taskbarEnabled: false
    
    ColumnLayout {
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.top: parent.top
        width: root.cappedWidth
        spacing: Tokens.spacing.extraLarge
        
        Process {
            id: engineStatus
            running: true
            command: ["solar-shell", "engine", "get"]
            stdout: StdioCollector {
                onStreamFinished: {
                    root.currentEngine = text.trim();
                }
            }
        }
        
        Process {
            id: taskbarStatus
            running: true
            command: ["solar-shell", "taskbar", "get"]
            stdout: StdioCollector {
                onStreamFinished: {
                    root.taskbarEnabled = (text.trim() === "true");
                }
            }
        }
        
        ColumnLayout {
            spacing: 0
            Layout.fillWidth: true
            
            SectionHeader {
                text: Tr.tr("Active Engine")
            }
            
            RowButton {
                text: Tr.tr("Noctalia")
                subtext: Tr.tr("Pure CachyOS C++23 Native Shell. Best for raw performance and gaming.")
                icon: "speed"
                trailingIcon: root.currentEngine === "noctalia" ? "check_circle" : ""
                onClicked: {
                    Quickshell.execDetached(["solar-shell", "switch", "noctalia"]);
                    engineStatus.running = true;
                }
            }
            RowButton {
                text: Tr.tr("Caelestia")
                subtext: Tr.tr("Pure Quickshell QML interface. Elegant, modern, and highly customizable.")
                icon: "auto_awesome"
                trailingIcon: root.currentEngine === "caelestia" ? "check_circle" : ""
                onClicked: {
                    Quickshell.execDetached(["solar-shell", "switch", "caelestia"]);
                    engineStatus.running = true;
                }
            }
            RowButton {
                text: Tr.tr("end4-pC (Material 3 Expressive)")
                subtext: Tr.tr("Material 3 Expressive Quickshell desktop shell with rich animations and panels.")
                icon: "palette"
                trailingIcon: root.currentEngine === "end4-pc" ? "check_circle" : ""
                onClicked: {
                    Quickshell.execDetached(["solar-shell", "switch", "end4-pc"]);
                    engineStatus.running = true;
                }
            }
            RowButton {
                text: Tr.tr("ii-p3drovfx (Material 3 + Island)")
                subtext: Tr.tr("Expressive Material 3 shell with Dynamic Island, panels, and lock screen.")
                icon: "widgets"
                trailingIcon: root.currentEngine === "ii-p3drovfx" ? "check_circle" : ""
                onClicked: {
                    Quickshell.execDetached(["solar-shell", "switch", "ii-p3drovfx"]);
                    engineStatus.running = true;
                }
            }
            RowButton {
                text: Tr.tr("We10X (Classic Familiar Layout)")
                subtext: Tr.tr("Familiar classic Windows 10 taskbar, Start menu, desktop icons, and Aero Snap.")
                icon: "grid_view"
                trailingIcon: root.currentEngine === "we10x" ? "check_circle" : ""
                onClicked: {
                    Quickshell.execDetached(["solar-shell", "switch", "we10x"]);
                    engineStatus.running = true;
                }
            }
        }
        
        ColumnLayout {
            spacing: 0
            Layout.fillWidth: true
            
            SectionHeader {
                text: Tr.tr("SolarUI Taskbar")
            }
            
            ToggleRow {
                text: Tr.tr("Enable KDE-style Taskbar")
                subtext: Tr.tr("Shows active window icons at the bottom of the screen.")
                checked: root.taskbarEnabled
                onClicked: {
                    root.taskbarEnabled = !root.taskbarEnabled;
                    Quickshell.execDetached(["solar-shell", "taskbar", "set", root.taskbarEnabled ? "true" : "false"]);
                }
            }
        }
    }
}
