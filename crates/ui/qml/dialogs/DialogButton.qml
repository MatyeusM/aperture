import QtQuick
import QtQuick.Controls
import Aperture 1.0

// Button used in every dialog footer, semibold throughout.
// Primary actions are outlined in the brand colour (accent, or danger
// for destructive confirms) with brand-coloured text on the base
// surface; hover/focus inverts them — brand fill, dark text — and
// pressing deepens the fill. Secondary actions keep muted-white text
// and a faint border; hovering turns text + border brand-coloured.
// Colour changes animate over Theme.fastMs.
// Dialogs keep visible focus (decisions/0001 exception): a focused
// primary inverts like a hovered one; a focused secondary instead
// gets a 2 px focus border (text unchanged), so the safe default —
// e.g. Cancel on a destructive confirm — never reads as the primary.
Button {
    id: root

    property bool primary: false
    property bool danger: false

    readonly property color brand: (root.primary && root.danger) ? Theme.danger : Theme.accent
    readonly property bool engaged: root.hovered || root.activeFocus
    // Not readonly: Behavior below needs a writable property to animate.
    property color labelColor: root.primary
        ? ((root.engaged || root.down) ? Theme.accentText : root.brand)
        : root.down ? Qt.darker(Theme.accent, 1.12)
            : root.hovered ? Theme.accent : Theme.text

    Behavior on labelColor {
        ColorAnimation { duration: Theme.duration(Theme.fastMs) }
    }

    font.family: Theme.fontFamily
    font.pixelSize: Theme.fontBase
    font.weight: Font.DemiBold
    font.letterSpacing: 0.5
    padding: 10
    flat: !root.primary

    palette.buttonText: root.labelColor

    background: ChamferRect {
        fill: root.primary
            ? (root.down
                ? Qt.darker(root.brand, 1.12)
                : root.engaged ? root.brand : Theme.surface)
            : root.down ? Theme.selection : Theme.surface
        edgeWidth: root.primary ? 2 : (root.activeFocus ? 2 : 1)
        edgeColor: root.primary
            ? (root.down ? Qt.darker(root.brand, 1.12) : root.brand)
            : root.down ? Qt.darker(Theme.accent, 1.12)
                : root.hovered ? Theme.accent
                    : root.activeFocus ? Theme.focus : Theme.border
        cut: 0
        cutBottomRight: 12

        Behavior on fill {
            ColorAnimation { duration: Theme.duration(Theme.fastMs) }
        }
        Behavior on edgeColor {
            ColorAnimation { duration: Theme.duration(Theme.fastMs) }
        }
    }

    // Enter/Return activates the focused button (Space already does via
    // AbstractButton); without this the first Enter in a dialog is dead.
    Keys.onReturnPressed: root.clicked()
    Keys.onEnterPressed: root.clicked()

    Accessible.name: root.text
}
