// ==============================================================================
// Blaze AI Motion — Live Companion Multi-Monitor Wayland Overlay (`shell.qml`)
// ==============================================================================
// - Unslop quiet chrome design matching Blaze AI Motion Studio (`resolved_theme`)
// - Strict Wayland click-through `mask: Region`: inactive monitors are 100%
//   click-through; active monitor accepts pointer input ONLY on the avatar,
//   open floating chat bubble, or first-run onboarding card.
// - `EdgeAurora`, `PointerOverlay`, and `AiCursorOverlay` are NEVER in `mask: Region`.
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
    property bool ttsEnabled: true
    property bool desktopControlEnabled: true
    property string activeOutput: ""
    property bool sensitivePaused: false
    property bool copilotReadOnly: false
    property string allowlistedGame: ""
    property string driveGameName: ""
    property bool anticheatBlocked: false
    property bool liveGameDriverEnabled: true
    property bool driveActive: false
    property bool drivePausedUnfocused: false
    property string driveGoal: ""
    property real driveSteer: 0.0
    property real driveThrottle: 0.0
    property real driveBrake: 0.0
    property bool driveHandbrake: false
    property bool driveStallRecovery: false
    property string voiceState: "idle"
    property real voiceRms: 0.0
    property string streamingStatus: ""
    property string streamingDraft: ""

    property real avatarNormX: 0.86
    property real avatarNormY: 0.78
    property bool bubbleOpen: false
    property double lastLocalBubbleToggleMs: 0

    // Blaze AI Motion Studio Unslop palette tokens (hex only, never CSS rgba)
    property bool stIsLight: false
    property color stCanvas: "#141416"
    property color stSurface: "#19191c"
    property color stRaised: "#222226"
    property color stTextPrimary: "#ededed"
    property color stTextSecondary: "#a1a1a6"
    property color stTextMuted: "#85858b"
    property color stAccent: "#e4e4e7"
    property color stAccentFg: "#171717"
    property color stPositive: "#4cc38a"
    property color stWarning: "#d9a03f"
    property color stDanger: "#e5484d"
    property int stRadiusCard: 14
    property int stRadiusControl: 10

    readonly property color hairlineBorder: stIsLight
        ? Qt.rgba(0.06, 0.09, 0.16, 0.14)
        : Qt.rgba(1.0, 1.0, 1.0, 0.10)
    readonly property color subtleHoverBg: stIsLight
        ? Qt.rgba(0.06, 0.09, 0.16, 0.06)
        : Qt.rgba(1.0, 1.0, 1.0, 0.07)

    // Material You wallpaper-derived perimeter aurora tokens (EdgeAurora only)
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

    // Independent AI desktop cursor state (`ai_cursor`)
    property bool aiCursorActive: false
    property real aiCursorX: 0.5
    property real aiCursorY: 0.5
    property string aiCursorMode: "move"
    property string aiCursorLabel: ""
    property int aiCursorDurationMs: 12000
    property int aiCursorNonce: 0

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
            if (ev.bubble_open !== undefined && (Date.now() - liveRoot.lastLocalBubbleToggleMs) > 1500) {
                bubbleOpen = !!ev.bubble_open
            }
            if (ev.is_cloud !== undefined) isCloud = !!ev.is_cloud
            if (ev.provider_label !== undefined) providerLabel = String(ev.provider_label)
            if (ev.tts_enabled !== undefined) ttsEnabled = !!ev.tts_enabled
            if (ev.desktop_control_enabled !== undefined) desktopControlEnabled = !!ev.desktop_control_enabled
            if (ev.active_output !== undefined) activeOutput = String(ev.active_output)
            if (ev.sensitive_paused !== undefined) sensitivePaused = !!ev.sensitive_paused
            if (ev.copilot_readonly !== undefined) copilotReadOnly = !!ev.copilot_readonly
            if (ev.allowlisted_game !== undefined) {
                allowlistedGame = String(ev.allowlisted_game)
                if (allowlistedGame !== "") driveGameName = allowlistedGame
            }
            if (ev.anticheat_blocked !== undefined) anticheatBlocked = !!ev.anticheat_blocked
            if (ev.live_game_driver_enabled !== undefined) liveGameDriverEnabled = !!ev.live_game_driver_enabled
            if (ev.drive_active !== undefined) {
                var prevDriving = driveActive
                driveActive = !!ev.drive_active
                if (!prevDriving && driveActive && !bubbleOpen) {
                    lastLocalBubbleToggleMs = Date.now()
                    bubbleOpen = true
                    sendIpc({ cmd: "bubble_state", open: true })
                }
                if (!driveActive) driveGameName = allowlistedGame
            }
            if (ev.drive_goal !== undefined) driveGoal = String(ev.drive_goal)
            if (typeof ev.avatar_x === "number" && isFinite(ev.avatar_x) && ev.avatar_x >= 0.02 && ev.avatar_x <= 0.98) {
                avatarNormX = Math.max(0.05, Math.min(0.95, ev.avatar_x))
            }
            if (typeof ev.avatar_y === "number" && isFinite(ev.avatar_y) && ev.avatar_y >= 0.02 && ev.avatar_y <= 0.98) {
                avatarNormY = Math.max(0.05, Math.min(0.95, ev.avatar_y))
            }
            if (ev.palette) {
                if (ev.palette.primary) auroraPrimary = ev.palette.primary
                if (ev.palette.secondary) auroraSecondary = ev.palette.secondary
                if (ev.palette.tertiary) auroraTertiary = ev.palette.tertiary
                if (ev.palette.container) auroraContainer = ev.palette.container
            }
            if (ev.studio_theme) {
                if (ev.studio_theme.is_light !== undefined) stIsLight = !!ev.studio_theme.is_light
                if (ev.studio_theme.canvas_hex) stCanvas = ev.studio_theme.canvas_hex
                if (ev.studio_theme.surface_hex) stSurface = ev.studio_theme.surface_hex
                if (ev.studio_theme.raised_hex) stRaised = ev.studio_theme.raised_hex
                if (ev.studio_theme.text_primary) stTextPrimary = ev.studio_theme.text_primary
                if (ev.studio_theme.text_secondary) stTextSecondary = ev.studio_theme.text_secondary
                if (ev.studio_theme.text_muted) stTextMuted = ev.studio_theme.text_muted
                if (ev.studio_theme.accent_hex) stAccent = ev.studio_theme.accent_hex
                if (ev.studio_theme.accent_fg) stAccentFg = ev.studio_theme.accent_fg
                if (ev.studio_theme.positive) stPositive = ev.studio_theme.positive
                if (ev.studio_theme.warning) stWarning = ev.studio_theme.warning
                if (ev.studio_theme.danger) stDanger = ev.studio_theme.danger
                if (typeof ev.studio_theme.radius_card === "number") {
                    stRadiusCard = Math.max(8, Math.min(20, Math.round(ev.studio_theme.radius_card)))
                }
                if (typeof ev.studio_theme.radius_control === "number") {
                    stRadiusControl = Math.max(6, Math.min(14, Math.round(ev.studio_theme.radius_control)))
                }
            }
            break

        case "open_bubble":
            lastLocalBubbleToggleMs = Date.now()
            bubbleOpen = true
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

        case "ai_cursor":
            if (ev.output) activeOutput = String(ev.output)
            aiCursorX = typeof ev.x === "number" ? ev.x : 0.5
            aiCursorY = typeof ev.y === "number" ? ev.y : 0.5
            aiCursorMode = String(ev.mode || "move")
            aiCursorLabel = String(ev.label || "")
            aiCursorDurationMs = typeof ev.duration_ms === "number" ? ev.duration_ms : 12000
            aiCursorActive = true
            aiCursorNonce += 1
            break

        case "ai_cursor_hide":
            aiCursorActive = false
            break

        case "bubble_message":
            lastLocalBubbleToggleMs = Date.now()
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
            lastLocalBubbleToggleMs = Date.now()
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

        case "stream_status":
            if (ev.status !== undefined) streamingStatus = String(ev.status)
            break

        case "stream_delta":
            if (ev.text !== undefined) streamingDraft = String(ev.text)
            break

        case "stream_end":
            streamingStatus = ""
            streamingDraft = ""
            break

        case "drive_telemetry":
            var wasDriving = driveActive
            if (ev.active !== undefined) driveActive = !!ev.active
            if (ev.paused_unfocused !== undefined) drivePausedUnfocused = !!ev.paused_unfocused
            if (ev.game_name !== undefined && String(ev.game_name) !== "") {
                allowlistedGame = String(ev.game_name)
                driveGameName = String(ev.game_name)
            }
            if (ev.goal !== undefined) driveGoal = String(ev.goal)
            if (typeof ev.steer === "number") driveSteer = Math.max(-1.0, Math.min(1.0, ev.steer))
            if (typeof ev.throttle === "number") driveThrottle = Math.max(0.0, Math.min(1.0, ev.throttle))
            if (typeof ev.brake === "number") driveBrake = Math.max(0.0, Math.min(1.0, ev.brake))
            if (ev.handbrake !== undefined) driveHandbrake = !!ev.handbrake
            if (ev.stall_recovery !== undefined) driveStallRecovery = !!ev.stall_recovery
            if (!wasDriving && driveActive && !bubbleOpen) {
                lastLocalBubbleToggleMs = Date.now()
                bubbleOpen = true
                sendIpc({ cmd: "bubble_state", open: true })
            }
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
            readonly property real effW: overlayWin.width > 120
                ? overlayWin.width
                : (modelData && modelData.width > 120 ? modelData.width : 1920)
            readonly property real effH: overlayWin.height > 120
                ? overlayWin.height
                : (modelData && modelData.height > 120 ? modelData.height : 1080)
            readonly property bool geometryReady: overlayWin.width > 120 && overlayWin.height > 120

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
            // armed the chat input, and IMMEDIATELY drops to None on Esc or bubble collapse.
            WlrLayershell.keyboardFocus: (isActiveScreen && liveRoot.bubbleOpen && inputArmed)
                ? WlrKeyboardFocus.OnDemand
                : WlrKeyboardFocus.None

            // STRICT: Click-through mask ONLY covers avatar, open bubble, or onboarding card on the active monitor!
            // EdgeAurora, PointerOverlay, and AiCursorOverlay are NEVER included here.
            mask: Region {
                x: overlayWin.isActiveScreen ? avatarContainer.x : 0
                y: overlayWin.isActiveScreen ? avatarContainer.y : 0
                width: overlayWin.isActiveScreen ? avatarContainer.width : 0
                height: overlayWin.isActiveScreen ? avatarContainer.height : 0

                Region {
                    x: (overlayWin.isActiveScreen && liveRoot.bubbleOpen) ? chatBubble.x : 0
                    y: (overlayWin.isActiveScreen && liveRoot.bubbleOpen) ? chatBubble.y : 0
                    width: (overlayWin.isActiveScreen && liveRoot.bubbleOpen) ? chatBubble.width : 0
                    height: (overlayWin.isActiveScreen && liveRoot.bubbleOpen) ? chatBubble.height : 0
                }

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
                function onAiCursorNonceChanged() {
                    if (overlayWin.isActiveScreen && liveRoot.aiCursorActive) {
                        aiCursorOverlay.showAt(
                            liveRoot.aiCursorX,
                            liveRoot.aiCursorY,
                            liveRoot.aiCursorMode,
                            liveRoot.aiCursorLabel,
                            liveRoot.aiCursorDurationMs
                        )
                    }
                }
                function onAiCursorActiveChanged() {
                    if (!liveRoot.aiCursorActive) {
                        aiCursorOverlay.hideCursor()
                    }
                }
            }

            // --- Layer 2: Click-Through Visual Target Pointer (`point_at`) ---
            PointerOverlay {
                id: pointerOverlay
                ringColor: liveRoot.stAccent
                secondaryColor: liveRoot.stPositive
            }

            // --- Layer 2b: Independent Visual AI Cursor (`ai_cursor`) ---
            AiCursorOverlay {
                id: aiCursorOverlay
                actorName: liveRoot.companionName
                surfaceColor: liveRoot.stSurface
                borderColor: liveRoot.hairlineBorder
                textColor: liveRoot.stTextPrimary
                mutedColor: liveRoot.stTextSecondary
                accentColor: liveRoot.stPositive
            }

            // --- Layer 3: Frameless Roaming Companion Character ---
            Item {
                id: avatarContainer
                visible: overlayWin.isActiveScreen
                width: 96
                height: 112
                z: 20

                property real targetPxX: Math.max(12, Math.min(overlayWin.effW - width - 12, liveRoot.avatarNormX * overlayWin.effW - width * 0.5))
                property real targetPxY: Math.max(12, Math.min(overlayWin.effH - height - 12, liveRoot.avatarNormY * overlayWin.effH - height * 0.5))

                x: targetPxX
                y: targetPxY

                Behavior on x {
                    enabled: !overlayWin.draggingAvatar && overlayWin.geometryReady
                    SpringAnimation { spring: 3.4; damping: 0.34; mass: 1.0 }
                }
                Behavior on y {
                    enabled: !overlayWin.draggingAvatar && overlayWin.geometryReady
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
                    auroraAccent: liveRoot.stAccent
                }

                // Quiet Unslop nameplate beneath avatar
                Rectangle {
                    anchors.horizontalCenter: parent.horizontalCenter
                    anchors.top: avatarCanvas.bottom
                    anchors.topMargin: 2
                    radius: 8
                    color: liveRoot.stSurface
                    border.width: 1
                    border.color: liveRoot.hairlineBorder
                    width: Math.min(96, nameRow.implicitWidth + 14)
                    height: 20

                    Row {
                        id: nameRow
                        anchors.centerIn: parent
                        spacing: 5

                        Rectangle {
                            width: 5
                            height: 5
                            radius: 3
                            anchors.verticalCenter: parent.verticalCenter
                            color: liveRoot.sensitivePaused
                                ? liveRoot.stTextMuted
                                : (liveRoot.isCloud ? liveRoot.stWarning : liveRoot.stPositive)
                        }

                        Text {
                            id: nameLbl
                            anchors.verticalCenter: parent.verticalCenter
                            text: liveRoot.companionName
                            textFormat: Text.PlainText
                            color: liveRoot.stTextPrimary
                            font.pixelSize: 11
                            font.weight: Font.DemiBold
                            elide: Text.ElideRight
                            width: Math.min(72, implicitWidth)
                            horizontalAlignment: Text.AlignHCenter
                        }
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
                            if (!overlayWin.geometryReady) return
                            var pt = mapToItem(overlayWin.contentItem, mouse.x, mouse.y)
                            var dx = pt.x - pressWinX
                            var dy = pt.y - pressWinY
                            if (Math.hypot(dx, dy) > 10) {
                                movedDuringDrag = true
                                overlayWin.draggingAvatar = true
                            }
                            if (overlayWin.draggingAvatar) {
                                var nx = Math.max(12, Math.min(overlayWin.effW - avatarContainer.width - 12, startContX + dx))
                                var ny = Math.max(12, Math.min(overlayWin.effH - avatarContainer.height - 12, startContY + dy))
                                liveRoot.avatarNormX = Math.max(0.05, Math.min(0.95, (nx + avatarContainer.width * 0.5) / overlayWin.effW))
                                liveRoot.avatarNormY = Math.max(0.05, Math.min(0.95, (ny + avatarContainer.height * 0.5) / overlayWin.effH))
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
                            if (overlayWin.geometryReady) {
                                liveRoot.sendIpc({
                                    cmd: "avatar_dragged",
                                    x: liveRoot.avatarNormX,
                                    y: liveRoot.avatarNormY
                                })
                            }
                        } else if (!movedDuringDrag) {
                            if (liveRoot.voiceState === "speaking") {
                                liveRoot.sendIpc({ cmd: "barge_in" })
                            } else {
                                liveRoot.lastLocalBubbleToggleMs = Date.now()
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
                accentColor: liveRoot.stAccent
                z: 28

                x: Math.max(16, Math.min(overlayWin.effW - width - 16, avatarContainer.x + avatarContainer.width * 0.5 - width * 0.5))
                y: (avatarContainer.y - height - 14 >= 16)
                    ? (avatarContainer.y - height - 14)
                    : Math.min(overlayWin.effH - height - 16, avatarContainer.y + avatarContainer.height + 12)

                onCompleted: {
                    liveRoot.onboardingSeen = true
                    liveRoot.sendIpc({ cmd: "onboarding_complete" })
                }
            }

            // --- Layer 5: Blaze AI Motion Unslop Floating Companion Bubble ---
            Rectangle {
                id: chatBubble
                visible: overlayWin.isActiveScreen && liveRoot.bubbleOpen
                width: 384
                height: Math.min(460, Math.max(176, bubbleLayout.implicitHeight + 22))
                radius: liveRoot.stRadiusCard
                color: liveRoot.stCanvas
                border.width: 1
                border.color: liveRoot.hairlineBorder
                z: 25

                x: Math.max(14, Math.min(overlayWin.effW - width - 14, avatarContainer.x + avatarContainer.width * 0.5 - width * 0.5))
                y: (avatarContainer.y - height - 12 >= 14)
                    ? (avatarContainer.y - height - 12)
                    : Math.min(overlayWin.effH - height - 14, avatarContainer.y + avatarContainer.height + 12)

                ColumnLayout {
                    id: bubbleLayout
                    anchors.fill: parent
                    anchors.margins: 11
                    spacing: 8

                    // Quiet single-line Unslop header + subtle hairline separator
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 6

                        Text {
                            text: liveRoot.companionName
                            textFormat: Text.PlainText
                            color: liveRoot.stTextPrimary
                            font.pixelSize: 13
                            font.weight: Font.Bold
                        }

                        // Quiet clickable route indicator (no neon pill box)
                        Rectangle {
                            radius: liveRoot.stRadiusControl
                            color: routePillMouse.containsMouse ? liveRoot.subtleHoverBg : "transparent"
                            implicitWidth: routeRow.implicitWidth + 10
                            implicitHeight: 22

                            Row {
                                id: routeRow
                                anchors.centerIn: parent
                                spacing: 5

                                Rectangle {
                                    width: 6
                                    height: 6
                                    radius: 3
                                    anchors.verticalCenter: parent.verticalCenter
                                    color: liveRoot.sensitivePaused
                                        ? liveRoot.stTextMuted
                                        : (liveRoot.driveActive
                                            ? liveRoot.stPositive
                                            : (liveRoot.isCloud ? liveRoot.stWarning : liveRoot.stPositive))
                                }

                                Text {
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: liveRoot.sensitivePaused
                                        ? (liveRoot.isTr ? "Duraklatıldı" : "Paused")
                                        : (liveRoot.driveActive
                                            ? "Xbox Pilot"
                                            : (liveRoot.copilotReadOnly
                                                ? "Co-Pilot"
                                                : (liveRoot.isCloud ? liveRoot.providerLabel : (liveRoot.isTr ? "Yerel" : "Local"))))
                                    textFormat: Text.PlainText
                                    color: liveRoot.stTextSecondary
                                    font.pixelSize: 11
                                    font.weight: Font.DemiBold
                                }
                            }

                            MouseArea {
                                id: routePillMouse
                                anchors.fill: parent
                                hoverEnabled: true
                                enabled: !liveRoot.sensitivePaused && !liveRoot.driveActive && !liveRoot.copilotReadOnly
                                cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                                onClicked: liveRoot.sendIpc({ cmd: "toggle_provider" })
                            }
                        }

                        Item { Layout.fillWidth: true }

                        // Ghost vision mode selector
                        Rectangle {
                            radius: liveRoot.stRadiusControl
                            color: vmMouse.containsMouse ? liveRoot.subtleHoverBg : "transparent"
                            implicitWidth: vmTxt.implicitWidth + 10
                            implicitHeight: 22

                            Text {
                                id: vmTxt
                                anchors.centerIn: parent
                                text: liveRoot.visionModeLabel
                                textFormat: Text.PlainText
                                color: liveRoot.stTextMuted
                                font.pixelSize: 11
                                font.weight: Font.Medium
                            }

                            MouseArea {
                                id: vmMouse
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: liveRoot.sendIpc({ cmd: "cycle_vision_mode" })
                            }
                        }

                        // Open Studio ghost button
                        Rectangle {
                            radius: liveRoot.stRadiusControl
                            color: studioMouse.containsMouse ? liveRoot.subtleHoverBg : "transparent"
                            implicitWidth: studioTxt.implicitWidth + 10
                            implicitHeight: 22

                            Text {
                                id: studioTxt
                                anchors.centerIn: parent
                                text: liveRoot.isTr ? "Stüdyo" : "Studio"
                                textFormat: Text.PlainText
                                color: studioMouse.containsMouse ? liveRoot.stTextPrimary : liveRoot.stTextSecondary
                                font.pixelSize: 11
                                font.weight: Font.DemiBold
                            }

                            MouseArea {
                                id: studioMouse
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: liveRoot.sendIpc({ cmd: "open_studio" })
                            }
                        }

                        // Minimize bubble
                        Rectangle {
                            radius: liveRoot.stRadiusControl
                            color: minMouse.containsMouse ? liveRoot.subtleHoverBg : "transparent"
                            implicitWidth: 22
                            implicitHeight: 22
                            Text {
                                anchors.centerIn: parent
                                text: "−"
                                color: liveRoot.stTextMuted
                                font.pixelSize: 13
                                font.weight: Font.Medium
                            }
                            MouseArea {
                                id: minMouse
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    chatInput.focus = false
                                    overlayWin.inputArmed = false
                                    liveRoot.lastLocalBubbleToggleMs = Date.now()
                                    liveRoot.bubbleOpen = false
                                    liveRoot.sendIpc({ cmd: "bubble_state", open: false })
                                }
                            }
                        }

                        // Close Live Mode
                        Rectangle {
                            radius: liveRoot.stRadiusControl
                            color: closeMouse.containsMouse ? Qt.rgba(0.90, 0.28, 0.30, 0.16) : "transparent"
                            implicitWidth: 22
                            implicitHeight: 22
                            Text {
                                anchors.centerIn: parent
                                text: "×"
                                color: closeMouse.containsMouse ? liveRoot.stDanger : liveRoot.stTextMuted
                                font.pixelSize: 14
                                font.weight: Font.Medium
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

                    // Hairline header separator
                    Rectangle {
                        Layout.fillWidth: true
                        height: 1
                        color: liveRoot.hairlineBorder
                    }

                    // Phase 2 Sandbox Driver Control Row (quiet Unslop surface)
                    Rectangle {
                        id: driveActionRow
                        visible: liveRoot.liveGameDriverEnabled
                            && !liveRoot.anticheatBlocked
                            && (liveRoot.allowlistedGame !== "" || liveRoot.driveActive)
                        Layout.fillWidth: true
                        radius: liveRoot.stRadiusControl
                        color: liveRoot.stSurface
                        border.width: 1
                        border.color: liveRoot.hairlineBorder
                        implicitHeight: 30

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 8
                            anchors.rightMargin: 6
                            spacing: 6

                            Rectangle {
                                width: 6
                                height: 6
                                radius: 3
                                color: liveRoot.driveActive ? liveRoot.stPositive : liveRoot.stTextMuted
                            }

                            Text {
                                text: (liveRoot.driveGameName !== ""
                                        ? liveRoot.driveGameName
                                        : (liveRoot.allowlistedGame !== "" ? liveRoot.allowlistedGame : (liveRoot.isTr ? "Oyun" : "Game")))
                                    + (liveRoot.driveActive
                                        ? (liveRoot.isTr ? " · Xbox 360 Aktif" : " · Xbox 360 Live")
                                        : (liveRoot.isTr ? " · Sürüş Hazır" : " · Ready to Drive"))
                                textFormat: Text.PlainText
                                color: liveRoot.stTextPrimary
                                font.pixelSize: 11
                                font.weight: Font.DemiBold
                                elide: Text.ElideRight
                                Layout.fillWidth: true
                            }

                            Rectangle {
                                radius: Math.max(6, liveRoot.stRadiusControl - 2)
                                color: liveRoot.driveActive
                                    ? liveRoot.stDanger
                                    : (driveBtnMouse.containsMouse ? liveRoot.stTextPrimary : liveRoot.stAccent)
                                implicitWidth: driveBtnTxt.implicitWidth + 14
                                implicitHeight: 22

                                Text {
                                    id: driveBtnTxt
                                    anchors.centerIn: parent
                                    text: liveRoot.driveActive
                                        ? (liveRoot.isTr ? "Sürüşü Durdur" : "Stop Driving")
                                        : (liveRoot.isTr ? "Sürüşü Devral" : "Take Wheel")
                                    color: liveRoot.driveActive ? "#ffffff" : liveRoot.stAccentFg
                                    font.pixelSize: 11
                                    font.weight: Font.Bold
                                }

                                MouseArea {
                                    id: driveBtnMouse
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: liveRoot.sendIpc({ cmd: "drive_toggle" })
                                }
                            }
                        }
                    }

                    // Phase 2 Active Virtual Xbox 360 Controller Telemetry HUD Strip
                    Rectangle {
                        id: driveHudStrip
                        visible: liveRoot.driveActive
                        Layout.fillWidth: true
                        radius: liveRoot.stRadiusControl
                        color: liveRoot.stSurface
                        border.width: 1
                        border.color: liveRoot.hairlineBorder
                        implicitHeight: driveHudCol.implicitHeight + 12

                        ColumnLayout {
                            id: driveHudCol
                            anchors.fill: parent
                            anchors.margins: 7
                            spacing: 5

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 6

                                Text {
                                    text: liveRoot.driveStallRecovery
                                        ? (liveRoot.isTr ? "Engel Kurtarma (Geri)" : "Stall Recovery (Rev)")
                                        : (liveRoot.drivePausedUnfocused
                                            ? (liveRoot.isTr ? "Odak Bekleniyor (Nötr)" : "Waiting Focus (Neutral)")
                                            : (liveRoot.driveGameName !== ""
                                                ? liveRoot.driveGameName
                                                : (liveRoot.allowlistedGame !== "" ? liveRoot.allowlistedGame : (liveRoot.isTr ? "Oyun" : "Game"))))
                                    textFormat: Text.PlainText
                                    color: liveRoot.driveStallRecovery ? liveRoot.stWarning : liveRoot.stPositive
                                    font.pixelSize: 11
                                    font.weight: Font.Bold
                                }

                                Item { Layout.fillWidth: true }

                                Text {
                                    text: liveRoot.driveHandbrake
                                        ? (liveRoot.isTr ? "EL FRENİ" : "HANDBRAKE")
                                        : "Xbox 360 · 20 Hz"
                                    textFormat: Text.PlainText
                                    color: liveRoot.driveHandbrake ? liveRoot.stDanger : liveRoot.stTextMuted
                                    font.pixelSize: 10
                                    font.weight: Font.DemiBold
                                }
                            }

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 8

                                ColumnLayout {
                                    Layout.fillWidth: true
                                    spacing: 2
                                    Text {
                                        text: (liveRoot.isTr ? "Direksiyon " : "Steer ") + Math.round(liveRoot.driveSteer * 100) + "%"
                                        textFormat: Text.PlainText
                                        color: liveRoot.stTextSecondary
                                        font.pixelSize: 10
                                    }
                                    Rectangle {
                                        Layout.fillWidth: true
                                        height: 5
                                        radius: 3
                                        color: liveRoot.stRaised
                                        clip: true

                                        Rectangle {
                                            anchors.verticalCenter: parent.verticalCenter
                                            width: Math.max(2, Math.abs(liveRoot.driveSteer) * (parent.width * 0.5))
                                            height: parent.height
                                            radius: 3
                                            x: liveRoot.driveSteer >= 0
                                                ? parent.width * 0.5
                                                : (parent.width * 0.5 - width)
                                            color: liveRoot.stAccent
                                        }
                                        Rectangle {
                                            x: parent.width * 0.5 - 1
                                            width: 2
                                            height: parent.height
                                            color: liveRoot.stTextMuted
                                        }
                                    }
                                }

                                ColumnLayout {
                                    Layout.preferredWidth: 88
                                    spacing: 2
                                    Text {
                                        text: (liveRoot.isTr ? "Gaz " : "Gas ") + Math.round(liveRoot.driveThrottle * 100) + "%"
                                        textFormat: Text.PlainText
                                        color: liveRoot.stPositive
                                        font.pixelSize: 10
                                    }
                                    Rectangle {
                                        Layout.fillWidth: true
                                        height: 5
                                        radius: 3
                                        color: liveRoot.stRaised
                                        clip: true
                                        Rectangle {
                                            width: parent.width * Math.max(0.0, Math.min(1.0, liveRoot.driveThrottle))
                                            height: parent.height
                                            radius: 3
                                            color: liveRoot.stPositive
                                        }
                                    }
                                }

                                ColumnLayout {
                                    Layout.preferredWidth: 80
                                    spacing: 2
                                    Text {
                                        text: (liveRoot.isTr ? "Fren " : "Brake ") + Math.round(liveRoot.driveBrake * 100) + "%"
                                        textFormat: Text.PlainText
                                        color: liveRoot.stDanger
                                        font.pixelSize: 10
                                    }
                                    Rectangle {
                                        Layout.fillWidth: true
                                        height: 5
                                        radius: 3
                                        color: liveRoot.stRaised
                                        clip: true
                                        Rectangle {
                                            width: parent.width * Math.max(0.0, Math.min(1.0, liveRoot.driveBrake))
                                            height: parent.height
                                            radius: 3
                                            color: liveRoot.stDanger
                                        }
                                    }
                                }
                            }

                            Text {
                                visible: liveRoot.driveGoal !== ""
                                Layout.fillWidth: true
                                text: (liveRoot.isTr ? "Hedef: " : "Goal: ") + liveRoot.driveGoal
                                textFormat: Text.PlainText
                                color: liveRoot.stTextSecondary
                                font.pixelSize: 10
                                elide: Text.ElideRight
                            }
                        }
                    }

                    // Clean borderless Blaze AI Motion editorial transcript
                    Flickable {
                        id: chatFlick
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        Layout.minimumHeight: 82
                        Layout.maximumHeight: 246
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
                            spacing: 7

                            Text {
                                visible: chatModel.count === 0 && approvalModel.count === 0 && liveRoot.streamingStatus === "" && liveRoot.streamingDraft === ""
                                Layout.fillWidth: true
                                text: liveRoot.isTr
                                    ? "Ekranını görüyorum. Yazabilir, mikrofonla konuşabilir veya Bak diyebilirsin. (Kapat: Super+Alt+Boşluk)"
                                    : "I can see your screen. Type, speak via mic, or click Look. (Close: Super+Alt+Space)"
                                textFormat: Text.PlainText
                                color: liveRoot.stTextMuted
                                font.pixelSize: 12
                                wrapMode: Text.Wrap
                            }

                            Repeater {
                                model: chatModel
                                Item {
                                    Layout.fillWidth: true
                                    implicitHeight: model.role === "user"
                                        ? (userPill.implicitHeight)
                                        : (model.role === "system" ? sysRow.implicitHeight : assistantTxt.implicitHeight)

                                    // User prompt bubble (compact raised surface)
                                    Rectangle {
                                        id: userPill
                                        visible: model.role === "user"
                                        anchors.right: parent.right
                                        width: Math.min(parent.width - 28, userTxt.implicitWidth + 18)
                                        radius: liveRoot.stRadiusControl
                                        color: liveRoot.stRaised
                                        implicitHeight: userTxt.implicitHeight + 12

                                        Text {
                                            id: userTxt
                                            anchors.centerIn: parent
                                            width: Math.min(parent.width - 18, implicitWidth)
                                            text: model.text
                                            textFormat: Text.PlainText
                                            color: liveRoot.stTextPrimary
                                            font.pixelSize: 12
                                            wrapMode: Text.Wrap
                                        }
                                    }

                                    // Assistant prose (borderless directly on stCanvas — Blaze AI Motion style)
                                    Text {
                                        id: assistantTxt
                                        visible: model.role === "assistant"
                                        width: parent.width
                                        text: model.text
                                        textFormat: Text.PlainText
                                        color: liveRoot.stTextPrimary
                                        font.pixelSize: 13
                                        lineHeight: 1.35
                                        wrapMode: Text.Wrap
                                    }

                                    // Quiet left-bar system notice
                                    RowLayout {
                                        id: sysRow
                                        visible: model.role === "system"
                                        width: parent.width
                                        spacing: 7

                                        Rectangle {
                                            Layout.preferredWidth: 2
                                            Layout.fillHeight: true
                                            radius: 1
                                            color: liveRoot.stWarning
                                        }

                                        Text {
                                            Layout.fillWidth: true
                                            text: model.text
                                            textFormat: Text.PlainText
                                            color: liveRoot.stTextSecondary
                                            font.pixelSize: 11
                                            wrapMode: Text.Wrap
                                        }
                                    }
                                }
                            }

                            // Quiet live streaming / thinking indicator
                            ColumnLayout {
                                visible: liveRoot.streamingStatus !== "" || liveRoot.streamingDraft !== ""
                                Layout.fillWidth: true
                                spacing: 4

                                Text {
                                    visible: liveRoot.streamingStatus !== ""
                                    Layout.fillWidth: true
                                    text: liveRoot.streamingStatus
                                    textFormat: Text.PlainText
                                    color: liveRoot.stTextMuted
                                    font.pixelSize: 11
                                    font.weight: Font.Medium
                                    elide: Text.ElideRight
                                }

                                Text {
                                    visible: liveRoot.streamingDraft !== ""
                                    Layout.fillWidth: true
                                    text: liveRoot.streamingDraft
                                    textFormat: Text.PlainText
                                    color: liveRoot.stTextPrimary
                                    font.pixelSize: 13
                                    lineHeight: 1.35
                                    wrapMode: Text.Wrap
                                }
                            }

                            // Clean Studio-parity approval cards for file edits & commands
                            Repeater {
                                model: approvalModel
                                Rectangle {
                                    Layout.fillWidth: true
                                    radius: liveRoot.stRadiusControl
                                    color: liveRoot.stSurface
                                    border.width: 1
                                    border.color: liveRoot.hairlineBorder
                                    implicitHeight: apprCol.implicitHeight + 14

                                    ColumnLayout {
                                        id: apprCol
                                        anchors.fill: parent
                                        anchors.margins: 7
                                        spacing: 5

                                        Text {
                                            Layout.fillWidth: true
                                            text: model.title
                                            textFormat: Text.PlainText
                                            color: liveRoot.stTextPrimary
                                            font.pixelSize: 12
                                            font.weight: Font.Bold
                                        }
                                        Text {
                                            Layout.fillWidth: true
                                            text: model.summary
                                            textFormat: Text.PlainText
                                            color: liveRoot.stTextSecondary
                                            font.pixelSize: 11
                                            wrapMode: Text.Wrap
                                        }
                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: 6
                                            Item { Layout.fillWidth: true }
                                            Rectangle {
                                                radius: Math.max(6, liveRoot.stRadiusControl - 2)
                                                color: liveRoot.stRaised
                                                border.width: 1
                                                border.color: liveRoot.hairlineBorder
                                                implicitWidth: rejTxt.implicitWidth + 14
                                                implicitHeight: 22
                                                Text {
                                                    id: rejTxt
                                                    anchors.centerIn: parent
                                                    text: liveRoot.isTr ? "Reddet" : "Reject"
                                                    color: liveRoot.stTextSecondary
                                                    font.pixelSize: 11
                                                    font.weight: Font.Medium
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
                                                radius: Math.max(6, liveRoot.stRadiusControl - 2)
                                                color: liveRoot.stAccent
                                                implicitWidth: appTxt.implicitWidth + 14
                                                implicitHeight: 22
                                                Text {
                                                    id: appTxt
                                                    anchors.centerIn: parent
                                                    text: liveRoot.isTr ? "Onayla" : "Approve"
                                                    color: liveRoot.stAccentFg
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

                    // Blaze AI Motion Double-Shell Composer Deck
                    Rectangle {
                        Layout.fillWidth: true
                        radius: liveRoot.stRadiusControl + 2
                        color: liveRoot.stSurface
                        border.width: 1
                        border.color: (chatInput.activeFocus || overlayWin.inputArmed)
                            ? liveRoot.stTextMuted
                            : liveRoot.hairlineBorder
                        implicitHeight: composerDeckCol.implicitHeight + 14

                        ColumnLayout {
                            id: composerDeckCol
                            anchors.fill: parent
                            anchors.margins: 7
                            spacing: 6

                            // Upper input row + circular accent Send button
                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 6

                                Item {
                                    Layout.fillWidth: true
                                    implicitHeight: 28

                                    TextInput {
                                        id: chatInput
                                        anchors.fill: parent
                                        anchors.leftMargin: 4
                                        anchors.rightMargin: 4
                                        verticalAlignment: TextInput.AlignVCenter
                                        color: liveRoot.stTextPrimary
                                        selectionColor: liveRoot.stAccent
                                        selectedTextColor: liveRoot.stAccentFg
                                        font.pixelSize: 12
                                        clip: true

                                        onActiveFocusChanged: {
                                            if (!activeFocus && !inputHover.hovered) {
                                                overlayWin.inputArmed = false
                                            }
                                        }

                                        Keys.onEscapePressed: (event) => {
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

                                    // Pre-arm WlrKeyboardFocus.OnDemand on hover BEFORE first click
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
                                        anchors.leftMargin: 4
                                        visible: chatInput.text.length === 0 && !chatInput.activeFocus
                                        text: liveRoot.isTr ? "Bir şey sor veya komut ver..." : "Ask or command anything..."
                                        color: liveRoot.stTextMuted
                                        font.pixelSize: 12
                                    }
                                }

                                // Circular Send button (Blaze AI Motion style)
                                Rectangle {
                                    width: 28
                                    height: 28
                                    radius: 14
                                    readonly property bool hasDraft: chatInput.text.trim().length > 0
                                    color: hasDraft ? liveRoot.stAccent : liveRoot.stRaised
                                    Text {
                                        anchors.centerIn: parent
                                        text: "↑"
                                        color: parent.hasDraft ? liveRoot.stAccentFg : liveRoot.stTextMuted
                                        font.pixelSize: 14
                                        font.weight: Font.Bold
                                    }
                                    MouseArea {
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

                            // Quiet compact tool strip: Bak · Mikrofon · Ses Açık/Sessiz · İmleç
                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 4

                                // Look Now
                                Rectangle {
                                    radius: Math.max(6, liveRoot.stRadiusControl - 2)
                                    color: lookMouse.containsMouse ? liveRoot.subtleHoverBg : "transparent"
                                    implicitWidth: lookTxt.implicitWidth + 12
                                    implicitHeight: 24
                                    Text {
                                        id: lookTxt
                                        anchors.centerIn: parent
                                        text: liveRoot.isTr ? "Bak" : "Look"
                                        color: lookMouse.containsMouse ? liveRoot.stTextPrimary : liveRoot.stTextSecondary
                                        font.pixelSize: 11
                                        font.weight: Font.Medium
                                    }
                                    MouseArea {
                                        id: lookMouse
                                        anchors.fill: parent
                                        hoverEnabled: true
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: liveRoot.sendIpc({ cmd: "look_now" })
                                    }
                                }

                                // Microphone / Barge-in
                                Rectangle {
                                    radius: Math.max(6, liveRoot.stRadiusControl - 2)
                                    color: liveRoot.voiceState === "listening"
                                        ? Qt.rgba(0.90, 0.28, 0.30, 0.16)
                                        : (liveRoot.voiceState === "speaking"
                                            ? Qt.rgba(0.85, 0.63, 0.25, 0.16)
                                            : (micMouse.containsMouse ? liveRoot.subtleHoverBg : "transparent"))
                                    implicitWidth: micRow.implicitWidth + 12
                                    implicitHeight: 24

                                    Row {
                                        id: micRow
                                        anchors.centerIn: parent
                                        spacing: 5
                                        Rectangle {
                                            visible: liveRoot.voiceState === "listening" || liveRoot.voiceState === "speaking"
                                            width: 6
                                            height: 6
                                            radius: 3
                                            anchors.verticalCenter: parent.verticalCenter
                                            color: liveRoot.voiceState === "listening" ? liveRoot.stDanger : liveRoot.stWarning
                                        }
                                        Text {
                                            anchors.verticalCenter: parent.verticalCenter
                                            text: liveRoot.voiceState === "listening"
                                                ? (liveRoot.isTr ? "Dinliyor" : "Listening")
                                                : (liveRoot.voiceState === "speaking"
                                                    ? (liveRoot.isTr ? "Sustur" : "Stop")
                                                    : (liveRoot.isTr ? "Mikrofon" : "Mic"))
                                            color: liveRoot.voiceState === "listening"
                                                ? liveRoot.stDanger
                                                : (liveRoot.voiceState === "speaking" ? liveRoot.stWarning : (micMouse.containsMouse ? liveRoot.stTextPrimary : liveRoot.stTextSecondary))
                                            font.pixelSize: 11
                                            font.weight: Font.Medium
                                        }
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

                                // Speaker TTS toggle (speaks typed chats too when ON)
                                Rectangle {
                                    radius: Math.max(6, liveRoot.stRadiusControl - 2)
                                    color: ttsMouse.containsMouse ? liveRoot.subtleHoverBg : "transparent"
                                    implicitWidth: ttsRow.implicitWidth + 12
                                    implicitHeight: 24

                                    Row {
                                        id: ttsRow
                                        anchors.centerIn: parent
                                        spacing: 5
                                        Rectangle {
                                            width: 6
                                            height: 6
                                            radius: 3
                                            anchors.verticalCenter: parent.verticalCenter
                                            color: liveRoot.ttsEnabled ? liveRoot.stPositive : liveRoot.stTextMuted
                                        }
                                        Text {
                                            anchors.verticalCenter: parent.verticalCenter
                                            text: liveRoot.ttsEnabled
                                                ? (liveRoot.isTr ? "Ses Açık" : "Voice On")
                                                : (liveRoot.isTr ? "Sessiz" : "Muted")
                                            color: liveRoot.ttsEnabled ? liveRoot.stTextPrimary : liveRoot.stTextMuted
                                            font.pixelSize: 11
                                            font.weight: Font.Medium
                                        }
                                    }

                                    MouseArea {
                                        id: ttsMouse
                                        anchors.fill: parent
                                        hoverEnabled: true
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: liveRoot.sendIpc({ cmd: "toggle_tts" })
                                    }
                                }

                                // Desktop AI Cursor toggle (desktop-only, auto-hidden in games / sensitive windows)
                                Rectangle {
                                    visible: !liveRoot.sensitivePaused
                                        && !liveRoot.copilotReadOnly
                                        && !liveRoot.driveActive
                                        && !liveRoot.anticheatBlocked
                                    radius: Math.max(6, liveRoot.stRadiusControl - 2)
                                    color: curToggleMouse.containsMouse ? liveRoot.subtleHoverBg : "transparent"
                                    implicitWidth: curRow.implicitWidth + 12
                                    implicitHeight: 24

                                    Row {
                                        id: curRow
                                        anchors.centerIn: parent
                                        spacing: 5
                                        Rectangle {
                                            width: 6
                                            height: 6
                                            radius: 3
                                            anchors.verticalCenter: parent.verticalCenter
                                            color: liveRoot.desktopControlEnabled ? liveRoot.stPositive : liveRoot.stTextMuted
                                        }
                                        Text {
                                            anchors.verticalCenter: parent.verticalCenter
                                            text: liveRoot.isTr ? "İmleç" : "Cursor"
                                            color: liveRoot.desktopControlEnabled ? liveRoot.stTextPrimary : liveRoot.stTextMuted
                                            font.pixelSize: 11
                                            font.weight: Font.Medium
                                        }
                                    }

                                    MouseArea {
                                        id: curToggleMouse
                                        anchors.fill: parent
                                        hoverEnabled: true
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: liveRoot.sendIpc({ cmd: "toggle_desktop_control" })
                                    }
                                }

                                Item { Layout.fillWidth: true }
                            }
                        }
                    }
                }
            }
        }
    }
}
