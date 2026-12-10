import QtQuick
import QtQuick.Controls
import Aperture 1.0

// Shared dialog chrome: header, footer, and content all use the app palette.
Dialog {
    // Without an explicit implicit size the Basic style collapses content to
    // the title and footer, clipping prompts and text fields.
    implicitWidth: 460
    implicitHeight: 220

    palette.window: Theme.surfaceRaised
    palette.windowText: Theme.text
    palette.base: Theme.surface
    palette.text: Theme.text
    palette.button: Theme.surfaceRaised
    palette.buttonText: Theme.text
    palette.highlight: Theme.accent
    palette.highlightedText: Theme.accentText

    // Keep dialogs centered in the window. Qt Quick Controls overlays do not
    // honor anchors.centerIn, so position explicitly once the parent is known.
    onParentChanged: reposition()
    Component.onCompleted: reposition()

    function reposition() {
        if (!parent)
            return;
        x = Math.max(0, (parent.width - width) / 2);
        y = Math.max(0, (parent.height - height) / 2);
    }
    onWidthChanged: reposition()
    onHeightChanged: reposition()

    background: ChamferRect {
        fill: Theme.surfaceRaised
        edgeColor: Theme.border
        edgeWidth: 1
        cut: 0
        cutTopRight: 20
        cutBottomLeft: 20
    }
}
