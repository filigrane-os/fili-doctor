// The details of the piece chosen in the diagram, beside it: its plain name and state first, the problems found on it with
// their action, then its technical names (PipeWire id, node.name, profile…), which can be selected and copied.
import QtQuick
import Fili.Doctor
import Fili.UI

Rectangle {
    id: panel
    required property var win
    property var node: null
    readonly property var findings: node && win.report ? (win.report.findings || []).filter(f => f.node === node.id) : []
    color: FiliTheme.background
    Rectangle { width: FiliTheme.borderWidth; height: parent.height; color: FiliTheme.divider }

    FiliIconButton {
        id: closer
        anchors { top: parent.top; topMargin: FiliTheme.space2; right: parent.right; rightMargin: FiliTheme.space2 }
        name: "x"
        tip: Fili.tr("Close the details")
        hint: "Esc"
        onClicked: panel.win.select("")
    }
    Flickable {
        id: flick
        anchors { top: parent.top; bottom: parent.bottom; left: parent.left; leftMargin: FiliTheme.borderWidth; right: parent.right }
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        contentWidth: width
        contentHeight: column.height + 2 * FiliTheme.space4
        KineticScroll {}
        Column {
            id: column
            x: FiliTheme.space4
            y: FiliTheme.space4
            width: flick.width - 2 * FiliTheme.space4
            spacing: FiliTheme.space3
            Text {
                width: parent.width - closer.width
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                text: panel.node ? panel.node.title : ""
                font.family: FiliTheme.font
                font.pixelSize: FiliTheme.sizeTitle
                font.weight: FiliTheme.weightAccent
                color: FiliTheme.text
            }
            Text {
                width: parent.width
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                visible: text !== ""
                text: !panel.node ? "" : [panel.node.word ? Fili.tr(panel.node.word) : panel.node.state === "idle" ? Fili.tr("Not in use") : Fili.tr("Works"), panel.node.subtitle ? Fili.tr(panel.node.subtitle) : ""].filter(t => t !== "").join(" · ")
                font.family: FiliTheme.font
                font.pixelSize: FiliTheme.size
                font.weight: FiliTheme.weightAccent
                color: !panel.node ? FiliTheme.text : panel.node.state === "error" ? FiliTheme.danger : panel.node.state === "warning" ? FiliTheme.warning : FiliTheme.textSecondary
            }
            Repeater {
                model: panel.findings
                FindingRow { required property var modelData; width: column.width; win: panel.win; finding: modelData }
            }
            Text {
                visible: panel.node !== null && panel.node.details.length > 0
                text: Fili.tr("Technical names")
                font.family: FiliTheme.font
                font.pixelSize: FiliTheme.sizeSmall
                font.weight: FiliTheme.weightAccent
                color: FiliTheme.textSecondary
            }
            Repeater {
                model: panel.node ? panel.node.details : []
                Column {
                    required property var modelData
                    width: column.width
                    spacing: 1
                    Text {
                        width: parent.width
                        elide: Text.ElideRight
                        text: Fili.tr(modelData[0])
                        font.family: FiliTheme.font
                        font.pixelSize: FiliTheme.sizeSmall
                        color: FiliTheme.textSecondary
                    }
                    TextEdit {
                        width: parent.width
                        readOnly: true
                        selectByMouse: true
                        wrapMode: TextEdit.WrapAnywhere
                        textFormat: TextEdit.PlainText
                        text: modelData[1]
                        font.family: FiliTheme.mono
                        font.pixelSize: FiliTheme.sizeSmall
                        color: FiliTheme.text
                        selectionColor: FiliTheme.selection
                        selectedTextColor: FiliTheme.text
                    }
                }
            }
        }
    }
    FiliScrollBar { flick: flick; anchors { top: parent.top; bottom: parent.bottom; right: parent.right } }
}
