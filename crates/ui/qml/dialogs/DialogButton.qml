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
    font.letterSpacing: 0.5
    padding: 10
    flat: !root.primary

    palette.buttonText: root.primary ? Theme.accentText : Theme.text

    // Dialogs keep visible focus (decisions/0001 exception): a 2 px ring
    // inside the button edge. On filled primary buttons the ring uses the
    // background color so it stays visible against the accent/danger fill.
    background: ChamferRect {
        // Primary buttons brighten on hover and deepen when pressed;
        // flat buttons lift to the raised surface on hover.
        fill: root.primary
            ? (root.down
                ? Qt.darker(root.danger ? Theme.danger : Theme.accent, 1.12)
                : root.hovered
                    ? Qt.lighter(root.danger ? Theme.danger : Theme.accent, 1.12)
                    : (root.danger ? Theme.danger : Theme.accent))
            : root.hovered ? Theme.surfaceRaised : "transparent"
        edgeWidth: root.activeFocus ? 2 : (root.primary ? 0 : 1)
        edgeColor: root.activeFocus
            ? (root.primary ? Theme.background : Theme.focus)
            : Theme.border
        cut: 0
        cutBottomRight: 12
    }

    // Enter/Return activates the focused button (Space already does via
    // AbstractButton); without this the first Enter in a dialog is dead.
    Keys.onReturnPressed: root.clicked()
    Keys.onEnterPressed: root.clicked()

    Accessible.name: root.text
}
