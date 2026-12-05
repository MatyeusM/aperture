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
    property bool ctrlHeld: false
    readonly property real actualZoom: root.fitScale > 0 ? 1 / root.fitScale : 1

    focus: true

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
        if (root.zoom < actual && next >= actual)
            next = actual;
        else if (root.zoom > actual && next <= actual)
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

    Connections {
        target: root.model
        function onImagePathChanged() {
            root.fit();
            canvas.forceActiveFocus();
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
                spacing: 2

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
            focus: true

            onWidthChanged: root.recomputeFit()
            onHeightChanged: root.recomputeFit()
            Component.onCompleted: canvas.forceActiveFocus()

            Image {
                id: picture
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
                    var ctrl = root.ctrlHeld || (event.modifiers & Qt.ControlModifier);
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

            Text {
                anchors.centerIn: parent
                visible: root.model && root.model.error.length > 0
                text: root.model ? root.model.error : ""
                color: Theme.danger
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontBase
                wrapMode: Text.Wrap
                width: Math.min(480, parent.width - Theme.space2xl)
                horizontalAlignment: Text.AlignHCenter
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

    Keys.onReleased: function(event) {
        if (event.key === Qt.Key_Control)
            root.ctrlHeld = false;
    }

    Keys.onPressed: function(event) {
        if (!root.model)
            return;
        if (event.key === Qt.Key_Control) {
            root.ctrlHeld = true;
            return;
        }
        switch (event.key) {
        case Qt.Key_Left:
            root.model.previous();
            break;
        case Qt.Key_Right:
            root.model.next();
            break;
        case Qt.Key_Plus:
        case Qt.Key_Equal:
            root.zoomIn();
            break;
        case Qt.Key_Minus:
            root.zoomOut();
            break;
        case Qt.Key_0:
            root.fit();
            break;
        default:
            return;
        }
        event.accepted = true;
    }
}
