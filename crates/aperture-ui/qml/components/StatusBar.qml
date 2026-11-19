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
            elide: Text.ElideRight
            Layout.fillWidth: true
            Accessible.name: text
        }

        Text {
            visible: root.controller && root.controller.hiddenCount > 0
            text: qsTr("%1 hidden").arg(root.controller.hiddenCount)
            color: Theme.textMuted
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBase
        }

        Text {
            text: root.controller ? root.controller.platformLabel : ""
            color: Theme.textMuted
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBase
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
