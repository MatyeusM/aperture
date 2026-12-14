import QtQuick
import Aperture 1.0

// Large hover preview for image files: accent frame around the image,
// sized/positioned by the owning view. In-scene and MouseArea-free, so
// clicks and drags pass through to the delegate below (see HoverTip).
Rectangle {
    id: root

    property url imageUrl: ""

    color: Theme.surfaceRaised
    border.width: 2
    border.color: Theme.accent

    Image {
        id: picture
        anchors.fill: parent
        anchors.margins: 6
        source: root.imageUrl
        asynchronous: true
        sourceSize.width: 960
        sourceSize.height: 960
        fillMode: Image.PreserveAspectFit
        smooth: true
        visible: status === Image.Ready
    }

    Text {
        anchors.centerIn: parent
        visible: picture.status === Image.Loading || root.imageUrl.toString().length === 0
        text: qsTr("Loading preview…")
        color: Theme.textMuted
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontBase
    }

    Text {
        anchors.centerIn: parent
        visible: picture.status === Image.Error
        text: qsTr("No preview available (unsupported format)")
        color: Theme.textMuted
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontBase
    }
}
