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
    // Toggle buttons bind `active` to the state they reflect; making the
    // button checkable exposes that state to assistive tech instead of
    // announcing a plain button.
    property bool toggleable: false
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
    // No focus inside tabs (docs/decisions/0001): toolbar/keyboard actions
    // go through shortcuts and menus, not Tab traversal or focus rings
    // competing with the active-toggle fill.
    focusPolicy: Qt.NoFocus
    checkable: root.toggleable
    checked: root.toggleable ? root.active : false

    Accessible.name: root.label
    Accessible.description: root.label
    ToolTip.text: root.label
    ToolTip.visible: root.hovered
    ToolTip.delay: 400

    background: ChamferRect {
        // The active fill is the only persistent state; hover/down are
        // transient pointer feedback. No focus ring (decisions/0001).
        fill: root.down ? Theme.surfaceRaised
            : root.active ? Theme.selection
            : root.hovered ? Theme.surfaceRaised : "transparent"
        // One cut per button: bottom-right only, sized to read.
        cut: 0
        cutBottomRight: 8

        ChamferRect {
            anchors.fill: parent
            fill: Theme.accent
            opacity: root.flash * 0.6
            cut: 0
            cutBottomRight: 8
        }
    }

    contentItem: AppIcon {
        name: root.iconName
        tint: root.active || root.flash > 0 ? Theme.accent : root.tint
        size: root.iconPx
        anchors.centerIn: parent
    }
}
