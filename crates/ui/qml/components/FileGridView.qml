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
    // Real rows grow with wrapped names, but this one-line bound is the
    // minimum, so it is the safe base for any viewport maths.
    readonly property int minRowHeight: 4
        + Math.round((root.controller ? root.controller.iconSize : 96) * 0.72)
        + 12 + 22 + 4 + 20 + 4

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
    cacheBuffer: 0
    keyNavigationEnabled: false
    boundsMovement: Flickable.StopAtBounds

    Connections {
        target: root.controller
        function onPathChanged() {
            snapAnim.stop();
            root.contentY = 0;
            root.currentIndex = -1;
            root.snapTargetRow = 0;
            root.snapTargetY = 0;
        }
    }

    property int snapTargetRow: 0
    property real snapTargetY: 0
    property bool snapping: false

    NumberAnimation {
        id: snapAnim
        target: root
        property: "contentY"
        duration: 110
        easing.type: Easing.OutCubic
        onFinished: root.snapping = false
    }

    // Folio's KineticScroll: accumulate notches into one target and ease to
    // it. Variable-height rows are deliberately measured with the one-line
    // minimum, so no positionViewAtIndex is needed during the animation.
    function scrollRows(direction) {
        var max = Math.max(0, root.contentHeight - root.height);
        var from = root.contentY;
        var base = root.snapping ? root.snapTargetY : from;
        root.snapTargetY = Math.min(max, Math.max(0, base + direction * root.minRowHeight));
        root.snapTargetRow = Math.max(0, root.snapTargetRow + direction);

        snapAnim.stop();
        snapAnim.from = from;
        snapAnim.to = root.snapTargetY;
        root.snapping = true;
        snapAnim.restart();
    }

    function move(delta) {
        // Arrow keys follow the single selected item; with no selection or a
        // multi-selection there is nothing unambiguous to move from.
        var count = root.controller ? root.controller.visibleCount : 0;
        if (!count || !root.selection || root.selection.count !== 1)
            return;

        var current = root.currentIndex;
        if (current < 0 || current >= count) {
            var selected = root.selection.firstPath();
            for (var i = 0; i < count; i++) {
                if (root.controller.rowPath(i) === selected) {
                    current = i;
                    break;
                }
            }
        }
        if (current < 0)
            return;

        var next = Math.max(0, Math.min(count - 1, current + delta));
        root.currentIndex = next;
        root.selection.setSingle(next, root.controller.rowPath(next));
        root.snapTargetRow = Math.floor(next / root.columnCount);
        snapAnim.stop();
        root.positionViewAtIndex(root.snapTargetRow, ListView.Contain);
        root.snapTargetY = root.contentY;
        root.snapping = false;
    }

    Keys.onUpPressed: function(event) {
        move(-columnCount);
        event.accepted = true;
    }
    Keys.onDownPressed: function(event) {
        move(columnCount);
        event.accepted = true;
    }
    Keys.onLeftPressed: function(event) {
        move(-1);
        event.accepted = true;
    }
    Keys.onRightPressed: function(event) {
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
                itemCount: root.cellValue(row.rowIndex * root.columnCount + index, "itemCount")
                width: root.gridCellWidth
                flatIndex: row.rowIndex * root.columnCount + index
                modelRevision: root.controller ? root.controller.dataRevision : 0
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
            if (delta === 0)
                return;
            root.scrollRows(delta > 0 ? -1 : 1);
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
