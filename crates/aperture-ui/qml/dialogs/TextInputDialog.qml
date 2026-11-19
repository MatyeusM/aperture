import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Aperture 1.0

AppDialog {
    id: root

    property string heading: ""
    property string prompt: ""
    property string initial: ""
    property int echo: TextInput.Normal

    signal submit(string text)

    title: root.heading
    modal: true
    width: Math.min(440, (root.parent ? root.parent.width : 800) - 48)
    standardButtons: Dialog.Ok | Dialog.Cancel

    background: Rectangle {
        color: Theme.surfaceRaised
        border.width: 1
        border.color: Theme.border
    }

    onOpened: {
        field.text = root.initial;
        field.forceActiveFocus();
        field.selectAll();
    }
    onAccepted: root.submit(field.text)

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: Theme.spaceLg
        spacing: Theme.spaceMd

        Label {
            text: root.prompt
            color: Theme.text
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBase
            wrapMode: Text.Wrap
            Layout.fillWidth: true
        }

        TextField {
            id: field
            Layout.fillWidth: true
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBase
            color: Theme.text
            echoMode: root.echo
            selectByMouse: true
            background: Rectangle {
                color: Theme.surface
                border.width: 1
                border.color: field.activeFocus ? Theme.focus : Theme.border
            }
        }
    }
}
