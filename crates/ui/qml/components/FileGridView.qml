import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Aperture 1.0

GridView {
    id: root

    property var controller: null
    property var selection: null
    property var contextMenu: null

    model: root.controller
    clip: true
    focus: true
    activeFocusOnTab: true
    currentIndex: -1
    cellWidth: (root.controller ? root.controller.iconSize : 96) + 72
    // Reserve two full text lines for every name so one- and two-line names
    // never shift the icon or the size label between cells.
    cellHeight: (root.controller ? root.controller.iconSize : 96) + 88

    function move(delta) {
        var count = root.count;
        if (!count)
            return;
        var next = root.currentIndex < 0 ? 0 : root.currentIndex + delta;
        next = Math.max(0, Math.min(count - 1, next));
        root.currentIndex = next;
        root.positionViewAtIndex(next, GridView.Contain);
        if (root.selection)
            root.selection.setSingle(next, root.controller.rowPath(next));
    }

    Keys.onUpPressed: {
        move(-Math.max(1, Math.floor(root.cellWidth ? Math.sqrt(root.count) : 1)));
        event.accepted = true;
    }
    Keys.onDownPressed: {
        move(Math.max(1, Math.floor(root.cellWidth ? Math.sqrt(root.count) : 1)));
        event.accepted = true;
    }
    Keys.onLeftPressed: {
        move(-1);
        event.accepted = true;
    }
    Keys.onRightPressed: {
        move(1);
        event.accepted = true;
    }
    Keys.onPressed: function(event) {
        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
            if (root.currentIndex >= 0)
                root.controller.openRow(root.currentIndex);
            event.accepted = true;
        }
    }

    delegate: ItemDelegate {
        id: cell

        required property string name
        required property string path
        required property bool isDir
        required property string sizeLabel
        required property string modified
        required property string kindLabel
        required property string iconName
        required property string customIcon
        required property bool isImage
        required property bool isArchive
        required property bool isDesktop
        required property int index

        readonly property bool webp: cell.name.toLowerCase().endsWith(".webp")

        width: GridView.view.cellWidth
        height: GridView.view.cellHeight
        padding: 0

        Accessible.name: cell.name + ", " + cell.kindLabel
        Accessible.description: cell.isDir ? qsTr("Folder") : cell.sizeLabel
        Accessible.selected: root.selection && root.selection.isSelected(cell.path)

        background: Rectangle {
            anchors.fill: parent
            anchors.margins: 3
            color: cell.Accessible.selected ? Theme.selection
                : mouse.containsMouse ? Theme.surfaceRaised : "transparent"
            border.width: cell.activeFocus ? 2 : 0
            border.color: Theme.focus
        }

        contentItem: Item {
            anchors.fill: parent

            Item {
                id: thumbnail
                anchors.horizontalCenter: parent.horizontalCenter
                anchors.top: parent.top
                anchors.topMargin: Theme.spaceXs
                width: root.controller ? root.controller.iconSize : 96
                height: width

                Image {
                    id: preview
                    anchors.centerIn: parent
                    width: Math.min(parent.width, thumbnail.width)
                    height: width
                    source: cell.isImage && !cell.webp ? Paths.url(cell.path) : ""
                    sourceSize.width: width * 2
                    sourceSize.height: height * 2
                    fillMode: Image.PreserveAspectFit
                    asynchronous: true
                    smooth: true
                    visible: cell.isImage && status === Image.Ready
                }

                AppIcon {
                    anchors.centerIn: parent
                    visible: !preview.visible
                    name: Icons.outline(cell.iconName)
                    source: cell.customIcon
                    size: Math.round(thumbnail.width * 0.72)
                    tint: Theme.text
                }
            }

            Text {
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.leftMargin: Theme.spaceSm
                anchors.rightMargin: Theme.spaceSm
                anchors.top: thumbnail.bottom
                anchors.topMargin: Theme.spaceXs
                height: 48
                text: cell.name
                color: Theme.text
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontBase
                font.weight: Font.Medium
                horizontalAlignment: Text.AlignHCenter
                verticalAlignment: Text.AlignTop
                wrapMode: Text.Wrap
                maximumLineCount: 2
            }

            Text {
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.leftMargin: Theme.spaceSm
                anchors.rightMargin: Theme.spaceSm
                anchors.top: thumbnail.bottom
                anchors.topMargin: 52
                height: 22
                text: cell.isDir ? "" : cell.sizeLabel
                color: Theme.textMuted
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontBase
                horizontalAlignment: Text.AlignHCenter
                verticalAlignment: Text.AlignTop
            }
        }

        Rectangle {
            id: dragGhost
            width: 1
            height: 1
            visible: false

            Drag.active: mouse.drag.active
            Drag.hotSpot: Qt.point(16, 16)
            Drag.supportedActions: Qt.CopyAction | Qt.MoveAction
            Drag.dragType: Drag.Automatic
            Drag.mimeData: ({
                "text/uri-list": root.selection ? root.selection.uriText() : "",
                "application/x-aperture-paths": root.selection ? root.selection.pathsText() : "",
                "application/x-aperture-action": (mouse.pressModifiers & Qt.ControlModifier) ? "copy" : "move"
            })
        }

        MouseArea {
            id: mouse
            anchors.fill: parent
            hoverEnabled: true
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            drag.target: dragGhost
            drag.threshold: 8
            property int pressModifiers: Qt.NoModifier

            onPressed: {
                pressModifiers = mouse.modifiers;
                cell.forceActiveFocus();
                root.currentIndex = cell.index;
                if (mouse.button === Qt.RightButton) {
                    if (root.selection && !root.selection.isSelected(cell.path))
                        root.selection.setSingle(cell.index, cell.path);
                    if (root.contextMenu) {
                        root.contextMenu.targetPath = cell.path;
                        root.contextMenu.targetRow = cell.index;
                        root.contextMenu.popup();
                    }
                    return;
                }
                if (root.selection)
                    root.selection.click(cell.index, cell.path, mouse.modifiers);
            }

            onDoubleClicked: function(mouse) {
                if (mouse.button === Qt.LeftButton)
                    root.controller.openRow(cell.index);
            }
        }
    }
}
