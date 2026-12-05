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

    function password() {
        root.inputMode = "password";
        input.heading = qsTr("Password required");
        input.prompt = qsTr("Enter the archive password");
        input.initial = "";
        input.echo = TextInput.Password;
        input.open();
    }

    function remove(paths, permanent) {
        root.confirmPaths = paths;
        root.confirmMode = permanent ? "delete" : "trash";
        confirm.heading = permanent ? qsTr("Delete permanently?") : qsTr("Move to trash?");
        confirm.message = permanent
            ? qsTr("These items will be deleted immediately. This cannot be undone.")
            : qsTr("These items will be moved to the trash.");
        confirm.actionLabel = permanent ? qsTr("Delete") : qsTr("Move to trash");
        confirm.destructive = permanent;
        confirm.open();
    }

    function emptyTrash() {
        root.confirmPaths = [];
        root.confirmMode = "empty";
        confirm.heading = qsTr("Empty trash?");
        confirm.message = qsTr("All items in the trash will be deleted permanently.");
        confirm.actionLabel = qsTr("Empty trash");
        confirm.destructive = true;
        confirm.open();
    }

    function properties() {
        if (root.controller)
            root.controller.showProperties(root.controller.path);
    }

    function shortcuts() {
        shortcutsDialog.open();
    }

    TextInputDialog {
        id: input
        onSubmit: function(text) {
            if (root.inputMode === "password")
                root.passwordAccepted(text);
        }
    }

    ConfirmDialog {
        id: confirm
        onConfirm: {
            if (root.confirmMode === "empty")
                root.emptyTrashAccepted();
            else
                root.deleteAccepted(root.confirmPaths, root.confirmMode === "delete");
            confirm.accept();
        }
    }

    PropertiesDialog {
        controller: root.controller
    }

    ShortcutsDialog {
        id: shortcutsDialog
    }
}
