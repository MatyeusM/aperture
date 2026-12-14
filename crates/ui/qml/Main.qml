import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Aperture 1.0

ApplicationWindow {
    id: window

    visible: true
    width: 1100
    height: 720
    minimumWidth: 760
    minimumHeight: 480
    title: TabsModel.activeKind === "browser"
        ? qsTr("Aperture — %1").arg(browser.displayPath)
        : qsTr("Aperture — %1").arg(TabsModel.activeTitle)
    color: Theme.background

    Component.onCompleted: {
        DevicesModel.start();
        PlacesModel.refresh();
    }

    // Latches for the lazy archive/image pages below: once a page kind
    // has been shown, its Loader stays active for the session. Set from
    // the TabsModel change signal — setting them from the Loaders'
    // own onActiveChanged would loop with their `active` bindings.
    property bool archiveEverActive: false
    property bool viewerEverActive: false

    Connections {
        target: TabsModel
        function onActiveKindChanged() {
            if (TabsModel.activeKind === "archive")
                window.archiveEverActive = true;
            else if (TabsModel.activeKind === "image")
                window.viewerEverActive = true;
        }
    }

    FontLoader { source: "qrc:/assets/fonts/rajdhani/Rajdhani-Regular.ttf" }
    FontLoader { source: "qrc:/assets/fonts/rajdhani/Rajdhani-Medium.ttf" }
    FontLoader { source: "qrc:/assets/fonts/rajdhani/Rajdhani-SemiBold.ttf" }
    FontLoader { source: "qrc:/assets/fonts/rajdhani/Rajdhani-Bold.ttf" }

    AppController {
        id: browser
        Component.onCompleted: {
            start();
            watchSettings();
        }
    }

    ArchiveModel { id: archive }
    ImageViewer { id: viewer }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        TitleBar {
            Layout.fillWidth: true
            controller: browser
        }

        StackLayout {
            id: pages
            Layout.fillWidth: true
            Layout.fillHeight: true
            currentIndex: TabsModel.activeKind === "browser"
                ? 0 : (TabsModel.activeKind === "archive" ? 1 : 2)

            BrowserPage {
                id: browserPage
                controller: browser
                archive: archive
                onRequestNewFolder: browserPage.startNewFolder()
                onRequestRename: function(path) { browserPage.startRename(path) }
                onRequestDelete: function(paths, permanent) { dialogs.remove(paths, permanent); }
                onRequestProperties: dialogs.properties()
                onRequestShortcuts: dialogs.shortcuts()
                onRequestEmptyTrash: dialogs.emptyTrash()
                onRequestRestore: function(paths) {
                    browser.restoreTrashPaths(paths);
                    browserPage.clearSelection();
                }
                onRequestRestoreAll: {
                    browser.restoreAllTrash();
                    browserPage.clearSelection();
                }
                onRequestExtractHere: function(path) { archive.extractHere(path); }
            }

            // Archive and image pages are constructed lazily on first
            // use (and kept alive afterwards): a plain browser session
            // never pays their QML object trees at startup.
            Loader {
                id: archiveLoader
                active: window.archiveEverActive || TabsModel.activeKind === "archive"
                sourceComponent: Component {
                    ArchivePage {
                        model: archive
                        onRequestPassword: dialogs.password()
                        onCloseRequested: TabsModel.closeActive()
                    }
                }
            }

            Loader {
                id: viewerLoader
                active: window.viewerEverActive || TabsModel.activeKind === "image"
                sourceComponent: Component {
                    ImageViewerPage {
                        model: viewer
                        onCloseRequested: TabsModel.closeActive()
                    }
                }
            }
        }
    }

    Toast {
        anchors.bottom: parent.bottom
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottomMargin: Theme.spaceLg
        controller: browser
        message: browser.toast
        kind: browser.toastKind
    }

    // App-wide busy cursor while a launch hand-off is in flight.
    // Qt 6.12 has no Item/Window cursorShape in QML, and a Wayland
    // client cannot set a session-wide cursor (the compositor takes
    // the cursor from the surface under the pointer), so this
    // pointer-transparent overlay is the closest equivalent: no
    // buttons accepted, events propagate, only visible while a
    // launched program still has no window (`browser.opening`).
    MouseArea {
        anchors.fill: parent
        z: 1000
        visible: browser.opening
        hoverEnabled: true
        acceptedButtons: Qt.NoButton
        propagateComposedEvents: true
        cursorShape: Theme.animations ? Qt.BusyCursor : Qt.WaitCursor
    }

    DialogLayer {
        id: dialogs
        controller: browser
        archive: archive

        onDeleteAccepted: function(paths, permanent) {
            if (permanent)
                browser.deletePaths(paths);
            else
                browser.trashPaths(paths);
            // Selection is cleared only now that deletion was confirmed;
            // cancelling the dialog leaves it intact.
            browserPage.clearSelection();
        }
        onPasswordAccepted: function(text) { archive.submitPassword(text); }
        onEmptyTrashAccepted: {
            browser.emptyTrash();
            PlacesModel.refresh();
        }
    }

    Connections {
        target: browser
        function onRequestOpenImage(path) { TabsModel.openImage(path); }
        function onRequestOpenArchive(path) { TabsModel.openArchive(path); }
        function onTrashChanged() { PlacesModel.refresh(); }
    }

    Connections {
        target: TabsModel
        function onActiveKindChanged() { syncTab(); }
        function onActivePathChanged() { syncTab(); }
    }

    Connections {
        target: archive
        function onRequestOpenImage(path) { TabsModel.openImage(path); }
        function onRequestOpenFile(path) { browser.openExternal(path); }
        function onRequestOpenArchive(path) { TabsModel.openArchive(path); }
        function onExtractHereFinished(message, kind) { browser.notify(message, kind); }
    }

    // True while a text field/editor owns the keyboard: inline rename,
    // new-folder, or path entry. Window
    // shortcuts must not fire then — Backspace would navigate up instead
    // of deleting a character, Delete could trash the selection
    // mid-rename, Ctrl+A/C/V would act on files instead of the text.
    function isTextEditing() {
        // Explicit editor states only. Deriving this from focus
        // introspection (activeFocusItem/instanceof walks) proved
        // unreliable for TextField internals: it missed the path field
        // while editing and stayed stuck after Escape hid it.
        return browserPage.editingPath !== "" || browserPage.editingNewFolder
            || browserPage.editingNewFile || browserPage.pathEditing;
    }

    // Modal dialogs own the keyboard (decisions/0001 exception): tab
    // shortcuts stand down while one is open.
    function isDialogOpen() {
        return dialogs.anyOpen;
    }

    function browserNavEnabled() {
        return TabsModel.activeKind === "browser"
            && !window.isDialogOpen()
            && !browserPage.editingPath && !browserPage.editingNewFolder
            && !browserPage.editingNewFile && !browserPage.pathEditing;
    }

    function goPlace(index) {
        var id = PlacesModel.placeIdAt(index);
        var path = PlacesModel.placePathAt(index);
        if (path) {
            if (id)
                PlacesModel.recordUse(id);
            browser.navigate(path);
        }
    }

    function goDevice(index) {
        var path = DevicesModel.devicePathAt(index);
        if (path)
            browser.navigate(path);
    }

    function syncTab() {
        var kind = TabsModel.activeKind;
        var path = TabsModel.activePath;
        if (kind === "archive" && path && archive.archivePath !== path)
            archive.open(path);
        if (kind === "image" && path && viewer.imagePath !== path)
            viewer.open(path);
    }

    Shortcut { sequence: "Ctrl+Tab"; enabled: !window.isDialogOpen(); onActivated: TabsModel.next() }
    Shortcut { sequence: "Ctrl+Shift+Tab"; enabled: !window.isDialogOpen(); onActivated: TabsModel.previous() }
    Shortcut {
        sequence: "Ctrl+W"
        enabled: !window.isTextEditing() && !window.isDialogOpen()
        onActivated: {
            if (TabsModel.activeKind === "browser")
                window.close();
            else
                TabsModel.closeActive();
        }
    }
    Shortcut { sequence: "Ctrl+L"; enabled: window.browserNavEnabled(); onActivated: browserPage.focusPath() }
    Shortcut { sequence: "Ctrl+Shift+S"; enabled: window.browserNavEnabled(); onActivated: browserPage.showSortMenu() }
    Shortcut { sequence: "Ctrl+H"; enabled: window.browserNavEnabled(); onActivated: browser.toggleHidden() }
    Shortcut { sequence: "Ctrl+1"; enabled: window.browserNavEnabled(); onActivated: browser.chooseViewMode(0) }
    Shortcut { sequence: "Ctrl+2"; enabled: window.browserNavEnabled(); onActivated: browser.chooseViewMode(1) }
    Shortcut { sequence: "Alt+Left"; enabled: window.browserNavEnabled(); onActivated: browser.goBack() }
    Shortcut { sequence: "Alt+Right"; enabled: window.browserNavEnabled(); onActivated: browser.goForward() }
    Shortcut { sequence: "Alt+Up"; enabled: window.browserNavEnabled(); onActivated: browser.goUp() }
    Shortcut { sequence: "Backspace"; enabled: window.browserNavEnabled(); onActivated: browser.goUp() }
    Shortcut { sequence: "Ctrl+Shift+N"; enabled: window.browserNavEnabled(); onActivated: browserPage.startNewFolder() }
    Shortcut { sequence: "Delete"; enabled: window.browserNavEnabled(); onActivated: browserPage.trashSelection() }
    Shortcut { sequence: "Shift+Delete"; enabled: window.browserNavEnabled(); onActivated: browserPage.deleteSelection() }
    Shortcut { sequence: "Ctrl+A"; enabled: window.browserNavEnabled(); onActivated: browserPage.selectAll() }
    Shortcut { sequence: "Ctrl+C"; enabled: window.browserNavEnabled(); onActivated: browserPage.copySelection(false) }
    Shortcut { sequence: "Ctrl+X"; enabled: window.browserNavEnabled(); onActivated: browserPage.copySelection(true) }
    Shortcut { sequence: "Ctrl+V"; enabled: window.browserNavEnabled(); onActivated: browserPage.paste() }
    Shortcut { sequence: "Ctrl+C"; enabled: TabsModel.activeKind === "image" && !window.isDialogOpen(); onActivated: viewer.copy() }
    Shortcut { sequence: "Left"; enabled: TabsModel.activeKind === "image" && !window.isDialogOpen(); onActivated: viewer.previous() }
    Shortcut { sequence: "Right"; enabled: TabsModel.activeKind === "image" && !window.isDialogOpen(); onActivated: viewer.next() }
    Shortcut { sequence: "F2"; enabled: window.browserNavEnabled(); onActivated: browserPage.startRename(browserPage.selectedPath) }
    Shortcut {
        sequence: "Escape"
        enabled: !window.isTextEditing() && !window.isDialogOpen()
        onActivated: {
            if (TabsModel.activeKind !== "browser")
                TabsModel.closeActive();
            else
                browserPage.clearSelection();
        }
    }
    Shortcut { sequence: "?"; enabled: !window.isTextEditing() && !window.isDialogOpen(); onActivated: dialogs.shortcuts() }

    // --- Mode-routed current-item navigation (decisions/0001) ----------
    // No widget focus exists in tabs: these window shortcuts are the
    // keyboard. They stand down while text is being edited or a modal
    // dialog is open, and act on the active tab's current item.

    // Browser: arrows move the caret, Shift extends, PgUp/PgDn page,
    // Home/End jump, Enter/Space open, Menu/Shift+F10 is right-click,
    // Ctrl+I is Properties of the current item.
    Shortcut { sequence: "Up"; enabled: window.browserNavEnabled(); onActivated: browserPage.moveVertical(-1, false) }
    Shortcut { sequence: "Down"; enabled: window.browserNavEnabled(); onActivated: browserPage.moveVertical(1, false) }
    Shortcut { sequence: "Left"; enabled: window.browserNavEnabled(); onActivated: browserPage.moveHorizontal(-1, false) }
    Shortcut { sequence: "Right"; enabled: window.browserNavEnabled(); onActivated: browserPage.moveHorizontal(1, false) }
    Shortcut { sequence: "Shift+Up"; enabled: window.browserNavEnabled(); onActivated: browserPage.moveVertical(-1, true) }
    Shortcut { sequence: "Shift+Down"; enabled: window.browserNavEnabled(); onActivated: browserPage.moveVertical(1, true) }
    Shortcut { sequence: "Shift+Left"; enabled: window.browserNavEnabled(); onActivated: browserPage.moveHorizontal(-1, true) }
    Shortcut { sequence: "Shift+Right"; enabled: window.browserNavEnabled(); onActivated: browserPage.moveHorizontal(1, true) }
    Shortcut { sequence: "PgUp"; enabled: window.browserNavEnabled(); onActivated: browserPage.movePageCurrent(-1, false) }
    Shortcut { sequence: "PgDown"; enabled: window.browserNavEnabled(); onActivated: browserPage.movePageCurrent(1, false) }
    Shortcut { sequence: "Shift+PgUp"; enabled: window.browserNavEnabled(); onActivated: browserPage.movePageCurrent(-1, true) }
    Shortcut { sequence: "Shift+PgDown"; enabled: window.browserNavEnabled(); onActivated: browserPage.movePageCurrent(1, true) }
    Shortcut { sequence: "Home"; enabled: window.browserNavEnabled(); onActivated: browserPage.moveCurrentToEdge(true, false) }
    Shortcut { sequence: "End"; enabled: window.browserNavEnabled(); onActivated: browserPage.moveCurrentToEdge(false, false) }
    Shortcut { sequence: "Shift+Home"; enabled: window.browserNavEnabled(); onActivated: browserPage.moveCurrentToEdge(true, true) }
    Shortcut { sequence: "Shift+End"; enabled: window.browserNavEnabled(); onActivated: browserPage.moveCurrentToEdge(false, true) }
    Shortcut { sequence: "Return"; enabled: window.browserNavEnabled(); onActivated: browserPage.openCurrent() }
    Shortcut { sequence: "Enter"; enabled: window.browserNavEnabled(); onActivated: browserPage.openCurrent() }
    Shortcut { sequence: "Space"; enabled: window.browserNavEnabled(); onActivated: browserPage.openCurrent() }
    Shortcut { sequence: "Menu"; enabled: window.browserNavEnabled(); onActivated: browserPage.openCurrentContextMenu() }
    Shortcut { sequence: "Shift+F10"; enabled: window.browserNavEnabled(); onActivated: browserPage.openCurrentContextMenu() }
    Shortcut { sequence: "Ctrl+I"; enabled: window.browserNavEnabled(); onActivated: browserPage.showCurrentProperties() }

    // Sidebar by position (places are usage-ordered, so Alt+1..9 tracks
    // the visible list). Typing a path (Ctrl+L) reaches anything else.
    Shortcut { sequence: "Alt+1"; enabled: window.browserNavEnabled(); onActivated: window.goPlace(0) }
    Shortcut { sequence: "Alt+2"; enabled: window.browserNavEnabled(); onActivated: window.goPlace(1) }
    Shortcut { sequence: "Alt+3"; enabled: window.browserNavEnabled(); onActivated: window.goPlace(2) }
    Shortcut { sequence: "Alt+4"; enabled: window.browserNavEnabled(); onActivated: window.goPlace(3) }
    Shortcut { sequence: "Alt+5"; enabled: window.browserNavEnabled(); onActivated: window.goPlace(4) }
    Shortcut { sequence: "Alt+6"; enabled: window.browserNavEnabled(); onActivated: window.goPlace(5) }
    Shortcut { sequence: "Alt+7"; enabled: window.browserNavEnabled(); onActivated: window.goPlace(6) }
    Shortcut { sequence: "Alt+8"; enabled: window.browserNavEnabled(); onActivated: window.goPlace(7) }
    Shortcut { sequence: "Alt+9"; enabled: window.browserNavEnabled(); onActivated: window.goPlace(8) }
    Shortcut { sequence: "Alt+Shift+1"; enabled: window.browserNavEnabled(); onActivated: window.goDevice(0) }
    Shortcut { sequence: "Alt+Shift+2"; enabled: window.browserNavEnabled(); onActivated: window.goDevice(1) }
    Shortcut { sequence: "Alt+Shift+3"; enabled: window.browserNavEnabled(); onActivated: window.goDevice(2) }
    Shortcut { sequence: "Alt+Shift+4"; enabled: window.browserNavEnabled(); onActivated: window.goDevice(3) }
    Shortcut { sequence: "Alt+Shift+5"; enabled: window.browserNavEnabled(); onActivated: window.goDevice(4) }
    Shortcut { sequence: "Alt+Shift+6"; enabled: window.browserNavEnabled(); onActivated: window.goDevice(5) }
    Shortcut { sequence: "Alt+Shift+7"; enabled: window.browserNavEnabled(); onActivated: window.goDevice(6) }
    Shortcut { sequence: "Alt+Shift+8"; enabled: window.browserNavEnabled(); onActivated: window.goDevice(7) }
    Shortcut { sequence: "Alt+Shift+9"; enabled: window.browserNavEnabled(); onActivated: window.goDevice(8) }

    // Archive: arrows move the current entry, Enter opens, Backspace/Alt+Up
    // go to the parent folder inside the archive.
    Shortcut { sequence: "Up"; enabled: TabsModel.activeKind === "archive" && !window.isDialogOpen(); onActivated: archiveLoader.item.moveCurrent(-1) }
    Shortcut { sequence: "Down"; enabled: TabsModel.activeKind === "archive" && !window.isDialogOpen(); onActivated: archiveLoader.item.moveCurrent(1) }
    Shortcut { sequence: "PgUp"; enabled: TabsModel.activeKind === "archive" && !window.isDialogOpen(); onActivated: archiveLoader.item.movePage(-1) }
    Shortcut { sequence: "PgDown"; enabled: TabsModel.activeKind === "archive" && !window.isDialogOpen(); onActivated: archiveLoader.item.movePage(1) }
    Shortcut { sequence: "Home"; enabled: TabsModel.activeKind === "archive" && !window.isDialogOpen(); onActivated: archiveLoader.item.moveToEdge(true) }
    Shortcut { sequence: "End"; enabled: TabsModel.activeKind === "archive" && !window.isDialogOpen(); onActivated: archiveLoader.item.moveToEdge(false) }
    Shortcut { sequence: "Return"; enabled: TabsModel.activeKind === "archive" && !window.isDialogOpen(); onActivated: archiveLoader.item.openCurrent() }
    Shortcut { sequence: "Enter"; enabled: TabsModel.activeKind === "archive" && !window.isDialogOpen(); onActivated: archiveLoader.item.openCurrent() }
    Shortcut { sequence: "Backspace"; enabled: TabsModel.activeKind === "archive" && !window.isDialogOpen(); onActivated: archive.goUp() }
    Shortcut { sequence: "Alt+Up"; enabled: TabsModel.activeKind === "archive" && !window.isDialogOpen(); onActivated: archive.goUp() }

    // Image viewer: zoom keys and WASD pan (Left/Right/Ctrl+C are above).
    Shortcut { sequence: "+"; enabled: TabsModel.activeKind === "image" && !window.isDialogOpen(); onActivated: viewerLoader.item.zoomIn() }
    Shortcut { sequence: "="; enabled: TabsModel.activeKind === "image" && !window.isDialogOpen(); onActivated: viewerLoader.item.zoomIn() }
    Shortcut { sequence: "-"; enabled: TabsModel.activeKind === "image" && !window.isDialogOpen(); onActivated: viewerLoader.item.zoomOut() }
    Shortcut { sequence: "0"; enabled: TabsModel.activeKind === "image" && !window.isDialogOpen(); onActivated: viewerLoader.item.fit() }
    Shortcut { sequence: "W"; enabled: TabsModel.activeKind === "image" && !window.isDialogOpen(); onActivated: viewerLoader.item.panBy(0, -80) }
    Shortcut { sequence: "A"; enabled: TabsModel.activeKind === "image" && !window.isDialogOpen(); onActivated: viewerLoader.item.panBy(-80, 0) }
    Shortcut { sequence: "S"; enabled: TabsModel.activeKind === "image" && !window.isDialogOpen(); onActivated: viewerLoader.item.panBy(0, 80) }
    Shortcut { sequence: "D"; enabled: TabsModel.activeKind === "image" && !window.isDialogOpen(); onActivated: viewerLoader.item.panBy(80, 0) }
}
