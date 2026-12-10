import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Aperture 1.0

AppDialog {
    id: root

    property string heading: ""
    property string message: ""
    property string actionLabel: qsTr("Confirm")
    property bool destructive: false

    signal confirm()

    // Safe default: destructive confirmations start on Cancel, so a
    // stray Enter can never confirm deletion.
    onOpened: cancelButton.forceActiveFocus()

    title: root.heading
    modal: true
    width: Math.min(460, (root.parent ? root.parent.width : 800) - 48)
    implicitWidth: 460
    implicitHeight: 180
    standardButtons: Dialog.NoButton

    background: Rectangle {
        color: Theme.surfaceRaised
        border.width: 1
        border.color: Theme.border
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: Theme.spaceLg
        spacing: Theme.spaceMd

        Label {
            text: root.message
            color: Theme.text
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBase
            wrapMode: Text.Wrap
            Layout.fillWidth: true
        }

        RowLayout {
            Layout.fillWidth: true
            Layout.topMargin: Theme.spaceSm
            spacing: Theme.spaceSm

            Item { Layout.fillWidth: true }

            DialogButton {
                id: cancelButton
                text: qsTr("Cancel")
                onClicked: root.reject()
            }

            DialogButton {
                id: confirmButton
                text: root.actionLabel
                primary: true
                danger: root.destructive
                onClicked: root.confirm()
            }
        }
    }
}
