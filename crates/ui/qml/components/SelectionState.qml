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

    /// Retarget a selection entry after a rename so it does not go stale.
    function renamePath(oldPath, newPath) {
        if (!root.selected[oldPath] || !newPath)
            return;
        var next = {};
        for (var key in root.selected)
            next[key] = key === oldPath ? newPath : key;
        root.selected = next;
        root.order = root.order.map(function(path) {
            return path === oldPath ? newPath : path;
        });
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

    /// Replace the whole selection (rubber-band drag in the icon view).
    /// Anchor lands on the first selected row for later shift-clicks.
    function replaceSelection(paths) {
        root.selected = {};
        root.order = [];
        for (var i = 0; i < paths.length; i++) {
            if (paths[i] && !root.selected[paths[i]]) {
                root.selected[paths[i]] = true;
                root.order.push(paths[i]);
            }
        }
        root.anchorRow = -1;
        if (root.controller && root.order.length) {
            for (var r = 0; r < root.controller.visibleCount; r++) {
                if (root.controller.rowPath(r) === root.order[0]) {
                    root.anchorRow = r;
                    break;
                }
            }
        }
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
