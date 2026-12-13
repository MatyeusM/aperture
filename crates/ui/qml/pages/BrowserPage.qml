import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Aperture 1.0

Item {
    id: root

    property var controller: null
    property var archive: null
    signal requestNewFolder()
    signal requestRename(string path)
    signal requestDelete(var paths, bool permanent)
    signal requestProperties()
    signal requestShortcuts()
    signal requestEmptyTrash()
    signal requestRestore(var paths)
    signal requestRestoreAll()
    signal requestExtractHere(string path)

    property bool waiting: false
    property bool showLoadingBar: false
    property string selectedPath: selection.firstPath()
    property string editingPath: ""
    property bool editingNewFolder: false
    property bool pathEditing: toolbar.pathEditing

    SelectionState {
        id: selection
        controller: root.controller
    }

    Connections {
        target: selection
        function onChanged() {
            if (root.controller)
                root.controller.setSelectionPaths(selection.paths());
        }
    }

    Connections {
        target: root.controller
        function onLoadingChanged() {
            if (!root.controller) {
                root.waiting = false;
                return;
            }
            if (root.controller.loading) {
                waitTimer.restart();
                loadingBarTimer.restart();
            } else {
                waitTimer.stop();
                loadingBarTimer.stop();
                root.waiting = false;
                root.showLoadingBar = false;
            }
        }

        // A selection belongs to one directory. Keeping it across navigation
        // would make Delete act on the folder we just left - often the parent
        // of the current view.
        function onPathChanged() {
            selection.clear();
            // Inline rename/new-folder edits belong to this directory too.
            // Their editors live in per-folder delegates; navigating away
            // (e.g. a sidebar click mid-rename) destroys them without
            // their cancel signals, which would leave editingPath /
            // editingNewFolder set and every browser shortcut — Delete,
            // Ctrl+L, Ctrl+A — disabled until restart.
            root.cancelEdit();
        }
    }

    Timer {
        id: waitTimer
        interval: 400
        onTriggered: root.waiting = root.controller && root.controller.loading
    }

    // Fast scans finish before the bar would appear, so ordinary navigation
    // stays visually quiet. Slow volumes still show it after 300 ms.
    Timer {
        id: loadingBarTimer
        interval: 150
        onTriggered: root.showLoadingBar = root.controller && root.controller.loading
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        BrowserToolbar {
            id: toolbar
            Layout.fillWidth: true
            controller: root.controller
            onRequestProperties: root.requestProperties()
            onRequestShortcuts: root.requestShortcuts()
        }

        Rectangle {
            Layout.fillWidth: true
            height: 2
            color: Theme.border
            clip: true
            // The grey track is permanent chrome: a hairline separator
            // under the toolbar. Only the accent sweep is load-stateful.

            Rectangle {
                width: parent.width / 3
                height: 2
                color: Theme.accent
                // The sweep itself stays delayed (150 ms) so fast local
                // navigations don't flash accent; slow volumes pulse it.
                opacity: root.showLoadingBar ? 1 : 0

                Behavior on opacity {
                    NumberAnimation { duration: Theme.duration(Theme.fastMs) }
                }

                NumberAnimation on x {
                    from: -parent.width
                    to: parent.width * 3
                    duration: Theme.duration(900)
                    loops: Animation.Infinite
                    running: root.controller && root.controller.loading && Theme.animations
                }
            }
        }

        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 0

            Sidebar {
                Layout.fillHeight: true
                controller: root.controller
                onRequestEmptyTrash: root.requestEmptyTrash()
                onRequestRestoreAll: root.requestRestoreAll()
            }

            Item {
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true

                DropArea {
                    id: dropArea
                    anchors.fill: parent

                    onEntered: function(drag) {
                        dropHighlight.visible = true;
                        acceptDrag(drag);
                    }
                    onPositionChanged: function(drag) { acceptDrag(drag); }
                    onExited: dropHighlight.visible = false
                    onDropped: function(drop) {
                        dropHighlight.visible = false;
                        var internal = drop.getDataAsString("application/x-aperture-paths");
                        var action = dropAction(drop);
                        drop.accept(action);

                        var fromArchive = drop.getDataAsString("application/x-aperture-archive");
                        if (fromArchive && root.archive) {
                            var entries = drop.getDataAsString("application/x-aperture-entries")
                                .split("\n").filter(Boolean);
                            root.archive.extractEntriesTo(fromArchive, entries, root.controller.path);
                            return;
                        }
                        if (internal) {
                            // The accepted action is authoritative: Ctrl can be
                            // pressed or released during the drag. The custom
                            // mime string is only a fallback for older sources.
                            var moveItems = action === Qt.MoveAction;
                            if (drop.proposedAction === Qt.IgnoreAction)
                                moveItems = drop.getDataAsString("application/x-aperture-action") === "move";
                            root.controller.dropPaths(internal.split("\n").filter(Boolean), moveItems);
                        } else if (drop.urls.length) {
                            var paths = [];
                            for (var i = 0; i < drop.urls.length; i++)
                                paths.push(Paths.fromUri(drop.urls[i]));
                            root.controller.dropPaths(paths, false);
                        }
                    }

                    // External and archive drags always copy; internal drags
                    // follow the proposed action, which Ctrl switches to Copy.
                    function dropAction(event) {
                        var internal = event.getDataAsString("application/x-aperture-paths");
                        return internal && event.proposedAction !== Qt.IgnoreAction
                            ? event.proposedAction : Qt.CopyAction;
                    }

                    property string dropLabelText: ""

                    function acceptDrag(event) {
                        var action = dropAction(event);
                        dropLabelText = action === Qt.MoveAction
                            ? qsTr("Release to move") : qsTr("Release to copy");
                        event.accept(action);
                    }
                }

                MouseArea {
                    anchors.fill: parent
                    acceptedButtons: Qt.RightButton
                    onClicked: emptyMenu.popup()
                }

                Rectangle {
                    id: dropHighlight
                    anchors.fill: parent
                    anchors.margins: 4
                    visible: false
                    color: "transparent"
                    border.width: 2
                    border.color: Theme.accent

                    Text {
                        anchors.bottom: parent.bottom
                        anchors.bottomMargin: Theme.spaceMd
                        anchors.horizontalCenter: parent.horizontalCenter
                        text: dropArea.dropLabelText
                        color: Theme.accent
                        font.family: Theme.fontFamily
                        font.pixelSize: Theme.fontBase
                        font.weight: Font.DemiBold
                    }
                }

                StackLayout {
                    id: views
                    anchors.fill: parent
                    currentIndex: root.controller ? root.controller.viewMode : 0

                    FileListView {
                        id: listView
                        controller: root.controller
                        selection: selection
                        contextMenu: fileMenu
                        editingPath: root.editingPath
                        editingNewFolder: root.editingNewFolder
                        onRenameCommitted: function(path, name) { root.commitRename(path, name) }
                        onNewFolderCommitted: function(name) { root.commitNewFolder(name) }
                        onEditCanceled: root.cancelEdit()
                    }

                    FileGridView {
                        id: gridView
                        controller: root.controller
                        selection: selection
                        contextMenu: fileMenu
                        editingPath: root.editingPath
                        editingNewFolder: root.editingNewFolder
                        onRenameCommitted: function(path, name) { root.commitRename(path, name) }
                        onNewFolderCommitted: function(name) { root.commitNewFolder(name) }
                        onEditCanceled: root.cancelEdit()
                    }
                }

                EmptyState {
                    anchors.fill: parent
                    controller: root.controller
                    onRequestNewFolder: root.startNewFolder()
                    onRequestHiddenToggle: root.controller.toggleHidden()
                }

                Rectangle {
                    anchors.fill: parent
                    color: Theme.background
                    visible: root.controller && root.controller.error.length > 0

                    ColumnLayout {
                        anchors.centerIn: parent
                        spacing: Theme.spaceMd
                        width: Math.min(480, parent.width - Theme.space2xl)

                        AppIcon {
                            Layout.alignment: Qt.AlignHCenter
                            name: "alert-circle-outline"
                            size: 44
                            tint: Theme.danger
                        }
                        Text {
                            text: root.controller ? root.controller.error : ""
                            color: Theme.text
                            font.family: Theme.fontFamily
                            font.pixelSize: Theme.fontBase
                            wrapMode: Text.Wrap
                            horizontalAlignment: Text.AlignHCenter
                            Layout.fillWidth: true
                        }
                        Button {
                            id: retryButton
                            text: qsTr("Retry")
                            activeFocusOnTab: false
                            font.family: Theme.fontFamily
                            Layout.alignment: Qt.AlignHCenter
                            onClicked: root.controller.reload()
                            background: ChamferRect {
                                fill: retryButton.down ? Qt.darker(Theme.accent, 1.12)
                                    : retryButton.hovered ? Qt.lighter(Theme.accent, 1.12) : Theme.accent
                                cut: 0
                                cutBottomRight: 12
                            }
                            palette.buttonText: Theme.accentText
                        }
                    }
                }

                ChamferRect {
                    anchors.top: parent.top
                    anchors.right: parent.right
                    anchors.margins: Theme.spaceMd
                    visible: root.waiting
                    fill: Theme.surfaceRaised
                    edgeColor: Theme.border
                    edgeWidth: 1
                    cut: 0
                    cutTopRight: 12
                    cutBottomLeft: 12
                    implicitWidth: waitRow.implicitWidth + Theme.spaceSm * 2
                    implicitHeight: waitRow.implicitHeight + Theme.spaceSm * 2

                    RowLayout {
                        id: waitRow
                        anchors.fill: parent
                        anchors.margins: Theme.spaceSm
                        spacing: Theme.spaceSm
                        Text {
                            text: qsTr("Waiting for drive…")
                            color: Theme.text
                            font.family: Theme.fontFamily
                            font.pixelSize: Theme.fontBase
                        }
                        Button {
                            text: qsTr("Cancel")
                            activeFocusOnTab: false
                            flat: true
                            font.family: Theme.fontFamily
                            palette.buttonText: Theme.accent
                            onClicked: root.controller.cancelLoad()
                        }
                    }
                }
            }
        }

        StatusBar {
            Layout.fillWidth: true
            controller: root.controller
            selection: selection
        }
    }

    AppMenu {
        id: fileMenu
        property string targetPath: ""
        property int targetRow: -1
        property bool targetIsArchive: false

        // One verb: Open already dispatches (folder navigates, image/archive
        // open viewer tabs, executable launches, everything else goes to
        // the default application). A second near-identical item only
        // added menu noise.
        MenuItem { text: qsTr("Open"); onTriggered: root.controller.openRow(fileMenu.targetRow) }
        MenuItem { text: qsTr("Extract here…"); visible: fileMenu.targetIsArchive; onTriggered: root.requestExtractHere(fileMenu.targetPath) }
        MenuSeparator {}
        MenuItem { text: qsTr("Cut"); onTriggered: root.controller.copyPaths(visiblePaths(), true) }
        MenuItem { text: qsTr("Copy"); onTriggered: root.controller.copyPaths(visiblePaths(), false) }
        MenuSeparator {}
        MenuItem { text: qsTr("Restore"); visible: root.controller && root.controller.isTrash; onTriggered: {
            var paths = visiblePaths();
            if (paths.length)
                root.requestRestore(paths);
        } }
        MenuItem { text: qsTr("Rename"); visible: !(root.controller && root.controller.isTrash); onTriggered: root.startRename(fileMenu.targetPath) }
        // Moving to trash is reversible, so it happens immediately with
        // no confirmation (only permanent deletion asks). Selection is
        // cleared here because the items are leaving this folder.
        MenuItem { text: qsTr("Move to trash"); visible: !(root.controller && root.controller.isTrash); onTriggered: {
            var paths = visiblePaths();
            if (paths.length && root.controller) {
                root.controller.trashPaths(paths);
                selection.clear();
            }
        } }
        MenuItem { text: qsTr("Delete permanently"); onTriggered: {
            var paths = visiblePaths();
            if (paths.length)
                root.requestDelete(paths, true);
        } }
        MenuSeparator {}
        MenuItem { text: qsTr("Properties"); onTriggered: root.controller.showProperties(fileMenu.targetPath) }
    }

    AppMenu {
        id: emptyMenu
        MenuItem { text: qsTr("New folder"); onTriggered: root.startNewFolder() }
        MenuItem { text: qsTr("Paste"); enabled: root.controller && root.controller.clipboardCount > 0; onTriggered: root.controller.paste() }
        MenuSeparator {}
        MenuItem { text: qsTr("Select all"); onTriggered: selection.selectAll() }
        MenuItem { text: qsTr("Open terminal here"); onTriggered: root.controller.openTerminal() }
    }

    // --- Mode-routed keyboard commands (decisions/0001) -----------------
    // Main's window shortcuts call these when the browser tab is active
    // and no text editor/dialog owns the keys. The current item in the
    // active view is the only caret; there is no widget focus to manage.

    function activeView() {
        return views.currentIndex === 0 ? listView : gridView;
    }

    function moveCurrent(delta, extend) {
        activeView().move(delta, extend);
    }

    function moveVertical(direction, extend) {
        if (views.currentIndex === 0)
            listView.move(direction, extend);
        else
            gridView.move(direction * gridView.columnCount, extend);
    }

    function moveHorizontal(direction, extend) {
        activeView().move(direction, extend);
    }

    function movePageCurrent(direction, extend) {
        activeView().movePage(direction, extend);
    }

    function moveCurrentToEdge(first, extend) {
        activeView().moveToEdge(first, extend);
    }

    function openCurrent() {
        activeView().openCurrent();
    }

    /// Keyboard equivalent of right-clicking the current row: the same
    /// menu, anchored at the current delegate.
    function openCurrentContextMenu() {
        var view = activeView();
        var row = view.currentIndex;
        if (row < 0 || !root.controller)
            return;
        var path = root.controller.rowPath(row);
        if (!path)
            return;
        if (!selection.isSelected(path))
            selection.setSingle(row, path);
        fileMenu.targetPath = path;
        fileMenu.targetRow = row;
        fileMenu.targetIsArchive = root.controller.rowIsArchive(row);
        var item = view.currentItem;
        var pos = item ? item.mapToItem(root, 0, item.height) : Qt.point(0, 0);
        fileMenu.popup(pos.x, pos.y);
    }

    /// Properties of the selection (or current row), unlike the toolbar's
    /// folder properties.
    function showCurrentProperties() {
        var path = root.selectedPath;
        if (!path && root.controller) {
            var row = activeView().currentIndex;
            if (row >= 0)
                path = root.controller.rowPath(row);
        }
        if (path && root.controller)
            root.controller.showProperties(path);
    }

    function focusPath() {
        toolbar.focusPath();
    }

    function showSortMenu() {
        toolbar.showSortMenu();
    }

    function selectAll() {
        selection.selectAll();
    }

    function clearSelection() {
        selection.clear();
    }

    // Only rows still shown in this directory may be acted on. This keeps a
    // stale selection from ever deleting something outside the current view.
    function visiblePaths() {
        if (!root.controller)
            return [];
        var visible = {};
        for (var i = 0; i < root.controller.visibleCount; i++)
            visible[root.controller.rowPath(i)] = true;
        return selection.paths().filter(function(path) { return visible[path]; });
    }

    function copySelection(cut) {
        var paths = visiblePaths();
        if (paths.length)
            root.controller.copyPaths(paths, cut);
    }

    function paste() {
        root.controller.paste();
    }

    function trashSelection() {
        var paths = visiblePaths();
        if (!paths.length || !root.controller)
            return;
        // Trashing is reversible (restore from Trash), so do it at
        // once — confirmations are reserved for irreversible actions
        // (permanent delete, empty trash).
        root.controller.trashPaths(paths);
        selection.clear();
    }

    function deleteSelection() {
        var paths = visiblePaths();
        if (!paths.length)
            return;
        root.requestDelete(paths, true);
    }

    function startRename(path) {
        if (!path || !root.controller)
            return;
        root.editingNewFolder = false;
        root.editingPath = path;
    }

    function startNewFolder() {
        if (!root.controller)
            return;
        root.editingPath = "";
        root.editingNewFolder = true;
    }

    function commitRename(path, name) {
        root.controller.renamePath(path, name);
        selection.renamePath(path, Paths.parent(path) + "/" + name);
        root.cancelEdit();
    }

    function commitNewFolder(name) {
        root.controller.newFolder(name);
        root.cancelEdit();
    }

    function cancelEdit() {
        // Cancelling a rename must not discard the user's multi-selection.
        root.editingPath = "";
        root.editingNewFolder = false;
    }

    function showProperties() {
        root.requestProperties();
    }

    function showEmptyMenu() {
        emptyMenu.popup();
    }
}
