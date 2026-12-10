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
    implicitWidth: 520
    implicitHeight: 340

    footer: RowLayout {
        Layout.rightMargin: Theme.spaceMd
        Layout.bottomMargin: Theme.spaceSm
        Item { Layout.fillWidth: true }
        DialogButton {
            id: closeButton
            text: qsTr("Close")
            primary: true
            onClicked: root.reject()
        }
    }

    background: Rectangle {
        color: Theme.surfaceRaised
        border.width: 1
        border.color: Theme.border
    }

    onOpened: closeButton.forceActiveFocus()

    onClosed: {
        if (root.controller)
            root.controller.closeProperties();
    }

    ScrollView {
        anchors.fill: parent
        anchors.margins: Theme.spaceLg
        contentWidth: availableWidth

        TextEdit {
            width: root.width - Theme.spaceLg * 3
            text: root.controller ? root.controller.propertiesText : ""
            color: Theme.text
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBase
            wrapMode: Text.WrapAnywhere
            readOnly: true
            selectByMouse: true
            activeFocusOnTab: false
            Accessible.name: qsTr("File properties")
        }
    }
}
