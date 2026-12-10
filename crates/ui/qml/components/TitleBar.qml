import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Aperture 1.0

Rectangle {
    id: root

    property var controller: null
    property bool tiling: !!(root.controller && root.controller.isTiling)

    height: 38
    color: Theme.background

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: Theme.spaceMd
        anchors.rightMargin: tiling ? Theme.spaceSm : 0
        spacing: Theme.spaceMd

        Rectangle {
            width: 10
            height: 10
            color: Theme.accent
        }

        Text {
            text: "APERTURE"
            color: Theme.text
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBase
            font.weight: Font.Bold
            font.letterSpacing: 2
        }

        TabStrip {
            visible: TabsModel.hasViewers
            Layout.fillWidth: true
            Layout.maximumWidth: 600
        }

        Item { Layout.fillWidth: true }

        RowLayout {
            visible: !root.tiling
            spacing: 0

            IconButton {
                iconName: "window-minimize"
                label: qsTr("Minimize")
                iconPx: 14
                onClicked: {
                    if (Window.window)
                        Window.window.visibility = Window.Minimized;
                }
            }
            IconButton {
                iconName: "window-maximize"
                label: Window.window && Window.window.visibility === Window.Maximized
                    ? qsTr("Restore") : qsTr("Maximize")
                iconPx: 14
                onClicked: {
                    if (!Window.window)
                        return;
                    Window.window.visibility = Window.window.visibility === Window.Maximized
                        ? Window.Windowed : Window.Maximized;
                }
            }
            IconButton {
                iconName: "window-close"
                label: qsTr("Close window")
                iconPx: 14
                onClicked: {
                    if (Window.window)
                        Window.window.close();
                }
            }
        }
    }

    DragHandler {
        target: null
        acceptedButtons: Qt.LeftButton
        dragThreshold: 6
        onActiveChanged: {
            if (!active || !Window.window)
                return;
            if (typeof Window.window.startSystemMove === "function")
                Window.window.startSystemMove();
        }
    }
}
