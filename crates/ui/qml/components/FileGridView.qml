import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Aperture 1.0

GridView {
    id: root

    property var controller: null
    property var selection: null
    property var contextMenu: null
    property string editingPath: ""
    property bool editingNewFolder: false
    property int currentIndex: -1

    readonly property int gridCellWidth: (root.controller ? root.controller.iconSize : 96) + 72
    readonly property int gridCellHeight: 135

    signal renameCommitted(string path, string name)
    signal newFolderCommitted(string name)
    signal editCanceled()

    model: root.controller
    cellWidth: root.gridCellWidth
    cellHeight: root.gridCellHeight
    clip: true
    focus: true
    activeFocusOnTab: true
    reuseItems: true
    boundsMovement: Flickable.StopAtBounds

    function move(delta) {
        var count = root.count;
        if (!count)
            return;
        var next = root.currentIndex < 0 ? 0 : root.currentIndex + delta;
        next = Math.max(0, Math.min(count - 1, next));
        root.currentIndex = next;
        if (root.selection)
            root.selection.setSingle(next, root.controller.rowPath(next));
        root.positionViewAtIndex(next, GridView.Contain);
    }

    Keys.onUpPressed: {
        move(-Math.max(1, Math.floor(root.width / root.cellWidth)));
        event.accepted = true;
    }
    Keys.onDownPressed: {
        move(Math.max(1, Math.floor(root.width / root.cellWidth)));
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
            if (root.currentIndex >= 0 && root.controller)
                root.controller.openRow(root.currentIndex);
            event.accepted = true;
        }
    }

    delegate: FileGridCell {
        width: root.cellWidth
        height: root.cellHeight
        controller: root.controller
        selection: root.selection
        contextMenu: root.contextMenu
        view: root
        editingPath: root.editingPath
        onRenameCommitted: function(path, name) { root.renameCommitted(path, name) }
        onEditCanceled: root.editCanceled()
    }

    // Phantom first cell for creating a folder in place.
    Rectangle {
        x: 4
        y: root.contentY + 4
        width: root.gridCellWidth
        height: root.gridCellHeight
        z: 10
        visible: root.editingNewFolder
        color: Theme.selection

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 4
            spacing: 4

            Item {
                Layout.fillWidth: true
                Layout.fillHeight: true
                AppIcon {
                    anchors.centerIn: parent
                    name: "folder-outline"
                    size: 68
                    tint: Theme.text
                }
            }

            TextField {
                id: newFolderField
                Layout.fillWidth: true
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontBase
                color: Theme.text
                selectByMouse: true
                horizontalAlignment: TextInput.AlignHCenter
                Accessible.name: qsTr("New folder name")
                property bool committing: false

                background: Rectangle {
                    color: Theme.surface
                    border.width: 1
                    border.color: newFolderField.activeFocus ? Theme.focus : Theme.border
                }

                onVisibleChanged: {
                    if (visible) {
                        text = "";
                        forceActiveFocus();
                    }
                }

                Keys.onReturnPressed: commitNewFolder()
                Keys.onEscapePressed: root.editCanceled()
                onActiveFocusChanged: {
                    if (!activeFocus && !committing && visible)
                        root.editCanceled();
                }

                function commitNewFolder() {
                    var value = text.trim();
                    if (!value) {
                        root.editCanceled();
                        return;
                    }
                    committing = true;
                    root.newFolderCommitted(value);
                }
            }
        }
    }

    MouseArea {
        x: 0
        y: root.contentY
        width: root.width
        height: root.height
        acceptedButtons: Qt.NoButton
        z: 2

        onWheel: function(event) {
            var delta = event.angleDelta.y !== 0 ? event.angleDelta.y : event.pixelDelta.y;
            if (event.inverted)
                delta = -delta;
            var max = Math.max(0, root.contentHeight - root.height);
            root.contentY = Math.min(max, Math.max(0, root.contentY - delta * 12));
            event.accepted = true;
        }
    }

    ScrollBar.vertical: ScrollBar {
        policy: ScrollBar.AsNeeded
        width: 4
        background: Rectangle { color: "transparent" }
        contentItem: Rectangle { color: Theme.border }
    }
}
