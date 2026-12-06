import QtQuick
import QtQuick.Controls
import qs.theme

Slider {
    id: root
    property color accent: Theme.atlasCopper
    from: 0; to: 1; stepSize: 0.01
    implicitHeight: Theme.px(30)
    leftPadding: Theme.px(8); rightPadding: leftPadding
    opacity: enabled ? 1 : 0.4
    hoverEnabled: true

    background: Rectangle {
        x: root.leftPadding; y: root.topPadding + root.availableHeight / 2 - height / 2
        width: root.availableWidth; height: Theme.px(6); radius: height / 2
        color: Theme.field; border.width: 1; border.color: Theme.divider
        Rectangle {
            width: root.visualPosition * parent.width; height: parent.height; radius: parent.radius
            gradient: Gradient {
                orientation: Gradient.Horizontal
                GradientStop { position: 0; color: Qt.darker(root.accent, 1.15) }
                GradientStop { position: 1; color: root.accent }
            }
        }
    }

    handle: Rectangle {
        x: root.leftPadding + root.visualPosition * (root.availableWidth - width)
        y: root.topPadding + root.availableHeight / 2 - height / 2
        width: Theme.px(root.pressed || root.hovered ? 17 : 15)
        height: width; radius: height / 2
        color: root.pressed ? root.accent : Theme.atlasPaper
        border.width: root.visualFocus ? 2 : 1
        border.color: root.visualFocus ? Theme.focusRing : root.hovered || root.pressed ? root.accent : Theme.glassDeep
    }
}
