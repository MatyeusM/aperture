import QtQuick
import Aperture 1.0

// In-scene hover bubble (full filename, button labels). Deliberately NOT
// the ToolTip popup: on Wayland the tooltip is a separate surface that
// captures the pointer, so clicks on it never reach the item below.
// This bubble lives in the same scene and contains no MouseArea, so
// presses/drags pass through to whatever is underneath.
Item {
    id: root

    property string text: ""
    property int maxWidth: 520

    implicitWidth: Math.min(label.implicitWidth + Theme.spaceMd * 2, root.maxWidth)
    implicitHeight: label.implicitHeight + Theme.spaceSm * 2

    Rectangle {
        anchors.fill: parent
        color: Theme.surfaceRaised
        border.width: 1
        border.color: Theme.border
    }

    Text {
        id: label
        anchors.centerIn: parent
        width: Math.min(implicitWidth, root.maxWidth - Theme.spaceMd * 2)
        text: root.text
        color: Theme.text
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontBase
        textFormat: Text.PlainText
        elide: Text.ElideRight
        maximumLineCount: 1
    }
}
