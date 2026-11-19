import QtQuick
import QtQuick.Controls
import Aperture 1.0

// Shared dialog chrome: header, footer, and content all use the app palette.
Dialog {
    palette.window: Theme.surfaceRaised
    palette.windowText: Theme.text
    palette.base: Theme.surface
    palette.text: Theme.text
    palette.button: Theme.surfaceRaised
    palette.buttonText: Theme.text
    palette.highlight: Theme.accent
    palette.highlightedText: Theme.accentText

    background: Rectangle {
        color: Theme.surfaceRaised
        border.width: 1
        border.color: Theme.border
    }
}
