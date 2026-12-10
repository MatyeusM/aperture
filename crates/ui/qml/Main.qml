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

            ArchivePage {
                id: archivePage
                model: archive
                onRequestPassword: dialogs.password()
                onCloseRequested: TabsModel.closeActive()
            }

            ImageViewerPage {
                id: viewerPage
                model: viewer
                onCloseRequested: TabsModel.closeActive()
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

    DialogLayer {
        id: dialogs
        controller: browser
        archive: archive

        onDeleteAccepted: function(paths, permanent) {
            if (permanent)
                browser.deletePaths(paths);
            else
                browser.trashPaths(paths);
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
    // new-folder, path entry, filter, or any focused text input. Window
    // shortcuts must not fire then — Backspace would navigate up instead
    // of deleting a character, Delete could trash the selection
    // mid-rename, Ctrl+A/C/V would act on files instead of the text.
    function isTextEditing() {
        if (browserPage.editingPath !== "" || browserPage.editingNewFolder)
            return true;
        var item = window.activeFocusItem;
        while (item) {
            if (item instanceof TextInput || item instanceof TextEdit)
                return true;
            if (item.echoMode !== undefined && item.text !== undefined)
                return true; // TextField (incl. password echo modes)
            item = item.parent;
        }
        return false;
    }

    function syncTab() {
        var kind = TabsModel.activeKind;
        var path = TabsModel.activePath;
        if (kind === "archive" && path && archive.archivePath !== path)
            archive.open(path);
        if (kind === "image" && path && viewer.imagePath !== path)
            viewer.open(path);
    }

    Shortcut { sequence: "Ctrl+Tab"; onActivated: TabsModel.next() }
    Shortcut { sequence: "Ctrl+Shift+Tab"; onActivated: TabsModel.previous() }
    Shortcut {
        sequence: "Ctrl+W"
        enabled: !window.isTextEditing()
        onActivated: {
            if (TabsModel.activeKind === "browser")
                window.close();
            else
                TabsModel.closeActive();
        }
    }
    Shortcut { sequence: "Ctrl+L"; enabled: !window.isTextEditing(); onActivated: browserPage.focusPath() }
    Shortcut { sequence: "Ctrl+F"; enabled: TabsModel.activeKind === "browser" && !window.isTextEditing(); onActivated: browserPage.toggleFilter() }
    Shortcut { sequence: "Ctrl+Shift+S"; enabled: TabsModel.activeKind === "browser" && !window.isTextEditing(); onActivated: browserPage.showSortMenu() }
    Shortcut { sequence: "Ctrl+H"; enabled: TabsModel.activeKind === "browser" && !window.isTextEditing(); onActivated: browser.toggleHidden() }
    Shortcut { sequence: "Ctrl+1"; enabled: TabsModel.activeKind === "browser" && !window.isTextEditing(); onActivated: browser.chooseViewMode(0) }
    Shortcut { sequence: "Ctrl+2"; enabled: TabsModel.activeKind === "browser" && !window.isTextEditing(); onActivated: browser.chooseViewMode(1) }
    Shortcut { sequence: "Alt+Left"; enabled: TabsModel.activeKind === "browser" && !window.isTextEditing(); onActivated: browser.goBack() }
    Shortcut { sequence: "Alt+Right"; enabled: TabsModel.activeKind === "browser" && !window.isTextEditing(); onActivated: browser.goForward() }
    Shortcut { sequence: "Alt+Up"; enabled: TabsModel.activeKind === "browser" && !window.isTextEditing(); onActivated: browser.goUp() }
    Shortcut { sequence: "Backspace"; enabled: TabsModel.activeKind === "browser" && !window.isTextEditing(); onActivated: browser.goUp() }
    Shortcut { sequence: "Ctrl+Shift+N"; enabled: TabsModel.activeKind === "browser" && !window.isTextEditing(); onActivated: browserPage.startNewFolder() }
    Shortcut { sequence: "Delete"; enabled: TabsModel.activeKind === "browser" && !window.isTextEditing(); onActivated: browserPage.trashSelection() }
    Shortcut { sequence: "Shift+Delete"; enabled: TabsModel.activeKind === "browser" && !window.isTextEditing(); onActivated: browserPage.deleteSelection() }
    Shortcut { sequence: "Ctrl+A"; enabled: TabsModel.activeKind === "browser" && !window.isTextEditing(); onActivated: browserPage.selectAll() }
    Shortcut { sequence: "Ctrl+C"; enabled: TabsModel.activeKind === "browser" && !window.isTextEditing(); onActivated: browserPage.copySelection(false) }
    Shortcut { sequence: "Ctrl+X"; enabled: TabsModel.activeKind === "browser" && !window.isTextEditing(); onActivated: browserPage.copySelection(true) }
    Shortcut { sequence: "Ctrl+V"; enabled: TabsModel.activeKind === "browser" && !window.isTextEditing(); onActivated: browserPage.paste() }
    Shortcut { sequence: "Ctrl+C"; enabled: TabsModel.activeKind === "image"; onActivated: viewer.copy() }
    Shortcut { sequence: "Left"; enabled: TabsModel.activeKind === "image"; onActivated: viewer.previous() }
    Shortcut { sequence: "Right"; enabled: TabsModel.activeKind === "image"; onActivated: viewer.next() }
    Shortcut { sequence: "F2"; enabled: TabsModel.activeKind === "browser" && !window.isTextEditing(); onActivated: browserPage.startRename(browserPage.selectedPath) }
    Shortcut {
        sequence: "Escape"
        enabled: !window.isTextEditing()
        onActivated: {
            if (TabsModel.activeKind !== "browser")
                TabsModel.closeActive();
            else
                browserPage.clearSelection();
        }
    }
    Shortcut { sequence: "?"; enabled: !window.isTextEditing(); onActivated: dialogs.shortcuts() }
}
