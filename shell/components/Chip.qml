import QtQuick
import qs.theme

// Small rounded label used for git branches, versions, counts, shortcuts.
Rectangle {
    id: root

    property string text: ""
    property color textColor: Theme.inkDim
    property color fillColor: Theme.card
    property color strokeColor: Theme.rim
    property bool mono: false
    property int horizontalPadding: Theme.px(9)

    implicitWidth: label.implicitWidth + horizontalPadding * 2
    implicitHeight: Theme.px(23)
    radius: Theme.radiusPill
    color: fillColor
    border.width: strokeColor.a > 0 ? 1 : 0
    border.color: strokeColor

    Text {
        id: label
        anchors.centerIn: parent
        text: root.text
        textFormat: Text.PlainText
        color: root.textColor
        font.family: root.mono ? Theme.fontMono : Theme.fontSans
        font.pixelSize: Theme.fontCaption
        font.weight: Font.Medium
    }
}
