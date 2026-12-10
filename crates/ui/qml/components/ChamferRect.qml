import QtQuick
import QtQuick.Shapes
import Aperture 1.0

// A rectangle with diagonally cut corners, drawn as one filled/stroked
// Shape polygon. The main window is never chamfered; this is for
// bounded surfaces: buttons, dialogs, tabs, toasts, cards.
//
// The path is inset by half the edge width so the stroke stays inside
// the item's bounds (same centerline trick as the quickshell Border).
Item {
    id: root

    property color fill: "transparent"
    property color edgeColor: "transparent"
    property real edgeWidth: 0
    // Cut size applied to every corner unless overridden per corner
    // (negative override values fall back to `cut`).
    property real cut: 0
    property real cutTopRight: -1
    property real cutBottomRight: -1
    property real cutBottomLeft: -1
    property real cutTopLeft: -1

    readonly property real inset: root.edgeWidth > 0 ? root.edgeWidth / 2 : 0
    readonly property real effW: Math.max(0, root.width - root.edgeWidth)
    readonly property real effH: Math.max(0, root.height - root.edgeWidth)

    function effCut(override) {
        var raw = override >= 0 ? override : root.cut;
        return Math.max(0, Math.min(raw, root.effW / 2, root.effH / 2));
    }
    readonly property real cTL: effCut(cutTopLeft)
    readonly property real cTR: effCut(cutTopRight)
    readonly property real cBR: effCut(cutBottomRight)
    readonly property real cBL: effCut(cutBottomLeft)

    Shape {
        anchors.fill: parent
        antialiasing: true

        ShapePath {
            strokeColor: root.edgeColor
            strokeWidth: root.edgeWidth
            fillColor: root.fill
            joinStyle: ShapePath.MiterJoin

            PathMove {
                x: root.inset + root.cTL
                y: root.inset
            }
            PathLine {
                x: root.inset + root.effW - root.cTR
                y: root.inset
            }
            PathLine {
                x: root.inset + root.effW
                y: root.inset + root.cTR
            }
            PathLine {
                x: root.inset + root.effW
                y: root.inset + root.effH - root.cBR
            }
            PathLine {
                x: root.inset + root.effW - root.cBR
                y: root.inset + root.effH
            }
            PathLine {
                x: root.inset + root.cBL
                y: root.inset + root.effH
            }
            PathLine {
                x: root.inset
                y: root.inset + root.effH - root.cBL
            }
            PathLine {
                x: root.inset
                y: root.inset + root.cTL
            }
            PathLine {
                x: root.inset + root.cTL
                y: root.inset
            }
        }
    }
}
