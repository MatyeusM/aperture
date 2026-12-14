import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Aperture 1.0

ListView {
    id: root

    property var controller: null
    property var selection: null
    property var contextMenu: null
    property string editingPath: ""
    property bool editingNewFolder: false
    property bool editingNewFile: false
    property bool compact: root.width < 900
    property int rowPx: 38

    signal renameCommitted(string path, string name)
    signal newFolderCommitted(string name)
    signal newFileCommitted(string name)
    signal editCanceled()

    // View-level hover bubble (see HoverTip): one instance above all
    // delegate rows (z), positioned from the hovered row's label.
    property var hoverTipOwner: null

    function showHoverTip(owner, label, text) {
        var p = label.mapToItem(root.contentItem, 0, 0);
        hoverTip.maxWidth = Math.max(48, root.width - p.x - Theme.spaceSm);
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

    model: root.controller
    clip: true
    // No focus in tabs (decisions/0001): keys route from Main's window
    // shortcuts to move()/openCurrent() below, acting on currentIndex.
    focus: false
    activeFocusOnTab: false
    currentIndex: -1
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

    // Fractional wheel accumulation: high-resolution wheels/touchpads
    // emit many small deltas; converting each event to a whole row (and
    // restarting the snap animation per event) is what broke snapping.
    property real wheelAccum: 0

    function scrollRows(rows) {
        var max = Math.max(0, root.contentHeight - root.height);
        var from = root.contentY;
        var base = root.snapping ? root.snapTargetY : from;
        root.snapTargetY = Math.min(max, Math.max(0, base + rows * root.rowPx));
        root.snapTargetRow = Math.max(0, root.snapTargetRow + rows);

        snapAnim.stop();
        snapAnim.from = from;
        snapAnim.to = root.snapTargetY;
        root.snapping = true;
        snapAnim.restart();
    }

    // Movement is invoked by Main's mode-routed shortcuts (decisions/0001),
    // never by widget focus. `extend` grows the selection from the anchor
    // (Shift+arrows) instead of collapsing it to the new current row.
    function move(delta, extend) {
        var count = root.count;
        if (!count)
            return;
        var base = root.currentIndex < 0 ? 0 : root.currentIndex;
        var next = Math.max(0, Math.min(count - 1, base + delta));
        root.currentIndex = next;
        root.snapTargetRow = next;
        snapAnim.stop();
        root.positionViewAtIndex(next, ListView.Contain);
        root.snapTargetY = root.contentY;
        root.snapping = false;
        if (root.selection) {
            var path = root.controller.rowPath(next);
            if (extend)
                root.selection.click(next, path, Qt.ShiftModifier);
            else
                root.selection.setSingle(next, path);
        }
    }

    function movePage(direction, extend) {
        var page = Math.max(1, Math.floor(root.height / root.rowPx) - 1);
        move(direction * page, extend);
    }

    function moveToEdge(first, extend) {
        var count = root.count;
        if (!count)
            return;
        var base = root.currentIndex < 0 ? 0 : root.currentIndex;
        move((first ? 0 : count - 1) - base, extend);
    }

    function openCurrent() {
        if (root.currentIndex >= 0 && root.controller)
            root.controller.openRow(root.currentIndex);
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
        required property bool isImage
        required property bool isArchive
        required property bool isDesktop
        required property int index
        property var itemCount: model.itemCount

        onHoveredChanged: {
            if (hovered && nameLabel.truncated && root.editingPath !== row.path)
                nameTipTimer.restart();
            else {
                nameTipTimer.stop();
                root.hideHoverTip(row);
            }
            if (hovered && row.isImage && root.editingPath !== row.path)
                previewTimer.restart();
            else {
                previewTimer.stop();
                root.hideHoverPreview(row);
            }
        }

        onPathChanged: {
            // Delegate reuse: never leave the previous file's bubble up.
            nameTipTimer.stop();
            previewTimer.stop();
            root.hideHoverTip(row);
            root.hideHoverPreview(row);
        }

        width: ListView.view.width
        height: root.rowPx
        padding: 0
        activeFocusOnTab: false

        Accessible.name: row.name + ", " + row.kindLabel
        Accessible.description: row.isDir ? qsTr("Folder") : row.sizeLabel
        Accessible.selected: root.selection && root.selection.isSelected(row.path)

        // Assistive-tech activation: the overlay MouseArea owns real
        // mouse clicks, so this only fires for synthetic AT clicks.
        onClicked: {
            if (root.editingPath !== row.path && !root.editingNewFolder)
                root.controller.openRow(row.index);
        }

        background: Rectangle {
            color: row.Accessible.selected ? Theme.selection
                : mouse.containsMouse ? Theme.surfaceRaised : "transparent"

            // The current row is the keyboard caret (decisions/0001):
            // one accent bar at the left edge instead of a full outline.
            Rectangle {
                anchors.left: parent.left
                anchors.top: parent.top
                anchors.bottom: parent.bottom
                width: 3
                color: Theme.accent
                visible: root.currentIndex === row.index
            }
        }

        contentItem: RowLayout {
            spacing: Theme.spaceSm
            anchors.fill: parent
            anchors.leftMargin: Theme.spaceSm
            anchors.rightMargin: Theme.spaceSm

            AppIcon {
                name: Icons.outline(row.iconName)
                size: 20
                tint: Theme.text
            }

            Text {
                id: nameLabel
                visible: root.editingPath !== row.path
                text: row.name
                color: Theme.text
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontBase
                font.weight: Font.Medium
                textFormat: Text.PlainText
                elide: Text.ElideRight
                Layout.fillWidth: true
                // Elided names need a way back to the full text: an
                // in-scene hover bubble (see HoverTip), never the ToolTip
                // popup whose Wayland surface swallows clicks.
                onTruncatedChanged: {
                    if (!truncated) {
                        nameTipTimer.stop();
                        root.hideHoverTip(row);
                    } else if (row.hovered)
                        nameTipTimer.restart();
                }
            }

            TextField {
                id: renameField
                visible: root.editingPath === row.path
                Layout.fillWidth: true
                text: Paths.name(row.path)
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontBase
                color: Theme.text
                selectByMouse: true
                activeFocusOnTab: false
                Accessible.name: qsTr("Rename")
                property bool committing: false

                background: Item {
                    Rectangle {
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.bottom: parent.bottom
                        anchors.bottomMargin: 3
                        height: 2
                        color: Theme.focus
                    }
                }

                onVisibleChanged: {
                    if (visible) {
                        forceActiveFocus();
                        select(0, Paths.stem(row.path).length);
                    }
                }

                Keys.onReturnPressed: commitName()
                Keys.onEscapePressed: root.editCanceled()
                onActiveFocusChanged: {
                    if (!activeFocus && !committing && visible)
                        root.editCanceled();
                }

                function commitName() {
                    var value = text.trim();
                    if (!value) {
                        root.editCanceled();
                        return;
                    }
                    committing = true;
                    root.renameCommitted(row.path, value);
                }
            }

            Text {
                visible: !root.compact
                text: row.isDir
                    ? (row.itemCount !== undefined && row.itemCount >= 0
                        ? qsTr("%1 items").arg(row.itemCount) : "")
                    : row.sizeLabel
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

        // The full-name bubble lives at view level (above all rows);
        // it has no MouseArea, so clicks/drags pass through to the row.
        Timer {
            id: nameTipTimer
            interval: 600
            onTriggered: root.showHoverTip(row, nameLabel, row.name)
        }

        Timer {
            id: previewTimer
            interval: 3000
            onTriggered: root.showHoverPreview(row, nameLabel, row.path)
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

            Drag.onActiveChanged: {
                if (dragGhost.Drag.active)
                    row.dragStarted = true;
            }
        }

        MouseArea {
            id: mouse
            anchors.fill: parent
            enabled: root.editingPath !== row.path && !root.editingNewFolder
            hoverEnabled: true
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            drag.target: dragGhost
            drag.threshold: 8

            onPressed: function(mouse) {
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
                    dragGhost.Drag.mimeData = {
                        "text/uri-list": root.selection ? root.selection.uriText() : "",
                        "application/x-aperture-paths": root.selection ? root.selection.pathsText() : "",
                        "application/x-aperture-action": row.copyDrag ? "copy" : "move"
                    };
                }
                if (mouse.button === Qt.RightButton) {
                    if (root.selection && !root.selection.isSelected(row.path))
                        root.selection.setSingle(row.index, row.path);
                    if (root.contextMenu) {
                        root.contextMenu.targetPath = row.path;
                        root.contextMenu.targetRow = row.index;
                        root.contextMenu.targetIsDir = row.isDir;
                        root.contextMenu.targetIsArchive = row.isArchive;
                        root.contextMenu.targetIsImage = row.isImage;
                        root.contextMenu.targetIsDesktop = row.isDesktop;
                        root.contextMenu.targetIsExecutable = root.controller
                            ? root.controller.rowIsExecutable(row.index) : false;
                        root.contextMenu.popup();
                    }
                }
            }

            onReleased: function(mouse) {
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

    // A phantom first row for creating a folder in place. Empty input cancels.
    Rectangle {
        id: phantomBox
        focus: true
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        height: root.rowPx
        z: 10
        visible: root.editingNewFolder
        color: Theme.selection

        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: Theme.spaceSm
            anchors.rightMargin: Theme.spaceSm
            spacing: Theme.spaceSm

            AppIcon {
                name: "folder-outline"
                size: 20
                tint: Theme.text
            }

            TextField {
                id: newFolderField
                Layout.fillWidth: true
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontBase
                color: Theme.text
                selectByMouse: true
                activeFocusOnTab: false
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

    // Phantom first row for creating a file in place. Starts empty;
    // nothing is created until a name is committed (empty cancels).
    Rectangle {
        id: phantomFileBox
        focus: true
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        height: root.rowPx
        z: 10
        visible: root.editingNewFile
        color: Theme.selection

        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: Theme.spaceSm
            anchors.rightMargin: Theme.spaceSm
            spacing: Theme.spaceSm

            AppIcon {
                name: "file-outline"
                size: 20
                tint: Theme.text
            }

            TextField {
                id: newFileField
                Layout.fillWidth: true
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontBase
                color: Theme.text
                selectByMouse: true
                activeFocusOnTab: false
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

    // Let Flickable's kinetic engine do the smoothing: animating contentY
    // directly stutters in very large directories such as /usr/bin.
    MouseArea {
        anchors.fill: parent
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
}
