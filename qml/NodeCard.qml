// A piece of the chain in the diagram: its icon, its plain name, what it is, and its state as a word when it is not fine.
// A click (or Enter) opens its detail panel; the card of a broken piece has a border in the colour of its state.
// Under it, its action: the repair when something is wrong, else the first thing it can do; the arrow beside it and a
// right click (or the Menu key) list everything it can do, greyed with a lock when it cannot run now (the detail panel
// says why and what would let it run).
import QtQuick
import Fili.Doctor
import Fili.UI

Rectangle {
    id: card
    required property var win
    property var node: ({})
    // Height of the top (icon, name, state): the links of the diagram meet the card in its middle
    property int headHeight: 52
    readonly property var actions: node.actions || []
    // The button: the repair when something is wrong; else its one action (greyed with why on hover when it cannot run),
    // or "Actions…" for the list when it has several (no card guesses which of its profiles the user wants)
    readonly property var repair: actions.find(a => a.fixes !== "" && a.blocked === "") || null
    readonly property var first: repair || (actions.length === 1 ? actions[0] : null)
    readonly property bool listOnly: first === null && actions.length > 1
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
    Keys.onMenuPressed: if (actions.length) win.openActions(card, FiliTheme.space3, headHeight, actions, node.id)
    Accessible.role: Accessible.Button
    Accessible.name: node.title + (node.word ? ", " + Fili.tr(node.word) : "")
    FocusRing { target: card }

    FiliIcon {
        id: mark
        anchors { left: parent.left; leftMargin: FiliTheme.space3; verticalCenter: head.verticalCenter }
        name: card.node.icon || "circle"
        size: 18
        color: card.node.state === "error" || card.node.state === "warning" ? card.stateInk : card.selected ? FiliTheme.accentColor : FiliTheme.textSecondary
    }
    Item { id: head; width: parent.width; height: card.headHeight }
    Column {
        anchors { left: mark.right; leftMargin: FiliTheme.space2; right: parent.right; rightMargin: FiliTheme.space2; verticalCenter: head.verticalCenter }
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
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        onClicked: mouse => {
            if (mouse.button === Qt.RightButton)
                card.win.openActions(card, mouse.x, mouse.y, card.actions, card.node.id);
            else
                card.win.select(card.node.id);
        }
        onContainsMouseChanged: containsMouse ? card.win.showTip(card, card.node.title) : card.win.hideTip(card)
    }

    // ---- Its action, under a line --------------------------------------------------------------------------------------
    Rectangle {
        visible: card.actions.length > 0
        y: card.headHeight
        x: FiliTheme.borderWidth
        width: parent.width - 2 * FiliTheme.borderWidth
        height: FiliTheme.borderWidth
        color: FiliTheme.divider
    }
    FiliButton {
        id: act
        visible: card.actions.length > 0
        anchors { left: parent.left; leftMargin: FiliTheme.space1; right: more.visible ? more.left : parent.right; rightMargin: FiliTheme.space1 }
        y: card.headHeight + (card.height - card.headHeight - height) / 2
        // A repair in the accent, outlined; what is only offered in plain text
        primary: card.first !== null && card.first.fixes !== ""
        iconName: card.first !== null && card.first.blocked !== "" ? "lock" : ""
        label: card.listOnly ? Fili.tr("Actions…") : card.first ? card.win.say(card.first.label_template, card.first.label_args) : ""
        enabledState: card.listOnly || (card.first !== null && card.first.blocked === "" && card.win.running === "")
        onClicked: card.listOnly ? card.win.openActions(act, 0, act.height, card.actions, card.node.id) : card.win.askAction(card.first)
        // Greyed, it still says why on hover: the button takes no click, this handler still sees the pointer
        HoverHandler {
            onHoveredChanged: hovered && !card.listOnly ? card.win.showTip(act, card.win.actionTip(card.first)) : card.win.hideTip(act)
        }
    }
    FiliIconButton {
        id: more
        visible: !card.listOnly && card.actions.length > 1
        anchors { right: parent.right; rightMargin: FiliTheme.space1; verticalCenter: act.verticalCenter }
        name: "chevron-down"
        iconSize: 14
        tip: Fili.tr("All it can do")
        onClicked: card.win.openActions(more, 0, more.height, card.actions, card.node.id)
    }
}
