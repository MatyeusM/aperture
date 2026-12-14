import QtQuick
import QtQuick.Controls
import Aperture 1.0

Item {
    id: root

    // Dialogs measure themselves against their parent. Without a size they
    // collapse to zero width and appear not to open at all.
    anchors.fill: parent

    property var controller: null
    property var archive: null

    signal deleteAccepted(var paths, bool permanent)
    signal passwordAccepted(string text)
    signal emptyTrashAccepted()

    property string inputMode: ""
    property string confirmMode: ""
    property var confirmPaths: []

    // Dialogs are constructed lazily on first use (then kept alive):
    // a plain browser session never pays their object trees at startup.
    property bool inputLoaded: false
    property bool confirmLoaded: false
    property bool propsLoaded: false
    property bool shortcutsLoaded: false

    // Any modal dialog open? Main's tab shortcuts stand down while so.
    readonly property bool anyOpen: (inputLoader.item && inputLoader.item.visible)
        || (confirmLoader.item && confirmLoader.item.visible)
        || (propsLoader.item && propsLoader.item.visible)
        || (shortcutsLoader.item && shortcutsLoader.item.visible)

    function password() {
        root.inputLoaded = true;
        inputLoader.active = true;
        var dlg = inputLoader.item;
        if (!dlg)
            return;
        root.inputMode = "password";
        dlg.heading = qsTr("Password required");
        dlg.prompt = qsTr("Enter the archive password");
        dlg.initial = "";
        dlg.echo = TextInput.Password;
        dlg.open();
    }

    function remove(paths, permanent) {
        root.confirmLoaded = true;
        confirmLoader.active = true;
        var dlg = confirmLoader.item;
        if (!dlg)
            return;
        root.confirmPaths = paths;
        root.confirmMode = permanent ? "delete" : "trash";
        dlg.heading = permanent ? qsTr("Delete permanently?") : qsTr("Move to trash?");
        var names = paths.map(function(path) { return Paths.name(path); });
        var describe = names.length <= 3 ? names.join(", ")
            : names.slice(0, 3).join(", ")
                + qsTr(" and %1 more").arg(names.length - 3);
        dlg.message = permanent
            ? qsTr("These items will be deleted immediately and cannot be undone: %1").arg(describe)
            : qsTr("These items will be moved to the trash: %1").arg(describe);
        dlg.actionLabel = permanent ? qsTr("Delete") : qsTr("Move to trash");
        dlg.destructive = permanent;
        dlg.open();
    }

    function emptyTrash() {
        root.confirmLoaded = true;
        confirmLoader.active = true;
        var dlg = confirmLoader.item;
        if (!dlg)
            return;
        root.confirmPaths = [];
        root.confirmMode = "empty";
        dlg.heading = qsTr("Empty trash?");
        dlg.message = qsTr("All items in the trash will be deleted permanently.");
        dlg.actionLabel = qsTr("Empty trash");
        dlg.destructive = true;
        dlg.open();
    }

    function properties(path) {
        root.propsLoaded = true;
        propsLoader.active = true;
        if (root.controller)
            root.controller.showProperties(path ? path : root.controller.path);
    }

    function shortcuts() {
        root.shortcutsLoaded = true;
        shortcutsLoader.active = true;
        if (shortcutsLoader.item)
            shortcutsLoader.item.open();
    }

    Loader {
        id: inputLoader
        anchors.fill: parent
        asynchronous: false
        active: root.inputLoaded
        sourceComponent: Component {
            TextInputDialog {
                onSubmit: function(text) {
                    if (root.inputMode === "password")
                        root.passwordAccepted(text);
                }
            }
        }
    }

    Loader {
        id: confirmLoader
        anchors.fill: parent
        asynchronous: false
        active: root.confirmLoaded
        sourceComponent: Component {
            ConfirmDialog {
                id: confirmDialog
                onConfirm: {
                    if (root.confirmMode === "empty")
                        root.emptyTrashAccepted();
                    else
                        root.deleteAccepted(root.confirmPaths, root.confirmMode === "delete");
                    confirmDialog.accept();
                }
            }
        }
    }

    Loader {
        id: propsLoader
        anchors.fill: parent
        asynchronous: false
        active: root.propsLoaded
        sourceComponent: Component {
            PropertiesDialog {
                controller: root.controller
            }
        }
    }

    Loader {
        id: shortcutsLoader
        anchors.fill: parent
        asynchronous: false
        active: root.shortcutsLoaded
        sourceComponent: Component {
            ShortcutsDialog {}
        }
    }
}
