import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Aperture 1.0

ListView {
    id: root

    property var controller: null
    property var selection: null
    property var contextMenu: null
    property bool compact: root.width < 900
    property int rowPx: 38

    model: root.controller
    clip: true
    focus: true
    activeFocusOnTab: true
    currentIndex: -1
    boundsMovement: Flickable.StopAtBounds

    function move(delta) {
        var count = root.count;
        if (!count)
            return;
        var next = root.currentIndex < 0 ? 0 : root.currentIndex + delta;
        next = Math.max(0, Math.min(count - 1, next));
        root.currentIndex = next;
        root.positionViewAtIndex(next, ListView.Contain);
        if (root.selection)
            root.selection.setSingle(next, root.controller.rowPath(next));
    }

    Keys.onUpPressed: {
        move(-1);
        event.accepted = true;
    }
    Keys.onDownPressed: {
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
        id: row

        required property string name
        required property string path
        required property bool isDir
        required property bool isSymlink
        required property string sizeLabel
        required property string modified
        required property string kindLabel
        required property string iconName
        required property string customIcon
        required property bool isImage
        required property bool isArchive
        required property bool isDesktop
        required property int index

        width: ListView.view.width
        height: root.rowPx
        padding: 0

        Accessible.name: row.name + ", " + row.kindLabel
        Accessible.description: row.isDir ? qsTr("Folder") : row.sizeLabel
        Accessible.selected: root.selection && root.selection.isSelected(row.path)

        background: Rectangle {
            color: row.Accessible.selected ? Theme.selection
                : mouse.containsMouse ? Theme.surfaceRaised : "transparent"
            border.width: row.activeFocus ? 2 : 0
            border.color: Theme.focus
        }

        contentItem: RowLayout {
            spacing: Theme.spaceSm
            anchors.fill: parent
            anchors.leftMargin: Theme.spaceSm
            anchors.rightMargin: Theme.spaceSm

            AppIcon {
                name: Icons.outline(row.iconName)
                source: row.customIcon
                size: 20
                tint: Theme.text
            }

            Text {
                text: row.name
                color: Theme.text
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontBase
                font.weight: Font.Medium
                elide: Text.ElideRight
                Layout.fillWidth: true
            }

            Text {
                visible: !root.compact && !row.isDir
                text: row.sizeLabel
                color: Theme.textMuted
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontBase
                Layout.preferredWidth: 80
                horizontalAlignment: Text.AlignRight
            }

            Text {
                visible: !root.compact
                text: row.modified
                color: Theme.textMuted
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontBase
                elide: Text.ElideRight
                Layout.preferredWidth: 140
            }

            Text {
                visible: root.width >= 1000
                text: row.kindLabel
                color: Theme.textMuted
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontBase
                elide: Text.ElideRight
                Layout.preferredWidth: 110
            }
        }

        property bool dragStarted: false
        property bool pendingCtrlToggle: false
        property bool copyDrag: false

        Rectangle {
            id: dragGhost
            width: 1
            height: 1
            visible: false

            Drag.active: mouse.drag.active
            Drag.hotSpot: Qt.point(16, 16)
            Drag.proposedAction: row.copyDrag ? Qt.CopyAction : Qt.MoveAction
            Drag.supportedActions: Qt.CopyAction | Qt.MoveAction
            Drag.dragType: Drag.Automatic
            Drag.mimeData: ({
                "text/uri-list": root.selection ? root.selection.uriText() : "",
                "application/x-aperture-paths": root.selection ? root.selection.pathsText() : "",
                "application/x-aperture-action": row.copyDrag ? "copy" : "move"
            })

            Drag.onActiveChanged: {
                if (dragGhost.Drag.active)
                    row.dragStarted = true;
            }
        }

        MouseArea {
            id: mouse
            anchors.fill: parent
            hoverEnabled: true
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            drag.target: dragGhost
            drag.threshold: 8

            onPressed: {
                row.forceActiveFocus();
                root.currentIndex = row.index;
                if (mouse.button === Qt.LeftButton) {
                    dragStarted = false;
                    copyDrag = !!(mouse.modifiers & Qt.ControlModifier);
                    // Ctrl+click on a selected row toggles it off. Defer that
                    // until release so a Ctrl+drag still drags the selection.
                    pendingCtrlToggle = copyDrag && root.selection
                        && root.selection.isSelected(row.path);
                    if (!pendingCtrlToggle && root.selection)
                        root.selection.click(row.index, row.path, mouse.modifiers);
                }
                if (mouse.button === Qt.RightButton) {
                    if (root.selection && !root.selection.isSelected(row.path))
                        root.selection.setSingle(row.index, row.path);
                    if (root.contextMenu) {
                        root.contextMenu.targetPath = row.path;
                        root.contextMenu.targetRow = row.index;
                        root.contextMenu.popup();
                    }
                }
            }

            onReleased: {
                if (pendingCtrlToggle && !dragStarted && root.selection)
                    root.selection.toggle(row.index, row.path);
                dragStarted = false;
                pendingCtrlToggle = false;
            }

            onCanceled: {
                dragStarted = false;
                pendingCtrlToggle = false;
            }

            onDoubleClicked: function(mouse) {
                if (mouse.button === Qt.LeftButton)
                    root.controller.openRow(row.index);
            }
        }
    }
}
