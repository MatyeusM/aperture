import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Aperture 1.0

RowLayout {
    id: root

    property var controller: null
    property bool compact: root.width < 760
    property bool filterExpanded: !root.compact
    signal requestShortcuts()
    signal requestNewFolder()
    signal requestProperties()

    height: 46
    spacing: 2

    function focusPath() {
        crumbs.edit();
    }

    IconButton {
        iconName: "arrow-left"
        label: qsTr("Back")
        enabled: root.controller && root.controller.canGoBack
        onClicked: root.controller.goBack()
    }

    IconButton {
        iconName: "arrow-right"
        label: qsTr("Forward")
        enabled: root.controller && root.controller.canGoForward
        onClicked: root.controller.goForward()
    }

    IconButton {
        iconName: "arrow-up"
        label: qsTr("Parent folder")
        enabled: root.controller && root.controller.canGoUp
        onClicked: root.controller.goUp()
    }

    Breadcrumbs {
        id: crumbs
        Layout.fillWidth: true
        Layout.minimumWidth: 80
        controller: root.controller
        path: root.controller ? root.controller.path : ""
        homePath: root.controller ? root.controller.homePath : ""
    }

    IconButton {
        iconName: "refresh"
        label: qsTr("Refresh")
        onClicked: root.controller.reload()
    }

    TextField {
        id: filterField
        visible: root.filterExpanded
        Layout.preferredWidth: root.compact ? 140 : 200
        Layout.maximumWidth: 240
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontBase
        placeholderText: qsTr("Filter")
        color: Theme.text
        selectByMouse: true
        Component.onCompleted: {
            if (root.controller)
                text = root.controller.filterText;
        }
        onTextChanged: {
            if (root.controller)
                root.controller.setFilter(text);
        }
        background: Rectangle {
            color: Theme.surfaceRaised
            border.width: 1
            border.color: filterField.activeFocus ? Theme.focus : Theme.border
        }
    }

    IconButton {
        iconName: "magnify"
        label: qsTr("Filter files")
        active: root.filterExpanded
        visible: root.compact
        onClicked: {
            root.filterExpanded = !root.filterExpanded;
            if (root.filterExpanded)
                filterField.forceActiveFocus();
        }
    }

    IconButton {
        iconName: "eye"
        label: qsTr("Show hidden files")
        active: root.controller && root.controller.showHidden
        onClicked: root.controller.toggleHidden()
    }

    IconButton {
        iconName: "view-list"
        label: qsTr("List view")
        active: root.controller && root.controller.viewMode === 0
        onClicked: root.controller.chooseViewMode(0)
    }

    IconButton {
        iconName: "view-grid"
        label: qsTr("Icons view")
        active: root.controller && root.controller.viewMode === 1
        onClicked: root.controller.chooseViewMode(1)
    }

    IconButton {
        iconName: "sort"
        label: qsTr("Sort")
        onClicked: sortMenu.popup()
    }

    IconButton {
        iconName: "folder-plus"
        label: qsTr("New folder")
        onClicked: root.requestNewFolder()
    }

    IconButton {
        iconName: "dots-vertical"
        label: qsTr("More")
        onClicked: moreMenu.popup()
    }

    AppMenu {
        id: sortMenu
        title: qsTr("Sort by")

        MenuItem { text: qsTr("Name"); checkable: true; checked: root.controller && root.controller.sortKey === 0; onTriggered: root.controller.sortBy(0) }
        MenuItem { text: qsTr("Size"); checkable: true; checked: root.controller && root.controller.sortKey === 1; onTriggered: root.controller.sortBy(1) }
        MenuItem { text: qsTr("Modified"); checkable: true; checked: root.controller && root.controller.sortKey === 2; onTriggered: root.controller.sortBy(2) }
        MenuItem { text: qsTr("Kind"); checkable: true; checked: root.controller && root.controller.sortKey === 3; onTriggered: root.controller.sortBy(3) }
        MenuSeparator {}
        MenuItem {
            text: root.controller && root.controller.sortAscending ? qsTr("Ascending") : qsTr("Descending")
            onTriggered: root.controller.setSort(root.controller.sortKey, !root.controller.sortAscending)
        }
    }

    AppMenu {
        id: moreMenu
        title: qsTr("More")

        MenuItem { text: qsTr("Open terminal here"); onTriggered: root.controller.openTerminal() }
        MenuItem { text: qsTr("Properties"); onTriggered: root.requestProperties() }
        MenuSeparator {}
        AppMenu {
            title: qsTr("Theme")
            MenuItem { text: qsTr("System"); checkable: true; checked: Theme.mode === 0; onTriggered: chooseTheme(0) }
            MenuItem { text: qsTr("Dark"); checkable: true; checked: Theme.mode === 1; onTriggered: chooseTheme(1) }
            MenuItem { text: qsTr("Light"); checkable: true; checked: Theme.mode === 2; onTriggered: chooseTheme(2) }

            function chooseTheme(mode) {
                Theme.selectMode(mode);
                if (root.controller)
                    root.controller.chooseThemeMode(mode);
            }
        }
        AppMenu {
            title: qsTr("Icon size")
            MenuItem { text: "64 px"; checkable: true; checked: root.controller && root.controller.iconSize === 64; onTriggered: root.controller.chooseIconSize(64) }
            MenuItem { text: "96 px"; checkable: true; checked: root.controller && root.controller.iconSize === 96; onTriggered: root.controller.chooseIconSize(96) }
            MenuItem { text: "128 px"; checkable: true; checked: root.controller && root.controller.iconSize === 128; onTriggered: root.controller.chooseIconSize(128) }
        }
        MenuSeparator {}
        MenuItem { text: qsTr("Toggle sidebar"); onTriggered: root.controller.toggleSidebar() }
        MenuItem { text: qsTr("Keyboard shortcuts"); onTriggered: root.requestShortcuts() }
    }
}
