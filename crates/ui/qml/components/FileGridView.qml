import QtQuick
import QtQuick.Controls
import Aperture 1.0

Flickable {
    id: root

    property var controller: null
    property var selection: null
    property var contextMenu: null
    property int currentIndex: -1

    readonly property int cellWidth: (root.controller ? root.controller.iconSize : 96) + 72
    readonly property int columnCount: Math.max(1, Math.floor(root.width / cellWidth))

    clip: true
    focus: true
    activeFocusOnTab: true
    boundsMovement: Flickable.StopAtBounds
    contentWidth: width
    contentHeight: flow.implicitHeight

    function move(delta) {
        var count = root.controller ? root.controller.visibleCount : 0;
        if (!count)
            return;
        var next = root.currentIndex < 0 ? 0 : root.currentIndex + delta;
        next = Math.max(0, Math.min(count - 1, next));
        root.currentIndex = next;
        if (root.selection)
            root.selection.setSingle(next, root.controller.rowPath(next));
        ensureVisible(next);
    }

    function ensureVisible(index) {
        var row = Math.floor(index / columnCount);
        var heightPerRow = flow.implicitHeight / Math.max(1, Math.ceil((root.controller ? root.controller.visibleCount : 0) / columnCount));
        var y = row * heightPerRow;
        if (y < contentY)
            contentY = y;
        else if (y + heightPerRow > contentY + height)
            contentY = y + heightPerRow - height;
    }

    Keys.onUpPressed: {
        move(-columnCount);
        event.accepted = true;
    }
    Keys.onDownPressed: {
        move(columnCount);
        event.accepted = true;
    }
    Keys.onLeftPressed: {
        move(-1);
        event.accepted = true;
    }
    Keys.onRightPressed: {
        move(1);
        event.accepted = true;
    }
    Keys.onPressed: function(event) {
        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
            if (root.currentIndex >= 0 && root.controller)
                root.controller.openRow(root.currentIndex);
            event.accepted = true;
        }
    }

    Flow {
        id: flow
        width: root.width
        spacing: 0

        Repeater {
            model: root.controller

            delegate: FileGridCell {
                controller: root.controller
                selection: root.selection
                contextMenu: root.contextMenu
                view: root
            }
        }
    }
}
