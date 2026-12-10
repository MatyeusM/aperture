import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Aperture 1.0

AppDialog {
    id: root

    title: qsTr("Keyboard shortcuts")
    modal: true
    width: Math.min(720, (root.parent ? root.parent.width : 800) - 48)
    height: Math.min(640, (root.parent ? root.parent.height : 800) - 48)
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

    property var rows: [
        ["Ctrl+Tab / Ctrl+Shift+Tab", qsTr("Next / previous tab")],
        ["Ctrl+W", qsTr("Close viewer tab or window")],
        ["Ctrl+L", qsTr("Edit location")],
        ["Ctrl+F", qsTr("Filter files")],
        ["Ctrl+H", qsTr("Show hidden files")],
        ["Ctrl+1 / Ctrl+2", qsTr("List / icons view")],
        ["Alt+1…9 / Alt+Shift+1…9", qsTr("Open place / device by sidebar position")],
        ["Alt+Left / Alt+Right", qsTr("Back / forward")],
        ["Alt+Up / Backspace", qsTr("Parent folder")],
        ["Arrow keys", qsTr("Move in the current view")],
        ["Shift+arrows", qsTr("Extend selection")],
        ["PgUp / PgDn, Home / End", qsTr("Page / first / last item")],
        ["Enter / Space", qsTr("Open selection")],
        ["Menu / Shift+F10", qsTr("Context menu for the current item")],
        ["Ctrl+I", qsTr("Properties of the current item")],
        ["F2", qsTr("Rename")],
        ["Delete / Shift+Delete", qsTr("Move to trash / delete permanently")],
        ["Ctrl+Shift+N", qsTr("New folder")],
        ["Ctrl+A", qsTr("Select all")],
        ["Ctrl+C / Ctrl+X / Ctrl+V", qsTr("Copy / cut / paste")],
        ["Ctrl+Shift+S", qsTr("Sort menu")],
        ["Ctrl + drag", qsTr("Copy instead of move (hold during drag)")],
        ["Escape", qsTr("Clear selection / close viewer tab")],
        ["?", qsTr("Show this dialog")],
        ["Viewer: Left / Right", qsTr("Previous / next image")],
        ["Viewer: wheel, + / -", qsTr("Zoom in and out (fit is the minimum)")],
        ["Viewer: Ctrl+wheel", qsTr("Zoom around the pointer")],
        ["Viewer: 0", qsTr("Fit to window (minimum zoom)")],
        ["Viewer: W / A / S / D", qsTr("Pan zoomed image")],
        ["Viewer: Ctrl+C", qsTr("Copy image")]
    ]

    ScrollView {
        anchors.fill: parent
        anchors.margins: Theme.spaceLg
        contentWidth: availableWidth

        ColumnLayout {
            width: root.width - Theme.spaceLg * 3
            spacing: Theme.spaceXs

            Repeater {
                model: root.rows

                delegate: RowLayout {
                    Layout.fillWidth: true
                    spacing: Theme.spaceMd

                    Text {
                        text: modelData[0]
                        color: Theme.accent
                        font.family: Theme.fontFamily
                        font.pixelSize: Theme.fontBase
                        Layout.preferredWidth: 230
                        Accessible.name: text
                    }

                    Text {
                        text: modelData[1]
                        color: Theme.text
                        font.family: Theme.fontFamily
                        font.pixelSize: Theme.fontBase
                        wrapMode: Text.Wrap
                        Layout.fillWidth: true
                    }
                }
            }
        }
    }
}
