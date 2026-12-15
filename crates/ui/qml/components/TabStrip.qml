import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Aperture 1.0

Item {
    id: root

    property int maxWidth: 600
    // The delegate for the active tab, resolved from TabsModel's
    // authoritative activeIndex whenever activation or the tab set
    // changes. The bulge below binds to its geometry.
    property var activeItem: null

    clip: true
    implicitWidth: Math.min(root.maxWidth, list.contentWidth)
    implicitHeight: 34

    property int activeItemRetries: 0

    // Activation and model changes land before the view has laid out
    // (or even created) the affected delegates, so resolve a deferred
    // tick later and retry a few frames until the active delegate
    // exists. (ListView.itemAt(index) is not usable from QML here —
    // it raises "Insufficient arguments" — so scan the content items
    // for the delegate whose isActiveTab, the same kind+path identity
    // that drives the accent text, is set.) A still-valid previous
    // item stays bound meanwhile, so the bulge slides from the old
    // tab to the new one once the new delegate appears instead of
    // blinking out. Giving up (null) is correct when the active tab
    // is scrolled outside the view's cache; scrolling back
    // re-resolves via contentX.
    function refreshActiveItem() {
        var item = null;
        var kids = list.contentItem ? list.contentItem.children : [];
        for (var i = 0; i < kids.length; i++) {
            if (kids[i].isActiveTab) {
                item = kids[i];
                break;
            }
        }
        if (item) {
            root.activeItem = item;
            root.activeItemRetries = 0;
        } else if (root.activeItemRetries > 0) {
            root.activeItemRetries -= 1;
            Qt.callLater(function() { root.refreshActiveItem(); });
        } else {
            root.activeItem = null;
        }
    }

    function refreshActiveItemSoon() {
        root.activeItemRetries = 12;
        Qt.callLater(function() { root.refreshActiveItem(); });
    }

    Component.onCompleted: root.refreshActiveItemSoon()

    Connections {
        target: TabsModel
        function onActiveIndexChanged() { root.refreshActiveItemSoon(); }
        function onActiveKindChanged() { root.refreshActiveItemSoon(); }
        function onActivePathChanged() { root.refreshActiveItemSoon(); }
        function onCountChanged() { root.refreshActiveItemSoon(); }
    }

    ListView {
        id: list

        anchors.fill: parent
        model: TabsModel
        orientation: ListView.Horizontal
        focus: false
        activeFocusOnTab: false
        clip: true
        spacing: 2

        onContentWidthChanged: root.refreshActiveItemSoon()
        onWidthChanged: root.refreshActiveItemSoon()
        onContentXChanged: {
            if (!root.activeItem)
                root.refreshActiveItemSoon();
        }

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
            // Fill the strip height so the tab's bottom edge lands exactly
            // on the title bar's bottom rule (see TitleBar): the tabs sit
            // on the rule instead of floating above it.
            height: ListView.view.height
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

            Component.onCompleted: root.refreshActiveItemSoon()

            // No outline here any more: the shared bulge below draws
            // the active tab's top/left/right accent border and slides
            // between tabs. The delegate background is only the hover
            // elevation for inactive tabs (raised surface, stopping
            // 1 px short of the bottom so the rule stays visible
            // under the pointer); active state shows in the accent
            // icon/text and in the bulge's position.
            background: Item {
                Rectangle {
                    anchors.fill: parent
                    anchors.bottomMargin: 1
                    color: tab.hovered && !tab.isActiveTab ? Theme.surfaceRaised : "transparent"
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
                    tint: tab.isActiveTab ? Theme.accent
                        : tab.hovered ? Theme.text : Theme.textMuted
                }

                Text {
                    id: tabText
                    text: tab.title
                    color: tab.isActiveTab ? Theme.accent
                        : tab.hovered ? Theme.text : Theme.textMuted
                    font.family: Theme.fontFamily
                    font.pixelSize: Theme.fontBase
                    font.weight: Font.Medium
                    elide: Text.ElideRight
                    Layout.fillWidth: true
                }

                IconButton {
                    visible: tab.closable
                    tint: tab.isActiveTab ? Theme.accent
                        : tab.hovered ? Theme.text : Theme.textMuted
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

    // The active tab's outline: top/left/right accent borders, open
    // at the bottom so it merges into the content below. One shared
    // item bound to the active delegate's geometry; the Behaviors
    // slide and stretch it to the newly active tab when selection
    // changes (instant when Theme.animations is off). Its bottom-row
    // mask knocks out the title bar's accent rule segment under the
    // bulge wherever it currently is, mid-slide included. MouseArea-
    // free, like HoverPreview, so clicks and hover pass through to
    // the delegates below.
    Item {
        id: bulge

        visible: TabsModel.hasViewers && root.activeItem !== null
        y: 0
        height: root.height
        x: root.activeItem ? root.activeItem.x - list.contentX : 0
        width: root.activeItem ? root.activeItem.width : 0

        Behavior on x {
            NumberAnimation {
                duration: Theme.duration(Theme.slowMs)
                easing.type: Easing.OutCubic
            }
        }
        Behavior on width {
            NumberAnimation {
                duration: Theme.duration(Theme.slowMs)
                easing.type: Easing.OutCubic
            }
        }

        Rectangle {
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            height: 1
            color: Theme.background
        }
        Rectangle {
            anchors.top: parent.top
            anchors.left: parent.left
            anchors.right: parent.right
            height: 1
            color: Theme.accent
        }
        Rectangle {
            anchors.left: parent.left
            anchors.top: parent.top
            anchors.bottom: parent.bottom
            width: 1
            color: Theme.accent
        }
        Rectangle {
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.bottom: parent.bottom
            width: 1
            color: Theme.accent
        }
    }
}
