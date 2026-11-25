import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Aperture 1.0

AppDialog {
    id: root

    property var controller: null

    title: controller ? controller.propertiesTitle : qsTr("Properties")
    visible: !!(controller && controller.propertiesVisible)
    modal: true
    width: Math.min(520, (root.parent ? root.parent.width : 800) - 48)
    standardButtons: Dialog.Close

    background: Rectangle {
        color: Theme.surfaceRaised
        border.width: 1
        border.color: Theme.border
    }

    onClosed: {
        if (root.controller)
            root.controller.closeProperties();
    }

    ScrollView {
        anchors.fill: parent
        anchors.margins: Theme.spaceLg
        contentWidth: availableWidth

        Text {
            width: root.width - Theme.spaceLg * 3
            text: root.controller ? root.controller.propertiesText : ""
            color: Theme.text
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBase
            lineHeight: 1.5
            wrapMode: Text.WrapAnywhere
            Accessible.name: qsTr("File properties")
        }
    }
}
