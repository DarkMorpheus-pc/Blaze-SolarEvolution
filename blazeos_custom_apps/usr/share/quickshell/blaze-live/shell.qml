// ==============================================================================
// Blaze AI Motion — Live Companion Multi-Monitor Wayland Overlay (`shell.qml`)
// ==============================================================================
// - Strict Wayland click-through `mask: Region`: inactive monitors are 100%
//   click-through; active monitor accepts pointer input ONLY on the avatar,
//   open floating chat bubble, or first-run onboarding card.
// - `EdgeAurora` and `PointerOverlay` are NEVER in `mask: Region`.
// - `WlrKeyboardFocus.OnDemand` is pre-armed on hover over the chat input and
//   drops immediately back to `None` on hover exit, bubble collapse, or `Esc`
//   (universal kill-switch is `Mod+Alt+Space`, NEVER `Esc`).
// ==============================================================================
import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Io
import Quickshell.Wayland

ShellRoot {
    id: liveRoot

    // --- Shared Companion State synced from `solar-shell live --daemon` ---
    property string companionName: "Persephone"
    property string companionShape: "circle"
    property string companionExpression: "neutral"
    property string companionColor: "#1e1e22"
    property bool wearsGlasses: false
    property bool isTr: true
    property string visionMode: "event_driven"
    property string visionModeLabel: "İsteğe Bağlı"
    property bool onboardingSeen: true
    property bool isCloud: true
    property string providerLabel: "Gemini"
    property string activeOutput: ""
    property bool sensitivePaused: false
    property bool copilotReadOnly: false
    property string voiceState: "idle"
    property real voiceRms: 0.0

    property real avatarNormX: 0.86
    property real avatarNormY: 0.78
    property bool bubbleOpen: false

    // Material You wallpaper-derived perimeter aurora tokens
    property color auroraPrimary: "#80d4ff"
    property color auroraSecondary: "#a78bfa"
    property color auroraTertiary: "#f472b6"
    property color auroraContainer: "#38bdf8"
    property int auroraPulseNonce: 0

    // Target pointer state (`point_at`)
    property bool pointerActive: false
    property real pointerX: 0.5
    property real pointerY: 0.5
    property string pointerLabel: ""
    property int pointerDurationMs: 5500
    property int pointerNonce: 0

    ListModel { id: chatModel }
    ListModel { id: approvalModel }

    function sendIpc(payload) {
        try {
            Quickshell.execDetached(["solar-shell", "live", "--ipc", JSON.stringify(payload)])
        } catch (e) {}
    }

    function handleDaemonEvent(rawLine) {
        var trimmed = String(rawLine || "").trim()
        if (!trimmed.startsWith("{")) return
        var ev
        try {
            ev = JSON.parse(trimmed)
        } catch (e) {
            return
        }

        switch (ev.type) {
        case "sync_profile":
            if (ev.name !== undefined) companionName = String(ev.name)
            if (ev.shape !== undefined) companionShape = String(ev.shape)
            if (ev.expression !== undefined) companionExpression = String(ev.expression)
            if (ev.color !== undefined) companionColor = String(ev.color)
            if (ev.glasses !== undefined) wearsGlasses = !!ev.glasses
            if (ev.lang !== undefined) isTr = (String(ev.lang) !== "en")
            if (ev.vision_mode !== undefined) visionMode = String(ev.vision_mode)
            if (ev.vision_mode_label !== undefined) visionModeLabel = String(ev.vision_mode_label)
            if (ev.onboarding_seen !== undefined) onboardingSeen = !!ev.onboarding_seen
            if (ev.is_cloud !== undefined) isCloud = !!ev.is_cloud
            if (ev.provider_label !== undefined) providerLabel = String(ev.provider_label)
            if (ev.active_output !== undefined) activeOutput = String(ev.active_output)
            if (ev.sensitive_paused !== undefined) sensitivePaused = !!ev.sensitive_paused
            if (ev.copilot_readonly !== undefined) copilotReadOnly = !!ev.copilot_readonly
            if (typeof ev.avatar_x === "number") avatarNormX = Math.max(0.05, Math.min(0.95, ev.avatar_x))
            if (typeof ev.avatar_y === "number") avatarNormY = Math.max(0.05, Math.min(0.95, ev.avatar_y))
            if (ev.palette) {
                if (ev.palette.primary) auroraPrimary = ev.palette.primary
                if (ev.palette.secondary) auroraSecondary = ev.palette.secondary
                if (ev.palette.tertiary) auroraTertiary = ev.palette.tertiary
                if (ev.palette.container) auroraContainer = ev.palette.container
            }
            break

        case "edge_aurora":
            if (ev.output) activeOutput = String(ev.output)
            if (ev.primary) auroraPrimary = ev.primary
            if (ev.secondary) auroraSecondary = ev.secondary
            if (ev.tertiary) auroraTertiary = ev.tertiary
            if (ev.container) auroraContainer = ev.container
            auroraPulseNonce += 1
            break

        case "move_avatar":
            if (ev.output) activeOutput = String(ev.output)
            if (typeof ev.x === "number") avatarNormX = Math.max(0.05, Math.min(0.95, ev.x))
            if (typeof ev.y === "number") avatarNormY = Math.max(0.05, Math.min(0.95, ev.y))
            break

        case "set_expression":
            if (ev.expression) companionExpression = String(ev.expression)
            break

        case "point_at":
            if (ev.output) activeOutput = String(ev.output)
            pointerX = typeof ev.x === "number" ? ev.x : 0.5
            pointerY = typeof ev.y === "number" ? ev.y : 0.5
            pointerLabel = String(ev.label || "")
            pointerDurationMs = typeof ev.duration_ms === "number" ? ev.duration_ms : 5500
            pointerActive = true
            pointerNonce += 1
            break

        case "bubble_message":
            bubbleOpen = true
            chatModel.append({
                role: String(ev.role || "assistant"),
                text: String(ev.text || "")
            })
            while (chatModel.count > 24) {
                chatModel.remove(0)
            }
            break

        case "tool_approval_request":
            bubbleOpen = true
            approvalModel.append({
                reqId: String(ev.id || ""),
                kind: String(ev.kind || "file_edit"),
                title: String(ev.title || ""),
                summary: String(ev.summary || "")
            })
            break

        case "voice_state":
            if (ev.state) voiceState = String(ev.state)
            if (typeof ev.rms === "number") voiceRms = ev.rms
            break

        case "shutdown":
            Qt.quit()
            break
        }
    }

    // Stream daemon events via battle-tested `Process + SplitParser`
    Process {
        id: eventStream
        running: true
        command: ["solar-shell", "live", "--events"]
        stdout: SplitParser {
            splitMarker: "\n"
            onRead: (line) => liveRoot.handleDaemonEvent(line)
        }
        onExited: Qt.quit()
    }

    Variants {
        model: Quickshell.screens

        PanelWindow {
            id: overlayWin
            required property var modelData
            screen: modelData

            readonly property bool isActiveScreen:
                liveRoot.activeOutput === ""
                    ? (Quickshell.screens.length > 0 && Quickshell.screens[0].name === modelData.name)
                    : (modelData.name === liveRoot.activeOutput)

            property bool inputArmed: false
            property bool draggingAvatar: false

            anchors {
                top: true
                bottom: true
                left: true
                right: true
            }
            color: "transparent"
            WlrLayershell.layer: WlrLayer.Overlay
            WlrLayershell.namespace: "blaze-live-companion"
            WlrLayershell.exclusionMode: ExclusionMode.Ignore
            // STRICT: Keyboard focus transitions to OnDemand ONLY while user explicitly
            // armed the chat input, and IMMEDIATELY drops to None on Esc or bubble collapse
            // so Niri's `layer_shell_on_demand_focus` returns focus to the game/IDE right away.
            WlrLayershell.keyboardFocus: (isActiveScreen && liveRoot.bubbleOpen && inputArmed)
                ? WlrKeyboardFocus.OnDemand
                : WlrKeyboardFocus.None

            // STRICT: Click-through mask ONLY covers avatar, open bubble, or onboarding card on the active monitor!
            // EdgeAurora and PointerOverlay are NEVER included here.
            mask: Region {
                // 1. Floating character hitbox
                x: overlayWin.isActiveScreen ? avatarContainer.x : 0
                y: overlayWin.isActiveScreen ? avatarContainer.y : 0
                width: overlayWin.isActiveScreen ? avatarContainer.width : 0
                height: overlayWin.isActiveScreen ? avatarContainer.height : 0

                // 2. Floating chat bubble (only when open)
                Region {
                    x: (overlayWin.isActiveScreen && liveRoot.bubbleOpen) ? chatBubble.x : 0
                    y: (overlayWin.isActiveScreen && liveRoot.bubbleOpen) ? chatBubble.y : 0
                    width: (overlayWin.isActiveScreen && liveRoot.bubbleOpen) ? chatBubble.width : 0
                    height: (overlayWin.isActiveScreen && liveRoot.bubbleOpen) ? chatBubble.height : 0
                }

                // 3. First-run 3-step onboarding card (only until completed)
                Region {
                    x: (overlayWin.isActiveScreen && !liveRoot.onboardingSeen) ? onboardingCard.x : 0
                    y: (overlayWin.isActiveScreen && !liveRoot.onboardingSeen) ? onboardingCard.y : 0
                    width: (overlayWin.isActiveScreen && !liveRoot.onboardingSeen) ? onboardingCard.width : 0
                    height: (overlayWin.isActiveScreen && !liveRoot.onboardingSeen) ? onboardingCard.height : 0
                }
            }

            // --- Layer 1: Material You Wallpaper Edge Aurora (100% click-through) ---
            EdgeAurora {
                id: edgeAurora
                primaryColor: liveRoot.auroraPrimary
                secondaryColor: liveRoot.auroraSecondary
                tertiaryColor: liveRoot.auroraTertiary
                containerColor: liveRoot.auroraContainer
            }

            Connections {
                target: liveRoot
                function onBubbleOpenChanged() {
                    if (!liveRoot.bubbleOpen) {
                        chatInput.focus = false
                        overlayWin.inputArmed = false
                    }
                }
                function onAuroraPulseNonceChanged() {
                    if (overlayWin.isActiveScreen && liveRoot.auroraPulseNonce > 0) {
                        edgeAurora.trigger(
                            liveRoot.auroraPrimary,
                            liveRoot.auroraSecondary,
                            liveRoot.auroraTertiary,
                            liveRoot.auroraContainer
                        )
                    }
                }
                function onPointerNonceChanged() {
                    if (overlayWin.isActiveScreen && liveRoot.pointerActive) {
                        pointerOverlay.showAt(
                            liveRoot.pointerX,
                            liveRoot.pointerY,
                            liveRoot.pointerLabel,
                            liveRoot.pointerDurationMs
                        )
                    }
                }
            }

            // --- Layer 2: Click-Through Visual Target Pointer (`point_at`) ---
            PointerOverlay {
                id: pointerOverlay
                ringColor: liveRoot.auroraPrimary
                secondaryColor: liveRoot.auroraTertiary
            }

            // --- Layer 3: Frameless Roaming Companion Character ---
            Item {
                id: avatarContainer
                visible: overlayWin.isActiveScreen
                width: 96
                height: 112
                z: 20

                property real targetPxX: Math.max(12, Math.min(overlayWin.width - width - 12, liveRoot.avatarNormX * overlayWin.width - width * 0.5))
                property real targetPxY: Math.max(12, Math.min(overlayWin.height - height - 12, liveRoot.avatarNormY * overlayWin.height - height * 0.5))

                x: targetPxX
                y: targetPxY

                Behavior on x {
                    enabled: !overlayWin.draggingAvatar
                    SpringAnimation { spring: 3.4; damping: 0.34; mass: 1.0 }
                }
                Behavior on y {
                    enabled: !overlayWin.draggingAvatar
                    SpringAnimation { spring: 3.4; damping: 0.34; mass: 1.0 }
                }

                AvatarCanvas {
                    id: avatarCanvas
                    anchors.horizontalCenter: parent.horizontalCenter
                    anchors.top: parent.top
                    width: 86
                    height: 86
                    shape: liveRoot.companionShape
                    expression: liveRoot.companionExpression
                    bodyColor: liveRoot.companionColor
                    wearsGlasses: liveRoot.wearsGlasses
                    isCloud: liveRoot.isCloud
                    sensitivePaused: liveRoot.sensitivePaused
                    voiceState: liveRoot.voiceState
                    voiceRms: liveRoot.voiceRms
                    auroraAccent: liveRoot.auroraPrimary
                }

                // Compact floating name + status badge directly beneath avatar
                Rectangle {
                    anchors.horizontalCenter: parent.horizontalCenter
                    anchors.top: avatarCanvas.bottom
                    anchors.topMargin: 2
                    radius: 9
                    color: "#e011151d"
                    border.width: 1
                    border.color: liveRoot.sensitivePaused
                        ? "#64748b"
                        : (liveRoot.isCloud ? "#80fbbf24" : "#8034d399")
                    width: Math.min(96, nameLbl.implicitWidth + 14)
                    height: 20

                    Text {
                        id: nameLbl
                        anchors.centerIn: parent
                        text: liveRoot.companionName
                        color: "#f1f5f9"
                        font.pixelSize: 11
                        font.weight: Font.DemiBold
                        elide: Text.ElideRight
                        width: Math.min(82, implicitWidth)
                        horizontalAlignment: Text.AlignHCenter
                    }
                }

                // Drag + click + hover gaze interaction
                MouseArea {
                    id: avatarMouse
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: pressed ? Qt.ClosedHandCursor : Qt.OpenHandCursor

                    property real pressWinX: 0
                    property real pressWinY: 0
                    property real startContX: 0
                    property real startContY: 0
                    property bool movedDuringDrag: false

                    onPositionChanged: (mouse) => {
                        if (pressed) {
                            var pt = mapToItem(overlayWin.contentItem, mouse.x, mouse.y)
                            var dx = pt.x - pressWinX
                            var dy = pt.y - pressWinY
                            if (Math.hypot(dx, dy) > 5) {
                                movedDuringDrag = true
                                overlayWin.draggingAvatar = true
                            }
                            if (overlayWin.draggingAvatar) {
                                var nx = Math.max(12, Math.min(overlayWin.width - avatarContainer.width - 12, startContX + dx))
                                var ny = Math.max(12, Math.min(overlayWin.height - avatarContainer.height - 12, startContY + dy))
                                liveRoot.avatarNormX = Math.max(0.05, Math.min(0.95, (nx + avatarContainer.width * 0.5) / Math.max(1, overlayWin.width)))
                                liveRoot.avatarNormY = Math.max(0.05, Math.min(0.95, (ny + avatarContainer.height * 0.5) / Math.max(1, overlayWin.height)))
                            }
                        } else {
                            var gx = Math.max(-5.0, Math.min(5.0, (mouse.x - avatarContainer.width * 0.5) * 0.12))
                            var gy = Math.max(-5.0, Math.min(5.0, (mouse.y - avatarCanvas.height * 0.5) * 0.12))
                            avatarCanvas.gazeX = gx
                            avatarCanvas.gazeY = gy
                        }
                    }

                    onExited: {
                        avatarCanvas.gazeX = 0
                        avatarCanvas.gazeY = 0
                    }

                    onPressed: (mouse) => {
                        var pt = mapToItem(overlayWin.contentItem, mouse.x, mouse.y)
                        pressWinX = pt.x
                        pressWinY = pt.y
                        startContX = avatarContainer.x
                        startContY = avatarContainer.y
                        movedDuringDrag = false
                    }

                    onReleased: {
                        if (overlayWin.draggingAvatar) {
                            overlayWin.draggingAvatar = false
                            liveRoot.sendIpc({
                                cmd: "avatar_dragged",
                                x: liveRoot.avatarNormX,
                                y: liveRoot.avatarNormY
                            })
                        } else if (!movedDuringDrag) {
                            // Single tap: if speaking -> instant barge-in; otherwise toggle chat bubble
                            if (liveRoot.voiceState === "speaking") {
                                liveRoot.sendIpc({ cmd: "barge_in" })
                            } else {
                                liveRoot.bubbleOpen = !liveRoot.bubbleOpen
                                liveRoot.sendIpc({ cmd: "bubble_state", open: liveRoot.bubbleOpen })
                            }
                        }
                    }
                }
            }

            // --- Layer 4: First-Run 3-Step Onboarding Card ---
            OnboardingCard {
                id: onboardingCard
                visible: overlayWin.isActiveScreen && !liveRoot.onboardingSeen
                isTr: liveRoot.isTr
                companionName: liveRoot.companionName
                accentColor: liveRoot.auroraPrimary
                z: 28

                x: Math.max(16, Math.min(overlayWin.width - width - 16, avatarContainer.x + avatarContainer.width * 0.5 - width * 0.5))
                y: (avatarContainer.y - height - 14 >= 16)
                    ? (avatarContainer.y - height - 14)
                    : Math.min(overlayWin.height - height - 16, avatarContainer.y + avatarContainer.height + 12)

                onCompleted: {
                    liveRoot.onboardingSeen = true
                    liveRoot.sendIpc({ cmd: "onboarding_complete" })
                }
            }

            // --- Layer 5: Floating Chat Bubble Above/Beside Character ---
            Rectangle {
                id: chatBubble
                visible: overlayWin.isActiveScreen && liveRoot.bubbleOpen
                width: 356
                height: Math.min(390, Math.max(180, bubbleLayout.implicitHeight + 24))
                radius: 16
                color: "#f211151d"
                border.width: 1
                border.color: Qt.rgba(liveRoot.auroraPrimary.r, liveRoot.auroraPrimary.g, liveRoot.auroraPrimary.b, 0.42)
                z: 25

                // Smart screen-edge clamping above or below character
                x: Math.max(14, Math.min(overlayWin.width - width - 14, avatarContainer.x + avatarContainer.width * 0.5 - width * 0.5))
                y: (avatarContainer.y - height - 12 >= 14)
                    ? (avatarContainer.y - height - 12)
                    : Math.min(overlayWin.height - height - 14, avatarContainer.y + avatarContainer.height + 12)

                ColumnLayout {
                    id: bubbleLayout
                    anchors.fill: parent
                    anchors.margins: 12
                    spacing: 8

                    // Header row: Name + Privacy Route + Vision Mode + Studio + Collapse/Close
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 6

                        Text {
                            text: liveRoot.companionName
                            color: "#f8fafc"
                            font.pixelSize: 13
                            font.weight: Font.Bold
                        }

                        // Cloud / Local / Paused status pill
                        Rectangle {
                            radius: 99
                            color: liveRoot.sensitivePaused
                                ? "#3394a3b8"
                                : (liveRoot.isCloud ? "#2bfbbf24" : "#2b34d399")
                            border.width: 1
                            border.color: liveRoot.sensitivePaused
                                ? "#64748b"
                                : (liveRoot.isCloud ? "#70fbbf24" : "#7034d399")
                            implicitWidth: routeTxt.implicitWidth + 12
                            implicitHeight: 20

                            Text {
                                id: routeTxt
                                anchors.centerIn: parent
                                text: liveRoot.sensitivePaused
                                    ? (liveRoot.isTr ? "Gizli Duraklatıldı" : "Privacy Paused")
                                    : (liveRoot.copilotReadOnly
                                        ? "Co-Pilot"
                                        : (liveRoot.isCloud ? liveRoot.providerLabel : (liveRoot.isTr ? "Yerel" : "Local")))
                                color: liveRoot.sensitivePaused
                                    ? "#cbd5e1"
                                    : (liveRoot.isCloud ? "#fde68a" : "#6ee7b7")
                                font.pixelSize: 11
                                font.weight: Font.Bold
                            }
                        }

                        Item { Layout.fillWidth: true }

                        // Vision Mode cycler chip
                        Rectangle {
                            radius: 8
                            color: vmMouse.containsMouse ? "#26ffffff" : "#14ffffff"
                            border.width: 1
                            border.color: "#28ffffff"
                            implicitWidth: vmTxt.implicitWidth + 12
                            implicitHeight: 22

                            Text {
                                id: vmTxt
                                anchors.centerIn: parent
                                text: liveRoot.visionModeLabel
                                color: "#e2e8f0"
                                font.pixelSize: 11
                                font.weight: Font.DemiBold
                            }

                            MouseArea {
                                id: vmMouse
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: liveRoot.sendIpc({ cmd: "cycle_vision_mode" })
                            }
                        }

                        // Open in Studio button
                        Rectangle {
                            radius: 8
                            color: studioMouse.containsMouse ? "#2e38bdf8" : "#1838bdf8"
                            border.width: 1
                            border.color: "#4438bdf8"
                            implicitWidth: studioTxt.implicitWidth + 12
                            implicitHeight: 22

                            Text {
                                id: studioTxt
                                anchors.centerIn: parent
                                text: liveRoot.isTr ? "Stüdyo" : "Studio"
                                color: "#7dd3fc"
                                font.pixelSize: 11
                                font.weight: Font.Bold
                            }

                            MouseArea {
                                id: studioMouse
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: liveRoot.sendIpc({ cmd: "open_studio" })
                            }
                        }

                        // Collapse bubble
                        Rectangle {
                            radius: 7
                            color: minMouse.containsMouse ? "#28ffffff" : "transparent"
                            implicitWidth: 22
                            implicitHeight: 22
                            Text {
                                anchors.centerIn: parent
                                text: "−"
                                color: "#cbd5e1"
                                font.pixelSize: 13
                                font.weight: Font.Bold
                            }
                            MouseArea {
                                id: minMouse
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    chatInput.focus = false
                                    overlayWin.inputArmed = false
                                    liveRoot.bubbleOpen = false
                                    liveRoot.sendIpc({ cmd: "bubble_state", open: false })
                                }
                            }
                        }

                        // Close Live Mode button
                        Rectangle {
                            radius: 7
                            color: closeMouse.containsMouse ? "#44ef4444" : "transparent"
                            implicitWidth: 22
                            implicitHeight: 22
                            Text {
                                anchors.centerIn: parent
                                text: "×"
                                color: closeMouse.containsMouse ? "#fca5a5" : "#94a3b8"
                                font.pixelSize: 14
                                font.weight: Font.Bold
                            }
                            MouseArea {
                                id: closeMouse
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: liveRoot.sendIpc({ cmd: "shutdown" })
                            }
                        }
                    }

                    // Scrollable transcript + Studio-parity live coding approval cards
                    Flickable {
                        id: chatFlick
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        Layout.minimumHeight: 86
                        Layout.maximumHeight: 240
                        clip: true
                        contentWidth: width
                        contentHeight: msgCol.implicitHeight
                        boundsBehavior: Flickable.StopAtBounds

                        onContentHeightChanged: {
                            if (contentHeight > height) {
                                contentY = contentHeight - height
                            }
                        }

                        ColumnLayout {
                            id: msgCol
                            width: chatFlick.width
                            spacing: 6

                            Text {
                                visible: chatModel.count === 0 && approvalModel.count === 0
                                Layout.fillWidth: true
                                text: liveRoot.isTr
                                    ? "Ekranını görüyorum. Yazabilir, mikrofonla konuşabilir veya Şimdi Bak diyebilirsin. (Kapat: Super+Alt+Boşluk)"
                                    : "Ready to watch your screen. Type, talk via mic, or click Look Now. (Stop: Super+Alt+Space)"
                                color: "#94a3b8"
                                font.pixelSize: 12
                                wrapMode: Text.Wrap
                            }

                            Repeater {
                                model: chatModel
                                Rectangle {
                                    Layout.fillWidth: true
                                    radius: 10
                                    color: model.role === "user"
                                        ? "#2638bdf8"
                                        : (model.role === "system" ? "#22f59e0b" : "#16ffffff")
                                    border.width: 1
                                    border.color: model.role === "user"
                                        ? "#4438bdf8"
                                        : (model.role === "system" ? "#44f59e0b" : "#1cffffff")
                                    implicitHeight: msgTxt.implicitHeight + 12

                                    Text {
                                        id: msgTxt
                                        anchors.fill: parent
                                        anchors.margins: 6
                                        text: model.text
                                        color: model.role === "system" ? "#fde68a" : "#f1f5f9"
                                        font.pixelSize: 12
                                        wrapMode: Text.Wrap
                                    }
                                }
                            }

                            // Inline Studio-parity Approve/Reject cards for live coding
                            Repeater {
                                model: approvalModel
                                Rectangle {
                                    Layout.fillWidth: true
                                    radius: 10
                                    color: "#2210b981"
                                    border.width: 1
                                    border.color: "#5510b981"
                                    implicitHeight: apprCol.implicitHeight + 14

                                    ColumnLayout {
                                        id: apprCol
                                        anchors.fill: parent
                                        anchors.margins: 7
                                        spacing: 5

                                        Text {
                                            Layout.fillWidth: true
                                            text: model.title
                                            color: "#6ee7b7"
                                            font.pixelSize: 12
                                            font.weight: Font.Bold
                                        }
                                        Text {
                                            Layout.fillWidth: true
                                            text: model.summary
                                            color: "#e2e8f0"
                                            font.pixelSize: 11
                                            wrapMode: Text.Wrap
                                        }
                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: 6
                                            Item { Layout.fillWidth: true }
                                            Rectangle {
                                                radius: 7
                                                color: "#24ef4444"
                                                border.width: 1
                                                border.color: "#55ef4444"
                                                implicitWidth: rejTxt.implicitWidth + 14
                                                implicitHeight: 22
                                                Text {
                                                    id: rejTxt
                                                    anchors.centerIn: parent
                                                    text: liveRoot.isTr ? "Reddet" : "Reject"
                                                    color: "#fca5a5"
                                                    font.pixelSize: 11
                                                    font.weight: Font.Bold
                                                }
                                                MouseArea {
                                                    anchors.fill: parent
                                                    cursorShape: Qt.PointingHandCursor
                                                    onClicked: {
                                                        liveRoot.sendIpc({ cmd: "tool_approval_reply", id: model.reqId, approved: false })
                                                        approvalModel.remove(index)
                                                    }
                                                }
                                            }
                                            Rectangle {
                                                radius: 7
                                                color: "#10b981"
                                                implicitWidth: appTxt.implicitWidth + 14
                                                implicitHeight: 22
                                                Text {
                                                    id: appTxt
                                                    anchors.centerIn: parent
                                                    text: liveRoot.isTr ? "Onayla" : "Approve"
                                                    color: "#052e16"
                                                    font.pixelSize: 11
                                                    font.weight: Font.Bold
                                                }
                                                MouseArea {
                                                    anchors.fill: parent
                                                    cursorShape: Qt.PointingHandCursor
                                                    onClicked: {
                                                        liveRoot.sendIpc({ cmd: "tool_approval_reply", id: model.reqId, approved: true })
                                                        approvalModel.remove(index)
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Bottom controls: Look Now + Mic + TextInput + Send
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 6

                        // Look Now button
                        Rectangle {
                            radius: 9
                            color: lookMouse.containsMouse ? "#28ffffff" : "#14ffffff"
                            border.width: 1
                            border.color: "#28ffffff"
                            implicitWidth: lookTxt.implicitWidth + 14
                            implicitHeight: 30
                            Text {
                                id: lookTxt
                                anchors.centerIn: parent
                                text: liveRoot.isTr ? "Bak" : "Look"
                                color: "#e2e8f0"
                                font.pixelSize: 12
                                font.weight: Font.DemiBold
                            }
                            MouseArea {
                                id: lookMouse
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: liveRoot.sendIpc({ cmd: "look_now" })
                            }
                        }

                        // Voice Mic / Barge-in button
                        Rectangle {
                            radius: 9
                            color: liveRoot.voiceState === "listening"
                                ? "#ccef4444"
                                : (liveRoot.voiceState === "speaking" ? "#ccf59e0b" : (micMouse.containsMouse ? "#28ffffff" : "#14ffffff"))
                            border.width: 1
                            border.color: liveRoot.voiceState === "listening" ? "#fca5a5" : "#28ffffff"
                            implicitWidth: micTxt.implicitWidth + 14
                            implicitHeight: 30
                            Text {
                                id: micTxt
                                anchors.centerIn: parent
                                text: liveRoot.voiceState === "listening"
                                    ? (liveRoot.isTr ? "Dinliyor" : "Live")
                                    : (liveRoot.voiceState === "speaking" ? (liveRoot.isTr ? "Dur" : "Stop") : (liveRoot.isTr ? "Ses" : "Mic"))
                                color: "#f8fafc"
                                font.pixelSize: 12
                                font.weight: Font.Bold
                            }
                            MouseArea {
                                id: micMouse
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    if (liveRoot.voiceState === "speaking") {
                                        liveRoot.sendIpc({ cmd: "barge_in" })
                                    } else {
                                        liveRoot.sendIpc({ cmd: "toggle_mic" })
                                    }
                                }
                            }
                        }

                        // Chat text input (Esc unfocuses & drops Wayland OnDemand back to None; NEVER kills Live Mode!)
                        Rectangle {
                            Layout.fillWidth: true
                            implicitHeight: 30
                            radius: 9
                            color: "#1e293b"
                            border.width: 1
                            border.color: (chatInput.activeFocus || overlayWin.inputArmed) ? liveRoot.auroraPrimary : "#334155"

                            TextInput {
                                id: chatInput
                                anchors.fill: parent
                                anchors.leftMargin: 9
                                anchors.rightMargin: 9
                                verticalAlignment: TextInput.AlignVCenter
                                color: "#f8fafc"
                                selectionColor: liveRoot.auroraPrimary
                                font.pixelSize: 12
                                clip: true

                                onActiveFocusChanged: {
                                    if (!activeFocus && !inputHover.hovered) {
                                        overlayWin.inputArmed = false
                                    }
                                }

                                Keys.onEscapePressed: (event) => {
                                    // Unfocus input AND drop WlrKeyboardFocus back to None so Niri
                                    // immediately releases keyboard focus back to the underlying game/IDE.
                                    chatInput.focus = false
                                    overlayWin.inputArmed = false
                                    event.accepted = true
                                }

                                onAccepted: {
                                    var msg = chatInput.text.trim()
                                    if (msg.length > 0) {
                                        chatInput.text = ""
                                        liveRoot.sendIpc({ cmd: "send_text", text: msg })
                                    }
                                }
                            }

                            // Pre-arm WlrKeyboardFocus.OnDemand on pointer hover BEFORE click so Niri's
                            // `focus_layer_surface_if_on_demand` grants wl_keyboard.enter on the very
                            // first click, while dropping back to None on hover exit (when unfocused) or Esc!
                            HoverHandler {
                                id: inputHover
                                cursorShape: Qt.IBeamCursor
                                onHoveredChanged: {
                                    if (hovered) {
                                        overlayWin.inputArmed = true
                                    } else if (!chatInput.activeFocus) {
                                        overlayWin.inputArmed = false
                                    }
                                }
                            }

                            Text {
                                anchors.verticalCenter: parent.verticalCenter
                                anchors.left: parent.left
                                anchors.leftMargin: 9
                                visible: chatInput.text.length === 0 && !chatInput.activeFocus
                                text: liveRoot.isTr ? "Bir şey sor..." : "Ask anything..."
                                color: "#64748b"
                                font.pixelSize: 12
                            }
                        }

                        // Send button
                        Rectangle {
                            radius: 9
                            color: sendMouse.containsMouse ? Qt.lighter(liveRoot.auroraPrimary, 1.08) : liveRoot.auroraPrimary
                            implicitWidth: sendTxt.implicitWidth + 16
                            implicitHeight: 30
                            Text {
                                id: sendTxt
                                anchors.centerIn: parent
                                text: liveRoot.isTr ? "Gönder" : "Send"
                                color: "#0b1120"
                                font.pixelSize: 12
                                font.weight: Font.Bold
                            }
                            MouseArea {
                                id: sendMouse
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    var msg = chatInput.text.trim()
                                    if (msg.length > 0) {
                                        chatInput.text = ""
                                        liveRoot.sendIpc({ cmd: "send_text", text: msg })
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
