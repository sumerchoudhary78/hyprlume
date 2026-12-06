import QtQuick
import QtQuick.Controls
import QtQuick.Templates as T
import qs.components
import qs.theme

T.Button {
    id: root
    property string iconName: ""
    property string tooltip: ""
    property bool selected: false
    property bool showChevron: false
    property color iconColor: Theme.inkDim
    property real maximumWidth: Infinity

    implicitHeight: Theme.barHeight
    implicitWidth: Math.max(Theme.px(34), implicitContentWidth + leftPadding + rightPadding)
    leftPadding: Theme.px(9)
    rightPadding: leftPadding
    hoverEnabled: true
    focusPolicy: Qt.TabFocus
    Accessible.name: tooltip || text
    opacity: enabled ? 1 : 0.55
    Keys.onReturnPressed: click()
    ToolTip.visible: hovered && !!tooltip
    ToolTip.text: tooltip
    ToolTip.delay: 550

    background: Rectangle {
        anchors.fill: parent
        anchors.topMargin: Theme.px(5)
        anchors.bottomMargin: anchors.topMargin
        radius: Theme.px(8)
        color: root.down ? Theme.pressed
            : root.selected ? Theme.copperTint
            : root.hovered ? Theme.hover : "transparent"
        border.width: root.visualFocus ? 2 : (root.selected || root.hovered ? 1 : 0)
        border.color: root.visualFocus ? Theme.focusRing
            : root.selected ? Theme.rimStrong : Theme.rim

        Behavior on color { ColorAnimation { duration: Theme.motionFast } }
    }
    contentItem: Row {
        id: contents
        spacing: Theme.px(7)
        Icon {
            id: leadingIcon
            anchors.verticalCenter: parent.verticalCenter
            visible: !!root.iconName
            name: root.iconName
            size: Theme.px(16)
            color: root.selected ? Theme.atlasCopper : root.iconColor
        }
        Text {
            anchors.verticalCenter: parent.verticalCenter
            visible: !!root.text
            text: root.text
            textFormat: Text.PlainText
            readonly property real available: root.maximumWidth - root.leftPadding - root.rightPadding
                - (leadingIcon.visible ? leadingIcon.width + contents.spacing : 0)
                - (chevron.visible ? chevron.width + contents.spacing : 0)
            width: Math.max(0, Math.min(implicitWidth, Theme.px(142), available))
            elide: Text.ElideRight
            font.family: Theme.fontSans
            font.pixelSize: Theme.px(13)
            font.weight: root.selected ? Font.DemiBold : Font.Medium
            color: root.selected ? Theme.atlasPaper : Theme.ink
        }
        Icon {
            id: chevron
            anchors.verticalCenter: parent.verticalCenter
            visible: root.showChevron
            size: Theme.px(10)
            name: "chevron-down"; color: root.selected ? Theme.atlasCopper : Theme.inkDim
        }
    }
    HoverHandler { cursorShape: Qt.PointingHandCursor }
}
