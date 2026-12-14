// The services of a domain as chips (PipeWire, WirePlumber; iwd; bluetoothd): their state in a word, and what they can
// do on a click
import QtQuick
import Fili.Doctor
import Fili.UI

Flow {
    id: band
    required property var win
    property var report: null
    width: parent ? parent.width : 0
    spacing: FiliTheme.space2
    visible: band.report !== null && !!band.report.diagram
    Repeater {
        model: band.report && band.report.diagram ? band.report.diagram.services : []
        Rectangle {
            id: chip
            required property var modelData
            readonly property color ink: modelData.state === "error" ? FiliTheme.danger : modelData.state === "warning" ? FiliTheme.warning : FiliTheme.textSecondary
            width: chipRow.implicitWidth + 2 * FiliTheme.space3
            height: 28
            radius: FiliTheme.radiusControl
            color: FiliTheme.surface
            border.width: modelData.state === "error" || modelData.state === "warning" ? 2 : FiliTheme.borderWidth
            border.color: modelData.state === "error" || modelData.state === "warning" ? ink : FiliTheme.border
            Row {
                id: chipRow
                anchors.centerIn: parent
                spacing: FiliTheme.space2
                Text { text: chip.modelData.name; font.family: FiliTheme.mono; font.pixelSize: FiliTheme.sizeSmall; color: FiliTheme.text; anchors.verticalCenter: parent.verticalCenter }
                Text { text: Fili.tr(chip.modelData.word); font.family: FiliTheme.font; font.pixelSize: FiliTheme.sizeSmall; font.weight: FiliTheme.weightAccent; color: chip.ink; anchors.verticalCenter: parent.verticalCenter }
            }
            // A click or a right click lists what the service can do (restart WirePlumber, stop the extra one)
            MouseArea {
                anchors.fill: parent
                hoverEnabled: true
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                cursorShape: (chip.modelData.actions || []).length ? Qt.PointingHandCursor : Qt.ArrowCursor
                onClicked: mouse => band.win.openActions(chip, mouse.x, mouse.y, chip.modelData.actions || [], "")
                onContainsMouseChanged: containsMouse && chip.modelData.pid ? band.win.showTip(chip, Fili.tr("Process %1").replace("%1", chip.modelData.pid)) : band.win.hideTip(chip)
            }
        }
    }
}
