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

            // Same treatment as a primary dialog button (e.g. Move to
            // trash): outlined accent + accent semibold text at rest,
            // inverted to accent fill + dark text on hover, deepened
            // when pressed. Hover only — no focus state inside tabs
            // (decisions/0001).
            Button {
                id: newFolderButton
                // Not readonly: Behavior below needs a writable property.
                property color labelColor: (newFolderButton.hovered || newFolderButton.down)
                    ? Theme.accentText : Theme.accent

                Behavior on labelColor {
                    ColorAnimation { duration: Theme.duration(Theme.fastMs) }
                }

                text: qsTr("New folder")
                activeFocusOnTab: false
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontBase
                font.weight: Font.DemiBold
                font.letterSpacing: 0.5
                padding: 10
                onClicked: root.requestNewFolder()
                background: ChamferRect {
                    fill: newFolderButton.down ? Qt.darker(Theme.accent, 1.12)
                        : newFolderButton.hovered ? Theme.accent : Theme.surface
                    edgeWidth: 2
                    edgeColor: newFolderButton.down ? Qt.darker(Theme.accent, 1.12) : Theme.accent
                    cut: 0
                    cutBottomRight: 12

                    Behavior on fill {
                        ColorAnimation { duration: Theme.duration(Theme.fastMs) }
                    }
                    Behavior on edgeColor {
                        ColorAnimation { duration: Theme.duration(Theme.fastMs) }
                    }
                }
                palette.buttonText: newFolderButton.labelColor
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
