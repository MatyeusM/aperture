import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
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
    // No focus in tabs (decisions/0001): Main's shortcuts call move() etc.
    focus: false
    activeFocusOnTab: false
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
        duration: Theme.duration(110)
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

    function move(delta, extend) {
        var count = root.controller ? root.controller.visibleCount : 0;
        if (!count || !root.selection)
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
        // No selection yet (fresh folder) or a multi-selection: movement
        // starts from the current row (or the first row) instead of being
        // dead until exactly one item is mouse-selected.
        if (current < 0 || current >= count)
            current = 0;

        var next = Math.max(0, Math.min(count - 1, current + delta));
        root.currentIndex = next;
        var path = root.controller.rowPath(next);
        if (extend)
            root.selection.click(next, path, Qt.ShiftModifier);
        else
            root.selection.setSingle(next, path);
        root.snapTargetRow = Math.floor(next / root.columnCount);
        snapAnim.stop();
        root.positionViewAtIndex(root.snapTargetRow, ListView.Contain);
        root.snapTargetY = root.contentY;
        root.snapping = false;
    }

    function movePage(direction, extend) {
        var rowsVisible = Math.max(1, Math.floor(root.height / root.minRowHeight) - 1);
        move(direction * root.columnCount * rowsVisible, extend);
    }

    function moveToEdge(first, extend) {
        var count = root.controller ? root.controller.visibleCount : 0;
        if (!count)
            return;
        var base = root.currentIndex < 0 ? 0 : root.currentIndex;
        move((first ? 0 : count - 1) - base, extend);
    }

    function openCurrent() {
        if (root.currentIndex >= 0 && root.controller)
            root.controller.openRow(root.currentIndex);
    }

    // RowLayout + fillHeight: every cell in a row stretches to the
    // tallest cell's height (like CSS grid row sizing), so hover and
    // selection boxes match across the row. Cell content stays
    // top-anchored (icon bottom, then first name line), so anchors
    // don't move when a long neighbour grows the row.
    delegate: RowLayout {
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
                Layout.preferredWidth: root.gridCellWidth
                Layout.fillHeight: true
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
                activeFocusOnTab: false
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
