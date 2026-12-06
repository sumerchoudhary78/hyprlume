import QtQuick
import QtQuick.Controls
import qs.theme

CheckBox {
    id: control
    spacing: Theme.px(8)
    padding: 0
    opacity: enabled ? 1 : 0.42
    hoverEnabled: true

    indicator: Rectangle {
        implicitWidth: Theme.px(17); implicitHeight: Theme.px(17)
        y: (control.height - height) / 2
        radius: Theme.px(5)
        color: control.checked ? Theme.copperTint : control.hovered ? Theme.cardHover : Theme.field
        border.width: control.visualFocus ? 2 : 1
        border.color: control.visualFocus ? Theme.focusRing : control.checked ? Theme.atlasCopper : Theme.rim
        Icon { anchors.centerIn: parent; size: Theme.px(11); name: "check"; color: Theme.atlasCopper; visible: control.checked }
    }

    contentItem: Text {
        text: control.text; textFormat: Text.PlainText
        leftPadding: control.indicator.width + control.spacing
        verticalAlignment: Text.AlignVCenter
        color: control.checked ? Theme.ink : Theme.inkDim
        font.family: Theme.fontSans; font.pixelSize: Theme.fontCaption
    }
}
