import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Aperture 1.0

Rectangle {
    id: root

    property var controller: null
    property var selection: null

    height: 30
    color: Theme.surface

    Timer {
        interval: 200
        repeat: true
        running: root.controller && root.controller.operationBusy
        onTriggered: root.controller.pollOperation()
    }

    ChamferRect {
        anchors.bottom: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        height: 34
        visible: root.controller && root.controller.operationBusy
        fill: Theme.surfaceRaised
        edgeColor: Theme.border
        edgeWidth: 1
        cut: 0
        cutTopRight: 12
        cutBottomLeft: 12

        RowLayout {
            anchors.fill: parent
            anchors.margins: 6
            spacing: Theme.spaceSm

            Text {
                text: root.controller ? root.controller.operationLabel : ""
                color: Theme.text
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontSm
                elide: Text.ElideRight
                Layout.fillWidth: true
            }

            Rectangle {
                Layout.preferredWidth: 120
                height: 4
                color: Theme.border

                Rectangle {
                    width: parent.width * Math.max(0, root.controller.operationProgress)
                    height: parent.height
                    color: Theme.accent
                }
            }

            DialogButton {
                text: qsTr("Cancel")
                onClicked: root.controller.cancelOperation()
            }
        }
    }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: Theme.spaceMd
        anchors.rightMargin: Theme.spaceSm
        spacing: Theme.spaceMd

        Text {
            text: root.selection && root.selection.count > 0
                ? qsTr("%1 selected").arg(root.selection.count)
                : (root.controller ? root.controller.summary : "")
            color: Theme.textMuted
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBase
            font.letterSpacing: 0.4
            elide: Text.ElideRight
            Layout.fillWidth: true
            Accessible.name: text
        }

        Rectangle {
            visible: root.controller && root.controller.hiddenCount > 0
            Layout.preferredWidth: 1
            Layout.fillHeight: true
            Layout.topMargin: 6
            Layout.bottomMargin: 6
            color: Theme.border
        }

        Text {
            visible: root.controller && root.controller.hiddenCount > 0
            text: qsTr("%1 hidden").arg(root.controller.hiddenCount)
            color: Theme.textMuted
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBase
            font.letterSpacing: 0.4
        }

        Rectangle {
            Layout.preferredWidth: 1
            Layout.fillHeight: true
            Layout.topMargin: 6
            Layout.bottomMargin: 6
            color: Theme.border
        }

        Text {
            text: root.controller ? root.controller.platformLabel : ""
            color: Theme.textMuted
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBase
            font.letterSpacing: 0.4
            elide: Text.ElideRight
            Layout.maximumWidth: 220
        }

        IconButton {
            iconName: "theme-light-dark"
            label: qsTr("Change theme")
            iconPx: 14
            onClicked: themeMenu.popup()
        }
    }

    AppMenu {
        id: themeMenu
        MenuItem { text: qsTr("System"); checkable: true; checked: Theme.mode === 0; onTriggered: apply(0) }
        MenuItem { text: qsTr("Dark"); checkable: true; checked: Theme.mode === 1; onTriggered: apply(1) }
        MenuItem { text: qsTr("Light"); checkable: true; checked: Theme.mode === 2; onTriggered: apply(2) }

        function apply(mode) {
            Theme.selectMode(mode);
            if (root.controller)
                root.controller.chooseThemeMode(mode);
        }
    }
}
