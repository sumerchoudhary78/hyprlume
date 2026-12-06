import QtQuick
import QtQuick.Layouts
import qs.theme

GlassSurface {
    id: root
    required property var feedback
    radius: Theme.radiusPanel
    tintTop: Theme.glassTop
    tint: Theme.glass

    RowLayout {
        anchors.fill: parent
        anchors.margins: Theme.px(13)
        spacing: Theme.px(12)
        Icon { name: root.feedback?.icon || "keyboard"; size: Theme.px(24); color: Theme.atlasCopper }
        ColumnLayout {
            Layout.fillWidth: true
            spacing: Theme.px(5)
            RowLayout {
                Layout.fillWidth: true
                Text {
                    Layout.fillWidth: true
                    text: root.feedback?.title || ""
                    textFormat: Text.PlainText
                    color: Theme.ink
                    font.family: Theme.fontSans
                    font.pixelSize: Theme.fontBody
                    font.weight: Font.Medium
                }
                Text {
                    Layout.maximumWidth: Theme.px(175)
                    text: root.feedback?.detail || ""
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    color: Theme.inkDim
                    font.family: Theme.fontMono
                    font.pixelSize: Theme.fontCaption
                }
            }
            Rectangle {
                Layout.fillWidth: true
                Layout.preferredHeight: Theme.px(4)
                visible: root.feedback?.percent !== null && root.feedback?.percent !== undefined
                radius: height / 2
                color: Theme.field
                border.width: 1
                border.color: Theme.divider
                Rectangle {
                    width: parent.width * (root.feedback?.percent || 0) / 100
                    height: parent.height
                    radius: parent.radius
                    color: Theme.atlasCopper
                }
            }
        }
    }
}
