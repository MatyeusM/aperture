import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Aperture 1.0

Item {
    id: root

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
        return list;
    }

    property var crumbs: root.build()

    function edit() {
        field.text = root.path;
        root.editing = true;
        field.forceActiveFocus();
        field.selectAll();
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
                    padding: 4
                    font.family: Theme.fontFamily
                    font.pixelSize: Theme.fontBase
                    font.weight: Font.DemiBold
                    palette.buttonText: index === root.crumbs.length - 1 ? Theme.accent : Theme.text
                    Accessible.name: crumb ? qsTr("Go to %1").arg(crumb.path) : ""
                    onClicked: {
                        if (root.controller && crumb)
                            root.controller.navigate(crumb.path);
                    }
                    background: Rectangle {
                        color: crumbButton.hovered ? Theme.surfaceRaised : "transparent"
                    }
                }
            }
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
        placeholderText: qsTr("Location")
        background: Rectangle {
            color: Theme.surfaceRaised
            border.color: field.activeFocus ? Theme.focus : Theme.border
            border.width: 1
        }
        onAccepted: {
            if (root.controller)
                root.controller.navigate(text);
            root.editing = false;
        }
        Keys.onEscapePressed: root.editing = false
    }
}
