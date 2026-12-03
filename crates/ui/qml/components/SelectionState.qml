import QtQuick
import Aperture 1.0

// Multi-selection kept as a path set. The controller owns the data; this only
// records which visible rows the user has chosen.
QtObject {
    id: root

    property var controller: null
    property var selected: ({})
    property var order: []
    property int anchorRow: -1
    property int count: 0

    signal changed()

    function isSelected(path) {
        return !!(root.selected && root.selected[path]);
    }

    function paths() {
        return root.order.slice();
    }

    function firstPath() {
        return root.order.length ? root.order[0] : "";
    }

    function pathsText() {
        return root.order.join("\n");
    }

    function uriText() {
        var lines = [];
        for (var i = 0; i < root.order.length; i++)
            lines.push(Paths.url(root.order[i]));
        return lines.join("\r\n") + (lines.length ? "\r\n" : "");
    }

    // Matching icons for the drag preview, resolved from visible rows.
    function icons() {
        var result = [];
        if (!root.controller)
            return result;
        for (var i = 0; i < root.order.length; i++) {
            var icon = "file-outline";
            for (var row = 0; row < root.controller.visibleCount; row++) {
                if (root.controller.rowPath(row) === root.order[i]) {
                    icon = root.controller.row_is_dir(row) ? "folder-outline" : "file-outline";
                    break;
                }
            }
            result.push(icon);
        }
        return result;
    }

    function emitChanged() {
        root.count = root.order.length;
        root.changed();
    }

    function clear() {
        root.selected = {};
        root.order = [];
        root.anchorRow = -1;
        root.emitChanged();
    }

    function setSingle(row, path) {
        if (!path)
            return;
        root.selected = {};
        root.selected[path] = true;
        root.order = [path];
        root.anchorRow = row;
        root.emitChanged();
    }

    function toggle(row, path) {
        if (!path)
            return;
        var next = {};
        for (var key in root.selected)
            next[key] = root.selected[key];
        var order = root.order.slice();
        var at = order.indexOf(path);
        if (at >= 0) {
            delete next[path];
            order.splice(at, 1);
        } else {
            next[path] = true;
            order.push(path);
        }
        root.selected = next;
        root.order = order;
        root.anchorRow = row;
        root.emitChanged();
    }

    function addRange(from, to) {
        if (!root.controller)
            return;
        var lo = Math.max(0, Math.min(from, to));
        var hi = Math.min(root.controller.visibleCount - 1, Math.max(from, to));
        var next = {};
        for (var key in root.selected)
            next[key] = root.selected[key];
        var order = root.order.slice();
        for (var i = lo; i <= hi; i++) {
            var path = root.controller.rowPath(i);
            if (path && !next[path]) {
                next[path] = true;
                order.push(path);
            }
        }
        root.selected = next;
        root.order = order;
        root.emitChanged();
    }

    function click(row, path, modifiers) {
        if ((modifiers & Qt.ShiftModifier) && root.anchorRow >= 0) {
            root.addRange(root.anchorRow, row);
        } else if (modifiers & Qt.ControlModifier) {
            root.toggle(row, path);
        } else {
            root.setSingle(row, path);
        }
    }

    function selectAll() {
        if (!root.controller)
            return;
        root.selected = {};
        root.order = [];
        for (var i = 0; i < root.controller.visibleCount; i++) {
            var path = root.controller.rowPath(i);
            if (path) {
                root.selected[path] = true;
                root.order.push(path);
            }
        }
        root.emitChanged();
    }
}
