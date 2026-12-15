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

    // The accent rule the tabs sit on. Always laid out (a 1 px overlay
    // inside the fixed title-bar height, so showing it never shifts
    // the layout below) but transparent while the browser is the only
    // tab: it appears with the first viewer tab. The active tab's
    // bulge masks out its segment as it slides between tabs
    // (see TabStrip).
    Rectangle {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        height: 1
        color: TabsModel.hasViewers ? Theme.accent : "transparent"
    }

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
            // Bottom-aligned so the tabs' bottom edge meets the rule
            // above instead of floating in the bar's vertical centre.
            Layout.alignment: Qt.AlignBottom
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
