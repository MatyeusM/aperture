import QtQuick
import QtQuick.Controls
import Aperture 1.0

Button {
    id: root

    property string iconName: ""
    property string label: ""
    property int iconPx: 18
    property color tint: Theme.text
    property bool active: false
    property bool focusOutline: false
    property bool pingOnClick: false
    property real flash: 0

    function ping() {
        flashAnimation.restart();
    }

    NumberAnimation {
        id: flashAnimation
        target: root
        property: "flash"
        from: 1
        to: 0
        duration: Theme.duration(Theme.fastMs)
    }

    onClicked: {
        if (root.pingOnClick)
            root.ping();
    }

    width: 32
    height: 32
    padding: 0
    display: AbstractButton.IconOnly
    focusPolicy: Qt.StrongFocus

    Accessible.name: root.label
    Accessible.description: root.label
    ToolTip.text: root.label
    ToolTip.visible: root.hovered
    ToolTip.delay: 400

    background: Rectangle {
        // Focus is deliberately invisible on toolbar buttons: their keyboard
        // counterpart is a shortcut. The More button opts into an outline.
        color: root.down ? Theme.surfaceRaised
            : root.active ? Theme.selection
            : root.hovered ? Theme.surfaceRaised : "transparent"
        border.width: root.focusOutline && root.activeFocus ? 2 : 0
        border.color: Theme.focus

        Rectangle {
            anchors.fill: parent
            color: Theme.accent
            opacity: root.flash * 0.6
        }
    }

    contentItem: AppIcon {
        name: root.iconName
        tint: root.active || root.flash > 0 ? Theme.accent : root.tint
        size: root.iconPx
        anchors.centerIn: parent
    }
}
