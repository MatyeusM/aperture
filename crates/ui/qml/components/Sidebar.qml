import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Aperture 1.0

Item {
    id: root

    property var controller: null

    signal requestEmptyTrash()
    signal requestRestoreAll()

    width: root.controller && root.controller.sidebarVisible ? Theme.sidebarWidth : 0
    clip: true

    Behavior on width {
        NumberAnimation { duration: Theme.duration(Theme.slowMs) }
    }

    Rectangle {
        anchors.fill: parent
        color: Theme.surface
    }

    Rectangle {
        width: 1
        height: parent.height
        anchors.right: parent.right
        color: Theme.border
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: Theme.spaceSm
        spacing: Theme.spaceXs

        Row {
            spacing: Theme.spaceSm
            Layout.topMargin: Theme.spaceSm

            Rectangle {
                width: 6
                height: 6
                anchors.verticalCenter: parent.verticalCenter
                color: Theme.accent
            }
            Text {
                text: qsTr("PLACES")
                color: Theme.textMuted
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontSm
                font.weight: Font.Medium
                font.letterSpacing: 2
            }
        }

        ListView {
            id: places
            Layout.fillWidth: true
            Layout.preferredHeight: places.contentHeight
            interactive: false
            focus: false
            activeFocusOnTab: false
            clip: true
            model: PlacesModel

            delegate: ItemDelegate {
                id: placeRow

                required property string placeId
                required property string name
                required property string path
                required property string iconName
                required property string description

                width: places.width
                height: 34
                padding: 0
                activeFocusOnTab: false
                // Collapsed sidebar (width 0) must expose nothing: no
                // invisible tab stops or AT targets on hidden rows.
                visible: root.controller ? root.controller.sidebarVisible : true

                Accessible.name: placeRow.name
                Accessible.description: placeRow.description
                Accessible.selected: root.controller && root.controller.path === placeRow.path

                background: ChamferRect {
                    fill: placeRow.hovered ? Theme.surfaceRaised : "transparent"
                    cut: 0
                    cutTopRight: 8
                }

                contentItem: RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: Theme.spaceSm
                    spacing: Theme.spaceSm

                    Rectangle {
                        width: 3
                        height: 16
                        color: Theme.accent
                        visible: placeRow.Accessible.selected
                    }

                    AppIcon {
                        name: placeRow.placeId === "trash"
                            ? (PlacesModel.trashEmpty ? "trash-can-outline" : "trash-can")
                            : placeRow.iconName
                        size: 20
                        tint: placeRow.Accessible.selected ? Theme.accent : Theme.textMuted
                    }

                    Text {
                        text: placeRow.name
                        color: placeRow.Accessible.selected ? Theme.text : Theme.textMuted
                        font.family: Theme.fontFamily
                        font.pixelSize: Theme.fontBase
                        font.weight: Font.DemiBold
                        elide: Text.ElideRight
                        Layout.fillWidth: true
                    }
                }

                onClicked: {
                    if (!root.controller)
                        return;
                    root.controller.navigate(placeRow.path);
                    PlacesModel.recordUse(placeRow.placeId);
                }

                MouseArea {
                    anchors.fill: parent
                    acceptedButtons: Qt.RightButton
                    enabled: placeRow.placeId === "trash"
                    onClicked: trashMenu.popup()
                }
            }
        }

        Row {
            spacing: Theme.spaceSm
            Layout.topMargin: Theme.spaceMd

            Rectangle {
                width: 6
                height: 6
                anchors.verticalCenter: parent.verticalCenter
                color: Theme.accent
            }
            Text {
                text: qsTr("DEVICES")
                color: Theme.textMuted
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontSm
                font.weight: Font.Medium
                font.letterSpacing: 2
            }
        }

        ListView {
            id: devices
            Layout.fillWidth: true
            Layout.fillHeight: true
            focus: false
            activeFocusOnTab: false
            clip: true
            model: DevicesModel

            delegate: ItemDelegate {
                id: deviceRow

                required property string deviceId
                required property string name
                required property string path
                required property string iconName
                required property string description
                required property string detail
                required property double totalSpace
                required property double availableSpace
                required property string totalLabel

                readonly property double usedRatio: deviceRow.totalSpace > 0
                    ? (deviceRow.totalSpace - deviceRow.availableSpace) / deviceRow.totalSpace : 0

                width: devices.width
                height: 40
                padding: 0
                activeFocusOnTab: false
                visible: root.controller ? root.controller.sidebarVisible : true

                Accessible.name: deviceRow.name
                Accessible.description: deviceRow.description + ", " + deviceRow.detail
                Accessible.selected: root.controller && root.controller.path === deviceRow.path

                background: ChamferRect {
                    fill: deviceRow.hovered ? Theme.surfaceRaised : "transparent"
                    cut: 0
                    cutTopRight: 8
                }

                contentItem: Item {
                    anchors.fill: parent

                    AppIcon {
                        anchors.left: parent.left
                        anchors.leftMargin: Theme.spaceSm
                        anchors.verticalCenter: parent.verticalCenter
                        name: deviceRow.iconName
                        size: 30
                        tint: Theme.textMuted
                    }

                    Column {
                        anchors.left: parent.left
                        anchors.leftMargin: Theme.spaceSm + 34
                        anchors.right: parent.right
                        anchors.rightMargin: Theme.spaceSm
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.verticalCenterOffset: -2
                        spacing: 4

                        Row {
                            width: parent.width
                            spacing: 0

                            Text {
                                width: Math.min(implicitWidth, Math.max(0, parent.width - sizeText.width))
                                text: deviceRow.name
                                color: Theme.text
                                font.family: Theme.fontFamily
                                font.pixelSize: Theme.fontBase
                                font.weight: Font.DemiBold
                                elide: Text.ElideRight
                            }

                            Text {
                                id: sizeText
                                text: " · " + deviceRow.totalLabel
                                color: Theme.textMuted
                                font.family: Theme.fontFamily
                                font.pixelSize: Theme.fontBase
                                font.weight: Font.Medium
                            }
                        }

                        Item {
                            width: parent.width
                            height: 6

                            Rectangle {
                                anchors.fill: parent
                                color: Theme.text
                                opacity: 0.2
                            }

                            Rectangle {
                                anchors.left: parent.left
                                anchors.top: parent.top
                                anchors.bottom: parent.bottom
                                width: parent.width * deviceRow.usedRatio
                                color: Theme.accent
                            }
                        }
                    }
                }

                onClicked: {
                    if (root.controller)
                        root.controller.navigate(deviceRow.path);
                }
            }
        }
    }

    AppMenu {
        id: trashMenu
        MenuItem {
            text: qsTr("Restore all items")
            enabled: !PlacesModel.trashEmpty
            onTriggered: root.requestRestoreAll()
        }
        MenuItem {
            text: qsTr("Empty trash…")
            enabled: !PlacesModel.trashEmpty
            onTriggered: root.requestEmptyTrash()
        }
    }
}
