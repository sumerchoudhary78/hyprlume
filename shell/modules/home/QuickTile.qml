import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Templates as T
import qs.components
import qs.theme

T.Button {
    id: root
    required property string iconName
    required property string detail
    Layout.fillWidth: true
    Layout.preferredWidth: 1
    implicitHeight: Theme.px(64)
    padding: Theme.px(11)
    hoverEnabled: true; focusPolicy: Qt.TabFocus
    Accessible.name: text + ", " + detail
    ToolTip.visible: hovered && (label.truncated || hint.truncated)
    ToolTip.text: Accessible.name
    ToolTip.delay: 550
    Keys.onReturnPressed: click()
    opacity: enabled ? 1 : 0.55

    background: Rectangle {
        radius: Theme.radiusTile
        color: root.down ? Theme.pressed
            : root.highlighted ? (root.hovered ? Qt.lighter(Theme.copperTint, 1.15) : Theme.copperTint)
            : root.hovered ? Theme.cardHover : Theme.card
        border.width: root.visualFocus ? 2 : 1
        border.color: root.visualFocus ? Theme.focusRing
            : root.highlighted ? Theme.rimStrong
            : root.hovered ? Theme.rimHighlight : Theme.rim

        Behavior on color { ColorAnimation { duration: Theme.motionFast } }
    }
    contentItem: RowLayout {
        spacing: Theme.px(10)
        Rectangle {
            Layout.preferredWidth: Theme.px(34)
            Layout.preferredHeight: Theme.px(34)
            radius: Theme.px(9)
            color: root.highlighted ? Theme.atlasCopper : Theme.glassInset
            border.width: 1
            border.color: root.highlighted ? "transparent" : Theme.divider
            Icon {
                anchors.centerIn: parent
                name: root.iconName
                size: Theme.px(17)
                color: root.highlighted ? Theme.onAccent : root.hovered ? Theme.atlasPaper : Theme.inkDim
            }
        }
        ColumnLayout {
            Layout.fillWidth: true; Layout.minimumWidth: 0
            spacing: Theme.px(2)
            Text {
                id: label
                Layout.fillWidth: true
                text: root.text; elide: Text.ElideRight
                color: root.highlighted ? Theme.atlasPaper : Theme.ink
                font.family: Theme.fontSans; font.pixelSize: Theme.px(13); font.weight: Font.DemiBold
            }
            Text {
                id: hint
                Layout.fillWidth: true
                text: root.detail; textFormat: Text.PlainText; elide: Text.ElideRight
                color: root.highlighted ? Theme.atlasCopper : Theme.inkDim
                font.family: Theme.fontSans; font.pixelSize: Theme.fontCaption
            }
        }
    }
    HoverHandler { cursorShape: Qt.PointingHandCursor }
}
