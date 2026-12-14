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
    property bool editingNewFile: false
    property int currentIndex: -1

    // View-level hover bubble (see HoverTip): one instance above all
    // delegates (z), positioned from the hovered cell's label. A bubble
    // inside each cell would paint below later sibling cells.
    property var hoverTipOwner: null

    function showHoverTip(owner, label, text) {
        var p = label.mapToItem(root.contentItem, 0, 0);
        hoverTip.text = text;
        hoverTipOwner = owner;
        hoverTip.x = p.x;
        hoverTip.y = p.y - hoverTip.height - 4;
        hoverTip.visible = true;
    }

    function hideHoverTip(owner) {
        if (hoverTipOwner === owner) {
            hoverTip.visible = false;
            hoverTipOwner = null;
        }
    }

    // Large image preview after a long hover: beside the cell (left
    // when hovering the right half, right otherwise), above/below the
    // label only when neither side fits — never over the cursor.
    property var hoverPreviewOwner: null

    property string hoverPreviewPath: ""

    function showHoverPreview(owner, label, path) {
        var p = label.mapToItem(root.contentItem, 0, 0);
        var vx = p.x - root.contentX;
        var vy = p.y - root.contentY;
        // Beside the cell when there is room: to the left when hovering
        // the right half of the window, to the right otherwise. The box
        // goes tall beside the cell (portrait images fill it); above /
        // below the label is the fallback when neither side fits. The
        // cursor rests on the cell, so the box never covers it.
        var sideLeft = vx + label.width / 2 > root.width / 2;
        var availW = sideLeft ? vx - 12 : root.width - (vx + label.width) - 12;
        var beside = availW >= 200;
        var w = beside ? Math.min(520, availW) : Math.min(480, root.width - 16);
        var h = beside ? Math.min(620, root.height - 16) : Math.min(360, root.height - 16);
        hoverPreview.width = w;
        hoverPreview.height = h;
        hoverPreviewPath = path;
        if (root.controller)
            root.controller.requestPreview(path);
        var x, y;
        if (beside) {
            x = sideLeft ? vx - w - 8 : vx + label.width + 8;
            y = vy + label.height / 2 - h / 2;
        } else {
            x = vx;
            y = vy >= h + 12 ? vy - h - 4 : vy + label.height + 4;
        }
        x = Math.min(Math.max(x, 4), Math.max(4, root.width - w - 4));
        y = Math.min(Math.max(y, 4), Math.max(4, root.height - h - 4));
        hoverPreview.x = x + root.contentX;
        hoverPreview.y = y + root.contentY;
        hoverPreviewOwner = owner;
        hoverPreview.visible = true;
    }

    function hideHoverPreview(owner) {
        if (hoverPreviewOwner === owner) {
            hoverPreview.visible = false;
            hoverPreviewOwner = null;
            hoverPreviewPath = "";
        }
    }

    // Rubber-band selection state (content coordinates).
    property var marqueeStart: null
    property var marqueeBase: []
    property bool marqueeActive: false
    property bool marqueeCtrl: false
    property bool marqueeMoved: false

    // CSS-grid-style tracks: the column count comes from the minimum
    // cell width, then tracks stretch to fill the viewport width
    // (capped by construction at <2x the minimum, <=1.33x at our
    // minimum window width). No dead space on the right, and longer
    // names get room instead of truncating.
    readonly property int minCellWidth: (root.controller ? root.controller.iconSize : 96) + 72
    readonly property int columnCount: Math.max(1, Math.floor(root.width / minCellWidth))
    readonly property int gridCellWidth: root.width > 0
        ? Math.floor(root.width / columnCount) : minCellWidth
    readonly property int rowCount: root.controller
        ? Math.ceil(root.controller.visibleCount / root.columnCount) : 0
    // Real rows grow with wrapped names, but this one-line bound is the
    // minimum, so it is the safe base for any viewport maths.
    readonly property int minRowHeight: 4
        + Math.round((root.controller ? root.controller.iconSize : 96) * 0.72)
        + 12 + 22 + 4 + 20 + 4

    signal renameCommitted(string path, string name)
    signal newFolderCommitted(string name)
    signal newFileCommitted(string name)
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
    // Fractional wheel accumulation (see FileListView): whole rows are
    // emitted only once 120 units of wheel delta have accumulated.
    property real wheelAccum: 0

    function scrollRows(rows) {
        var max = Math.max(0, root.contentHeight - root.height);
        var from = root.contentY;
        var base = root.snapping ? root.snapTargetY : from;
        root.snapTargetY = Math.min(max, Math.max(0, base + rows * root.minRowHeight));
        root.snapTargetRow = Math.max(0, root.snapTargetRow + rows);

        snapAnim.stop();
        snapAnim.from = from;
        snapAnim.to = root.snapTargetY;
        root.snapping = true;
        snapAnim.restart();
    }

    // Flat index of the cell at a content point, or -1 over empty area.
    // Flickable.itemAt returns the deepest item: a cell (flatIndex) or
    // the row delegate (rowIndex + column by x).
    function cellAt(pt) {
        var item = root.itemAt(pt.x, pt.y);
        if (!item)
            return -1;
        if (item.flatIndex !== undefined)
            return item.flatIndex;
        if (item.rowIndex === undefined || !root.controller)
            return -1;
        var col = Math.floor(pt.x / root.gridCellWidth);
        var count = Math.min(root.columnCount,
                             root.controller.visibleCount - item.rowIndex * root.columnCount);
        return (col >= 0 && col < count) ? item.rowIndex * root.columnCount + col : -1;
    }

    // Flat indices whose cells intersect a content-space rect. Only
    // realised (visible) row delegates are iterated, so this stays cheap.
    function marqueeIndices(rect) {
        var out = [];
        if (!root.controller)
            return out;
        var children = root.contentItem.data;
        for (var i = 0; i < children.length; i++) {
            var row = children[i];
            if (row.rowIndex === undefined || !row.height)
                continue;
            if (row.y + row.height < rect.y || row.y > rect.y + rect.h)
                continue;
            var count = Math.min(root.columnCount,
                                 root.controller.visibleCount - row.rowIndex * root.columnCount);
            for (var c = 0; c < count; c++) {
                var cx = row.x + c * root.gridCellWidth;
                if (cx + root.gridCellWidth < rect.x || cx > rect.x + rect.w)
                    continue;
                out.push(row.rowIndex * root.columnCount + c);
            }
        }
        return out;
    }

    function applyMarquee(rect) {
        if (!root.selection || !root.controller)
            return;
        var paths = root.marqueeCtrl ? root.marqueeBase.slice() : [];
        var idxs = root.marqueeIndices(rect);
        for (var i = 0; i < idxs.length; i++) {
            var p = root.controller.rowPath(idxs[i]);
            if (p && paths.indexOf(p) < 0)
                paths.push(p);
        }
        root.selection.replaceSelection(paths);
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
            // Clamp at 0: during navigation visibleCount drops to 0 while
            // row delegates from the old listing are still alive, which
            // would otherwise make this model negative (Qt warns
            // "Model size of -N is less than 0").
            model: root.controller
                ? Math.max(0, Math.min(root.columnCount,
                                       root.controller.visibleCount - row.rowIndex * root.columnCount))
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
        id: phantomBox
        focus: true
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
                    } else if (activeFocus) {
                        // Hidden fields keep activeFocus and eat keys
                        // (Delete/Home) meant for the view; hand focus
                        // to the inert phantom box instead.
                        phantomBox.forceActiveFocus();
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

    // Phantom first cell for creating a file in place. Starts empty;
    // nothing is created until a name is committed (empty cancels).
    Rectangle {
        id: phantomFileBox
        focus: true
        x: 4
        y: root.contentY + 4
        width: root.gridCellWidth
        height: 120
        z: 10
        visible: root.editingNewFile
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
                    name: "file-outline"
                    size: 48
                    tint: Theme.text
                }
            }

            TextField {
                id: newFileField
                width: parent.width
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontBase
                color: Theme.text
                selectByMouse: true
                activeFocusOnTab: false
                horizontalAlignment: TextInput.AlignHCenter
                Accessible.name: qsTr("New file name")
                property bool committing: false

                background: Rectangle {
                    color: Theme.surface
                    border.width: 1
                    border.color: newFileField.activeFocus ? Theme.focus : Theme.border
                }

                onVisibleChanged: {
                    if (visible) {
                        text = "";
                        forceActiveFocus();
                    } else if (activeFocus) {
                        phantomFileBox.forceActiveFocus();
                    }
                }

                Keys.onReturnPressed: commitNewFile()
                Keys.onEscapePressed: root.editCanceled()
                onActiveFocusChanged: {
                    if (!activeFocus && !committing && visible)
                        root.editCanceled();
                }

                function commitNewFile() {
                    var value = text.trim();
                    if (!value) {
                        root.editCanceled();
                        return;
                    }
                    committing = true;
                    root.newFileCommitted(value);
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
            root.wheelAccum += delta / 120.0;
            var steps = Math.trunc(root.wheelAccum);
            if (steps !== 0) {
                root.wheelAccum -= steps;
                root.scrollRows(-steps);
            }
            event.accepted = true;
        }
    }

    // Rubber-band selection rectangle (content coordinates).
    Rectangle {
        id: marqueeRect
        visible: root.marqueeActive
        z: 6
        color: Qt.alpha(Theme.accent, 0.15)
        border.color: Theme.accent
        border.width: 1
    }

    // Rubber-band selection: presses on cells are declined so the
    // cell's own MouseArea handles them (single select, item drag);
    // presses on empty area start a marquee instead of scrolling.
    // Wheel events are forwarded to the same kinetic scrolling as
    // the wheel MouseArea above (this overlay sits over it).
    MouseArea {
        x: 0
        y: 0
        width: Math.max(root.contentWidth, root.width)
        height: Math.max(root.contentHeight, root.height)
        z: 7
        acceptedButtons: Qt.LeftButton
        enabled: !root.editingNewFolder && root.editingPath === ""
        // A drag target is what stops Flickable from stealing the grab
        // mid-drag (cells do the same for item drags). The target moves
        // with the pointer, but onPositionChanged overwrites the
        // rectangle geometry absolutely, so no double movement shows.
        drag.target: marqueeRect
        drag.threshold: 4

        function rectFrom(pt) {
            return {
                x: Math.min(root.marqueeStart.x, pt.x),
                y: Math.min(root.marqueeStart.y, pt.y),
                w: Math.abs(pt.x - root.marqueeStart.x),
                h: Math.abs(pt.y - root.marqueeStart.y)
            };
        }

        onPressed: function(mouse) {
            // Leave the scrollbar strip to the ScrollBar.
            if (mouse.x >= root.width - 6) {
                mouse.accepted = false;
                return;
            }
            var pt = Qt.point(mouse.x, mouse.y);
            if (root.cellAt(pt) >= 0) {
                mouse.accepted = false;
                return;
            }
            root.marqueeActive = true;
            root.marqueeMoved = false;
            root.marqueeCtrl = !!(mouse.modifiers & Qt.ControlModifier);
            root.marqueeBase = (root.marqueeCtrl && root.selection)
                ? root.selection.paths() : [];
            root.marqueeStart = pt;
            marqueeRect.x = pt.x;
            marqueeRect.y = pt.y;
            marqueeRect.width = 0;
            marqueeRect.height = 0;
        }
        onPositionChanged: function(mouse) {
            if (!root.marqueeActive || !(mouse.buttons & Qt.LeftButton))
                return;
            var pt = Qt.point(mouse.x, mouse.y);
            if (Math.abs(pt.x - root.marqueeStart.x) > 4
                || Math.abs(pt.y - root.marqueeStart.y) > 4)
                root.marqueeMoved = true;
            var rect = rectFrom(pt);
            marqueeRect.x = rect.x;
            marqueeRect.y = rect.y;
            marqueeRect.width = rect.w;
            marqueeRect.height = rect.h;
            if (root.marqueeMoved)
                root.applyMarquee(rect);
        }
        onReleased: function(mouse) {
            if (!root.marqueeActive)
                return;
            root.marqueeActive = false;
            if (!root.marqueeMoved && !root.marqueeCtrl && root.selection)
                root.selection.clear();
        }
        onCanceled: {
            root.marqueeActive = false;
        }
        onWheel: function(event) {
            var delta = event.angleDelta.y !== 0 ? event.angleDelta.y : event.pixelDelta.y;
            if (event.inverted)
                delta = -delta;
            if (delta === 0)
                return;
            root.wheelAccum += delta / 120.0;
            var steps = Math.trunc(root.wheelAccum);
            if (steps !== 0) {
                root.wheelAccum -= steps;
                root.scrollRows(-steps);
            }
            event.accepted = true;
        }
    }

    HoverTip {
        id: hoverTip
        visible: false
        z: 100
    }

    HoverPreview {
        id: hoverPreview
        visible: false
        z: 101
        // WebP resolves asynchronously through the bridge (conversion
        // on a worker); direct formats arrive immediately.
        imageUrl: (root.controller && root.controller.previewPath === root.hoverPreviewPath)
            ? root.controller.previewUrl : ""
    }

    ScrollBar.vertical: ScrollBar {
        policy: ScrollBar.AsNeeded
        width: 4
        background: Rectangle { color: "transparent" }
        contentItem: Rectangle { color: Theme.border }
    }
}
