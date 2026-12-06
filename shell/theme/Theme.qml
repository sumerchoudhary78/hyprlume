pragma Singleton

import QtQuick
import Quickshell

// Shared Caldera editorial glass palette, typography and interaction timing.
//
// Sizes are logical pixels for a 1920x1080 workspace. Hyprland already applies
// the monitor scale factor, so a 4K screen at scale 2 needs no extra maths.
// `scale` is only a user preference for a denser or looser shell.
Singleton {
    id: theme

    // -- Scale ---------------------------------------------------------------

    property real scale: 1.0
    function px(value) {
        return Math.round(value * scale);
    }

    // -- Colour --------------------------------------------------------------
    // Warm Caldera petrol surfaces, paper ink, copper highlights and one
    // configurable action accent. Status colors are paired with labels or shapes.

    property bool highContrast: false
    property string wallpaperPath: ""

    readonly property color ink: highContrast ? "#ffffff" : "#f5edda"
    readonly property color inkDim: highContrast ? "#edf5f4" : "#b8c7c2"
    readonly property color inkFaint: highContrast ? "#d8e9e6" : "#839691"

    property string accentName: "cyan"
    readonly property color cyan: accentName === "violet" ? "#bba6ff" : accentName === "mint" ? "#94eab9" : "#82dcd8"
    readonly property color amber: "#f2bf7c"
    readonly property color violet: "#b8a2f5"
    readonly property color mint: "#72e5b2"
    readonly property color rose: "#f28b96"

    readonly property color atlasCopper: highContrast ? "#ffd19e" : "#f3a56e"
    readonly property color atlasPaper: highContrast ? "#ffffff" : "#f5edda"

    readonly property color glassTop: highContrast ? "#0b1214" : "#eb1b2e2e"
    readonly property color glass: highContrast ? "#070d0f" : "#ef101f20"
    readonly property color glassDeep: highContrast ? "#060b0d" : "#f50b1617"
    readonly property color glassInset: highContrast ? "#091113" : "#800a1516"
    readonly property color card: highContrast ? "#101c1f" : "#6b172a2b"
    readonly property color cardHover: highContrast ? "#18282c" : "#94213838"
    readonly property color cardActive: highContrast ? "#1e3438" : "#a8243e3c"
    readonly property color bar: highContrast ? "#080f11" : "#f00e1a1b"
    readonly property color field: highContrast ? "#060c0e" : "#cc0c1718"
    readonly property color control: highContrast ? "#152326" : "#a61c2e2f"
    readonly property color controlHover: highContrast ? "#1f3236" : "#cc253b3c"
    readonly property color scrim: highContrast ? "#cc060c0e" : "#8c071113"
    readonly property color scrimDeep: highContrast ? "#e6060c0e" : "#c8060e10"
    readonly property color selection: Qt.rgba(cyan.r, cyan.g, cyan.b, highContrast ? 0.24 : 0.16)
    readonly property color copperTint: Qt.rgba(atlasCopper.r, atlasCopper.g, atlasCopper.b, highContrast ? 0.28 : 0.16)
    readonly property color onAccent: "#0b1617"
    readonly property color focusRing: highContrast ? "#ffffff" : atlasCopper

    readonly property color rim: Qt.rgba(0.96, 0.93, 0.85, highContrast ? 0.85 : 0.17)
    readonly property color rimHighlight: Qt.rgba(0.96, 0.93, 0.85, highContrast ? 0.95 : 0.30)
    readonly property color rimStrong: Qt.rgba(0.95, 0.65, 0.43, highContrast ? 0.96 : 0.58)
    readonly property color rimAccent: Qt.rgba(cyan.r, cyan.g, cyan.b, highContrast ? 0.92 : 0.48)
    readonly property color divider: Qt.rgba(0.76, 0.84, 0.80, highContrast ? 0.54 : 0.14)
    readonly property color shadow: Qt.rgba(0.02, 0.05, 0.06, 0.48)

    readonly property color hover: Qt.rgba(0.96, 0.93, 0.85, 0.08)
    readonly property color pressed: Qt.rgba(0.96, 0.93, 0.85, 0.14)

    property real glassRefraction: 16

    // -- Typography ----------------------------------------------------------
    // Install `inter-font` and `ttf-jetbrains-mono`; Qt falls back to the
    // system sans/mono when they are missing, so the shell still renders.

    readonly property string fontSans: "Inter"
    readonly property string fontMono: "JetBrains Mono"
    readonly property FontLoader atlasTypeface: FontLoader { source: "../assets/fonts/instrument-serif/InstrumentSerif-Regular.ttf" }
    readonly property string fontAtlas: atlasTypeface.status === FontLoader.Ready ? atlasTypeface.name : "serif"

    readonly property int fontMicro: px(10)
    readonly property int fontCaption: px(12)
    readonly property int fontBody: px(14)
    readonly property int fontLabel: px(15)
    readonly property int fontTitle: px(18)
    readonly property int fontHeadline: px(22)
    readonly property int fontDisplay: px(56)

    // -- Metrics -------------------------------------------------------------

    readonly property int radiusPanel: px(20)
    readonly property int radiusCard: px(16)
    readonly property int radiusTile: px(11)
    readonly property int radiusPill: px(999)

    readonly property int gap: px(16)
    readonly property int gapSmall: px(10)
    readonly property int gapTight: px(6)
    readonly property int margin: px(20)

    readonly property int barHeight: px(40)
    readonly property int barZone: barHeight

    readonly property int borderWidth: 1

    // -- Motion --------------------------------------------------------------
    // Short, non-looping transitions only. The shell must not hold a frame
    // timer open while idle.

    readonly property int motionFast: 110
    readonly property int motionBase: 180
    readonly property int motionSlow: 260
    readonly property int easing: Easing.OutCubic
}
