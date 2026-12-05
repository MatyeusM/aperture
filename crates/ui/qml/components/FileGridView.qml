import QtQuick
import QtQuick.Controls
import Aperture 1.0

// Rows are real ListView items with variable heights, each holding a row of
// cells. Only visible rows exist, but their indices stay global.
ListView {
    id: root

    property var controller: null
    property var selection: null
    property var contextMenu: null
    property string editingPath: ""
    property bool editingNewFolder: false
    property int currentIndex: -1

    readonly property int gridCellWidth: (root.controller ? root.controller.iconSize : 96) + 72
    readonly property int columnCount: Math.max(1, Math.floor(root.width / gridCellWidth))
    readonly property int rowCount: root.controller
        ? Math.ceil(root.controller.visibleCount / root.columnCount) : 0

    signal renameCommitted(string path, string name)
    signal newFolderCommitted(string name)
    signal editCanceled()

    function cellValue(index, field) {
        if (!root.controller)
            return "";
        // Reading the revision makes cell bindings refresh after a sort or
        // watcher reload, since an invokable call alone has no notification.
        root.controller.dataRevision;
        return root.controller.cellData(index, field);
    }

    model: root.rowCount
    clip: true
    focus: true
    activeFocusOnTab: true
    reuseItems: true
    boundsMovement: Flickable.StopAtBounds

    function move(delta) {
        var count = root.controller ? root.controller.visibleCount : 0;
        if (!count)
            return;
        var next = root.currentIndex < 0 ? 0 : root.currentIndex + delta;
        next = Math.max(0, Math.min(count - 1, next));
        root.currentIndex = next;
        if (root.selection)
            root.selection.setSingle(next, root.controller.rowPath(next));
        root.positionViewAtIndex(Math.floor(next / root.columnCount), ListView.Contain);
    }

    Keys.onUpPressed: {
        move(-columnCount);
        event.accepted = true;
    }
    Keys.onDownPressed: {
        move(columnCount);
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

    delegate: Row {
        id: row
        property int rowIndex: index
        spacing: 0

        Repeater {
            model: root.controller
                ? Math.min(root.columnCount,
                           root.controller.visibleCount - row.rowIndex * root.columnCount)
                : 0

            delegate: FileGridCell {
                width: root.gridCellWidth
                flatIndex: row.rowIndex * root.columnCount + index
                view: root
                controller: root.controller
                selection: root.selection
                contextMenu: root.contextMenu
                editingPath: root.editingPath
                onRenameCommitted: function(path, name) { root.renameCommitted(path, name) }
                onEditCanceled: root.editCanceled()
            }
        }
    }

    // Phantom first cell for creating a folder in place.
    Rectangle {
        x: 4
        y: root.contentY + 4
        width: root.gridCellWidth
        height: 120
        z: 10
        visible: root.editingNewFolder
        color: Theme.selection

        Column {
            anchors.fill: parent
            anchors.margins: 4
            spacing: 4

            Item {
                width: parent.width
                height: 56
                AppIcon {
                    anchors.centerIn: parent
                    name: "folder-outline"
                    size: 48
                    tint: Theme.text
                }
            }

            TextField {
                id: newFolderField
                width: parent.width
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
