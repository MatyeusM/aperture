import QtQuick
import QtQuick.Controls
import Aperture 1.0

Menu {
    id: root

    palette.window: Theme.surfaceRaised
    palette.windowText: Theme.text
    palette.base: Theme.surface
    palette.text: Theme.text
    palette.highlight: Theme.accent
    palette.highlightedText: Theme.accentText
    palette.button: Theme.surfaceRaised
    palette.buttonText: Theme.text

    // Without an implicit size the custom background can collapse the popup
    // to a one-pixel line in the Basic style.
    implicitWidth: 220

    background: Rectangle {
        implicitWidth: 220
        color: Theme.surfaceRaised
        border.width: 1
        border.color: Theme.border
    }
}
