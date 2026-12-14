import QtQuick
import Qt5Compat.GraphicalEffects
import Aperture 1.0

// Curated MDI icons only: monochrome glyphs tinted to `tint`. There is
// deliberately no free-form image source — every icon in the interface
// comes from the curated set.
Item {
    id: root

    property string name: ""
    property color tint: Theme.text
    property int size: 20

    implicitWidth: root.size
    implicitHeight: root.size

    Image {
        id: glyph
        anchors.fill: parent
        source: Icons.url(root.name)
        sourceSize.width: root.size * 2
        sourceSize.height: root.size * 2
        fillMode: Image.PreserveAspectFit
        smooth: true
    }

    ColorOverlay {
        anchors.fill: parent
        source: glyph
        color: root.tint
        smooth: true
    }
}
