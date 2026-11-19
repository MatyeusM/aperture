pragma Singleton
import QtQuick
import Aperture 1.0

// Presentation tokens. Rust owns parsing; QML only reads flat values.
QtObject {
    readonly property int mode: ThemeBridge.mode
    readonly property bool dark: ThemeBridge.dark
    readonly property string themeName: ThemeBridge.themeName

    readonly property color background: ThemeBridge.background
    readonly property color surface: ThemeBridge.surface
    readonly property color surfaceRaised: ThemeBridge.surfaceRaised
    readonly property color border: ThemeBridge.border
    readonly property color text: ThemeBridge.text
    readonly property color textMuted: ThemeBridge.textMuted
    readonly property color accent: ThemeBridge.accent
    readonly property color accentText: ThemeBridge.accentText
    readonly property color danger: ThemeBridge.danger
    readonly property color selection: ThemeBridge.selection
    readonly property color focus: ThemeBridge.focus

    readonly property int rowHeight: ThemeBridge.rowHeight
    readonly property int sidebarWidth: ThemeBridge.sidebarWidth
    readonly property int fastMs: ThemeBridge.fastMs
    readonly property int slowMs: ThemeBridge.slowMs
    readonly property bool animations: ThemeBridge.animations

    readonly property string fontFamily: ThemeBridge.fontFamily
    // Tailwind-like scale. `fontSm` is only for medium-weight text; all
    // other text stays at `fontBase` or larger.
    readonly property int fontSm: 14
    readonly property int fontBase: 16
    readonly property int fontLg: 18
    readonly property int fontXl: 20
    readonly property int fontDisplay: 30

    readonly property int spaceXs: 4
    readonly property int spaceSm: 8
    readonly property int spaceMd: 12
    readonly property int spaceLg: 16
    readonly property int spaceXl: 24
    readonly property int space2xl: 32

    function reload() {
        ThemeBridge.reload();
    }
    function selectMode(mode) {
        ThemeBridge.selectMode(mode);
    }
    function duration(ms) {
        return animations ? ms : 0;
    }
}
