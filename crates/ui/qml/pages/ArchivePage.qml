import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Aperture 1.0

Item {
    id: root

    property var model: null
    signal requestPassword()
    signal closeRequested()

    Connections {
        target: root.model
        function onNeedsPasswordChanged() {
            if (root.model && root.model.needsPassword)
                root.requestPassword();
        }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        Rectangle {
            Layout.fillWidth: true
            height: 46
            color: Theme.surface

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: Theme.spaceMd
                anchors.rightMargin: Theme.spaceSm
                spacing: Theme.spaceMd

                AppIcon {
                    name: "zip-box-outline"
                    size: 20
                    tint: Theme.accent
                    Layout.rightMargin: Theme.spaceSm
                }

                IconButton {
                    iconName: "arrow-left"
                    label: qsTr("Back in archive")
                    enabled: root.model && root.model.canGoUp
                    onClicked: root.model.goUp()
                }

                Text {
                    text: root.model ? root.model.displayPath : ""
                    color: Theme.text
                    font.family: Theme.fontFamily
                    font.pixelSize: Theme.fontBase
                    font.weight: Font.DemiBold
                    elide: Text.ElideMiddle
                    Layout.fillWidth: true
                }

                Text {
                    visible: root.model && root.model.formatLabel.length > 0
                    text: root.model ? root.model.formatLabel : ""
                    color: Theme.textMuted
                    font.family: Theme.fontFamily
                    font.pixelSize: Theme.fontBase
                }

                IconButton {
                    iconName: "refresh"
                    label: qsTr("Refresh archive")
                    onClicked: root.model.reload()
                }

                Button {
                    id: extractButton
                    text: qsTr("Extract")
                    activeFocusOnTab: false
                    font.family: Theme.fontFamily
                    enabled: root.model && !root.model.extracting && !root.model.loading
                        && !root.model.error.length && root.model.count > 0
                    onClicked: root.model.extractAll()
                    background: ChamferRect {
                        fill: extractButton.down ? Qt.darker(Theme.accent, 1.12)
                            : extractButton.hovered ? Qt.lighter(Theme.accent, 1.12) : Theme.accent
                        cut: 0
                        cutBottomRight: 12
                    }
                    palette.buttonText: Theme.accentText
                }

                IconButton {
                    iconName: "close"
                    label: qsTr("Close archive")
                    onClicked: root.closeRequested()
                }
            }

            Rectangle {
                anchors.bottom: parent.bottom
                width: parent.width
                height: 1
                color: Theme.border
            }
        }

        Rectangle {
            Layout.fillWidth: true
            height: 2
            color: Theme.border

            Rectangle {
                anchors.fill: parent
                color: Theme.accent
                visible: root.model && root.model.loading
            }
        }

        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true

            ListView {
                id: entries
                anchors.fill: parent
                model: root.model
                clip: true
                // No focus in tabs (decisions/0001): Main shortcuts call
                // moveCurrent()/openCurrent() on this page.
                focus: false
                activeFocusOnTab: false
                currentIndex: -1
                delegate: ItemDelegate {
                    id: entry

                    required property string name
                    required property string path
                    required property bool isDir
                    required property string sizeLabel
                    required property string modified
                    required property string kindLabel
                    required property string iconName
                    required property bool safe
                    required property bool encrypted
                    required property string description
                    required property int index

                    width: entries.width
                    height: 36
                    padding: 0
                    activeFocusOnTab: false

                    Accessible.name: entry.name + ", " + entry.description
                    Accessible.description: !entry.safe ? qsTr("Unsafe entry")
                        : entry.encrypted ? qsTr("Encrypted") : entry.sizeLabel

                    // AT activation and keyboard Enter (via Main shortcuts)
                    // share this path with double-click.
                    onClicked: root.model.openEntry(entry.path)

                    background: Rectangle {
                        // Current entry is the caret; hover is transient.
                        color: entries.currentIndex === entry.index ? Theme.selection
                            : entry.hovered ? Theme.surfaceRaised : "transparent"
                    }

                    contentItem: RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: Theme.spaceSm
                        anchors.rightMargin: Theme.spaceSm
                        spacing: Theme.spaceSm

                        AppIcon {
                            name: Icons.outline(entry.iconName)
                            size: 20
                            tint: Theme.text
                        }
                        Text {
                            text: entry.name
                            color: entry.safe ? Theme.text : Theme.danger
                            font.family: Theme.fontFamily
                            font.pixelSize: Theme.fontBase
                            font.weight: Font.Medium
                            elide: Text.ElideRight
                            Layout.fillWidth: true
                        }
                        Text {
                            text: entry.encrypted ? qsTr("encrypted") : entry.sizeLabel
                            color: Theme.textMuted
                            font.family: Theme.fontFamily
                            font.pixelSize: Theme.fontBase
                            Layout.preferredWidth: 90
                            horizontalAlignment: Text.AlignRight
                        }
                        Text {
                            text: entry.modified
                            color: Theme.textMuted
                            font.family: Theme.fontFamily
                            font.pixelSize: Theme.fontBase
                            Layout.preferredWidth: 140
                        }
                    }

                    Rectangle {
                        id: dragGhost
                        width: 1
                        height: 1
                        visible: false

                        Drag.active: entryMouse.drag.active
                        Drag.hotSpot: Qt.point(16, 16)
                        Drag.proposedAction: Qt.CopyAction
                        Drag.supportedActions: Qt.CopyAction
                        Drag.dragType: Drag.Automatic
                        Drag.mimeData: ({
                            "application/x-aperture-archive": root.model ? root.model.archivePath : "",
                            "application/x-aperture-entries": entry.path
                        })
                    }

                    MouseArea {
                        id: entryMouse
                        anchors.fill: parent
                        acceptedButtons: Qt.LeftButton
                        drag.target: dragGhost
                        drag.threshold: 8

                        onPressed: {
                            entries.currentIndex = entry.index;
                        }
                        onDoubleClicked: root.model.openEntry(entry.path)
                    }
                }

            }

            Text {
                anchors.centerIn: parent
                visible: root.model && !root.model.loading && !root.model.error.length && root.model.count === 0
                text: qsTr("This archive is empty")
                color: Theme.textMuted
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontLg
            }

            ColumnLayout {
                anchors.centerIn: parent
                visible: root.model && root.model.error.length > 0
                spacing: Theme.spaceMd
                width: Math.min(480, parent.width - Theme.space2xl)

                Text {
                    text: root.model ? root.model.error : ""
                    color: Theme.danger
                    font.family: Theme.fontFamily
                    font.pixelSize: Theme.fontBase
                    wrapMode: Text.Wrap
                    horizontalAlignment: Text.AlignHCenter
                    Layout.fillWidth: true
                }

                Button {
                    text: qsTr("Retry")
                    activeFocusOnTab: false
                    font.family: Theme.fontFamily
                    Layout.alignment: Qt.AlignHCenter
                    onClicked: root.model.reload()
                }
            }

            Text {
                anchors.bottom: parent.bottom
                anchors.left: parent.left
                anchors.margins: Theme.spaceSm
                visible: root.model && root.model.unsafeCount > 0
                text: qsTr("%1 unsafe entries skipped").arg(root.model.unsafeCount)
                color: Theme.danger
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontBase
            }
        }

        Rectangle {
            Layout.fillWidth: true
            height: 28
            color: Theme.surface
            Text {
                anchors.fill: parent
                anchors.leftMargin: Theme.spaceMd
                text: root.model ? root.model.summary : ""
                color: Theme.textMuted
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontBase
                verticalAlignment: Text.AlignVCenter
                elide: Text.ElideRight
            }
        }
    }

    Toast {
        anchors.bottom: parent.bottom
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottomMargin: Theme.spaceLg
        controller: root.model
        clearMethod: "clearMessage"
        message: root.model ? root.model.message : ""
        kind: root.model ? root.model.messageKind : "info"
    }

    // Mode-routed keyboard commands (decisions/0001), called from Main.
    function moveCurrent(delta) {
        if (!entries.count)
            return;
        var base = entries.currentIndex < 0 ? 0 : entries.currentIndex;
        var next = Math.max(0, Math.min(entries.count - 1, base + delta));
        entries.currentIndex = next;
        entries.positionViewAtIndex(next, ListView.Contain);
    }

    function movePage(direction) {
        var page = Math.max(1, Math.floor(entries.height / 36) - 1);
        moveCurrent(direction * page);
    }

    function moveToEdge(first) {
        if (!entries.count)
            return;
        var base = entries.currentIndex < 0 ? 0 : entries.currentIndex;
        moveCurrent((first ? 0 : entries.count - 1) - base);
    }

    function openCurrent() {
        if (!root.model || entries.currentIndex < 0 || !entries.currentItem)
            return;
        root.model.openEntry(entries.currentItem.path);
    }
}
