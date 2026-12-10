import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Aperture 1.0

Item {
    id: root

    property var model: null
    signal closeRequested()

    property real zoom: 1
    property real fitScale: 1
    property real offsetX: 0
    property real offsetY: 0
    readonly property real actualZoom: root.fitScale > 0 ? 1 / root.fitScale : 1

    // No focus in tabs (decisions/0001): Main's window shortcuts own the
    // viewer keys (arrows, zoom, WASD pan) whenever this tab is active,
    // so they work after tab switches without any focus to restore.
    focus: false
    activeFocusOnTab: false

    function recomputeFit() {
        if (!picture.implicitWidth || !picture.implicitHeight)
            return;
        root.fitScale = Math.min(
            canvas.width / picture.implicitWidth,
            canvas.height / picture.implicitHeight,
            1
        );
    }

    // Fit is the floor: zoom 1 shows the whole image, larger values enlarge it.
    // 100% is always a step, so zooming crosses it instead of skipping past it.
    function zoomAt(factor, px, py) {
        if (root.fitScale <= 0)
            return;
        var next = root.zoom * factor;
        var actual = root.actualZoom;
        // Snap to 100% when crossing it or landing within 6% of it.
        // Without the near-snap, a step can land at e.g. 99.6% (rounded
        // to 100% in the label) and the following step snaps to exact
        // 100% — the label shows 100% twice for two near-identical zooms.
        var crossing = (root.zoom < actual && next > actual)
            || (root.zoom > actual && next < actual);
        if (crossing || Math.abs(next - actual) <= actual * 0.06)
            next = actual;
        next = Math.min(Math.max(next, 1), 8);
        if (next === root.zoom)
            return;
        var ratio = next / root.zoom;
        var dx = px - canvas.width / 2 - root.offsetX;
        var dy = py - canvas.height / 2 - root.offsetY;
        // Keep the image point under (px, py) in place.
        root.offsetX -= dx * (ratio - 1);
        root.offsetY -= dy * (ratio - 1);
        if (next === 1) {
            root.offsetX = 0;
            root.offsetY = 0;
        }
        root.zoom = next;
    }

    function zoomIn() {
        zoomAt(1.25, canvas.width / 2, canvas.height / 2);
    }
    function zoomOut() {
        zoomAt(1 / 1.25, canvas.width / 2, canvas.height / 2);
    }
    function fit() {
        root.zoom = 1;
        root.offsetX = 0;
        root.offsetY = 0;
    }

    /// Keyboard pan (WASD from Main shortcuts), clamped to the scaled
    /// image overflowing the canvas on each axis.
    function panBy(dx, dy) {
        if (root.zoom <= 1 || !picture.implicitWidth)
            return;
        var scaledW = picture.implicitWidth * root.fitScale * root.zoom;
        var scaledH = picture.implicitHeight * root.fitScale * root.zoom;
        var maxX = Math.max(0, (scaledW - canvas.width) / 2);
        var maxY = Math.max(0, (scaledH - canvas.height) / 2);
        root.offsetX = Math.max(-maxX, Math.min(maxX, root.offsetX + dx));
        root.offsetY = Math.max(-maxY, Math.min(maxY, root.offsetY + dy));
    }

    Connections {
        target: root.model
        function onImagePathChanged() {
            root.fit();
        }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        Rectangle {
            Layout.fillWidth: true
            height: 46
            color: Theme.surface

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: Theme.spaceMd
                anchors.rightMargin: Theme.spaceSm
                spacing: Theme.spaceMd

                IconButton {
                    iconName: "close"
                    label: qsTr("Close image")
                    onClicked: root.closeRequested()
                }

                IconButton {
                    iconName: "chevron-left"
                    label: qsTr("Previous image")
                    enabled: root.model && root.model.count > 1
                    onClicked: root.model.previous()
                }

                IconButton {
                    iconName: "chevron-right"
                    label: qsTr("Next image")
                    enabled: root.model && root.model.count > 1
                    onClicked: root.model.next()
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 0

                    Text {
                        text: root.model ? root.model.fileName : ""
                        color: Theme.text
                        font.family: Theme.fontFamily
                        font.pixelSize: Theme.fontBase
                        font.weight: Font.DemiBold
                        elide: Text.ElideMiddle
                        Layout.fillWidth: true
                    }
                    Text {
                        text: root.model
                            ? root.model.info + " · " + root.model.positionLabel
                            : ""
                        color: Theme.textMuted
                        font.family: Theme.fontFamily
                        font.pixelSize: Theme.fontBase
                        elide: Text.ElideMiddle
                        Layout.fillWidth: true
                    }
                }

                IconButton {
                    iconName: "magnify-minus"
                    label: qsTr("Zoom out")
                    onClicked: root.zoomOut()
                }

                Text {
                    text: Math.round(root.fitScale * root.zoom * 100) + "%"
                    Accessible.name: qsTr("Zoom level")
                    color: Theme.textMuted
                    font.family: Theme.fontFamily
                    font.pixelSize: Theme.fontBase
                    Layout.preferredWidth: 52
                    horizontalAlignment: Text.AlignHCenter
                }

                IconButton {
                    iconName: "magnify-plus"
                    label: qsTr("Zoom in")
                    onClicked: root.zoomIn()
                }

                IconButton {
                    iconName: "fit-to-page"
                    label: qsTr("Fit to window")
                    onClicked: root.fit()
                }

                IconButton {
                    iconName: "content-copy"
                    label: qsTr("Copy image")
                    onClicked: root.model.copy()
                }
            }

            Rectangle {
                anchors.bottom: parent.bottom
                width: parent.width
                height: 1
                color: Theme.border
            }
        }

        Item {
            id: canvas
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true

            onWidthChanged: root.recomputeFit()
            onHeightChanged: root.recomputeFit()

            Image {
                id: picture
                Accessible.name: root.model ? root.model.fileName : ""
                anchors.centerIn: parent
                source: root.model ? root.model.imageUrl : ""
                sourceSize.width: 1920
                sourceSize.height: 1920
                fillMode: Image.PreserveAspectFit
                asynchronous: true
                smooth: true
                scale: root.fitScale * root.zoom
                transform: Translate { x: root.offsetX; y: root.offsetY }
                onStatusChanged: {
                    if (status === Image.Ready)
                        root.recomputeFit();
                }
            }

            MouseArea {
                id: wheelArea
                anchors.fill: parent
                acceptedButtons: Qt.NoButton
                hoverEnabled: true

                onWheel: function(event) {
                    if (Math.abs(event.angleDelta.x) > Math.abs(event.angleDelta.y)) {
                        if (event.angleDelta.x > 0 && root.model)
                            root.model.previous();
                        else if (root.model)
                            root.model.next();
                        event.accepted = true;
                        return;
                    }

                    var delta = event.angleDelta.y !== 0
                        ? event.angleDelta.y : event.pixelDelta.y;
                    if (event.inverted)
                        delta = -delta;
                    var ctrl = !!(event.modifiers & Qt.ControlModifier);
                    if (delta > 0) {
                        if (ctrl) root.zoomAt(1.25, event.x, event.y);
                        else root.zoomIn();
                    } else if (delta < 0) {
                        if (ctrl) root.zoomAt(1 / 1.25, event.x, event.y);
                        else root.zoomOut();
                    }
                    event.accepted = true;
                }
            }

            DragHandler {
                id: pan
                target: null
                enabled: root.zoom > 1

                property real startX: 0
                property real startY: 0
                onActiveChanged: {
                    if (active) {
                        startX = root.offsetX;
                        startY = root.offsetY;
                    }
                }
                onTranslationChanged: {
                    if (active) {
                        root.offsetX = startX + translation.x;
                        root.offsetY = startY + translation.y;
                    }
                }
            }

            Text {
                anchors.centerIn: parent
                visible: root.model && root.model.loading
                text: qsTr("Loading image…")
                color: Theme.textMuted
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontBase
            }

            ColumnLayout {
                anchors.centerIn: parent
                visible: root.model && root.model.error.length > 0
                spacing: Theme.spaceMd
                width: Math.min(480, parent.width - Theme.space2xl)

                Text {
                    text: root.model ? root.model.error : ""
                    color: Theme.danger
                    font.family: Theme.fontFamily
                    font.pixelSize: Theme.fontBase
                    wrapMode: Text.Wrap
                    horizontalAlignment: Text.AlignHCenter
                    Layout.fillWidth: true
                }

                RowLayout {
                    Layout.alignment: Qt.AlignHCenter
                    spacing: Theme.spaceSm

                    Button {
                        text: qsTr("Retry")
                        activeFocusOnTab: false
                        font.family: Theme.fontFamily
                        onClicked: root.model.open(root.model.imagePath)
                    }
                    Button {
                        text: qsTr("Close")
                        activeFocusOnTab: false
                        font.family: Theme.fontFamily
                        onClicked: root.closeRequested()
                    }
                }
            }
        }
    }

    Toast {
        anchors.bottom: parent.bottom
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottomMargin: Theme.spaceLg
        controller: root.model
        clearMethod: "clearMessage"
        message: root.model ? root.model.message : ""
        kind: root.model ? root.model.messageKind : "info"
    }

}
