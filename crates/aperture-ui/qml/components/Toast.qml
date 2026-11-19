import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Aperture 1.0

Rectangle {
    id: root

    property string message: ""
    property string kind: "info"
    property var controller: null
    property string clearMethod: "clearToast"

    visible: root.message.length > 0
    width: Math.min(520, label.implicitWidth + Theme.space2xl * 2)
    height: 42
    color: Theme.surfaceRaised
    border.width: 1
    border.color: root.kind === "error" ? Theme.danger : Theme.accent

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
            elide: Text.ElideRight
            Layout.fillWidth: true
        }

        IconButton {
            iconName: "close"
            label: qsTr("Dismiss notification")
            iconPx: 14
            onClicked: {
                root.clear();
                timer.stop();
            }
        }
    }

    Timer {
        id: timer
        interval: 3400
        onTriggered: root.clear()
    }

    onMessageChanged: {
        if (root.message.length)
            timer.restart();
        else
            timer.stop();
    }
}
