import QtQuick
import QtQuick.Controls
import Aperture 1.0

// One cell in a row of the icons view. Its implicit height follows the tallest
// name in the row, so wrapped filenames never overlap the next row.
ItemDelegate {
    id: cell

    property var view: null
    property int flatIndex: -1
    property int modelRevision: 0

    property string name: view ? view.cellValue(flatIndex, "name") : ""
    property string path: view ? view.cellValue(flatIndex, "path") : ""
    property bool isDir: view ? view.cellValue(flatIndex, "isDir") === "true" : false
    property bool isArchive: view ? view.cellValue(flatIndex, "isArchive") === "true" : false
    property bool isImage: view ? view.cellValue(flatIndex, "isImage") === "true" : false
    property bool isDesktop: view ? view.cellValue(flatIndex, "isDesktop") === "true" : false
    property string sizeLabel: view ? view.cellValue(flatIndex, "sizeLabel") : ""
    property string kindLabel: view ? view.cellValue(flatIndex, "kindLabel") : ""
    property string iconName: view ? view.cellValue(flatIndex, "iconName") : ""
    property string itemCount: ""

    property var controller: null
    property var selection: null
    property var contextMenu: null
    property string editingPath: ""

    signal renameCommitted(string path, string name)
    signal editCanceled()

    property bool dragStarted: false
    property bool pendingCtrlToggle: false
    property bool copyDrag: false

    readonly property int visualSize: Math.round((view && view.controller ? view.controller.iconSize : 96) * 0.72)
    width: view ? view.gridCellWidth : 168
    activeFocusOnTab: false
    implicitHeight: 4 + visualSize + 12 + nameText.implicitHeight + 4 + 20 + 4

    readonly property bool selectedItem: {
        // Reading the revision forces re-evaluation on every selection change.
        cell.modelRevision;
        return !!cell.selection && cell.selection.isSelected(cell.path);
    }

    readonly property bool currentItem: !!cell.view
        && cell.view.currentIndex === cell.flatIndex

    onHoveredChanged: {
        if (hovered && nameText.truncated && !renameLoader.active)
            nameTipTimer.restart();
        else {
            nameTipTimer.stop();
            if (cell.view)
                cell.view.hideHoverTip(cell);
        }
        if (hovered && cell.isImage && !renameLoader.active)
            previewTimer.restart();
        else {
            previewTimer.stop();
            if (cell.view)
                cell.view.hideHoverPreview(cell);
        }
    }

    onPathChanged: {
        // Delegate reuse: never leave the previous file's bubble up.
        nameTipTimer.stop();
        previewTimer.stop();
        if (cell.view) {
            cell.view.hideHoverTip(cell);
            cell.view.hideHoverPreview(cell);
        }
    }

    Accessible.name: cell.name + ", " + cell.kindLabel
    Accessible.description: cell.isDir ? qsTr("Folder") : cell.sizeLabel
    Accessible.selected: cell.selectedItem

    // Assistive-tech activation (overlay MouseArea owns real mouse clicks).
    onClicked: {
        if (cell.controller && cell.path.length > 0
            && cell.editingPath !== cell.path)
            cell.controller.openRow(cell.flatIndex);
    }

    background: Item {
        // Hover is a plain square; the chamfer belongs to selection only.
        Rectangle {
            anchors.fill: parent
            color: !cell.selectedItem && !cell.currentItem && cellMouse.containsMouse
                ? Theme.surfaceRaised : "transparent"
        }

        // Selection layer: chamfered fill + accent edge. The current cell
        // is the keyboard caret (decisions/0001): a stronger outline than
        // the plain selection border, shown even if toggled off.
        ChamferRect {
            anchors.fill: parent
            visible: cell.selectedItem || cell.currentItem
            fill: cell.selectedItem ? Theme.selection : "transparent"
            edgeColor: Theme.accent
            edgeWidth: cell.currentItem ? 2 : 1
            cut: 0
            cutTopRight: 16
            cutBottomLeft: 16
        }
    }

    contentItem: Item {
        anchors.fill: parent

        Item {
            id: thumbnail
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.top: parent.top
            anchors.topMargin: 4
            width: cell.visualSize
            height: cell.visualSize

            AppIcon {
                anchors.bottom: parent.bottom
                anchors.horizontalCenter: parent.horizontalCenter
                anchors.bottomMargin: IconMetrics.baselineMargin(Icons.outline(cell.iconName.length ? cell.iconName : "file-outline")) * cell.visualSize / 24
                name: cell.iconName.length ? Icons.outline(cell.iconName) : "file-outline"
                size: cell.visualSize
                tint: Theme.text
            }
        }

        Text {
            id: nameText
            visible: !renameLoader.active
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.leftMargin: Theme.spaceSm
            anchors.rightMargin: Theme.spaceSm
            anchors.top: thumbnail.bottom
            anchors.topMargin: 12
            text: cell.name
            color: Theme.text
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBase
            font.weight: Font.Medium
            textFormat: Text.PlainText
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignTop
            wrapMode: Text.Wrap
            // Two lines, then elide: unbounded wrapping let one long name
            // grow its whole row. The full name stays in the hover bubble.
            maximumLineCount: 2
            elide: Text.ElideRight
            onTruncatedChanged: {
                if (!truncated) {
                    nameTipTimer.stop();
                    if (cell.view)
                        cell.view.hideHoverTip(cell);
                } else if (cell.hovered)
                    nameTipTimer.restart();
            }
        }

        // The full-name bubble lives at view level (FileGridView) so it
        // paints above sibling cells; it has no MouseArea, so clicks and
        // drags pass through to this cell.
        Timer {
            id: nameTipTimer
            interval: 600
            onTriggered: {
                if (cell.view)
                    cell.view.showHoverTip(cell, nameText, cell.name);
            }
        }

        Timer {
            id: previewTimer
            interval: 3000
            onTriggered: {
                if (cell.view)
                    cell.view.showHoverPreview(cell, nameText, cell.path);
            }
        }

        Loader {
            id: renameLoader
            active: cell.editingPath === cell.path && cell.path.length > 0
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.leftMargin: Theme.spaceSm
            anchors.rightMargin: Theme.spaceSm
            anchors.top: thumbnail.bottom
            anchors.topMargin: 12

            sourceComponent: Component {
                TextField {
                    width: renameLoader.width
                    text: Paths.name(cell.path)
                    font.family: Theme.fontFamily
                    font.pixelSize: Theme.fontBase
                    color: Theme.text
                    selectByMouse: true
                    activeFocusOnTab: false
                    horizontalAlignment: TextInput.AlignHCenter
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

                    Component.onCompleted: {
                        forceActiveFocus();
                        select(0, Paths.stem(cell.path).length);
                    }

                    Keys.onReturnPressed: commitName()
                    Keys.onEscapePressed: cell.editCanceled()
                    onActiveFocusChanged: {
                        if (!activeFocus && !committing)
                            cell.editCanceled();
                    }

                    function commitName() {
                        var value = text.trim();
                        if (!value) {
                            cell.editCanceled();
                            return;
                        }
                        committing = true;
                        cell.renameCommitted(cell.path, value);
                    }
                }
            }
        }

        Text {
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.leftMargin: Theme.spaceSm
            anchors.rightMargin: Theme.spaceSm
            anchors.top: nameText.bottom
            anchors.topMargin: 4
            height: 20
            text: cell.isDir ? cell.itemCount : cell.sizeLabel
            color: Theme.textMuted
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBase
            textFormat: Text.PlainText
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignTop
        }
    }

    Rectangle {
        id: dragGhost
        width: 1
        height: 1
        visible: false

        Drag.active: cellMouse.drag.active
        Drag.hotSpot: Qt.point(16, 16)
        Drag.proposedAction: cell.copyDrag ? Qt.CopyAction : Qt.MoveAction
        Drag.supportedActions: Qt.CopyAction | Qt.MoveAction
        Drag.dragType: Drag.Automatic

        Drag.onActiveChanged: {
            if (dragGhost.Drag.active)
                cell.dragStarted = true;
        }
    }

    MouseArea {
        id: cellMouse
        anchors.fill: parent
        enabled: cell.path.length > 0 && cell.editingPath !== cell.path
        hoverEnabled: true
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        drag.target: dragGhost
        drag.threshold: 8

        onPressed: function(mouse) {
            if (cell.view)
                cell.view.currentIndex = cell.flatIndex;
            if (mouse.button === Qt.LeftButton) {
                dragStarted = false;
                copyDrag = !!(mouse.modifiers & Qt.ControlModifier);
                pendingCtrlToggle = copyDrag && cell.selection
                    && cell.selection.isSelected(cell.path);
                if (!pendingCtrlToggle && cell.selection)
                    cell.selection.click(cell.flatIndex, cell.path, mouse.modifiers);
                dragGhost.Drag.mimeData = {
                    "text/uri-list": cell.selection ? cell.selection.uriText() : "",
                    "application/x-aperture-paths": cell.selection ? cell.selection.pathsText() : "",
                    "application/x-aperture-action": cell.copyDrag ? "copy" : "move"
                };
            }
            if (mouse.button === Qt.RightButton) {
                if (cell.selection && !cell.selection.isSelected(cell.path))
                    cell.selection.setSingle(cell.flatIndex, cell.path);
                if (cell.contextMenu) {
                    cell.contextMenu.targetPath = cell.path;
                    cell.contextMenu.targetRow = cell.flatIndex;
                    cell.contextMenu.targetIsDir = cell.isDir;
                    cell.contextMenu.targetIsArchive = cell.isArchive;
                    cell.contextMenu.targetIsImage = cell.isImage;
                    cell.contextMenu.targetIsDesktop = cell.isDesktop;
                    cell.contextMenu.targetIsExecutable = cell.controller
                        ? cell.controller.rowIsExecutable(cell.flatIndex) : false;
                    cell.contextMenu.popup();
                }
            }
        }

        onReleased: function(mouse) {
            if (pendingCtrlToggle && !dragStarted && cell.selection)
                cell.selection.toggle(cell.flatIndex, cell.path);
            dragStarted = false;
            pendingCtrlToggle = false;
        }

        onCanceled: {
            dragStarted = false;
            pendingCtrlToggle = false;
        }

        onDoubleClicked: function(mouse) {
            if (mouse.button === Qt.LeftButton && cell.controller)
                cell.controller.openRow(cell.flatIndex);
        }
    }
}
