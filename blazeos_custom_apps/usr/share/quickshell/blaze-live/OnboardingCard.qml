// ==============================================================================
// Blaze Live Companion — First-Run 3-Step Bilingual Interactive Onboarding Card
// Explains Super+Space hold toggle, Super+Alt+Space universal stop (keeping Esc
// untouched for games/browsers), roaming/chat/voice, and 3 vision/privacy modes.
// ==============================================================================
import QtQuick
import QtQuick.Layouts

Rectangle {
    id: cardRoot

    property bool isTr: true
    property string companionName: "Persephone"
    property color accentColor: "#80d4ff"
    property int stepIndex: 0

    signal completed()

    width: 348
    implicitHeight: contentCol.implicitHeight + 28
    height: implicitHeight
    radius: 16
    color: "#f211151d"
    border.width: 1
    border.color: Qt.rgba(accentColor.r, accentColor.g, accentColor.b, 0.48)

    readonly property var steps: [
        {
            titleTr: "Blaze Live Modu'na Hoş Geldin",
            titleEn: "Welcome to Blaze Live Mode",
            bodyTr: "Super + Boşluk tuşuna kısa basarsan Omnibar açılır, basılı tutarsan " + companionName + " ekrana gelir.\n\nHerhangi bir uygulama veya oyunda anında kapatmak için Super + Alt + Boşluk kullan (Esc oyunlar için serbest bırakılır).",
            bodyEn: "Tap Super + Space for Omnibar, or hold Super + Space to summon/hide " + companionName + ".\n\nPress Super + Alt + Space anytime to stop immediately (Esc stays untouched for games and browsers).",
            badgeTr: "1 / 3 · Kısayollar",
            badgeEn: "1 / 3 · Shortcuts"
        },
        {
            titleTr: "Gez, Konuş veya Yaz",
            titleEn: "Roam, Speak, or Type",
            bodyTr: companionName + " ekranında çerçevesiz gezer ve oyun/IDE odağını çalmaz.\n\nSürükleyerek istediğin yere taşı, üzerine tıklayıp sohbet balonundan yaz veya mikrofonla sesli konuş. Konuşurken tek tıkla sözünü kesebilirsin.",
            bodyEn: companionName + " floats framelessly without stealing focus from your game or editor.\n\nDrag to reposition, click to open the floating chat bubble, or tap the mic to talk hands-free with instant barge-in.",
            badgeTr: "2 / 3 · Etkileşim",
            badgeEn: "2 / 3 · Interaction"
        },
        {
            titleTr: "3 Görüş Modu & Gizlilik",
            titleEn: "3 Vision Modes & Privacy",
            bodyTr: "İsteğe Bağlı (varsayılan), Sürekli Sessiz (RAM tamponu) veya Sürekli Proaktif modlar arasında tek tıkla geçebilirsin.\n\nHem bulut hem yerel Ollama desteklenir. Şifre yöneticisi ve gizli pencerelerde ekran görme otomatik durur; oyunlarda anti-cheat güvenli Salt-Okunur Co-Pilot çalışır.",
            bodyEn: "Switch anytime between On-Demand (default), Continuous Silent (RAM ring buffer), and Continuous Proactive.\n\nSupports both Cloud and 100% local Ollama models. Automatically pauses on password managers/private windows, and runs Read-Only Co-Pilot over games.",
            badgeTr: "3 / 3 · Görüş & KVKK",
            badgeEn: "3 / 3 · Vision & Privacy"
        }
    ]

    ColumnLayout {
        id: contentCol
        anchors.fill: parent
        anchors.margins: 14
        spacing: 10

        RowLayout {
            Layout.fillWidth: true
            spacing: 8

            Rectangle {
                radius: 99
                color: Qt.rgba(cardRoot.accentColor.r, cardRoot.accentColor.g, cardRoot.accentColor.b, 0.18)
                border.width: 1
                border.color: Qt.rgba(cardRoot.accentColor.r, cardRoot.accentColor.g, cardRoot.accentColor.b, 0.45)
                implicitWidth: badgeText.implicitWidth + 16
                implicitHeight: 22

                Text {
                    id: badgeText
                    anchors.centerIn: parent
                    text: cardRoot.isTr ? cardRoot.steps[cardRoot.stepIndex].badgeTr : cardRoot.steps[cardRoot.stepIndex].badgeEn
                    color: cardRoot.accentColor
                    font.pixelSize: 11
                    font.weight: Font.Bold
                }
            }

            Item { Layout.fillWidth: true }

            // Skip button
            Rectangle {
                radius: 8
                color: skipArea.containsMouse ? "#26ffffff" : "transparent"
                implicitWidth: skipTxt.implicitWidth + 12
                implicitHeight: 22

                Text {
                    id: skipTxt
                    anchors.centerIn: parent
                    text: cardRoot.isTr ? "Atla" : "Skip"
                    color: "#94a3b8"
                    font.pixelSize: 12
                    font.weight: Font.Medium
                }

                MouseArea {
                    id: skipArea
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: cardRoot.completed()
                }
            }
        }

        Text {
            Layout.fillWidth: true
            text: cardRoot.isTr ? cardRoot.steps[cardRoot.stepIndex].titleTr : cardRoot.steps[cardRoot.stepIndex].titleEn
            color: "#f8fafc"
            font.pixelSize: 15
            font.weight: Font.Bold
            wrapMode: Text.Wrap
        }

        Text {
            Layout.fillWidth: true
            text: cardRoot.isTr ? cardRoot.steps[cardRoot.stepIndex].bodyTr : cardRoot.steps[cardRoot.stepIndex].bodyEn
            color: "#cbd5e1"
            font.pixelSize: 12
            lineHeight: 1.28
            wrapMode: Text.Wrap
        }

        RowLayout {
            Layout.fillWidth: true
            Layout.topMargin: 2
            spacing: 8

            // Step progress dots
            Row {
                spacing: 6
                Repeater {
                    model: 3
                    Rectangle {
                        width: index === cardRoot.stepIndex ? 18 : 6
                        height: 6
                        radius: 3
                        color: index === cardRoot.stepIndex ? cardRoot.accentColor : "#475569"
                        Behavior on width { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
                    }
                }
            }

            Item { Layout.fillWidth: true }

            // Back button (steps 2 & 3)
            Rectangle {
                visible: cardRoot.stepIndex > 0
                radius: 9
                color: backArea.containsMouse ? "#24ffffff" : "#14ffffff"
                border.width: 1
                border.color: "#28ffffff"
                implicitWidth: backTxt.implicitWidth + 18
                implicitHeight: 28

                Text {
                    id: backTxt
                    anchors.centerIn: parent
                    text: cardRoot.isTr ? "Geri" : "Back"
                    color: "#e2e8f0"
                    font.pixelSize: 12
                    font.weight: Font.DemiBold
                }

                MouseArea {
                    id: backArea
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: cardRoot.stepIndex = Math.max(0, cardRoot.stepIndex - 1)
                }
            }

            // Next / Start primary button
            Rectangle {
                radius: 9
                color: nextArea.containsMouse ? Qt.lighter(cardRoot.accentColor, 1.08) : cardRoot.accentColor
                implicitWidth: nextTxt.implicitWidth + 22
                implicitHeight: 28

                Text {
                    id: nextTxt
                    anchors.centerIn: parent
                    text: cardRoot.stepIndex < 2
                        ? (cardRoot.isTr ? "İleri" : "Next")
                        : (cardRoot.isTr ? "Başla" : "Start")
                    color: "#0b1120"
                    font.pixelSize: 12
                    font.weight: Font.Bold
                }

                MouseArea {
                    id: nextArea
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: {
                        if (cardRoot.stepIndex < 2) {
                            cardRoot.stepIndex += 1
                        } else {
                            cardRoot.completed()
                        }
                    }
                }
            }
        }
    }
}
