import QtQuick
import QtQuick.Controls
import Aperture 1.0

// Flat button used in every dialog footer. Primary actions are filled with the
// brand color; secondary actions stay flat with a visible hover state.
Button {
    id: root

    property bool primary: false
    property bool danger: false

    font.family: Theme.fontFamily
    font.pixelSize: Theme.fontBase
    padding: 10
    flat: !root.primary

    palette.buttonText: root.primary ? Theme.accentText : Theme.text

    background: Rectangle {
        color: root.primary
            ? (root.danger ? Theme.danger : Theme.accent)
            : root.hovered ? Theme.surfaceRaised : "transparent"
        border.width: root.primary ? 0 : 1
        border.color: Theme.border
    }

    Accessible.name: root.text
}
