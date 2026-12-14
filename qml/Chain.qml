// A diagram, its column titles above it; it scrolls sideways when the window is narrower than its columns
import QtQuick
import Fili.Doctor
import Fili.UI

Item {
    id: chain
    required property var win
    property var diagram: null
    width: parent ? parent.width : 0
    height: d.implicitHeight + titles
    readonly property int titles: 24
    Flickable {
        id: side
        anchors.fill: parent
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        flickableDirection: Flickable.HorizontalFlick
        contentWidth: Math.max(width, d.implicitWidth)
        contentHeight: height
        interactive: contentWidth > width
        Diagram {
            id: d
            y: chain.titles
            availableWidth: side.width
            width: implicitWidth
            height: implicitHeight
            win: chain.win
            diagram: chain.diagram
        }
    }
}
