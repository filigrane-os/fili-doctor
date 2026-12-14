// A piece of the chain in the diagram: its icon, its plain name, what it is, and its state as a word when it is not fine.
// A click (or Enter) opens its detail panel; the card of a broken piece has a border in the colour of its state.
import QtQuick
import Fili.Doctor
import Fili.UI

Rectangle {
    id: card
    required property var win
    property var node: ({})
    readonly property bool selected: win.selectedId === node.id
    readonly property color stateInk: node.state === "error" ? FiliTheme.danger : node.state === "warning" ? FiliTheme.warning : FiliTheme.textSecondary
    radius: FiliTheme.radiusControl
    color: selected ? FiliTheme.selection : over.containsMouse ? FiliTheme.hoverFill : FiliTheme.surface
    border.width: node.state === "error" || node.state === "warning" || selected ? 2 : FiliTheme.borderWidth
    border.color: node.state === "error" || node.state === "warning" ? stateInk : selected ? FiliTheme.accentColor : FiliTheme.border
    opacity: node.state === "idle" ? 0.75 : 1
    activeFocusOnTab: true
    Keys.onReturnPressed: win.select(node.id)
    Keys.onSpacePressed: win.select(node.id)
    Accessible.role: Accessible.Button
    Accessible.name: node.title + (node.word ? ", " + Fili.tr(node.word) : "")
    FocusRing { target: card }

    FiliIcon {
        id: mark
        anchors { left: parent.left; leftMargin: FiliTheme.space3; verticalCenter: parent.verticalCenter }
        name: card.node.icon || "circle"
        size: 18
        color: card.node.state === "error" || card.node.state === "warning" ? card.stateInk : card.selected ? FiliTheme.accentColor : FiliTheme.textSecondary
    }
    Column {
        anchors { left: mark.right; leftMargin: FiliTheme.space2; right: parent.right; rightMargin: FiliTheme.space2; verticalCenter: parent.verticalCenter }
        spacing: 1
        Text {
            width: parent.width
            elide: Text.ElideRight
            textFormat: Text.PlainText
            text: card.node.title || ""
            font.family: FiliTheme.font
            font.pixelSize: FiliTheme.sizeList
            font.weight: FiliTheme.weightAccent
            color: FiliTheme.text
        }
        Text {
            width: parent.width
            elide: Text.ElideRight
            textFormat: Text.PlainText
            visible: text !== ""
            // The word of the state comes first: it is what the user looks for
            text: [card.node.word ? Fili.tr(card.node.word) : "", card.node.subtitle ? Fili.tr(card.node.subtitle) : ""].filter(t => t !== "").join(" · ")
            font.family: FiliTheme.font
            font.pixelSize: FiliTheme.sizeSmall
            font.weight: card.node.word ? FiliTheme.weightAccent : Font.Normal
            color: card.node.word ? card.stateInk : FiliTheme.textSecondary
        }
    }
    MouseArea {
        id: over
        anchors.fill: parent
        hoverEnabled: true
        onClicked: card.win.select(card.node.id)
        onContainsMouseChanged: containsMouse ? card.win.showTip(card, card.node.title) : card.win.hideTip(card)
    }
}
