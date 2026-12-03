import QtQuick
import QtQuick.Controls
import Aperture 1.0

// One icon-view cell. Flow uses its implicitHeight to size the whole row,
// so tall names push the row down instead of overlapping or being clipped.
ItemDelegate {
    id: cell

    required property string name
    required property string path
    required property bool isDir
    required property string sizeLabel
    required property string modified
    required property string kindLabel
    required property string iconName
    required property string customIcon
    required property bool isImage
    required property bool isArchive
    required property bool isDesktop
    required property int index

    property var controller: null
    property var selection: null
    property var contextMenu: null
    property var view: null

    property bool dragStarted: false
    property bool pendingCtrlToggle: false
    property bool copyDrag: false

    readonly property int cellWidth: (view && view.controller ? view.controller.iconSize : 96) + 72
    readonly property int visualSize: Math.round((view && view.controller ? view.controller.iconSize : 96) * 0.72)
    readonly property bool webp: cell.name.toLowerCase().endsWith(".webp")

    width: cellWidth
    implicitHeight: 4 + visualSize + 12 + nameText.implicitHeight + 4 + 20 + 4

    Accessible.name: cell.name + ", " + cell.kindLabel
    Accessible.description: cell.isDir ? qsTr("Folder") : cell.sizeLabel
    Accessible.selected: cell.selection && cell.selection.isSelected(cell.path)

    background: Rectangle {
        anchors.fill: parent
        color: cell.Accessible.selected ? Theme.selection
            : cellMouse.containsMouse ? Theme.surfaceRaised : "transparent"
        border.width: cell.activeFocus ? 2 : 0
        border.color: Theme.focus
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

            Image {
                id: preview
                anchors.bottom: parent.bottom
                anchors.horizontalCenter: parent.horizontalCenter
                width: Math.min(parent.width, cell.visualSize)
                height: width
                source: cell.isImage && !cell.webp ? Paths.url(cell.path) : ""
                sourceSize.width: width * 2
                sourceSize.height: height * 2
                fillMode: Image.PreserveAspectFit
                asynchronous: true
                smooth: true
                visible: cell.isImage && status === Image.Ready
            }

            AppIcon {
                anchors.bottom: parent.bottom
                anchors.horizontalCenter: parent.horizontalCenter
                anchors.bottomMargin: cell.customIcon.length
                    ? 0
                    : IconMetrics.baselineMargin(Icons.outline(cell.iconName)) * cell.visualSize / 24
                visible: !preview.visible
                name: Icons.outline(cell.iconName)
                source: cell.customIcon
                size: cell.visualSize
                tint: Theme.text
            }
        }

        Text {
            id: nameText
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
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignTop
            wrapMode: Text.Wrap
            maximumLineCount: 0
        }

        Text {
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.leftMargin: Theme.spaceSm
            anchors.rightMargin: Theme.spaceSm
            anchors.top: nameText.bottom
            anchors.topMargin: 4
            height: 20
            text: cell.isDir ? "" : cell.sizeLabel
            color: Theme.textMuted
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontBase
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
        Drag.mimeData: ({
            "text/uri-list": cell.selection ? cell.selection.uriText() : "",
            "application/x-aperture-paths": cell.selection ? cell.selection.pathsText() : "",
            "application/x-aperture-action": cell.copyDrag ? "copy" : "move"
        })

        Drag.onActiveChanged: {
            if (dragGhost.Drag.active)
                cell.dragStarted = true;
        }
    }

    MouseArea {
        id: cellMouse
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        drag.target: dragGhost
        drag.threshold: 8

        onPressed: {
            cell.forceActiveFocus();
            if (cell.view)
                cell.view.currentIndex = cell.index;
            if (mouse.button === Qt.LeftButton) {
                dragStarted = false;
                copyDrag = !!(mouse.modifiers & Qt.ControlModifier);
                pendingCtrlToggle = copyDrag && cell.selection
                    && cell.selection.isSelected(cell.path);
                if (!pendingCtrlToggle && cell.selection)
                    cell.selection.click(cell.index, cell.path, mouse.modifiers);
            }
            if (mouse.button === Qt.RightButton) {
                if (cell.selection && !cell.selection.isSelected(cell.path))
                    cell.selection.setSingle(cell.index, cell.path);
                if (cell.contextMenu) {
                    cell.contextMenu.targetPath = cell.path;
                    cell.contextMenu.targetRow = cell.index;
                    cell.contextMenu.popup();
                }
            }
        }

        onReleased: {
            if (pendingCtrlToggle && !dragStarted && cell.selection)
                cell.selection.toggle(cell.index, cell.path);
            dragStarted = false;
            pendingCtrlToggle = false;
        }

        onCanceled: {
            dragStarted = false;
            pendingCtrlToggle = false;
        }

        onDoubleClicked: function(mouse) {
            if (mouse.button === Qt.LeftButton && cell.controller)
                cell.controller.openRow(cell.index);
        }
    }
}
