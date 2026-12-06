import QtQuick
import qs.components
import qs.theme

Item {
    id: root
    required property var backend
    property bool reducedEffects: false
    Rectangle {
        anchors.fill: parent; color: Theme.scrim
        MouseArea { anchors.fill: parent; onClicked: root.backend.send({op:"connectivity",request:{action:"close"}}) }
    }
    ConnectivityPanel {
        transform: PanelEntrance { reducedEffects: root.reducedEffects }
        anchors.centerIn: parent
        width: Math.min(Theme.px(880), root.width - Theme.px(32))
        height: Math.min(Theme.px(574), root.height - Theme.px(28))
        backend: root.backend
        reducedEffects: root.reducedEffects
    }
}
