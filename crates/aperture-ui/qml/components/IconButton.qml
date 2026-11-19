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
        color: root.down ? Theme.surfaceRaised
            : root.active ? Theme.selection
            : root.hovered ? Theme.surfaceRaised : "transparent"
        // Active state is a fill, not a border. The only outline is the
        // keyboard focus ring.
        border.width: root.activeFocus ? 2 : 0
        border.color: Theme.focus
    }

    contentItem: AppIcon {
        name: root.iconName
        tint: root.active ? Theme.accent : root.tint
        size: root.iconPx
        anchors.centerIn: parent
    }
}
