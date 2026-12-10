import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Shapes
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

    delegate: ItemDelegate {
        id: tab

        required property int index
        required property string kind
        required property string title
        required property string subtitle
        required property string path
        required property string iconName
        required property bool closable

        width: Math.min(220, Math.max(132, tabText.implicitWidth + 72))
        height: 30
        padding: 0
        activeFocusOnTab: false

        // Active identity by kind+path (unique per tab; viewer tabs are
        // deduped on exactly that pair). Index/currentIndex comparisons
        // proved unreliable here: the view's currentIndex fights its
        // binding when tabs are inserted, marking the wrong delegate.
        readonly property bool isActiveTab: TabsModel.activeKind === tab.kind
            && TabsModel.activePath === tab.path

        Accessible.name: tab.title + ", " + tab.kind
        Accessible.selected: tab.isActiveTab

        // Every tab carries the same top/right/bottom border with the
        // top-right corner cut; the left side stays open. No
        // fill/elevation change and no border-colour change between
        // active and inactive tabs: bright vs dimmed text/icon is the
        // active indication. The close button's right margin keeps it
        // clear of the diagonal.
        background: Item {
            id: tabBg

            readonly property real cut: 14
            readonly property real bw: 2
            readonly property color line: Theme.accent

            Rectangle {
                anchors.top: parent.top
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.rightMargin: tabBg.cut
                height: tabBg.bw
                color: tabBg.line
            }
            Rectangle {
                anchors.right: parent.right
                anchors.top: parent.top
                anchors.topMargin: tabBg.cut
                anchors.bottom: parent.bottom
                width: tabBg.bw
                color: tabBg.line
            }
            Shape {
                anchors.fill: parent
                antialiasing: true

                ShapePath {
                    strokeColor: tabBg.line
                    strokeWidth: tabBg.bw
                    fillColor: "transparent"
                    capStyle: ShapePath.RoundCap

                    PathMove {
                        x: tab.width - tabBg.cut
                        y: tabBg.bw / 2
                    }
                    PathLine {
                        x: tab.width - tabBg.bw / 2
                        y: tabBg.cut
                    }
                }
            }
            Rectangle {
                anchors.bottom: parent.bottom
                anchors.left: parent.left
                anchors.right: parent.right
                height: tabBg.bw
                color: tabBg.line
            }
        }

        contentItem: RowLayout {
            anchors.fill: parent
            anchors.leftMargin: Theme.spaceSm
            anchors.rightMargin: Theme.spaceMd
            spacing: Theme.spaceXs

            AppIcon {
                name: tab.iconName
                size: 16
                tint: tab.isActiveTab ? Theme.accent : Theme.textMuted
            }

            Text {
                id: tabText
                text: tab.title
                color: tab.isActiveTab ? Theme.text : Theme.textMuted
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontBase
                font.weight: Font.Medium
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
