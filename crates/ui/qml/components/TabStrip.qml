import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Aperture 1.0

ListView {
    id: root

    property int maxWidth: 600

    model: TabsModel
    orientation: ListView.Horizontal
    focus: false
    activeFocusOnTab: false
    clip: true
    implicitWidth: Math.min(root.maxWidth, contentWidth)
    implicitHeight: 34
    spacing: 2
    currentIndex: TabsModel.activeIndex

    delegate: ItemDelegate {
        id: tab

        required property int index
        required property string kind
        required property string title
        required property string subtitle
        required property string path
        required property string iconName
        required property bool closable

        width: Math.min(220, Math.max(120, tabText.implicitWidth + 60))
        height: 30
        padding: 0
        activeFocusOnTab: false

        Accessible.name: tab.title + ", " + tab.kind
        Accessible.selected: TabsModel.activeIndex === tab.index

        background: Rectangle {
            color: TabsModel.activeIndex === tab.index ? Theme.surfaceRaised : "transparent"
            border.width: TabsModel.activeIndex === tab.index ? 1 : 0
            border.color: Theme.border

            Rectangle {
                anchors.bottom: parent.bottom
                anchors.left: parent.left
                anchors.right: parent.right
                height: 2
                color: Theme.accent
                visible: TabsModel.activeIndex === tab.index
            }
        }

        contentItem: RowLayout {
            anchors.fill: parent
            anchors.leftMargin: Theme.spaceSm
            anchors.rightMargin: Theme.spaceXs
            spacing: Theme.spaceXs

            AppIcon {
                name: tab.iconName
                size: 16
                tint: TabsModel.activeIndex === tab.index ? Theme.accent : Theme.textMuted
            }

            Text {
                id: tabText
                text: tab.title
                color: TabsModel.activeIndex === tab.index ? Theme.text : Theme.textMuted
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontBase
                elide: Text.ElideRight
                Layout.fillWidth: true
            }

            IconButton {
                visible: tab.closable
                iconName: "close"
                label: qsTr("Close %1").arg(tab.title)
                iconPx: 12
                width: 20
                height: 20
                onClicked: TabsModel.close(tab.index)
            }
        }

        onClicked: TabsModel.activate(tab.index)
    }
}
