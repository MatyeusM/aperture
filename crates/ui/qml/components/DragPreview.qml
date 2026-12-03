import QtQuick
import QtQuick.Controls
import Aperture 1.0

// The item Qt Quick grabs as the drag image. A MouseArea moves it under the
// pointer; `hotX`/`hotY` keep the grab point locked to the cursor. Keep it
// visible from mouse press until release so the grab is never empty.
Item {
    id: root

    property var paths: []
    property var icons: []
    property int maxRows: 3
    property int glyph: 18
    property int hotX: 18
    property int hotY: 14

    readonly property int shown: Math.min(root.paths.length, root.maxRows)

    width: 196
    height: 12 + root.shown * 26 + (root.paths.length > root.maxRows ? 22 : 0)

    Rectangle {
        anchors.fill: parent
        color: Theme.surfaceRaised
        opacity: 0.96
        border.width: 1
        border.color: Theme.accent
    }

    Column {
        anchors.fill: parent
        anchors.margins: 6
        spacing: 4

        Repeater {
            model: root.shown

            Row {
                width: parent.width
                height: 22
                spacing: Theme.spaceSm

                Item {
                    width: root.glyph
                    height: 22
                    AppIcon {
                        anchors.centerIn: parent
                        name: root.icons[index] || "file-outline"
                        size: root.glyph
                        tint: Theme.accent
                    }
                }

                Text {
                    anchors.verticalCenter: parent.verticalCenter
                    width: parent.width - root.glyph - Theme.spaceSm
                    text: Paths.name(root.paths[index])
                    color: Theme.text
                    font.family: Theme.fontFamily
                    font.pixelSize: Theme.fontSm
                    font.weight: Font.Medium
                    elide: Text.ElideRight
                }
            }
        }

        Text {
            x: root.glyph + Theme.spaceSm
            visible: root.paths.length > root.maxRows
            text: qsTr("+%1 more").arg(root.paths.length - root.maxRows)
            color: Theme.textMuted
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontSm
            font.weight: Font.Medium
        }
    }
}
