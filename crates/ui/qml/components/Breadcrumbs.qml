import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Aperture 1.0

Item {
    id: root
    // Focus holder of last resort: when the editor closes we move
    // focus here explicitly, because a hidden TextField otherwise
    // keeps activeFocus and silently eats keys like Delete/Home.
    focus: true

    property var controller: null
    property string path: ""
    property string homePath: ""
    property bool editing: false

    function build() {
        var current = String(root.path || "").replace(/\/+$/, "");
        if (!current)
            return [];
        var home = String(root.homePath || "").replace(/\/+$/, "");
        var list = [];
        var rest = "";
        if (home && (current === home || current.indexOf(home + "/") === 0)) {
            list.push({ label: "~", path: home });
            rest = current === home ? "" : current.slice(home.length + 1);
        } else {
            list.push({ label: "/", path: "/" });
            rest = current.replace(/^\//, "");
        }
        var base = list[0].path;
        var parts = rest.split("/");
        for (var i = 0; i < parts.length; i++) {
            if (!parts[i])
                continue;
            base = (base === "/" ? "" : base) + "/" + parts[i];
            list.push({ label: parts[i], path: base });
        }
        // Deep paths collapse to first … last five. The fixed-size repeater
        // previously dropped components past ten silently (ancestors became
        // unreachable) and could clip the current folder off the right edge
        // at narrow widths; the current folder is always in the window now.
        if (list.length > 7) {
            return [list[0], { label: "…", path: "", ellipsis: true }]
                .concat(list.slice(list.length - 5));
        }
        return list;
    }

    property var crumbs: root.build()

    function edit() {
        field.text = root.path;
        root.editing = true;
        field.forceActiveFocus();
        field.selectAll();
    }

    function cancelEdit() {
        if (root.controller)
            root.controller.setFilter("");
        root.editing = false;
    }

    // The location editor doubles as the current-folder filter: text
    // that looks like a path (absolute, ~, or explicitly relative)
    // navigates/clears the filter; anything else filters the listing
    // live. There is no separate search field anymore.
    function isPathLike(text) {
        return text.startsWith("/") || text.startsWith("~")
            || text.startsWith("./") || text.startsWith("../");
    }

    onPathChanged: {
        if (root.editing) {
            root.editing = false;
            if (root.controller)
                root.controller.setFilter("");
        }
    }

    onEditingChanged: {
        if (!editing && field.activeFocus)
            root.forceActiveFocus();
    }

    implicitHeight: 30

    // Plain Rows pack to their implicit widths; RowLayout spreads children
    // across the available toolbar space, which left huge gaps.
    Row {
        id: crumbRow
        anchors.left: parent.left
        anchors.verticalCenter: parent.verticalCenter
        visible: !root.editing
        spacing: 0
        clip: true

        Repeater {
            // Constant model: delegates stay alive across navigation, so only
            // their bindings update instead of being destroyed and recreated.
            model: 10

            delegate: Row {
                property var crumb: index < root.crumbs.length ? root.crumbs[index] : null
                visible: crumb !== null
                spacing: 2

                Text {
                    visible: index > 0 && crumb !== null
                    text: "›"
                    color: Theme.textMuted
                    font.family: Theme.fontFamily
                    font.pixelSize: Theme.fontXl
                    font.weight: Font.DemiBold
                    anchors.verticalCenter: parent.verticalCenter
                    // The glyph sits low in Rajdhani's line box; lift it to
                    // optically match the center of the crumb labels.
                    anchors.verticalCenterOffset: -2
                }

                Button {
                    id: crumbButton
                    text: crumb ? crumb.label : ""
                    flat: true
                    activeFocusOnTab: false
                    enabled: crumb !== null && crumb.path.length > 0
                    padding: 4
                    font.family: Theme.fontFamily
                    font.pixelSize: Theme.fontBase
                    font.weight: Font.DemiBold
                    palette.buttonText: index === root.crumbs.length - 1 ? Theme.accent
                        : (crumb && crumb.ellipsis) ? Theme.textMuted : Theme.text
                    Accessible.name: crumb ? qsTr("Go to %1").arg(crumb.path) : ""
                    onClicked: {
                        if (!root.controller || !crumb)
                            return;
                        // Left-clicking the current folder opens manual
                        // path entry (which doubles as the filter — see
                        // the field below) instead of navigating to itself.
                        if (index === root.crumbs.length - 1)
                            root.edit();
                        else
                            root.controller.navigate(crumb.path);
                    }
                    background: ChamferRect {
                        fill: crumbButton.hovered ? Theme.surfaceRaised : "transparent"
                        cut: 0
                        cutBottomRight: 8
                    }

                    // Right-click on a crumb acts on that crumb's folder:
                    // copy its path, or spawn a new Aperture instance there.
                    // Left clicks pass through to the Button (navigate).
                    MouseArea {
                        anchors.fill: parent
                        acceptedButtons: Qt.RightButton
                        onClicked: {
                            if (crumb && crumb.path.length > 0) {
                                crumbMenu.targetPath = crumb.path;
                                crumbMenu.popup();
                            }
                        }
                    }
                }
            }
        }
    }

    AppMenu {
        id: crumbMenu
        property string targetPath: ""

        MenuItem {
            text: qsTr("Copy path")
            enabled: root.controller !== null
            onTriggered: root.controller.copyPath(crumbMenu.targetPath)
        }
        MenuItem {
            text: qsTr("Open terminal here")
            enabled: root.controller !== null
            onTriggered: root.controller.openTerminalAt(crumbMenu.targetPath)
        }
        MenuItem {
            text: qsTr("Open in new window")
            enabled: root.controller !== null
            onTriggered: root.controller.openInNewInstance(crumbMenu.targetPath)
        }
    }

    TextField {
        id: field
        anchors.fill: parent
        visible: root.editing
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontBase
        color: Theme.text
        selectByMouse: true
        activeFocusOnTab: false
        Accessible.name: qsTr("Location")
        placeholderText: qsTr("Location")
        background: Rectangle {
            color: Theme.surfaceRaised
            border.color: field.activeFocus ? Theme.focus : Theme.border
            border.width: 1
        }
        onTextChanged: {
            if (root.controller)
                root.controller.setFilter(isPathLike(text.trim()) ? "" : text);
        }
        onAccepted: {
            if (!root.controller) {
                root.editing = false;
                return;
            }
            if (isPathLike(text.trim())) {
                root.controller.setFilter("");
                root.editing = false;
                root.controller.navigate(text);
            } else if (root.controller.visibleCount === 1) {
                // Fuzzy input with exactly one match: Enter opens it
                // instead of merely closing the editor. Capture the
                // match BEFORE clearing the filter: setFilter("")
                // resets the model to the full sorted listing, so
                // openRow(0) afterwards would open the first
                // unfiltered item, not the match.
                var matchPath = root.controller.rowPath(0);
                var matchIsDir = root.controller.rowIsDir(0);
                var matchIsImage = root.controller.rowIsImage(0);
                var matchIsArchive = root.controller.rowIsArchive(0);
                var matchIsExecutable = root.controller.rowIsExecutable(0);
                root.controller.setFilter("");
                root.editing = false;
                if (matchPath)
                    root.controller.openPath(matchPath, matchIsDir, matchIsImage,
                                             matchIsArchive, matchIsExecutable);
            } else {
                root.editing = false;
            }
        }
        Keys.onEscapePressed: root.cancelEdit()
        // Clicking (or otherwise focusing) anything else closes the
        // editor, clearing any filter text it applied. Clicks that
        // don't move focus are caught by BrowserPage's click-away
        // catcher over the content area.
        onActiveFocusChanged: {
            if (!activeFocus && root.editing)
                root.cancelEdit();
        }
    }
}
