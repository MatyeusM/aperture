import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Aperture 1.0

ChamferRect {
    id: root

    property string message: ""
    property string kind: "info"
    property var controller: null
    property string clearMethod: "clearToast"

    visible: root.message.length > 0
    width: Math.min(520, label.implicitWidth + Theme.space2xl * 2)
    // Grows with wrapped text instead of eliding long errors away.
    height: Math.max(42, label.implicitHeight + Theme.space2xl)
    fill: Theme.surfaceRaised
    edgeWidth: 1
    edgeColor: root.kind === "error" ? Theme.danger : Theme.accent
    cut: 0
    cutTopRight: 12
    cutBottomLeft: 12

    opacity: root.visible ? 1 : 0
    Behavior on opacity {
        NumberAnimation { duration: Theme.duration(Theme.fastMs) }
    }

    Accessible.name: root.message
    Accessible.role: Accessible.Notification

    function clear() {
        if (!root.controller)
            return;
        if (root.clearMethod === "clearMessage")
            root.controller.clearMessage();
        else
            root.controller.clearToast();
    }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: Theme.spaceLg
        anchors.rightMargin: Theme.spaceSm
        spacing: Theme.spaceMd

        AppIcon {
            name: root.kind === "error" ? "alert-circle-outline" : "information-outline"
            size: 18
            tint: root.kind === "error" ? Theme.danger : Theme.accent
        }

        Text {
            id: label
            text: root.message
            color: Theme.text
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBase
            wrapMode: Text.WordWrap
            Layout.fillWidth: true
        }
    }

    // Clicking anywhere on the toast dismisses it immediately (no
    // separate close button to crowd the text).
    MouseArea {
        anchors.fill: parent
        cursorShape: Qt.PointingHandCursor
        onClicked: {
            root.clear();
            timer.stop();
        }
    }

    HoverHandler {
        id: hoverHandler
        onHoveredChanged: {
            if (!root.visible)
                return;
            if (hovered)
                timer.stop();
            else
                timer.restart();
        }
    }

    Timer {
        id: timer
        // Errors carry actionable text (long paths, recovery hints) and
        // stay until read; info toasts remain brief.
        interval: root.kind === "error" ? 10000 : 3400
        onTriggered: root.clear()
    }

    onMessageChanged: {
        if (root.message.length)
            timer.restart();
        else
            timer.stop();
    }
}
