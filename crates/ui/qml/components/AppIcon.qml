import QtQuick
import Qt5Compat.GraphicalEffects
import Aperture 1.0

// Curated MDI icons are monochrome and get tinted. `source` is the one
// exception: a resolved .desktop icon keeps its own colors.
Item {
    id: root

    property string name: ""
    property url source: ""
    property color tint: Theme.text
    property int size: 20

    readonly property bool custom: root.source.toString().length > 0

    implicitWidth: root.size
    implicitHeight: root.size

    Image {
        id: glyph
        anchors.fill: parent
        source: custom ? root.source : Icons.url(root.name)
        sourceSize.width: root.size * 2
        sourceSize.height: root.size * 2
        fillMode: Image.PreserveAspectFit
        smooth: true
        visible: !custom
    }

    Image {
        id: customGlyph
        anchors.fill: parent
        source: root.source
        sourceSize.width: root.size * 2
        sourceSize.height: root.size * 2
        fillMode: Image.PreserveAspectFit
        smooth: true
        visible: custom
    }

    ColorOverlay {
        anchors.fill: parent
        source: glyph
        color: root.tint
        visible: !custom
        smooth: true
    }
}
