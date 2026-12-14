// A problem found: the cause in one sentence and the action that repairs it. A click on the sentence shows the piece in
// the diagram and its details; the button runs the action (asking first when it interrupts something).
import QtQuick
import Fili.Doctor
import Fili.UI

Rectangle {
    id: row
    required property var win
    property var finding: ({})
    readonly property bool error: finding.state === "error"
    implicitHeight: body.implicitHeight + 2 * FiliTheme.space2
    radius: FiliTheme.radiusControl
    color: over.containsMouse ? FiliTheme.hoverFill : "transparent"
    activeFocusOnTab: true
    Keys.onReturnPressed: if (finding.node) win.select(finding.node)
    FocusRing { target: row }

    FiliIcon {
        id: mark
        x: FiliTheme.space2
        y: FiliTheme.space2 + 1
        name: row.error ? "circle-off" : "triangle"
        color: row.error ? FiliTheme.danger : FiliTheme.warning
    }
    MouseArea {
        id: over
        anchors.fill: parent
        hoverEnabled: true
        enabled: (row.finding.node || "") !== ""
        onClicked: row.win.select(row.finding.node)
    }
    Column {
        id: body
        anchors { left: mark.right; leftMargin: FiliTheme.space2; right: parent.right; rightMargin: FiliTheme.space3; top: parent.top; topMargin: FiliTheme.space2 }
        spacing: 2
        Text {
            width: parent.width
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            text: row.win.say(row.finding.template, row.finding.args)
            font.family: FiliTheme.font
            font.pixelSize: FiliTheme.size
            color: FiliTheme.text
        }
        Text {
            width: parent.width
            wrapMode: Text.Wrap
            visible: !!row.finding.action && row.finding.action.interrupts !== ""
            text: row.finding.action ? Fili.tr(row.finding.action.interrupts) : ""
            font.family: FiliTheme.font
            font.pixelSize: FiliTheme.sizeSmall
            color: FiliTheme.textSecondary
        }
        // Under the sentence, at its own width: a long label ("Send Google Chrome to …") never runs out of the row
        Item { width: 1; height: FiliTheme.space1; visible: fix.visible }
        FiliButton {
            id: fix
            visible: !!row.finding.action
            primary: true
            label: row.finding.action ? row.win.say(row.finding.action.label_template, row.finding.action.label_args) : ""
            enabledState: row.win.running === ""
            onClicked: row.win.ask(row.finding)
        }
    }
}
