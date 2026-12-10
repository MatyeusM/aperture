import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Aperture 1.0

Item {
    id: root

    property var controller: null
    signal requestNewFolder()
    signal requestHiddenToggle()

    visible: !!(root.controller && !root.controller.loading && !root.controller.error.length
        && root.controller.visibleCount === 0)

    ColumnLayout {
        anchors.centerIn: parent
        spacing: Theme.spaceMd
        width: Math.min(360, parent.width - Theme.space2xl)

        AppIcon {
            Layout.alignment: Qt.AlignHCenter
            name: "folder-open-outline"
            size: 56
            tint: Theme.textMuted
        }

        Text {
            Layout.alignment: Qt.AlignHCenter
            text: qsTr("This folder is empty")
            color: Theme.text
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontXl
            font.weight: Font.DemiBold
        }

        Text {
            Layout.alignment: Qt.AlignHCenter
            text: root.controller && root.controller.hiddenCount > 0
                ? (root.controller.hiddenCount === 1
                    ? qsTr("1 hidden item")
                    : qsTr("%1 hidden items").arg(root.controller.hiddenCount))
                : qsTr("Nothing to show here yet.")
            color: Theme.textMuted
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBase
            wrapMode: Text.Wrap
            horizontalAlignment: Text.AlignHCenter
        }

        RowLayout {
            Layout.alignment: Qt.AlignHCenter
            spacing: Theme.spaceSm
            Layout.topMargin: Theme.spaceSm

            Button {
                id: newFolderButton
                text: qsTr("New folder")
                activeFocusOnTab: false
                font.family: Theme.fontFamily
                onClicked: root.requestNewFolder()
                background: ChamferRect {
                    fill: newFolderButton.down ? Qt.darker(Theme.accent, 1.12)
                        : newFolderButton.hovered ? Qt.lighter(Theme.accent, 1.12) : Theme.accent
                    cut: 0
                    cutBottomRight: 12
                }
                palette.buttonText: Theme.accentText
            }

            Button {
                visible: root.controller && root.controller.hiddenCount > 0
                text: qsTr("Show hidden files")
                activeFocusOnTab: false
                flat: true
                font.family: Theme.fontFamily
                palette.buttonText: Theme.text
                onClicked: root.requestHiddenToggle()
            }
        }
    }
}
