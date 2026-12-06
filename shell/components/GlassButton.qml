import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import qs.theme

T.Button {
    id: root

    property string iconName: ""
    property bool primary: false
    property bool compact: false
    property bool quiet: false
    property color accent: Theme.atlasCopper

    implicitHeight: Theme.px(compact ? 32 : 40)
    implicitWidth: Math.max(implicitHeight, implicitContentWidth + Theme.px(compact ? 20 : 28))
    padding: 0
    hoverEnabled: true
    focusPolicy: Qt.TabFocus
    Keys.onReturnPressed: click()

    background: Rectangle {
        radius: Theme.px(root.compact ? 8 : 10)
        color: !root.enabled ? Theme.glassInset : root.primary
            ? (root.down ? Qt.darker(root.accent, 1.15) : root.hovered ? Qt.lighter(root.accent, 1.07) : root.accent)
            : root.down ? Theme.pressed : root.hovered ? (root.quiet ? Theme.hover : Theme.controlHover) : root.quiet ? "transparent" : Theme.control
        border.width: root.visualFocus ? 2 : 1
        border.color: root.visualFocus ? (root.primary ? Theme.atlasPaper : Theme.focusRing)
            : root.primary ? Qt.rgba(1, 1, 1, 0.18)
            : root.quiet ? (root.hovered ? Theme.rim : "transparent")
            : root.hovered ? Theme.rimHighlight : Theme.rim

        Behavior on color { ColorAnimation { duration: Theme.motionFast } }
    }

    contentItem: Item {
        implicitWidth: content.implicitWidth
        implicitHeight: content.implicitHeight

        RowLayout {
            id: content
            anchors.centerIn: parent
            spacing: Theme.px(7)

            Icon {
                visible: !!root.iconName
                name: root.iconName
                size: Theme.px(root.compact ? 15 : 17)
                color: !root.enabled ? Theme.inkFaint : root.primary ? Theme.onAccent : root.hovered ? Theme.ink : Theme.inkDim
            }

            Text {
                visible: !!root.text
                text: root.text
                textFormat: Text.PlainText
                color: !root.enabled ? Theme.inkFaint : root.primary ? Theme.onAccent : Theme.ink
                font.family: Theme.fontSans
                font.pixelSize: root.compact ? Theme.fontCaption : Theme.fontBody
                font.weight: Font.DemiBold
            }
        }
    }

    HoverHandler { cursorShape: Qt.PointingHandCursor }
}
