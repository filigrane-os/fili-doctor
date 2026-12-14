// One diagram of the doctor: fixed columns read left to right (what the user uses → the hardware), a card per piece and a
// line per link. The same picture comes back every time: columns never move, and a card sits level with what feeds it
// when there is room. A broken link is drawn in the danger colour, dashed, with its word on it; a link that waits is
// dashed in the secondary colour. Never colour alone: the card and the link carry their word too.
import QtQuick
import Fili.Doctor
import Fili.UI

Item {
    id: dia
    required property var win
    property var diagram: null
    // Columns that have a card, in their fixed order
    readonly property var columns: diagram ? diagram.columns.filter(c => diagram.nodes.some(n => n.column === c.id)) : []
    // The top of a card (its name and state, where the links meet it); a card with an action has its button under it
    readonly property int cardHeight: 52
    readonly property int actionHeight: 30
    function heightOf(n) { return cardHeight + ((n.actions || []).length ? actionHeight : 0); }
    readonly property int gap: FiliTheme.space3
    // Room between two columns for the lines and their words; narrower when six columns must fit the window (Wi-Fi)
    readonly property int lane: columns.length > 5 ? 28 : 40
    // The width the diagram may take; it is wider (and its page scrolls sideways) only when the columns do not fit
    property real availableWidth: width
    readonly property real colWidth: columns.length === 0 ? 0 : Math.max(136, Math.min(240, (availableWidth - lane * (columns.length - 1)) / columns.length))
    // id → {x, y} of every card
    readonly property var place: layout()
    implicitHeight: Object.keys(place).reduce((h, k) => Math.max(h, place[k].y + place[k].h), 0)
    implicitWidth: columns.length * colWidth + Math.max(0, columns.length - 1) * lane

    // Column by column: a card wants the middle of what feeds it, then the cards of a column are pushed down so they never
    // overlap; a card nothing feeds goes under the others, in the order of the report
    function layout() {
        const out = {};
        if (!diagram)
            return out;
        const feeds = {};
        for (const e of diagram.edges)
            (feeds[e.to] = feeds[e.to] || []).push(e.from);
        columns.forEach((c, i) => {
            const cards = diagram.nodes.filter(n => n.column === c.id).map((n, order) => {
                const from = (feeds[n.id] || []).filter(f => out[f] !== undefined);
                const want = from.length ? from.reduce((s, f) => s + out[f].y, 0) / from.length : Infinity;
                return { id: n.id, want: want, order: order, h: dia.heightOf(n) };
            });
            cards.sort((a, b) => a.want === b.want ? a.order - b.order : a.want - b.want);
            let next = 0;
            for (const k of cards) {
                const y = Math.max(next, k.want === Infinity ? next : k.want);
                out[k.id] = { x: i * (colWidth + lane), y: y, h: k.h };
                next = y + k.h + gap;
            }
        });
        return out;
    }
    function stateColor(s) { return s === "error" ? FiliTheme.danger : s === "warning" ? FiliTheme.warning : FiliTheme.textSecondary; }

    // Column titles sit above the diagram, in the same place every time
    Repeater {
        model: dia.columns
        Text {
            required property var modelData
            required property int index
            x: index * (dia.colWidth + dia.lane)
            y: -height - FiliTheme.space2
            width: dia.colWidth
            elide: Text.ElideRight
            text: Fili.tr(modelData.title)
            font.family: FiliTheme.font
            font.pixelSize: FiliTheme.sizeSmall
            font.weight: FiliTheme.weightAccent
            color: FiliTheme.textSecondary
        }
    }

    Canvas {
        id: lines
        anchors.fill: parent
        onPaint: {
            const ctx = getContext("2d");
            ctx.reset();
            if (!dia.diagram)
                return;
            for (const e of dia.diagram.edges) {
                const a = dia.place[e.from], b = dia.place[e.to];
                if (!a || !b)
                    continue;
                const x1 = a.x + dia.colWidth, y1 = a.y + dia.cardHeight / 2, x2 = b.x, y2 = b.y + dia.cardHeight / 2, mid = (x1 + x2) / 2;
                ctx.beginPath();
                ctx.lineWidth = e.state === "error" ? 2 : 1.5;
                ctx.strokeStyle = e.state === "ok" ? FiliTheme.border : dia.stateColor(e.state);
                ctx.setLineDash(e.state === "ok" ? [] : [5, 4]);
                ctx.moveTo(x1, y1);
                ctx.bezierCurveTo(mid, y1, mid, y2, x2, y2);
                ctx.stroke();
                // An arrow head where it arrives
                ctx.setLineDash([]);
                ctx.beginPath();
                ctx.moveTo(x2 - 6, y2 - 4);
                ctx.lineTo(x2, y2);
                ctx.lineTo(x2 - 6, y2 + 4);
                ctx.stroke();
            }
        }
        Connections {
            target: dia
            function onPlaceChanged() { lines.requestPaint(); }
            function onWidthChanged() { lines.requestPaint(); }
        }
        Connections {
            target: FiliTheme
            function onBorderChanged() { lines.requestPaint(); }
        }
    }

    // The word of a link that is not fine, on the line, readable over it
    Repeater {
        model: dia.diagram ? dia.diagram.edges.filter(e => e.word !== "" && dia.place[e.from] && dia.place[e.to]) : []
        Rectangle {
            required property var modelData
            readonly property var a: dia.place[modelData.from]
            readonly property var b: dia.place[modelData.to]
            x: (a.x + dia.colWidth + b.x) / 2 - width / 2
            y: (a.y + b.y + dia.cardHeight) / 2 - height / 2
            width: Math.min(word.implicitWidth + 2 * FiliTheme.space1, dia.lane + dia.colWidth / 2)
            height: word.implicitHeight + 2
            radius: FiliTheme.radiusMark
            color: FiliTheme.background
            Text {
                id: word
                anchors.centerIn: parent
                width: parent.width - 2 * FiliTheme.space1
                horizontalAlignment: Text.AlignHCenter
                elide: Text.ElideRight
                text: Fili.tr(modelData.word)
                font.family: FiliTheme.font
                font.pixelSize: FiliTheme.sizeSmall
                font.weight: FiliTheme.weightAccent
                color: dia.stateColor(modelData.state)
            }
        }
    }

    Repeater {
        model: dia.diagram ? dia.diagram.nodes : []
        NodeCard {
            required property var modelData
            win: dia.win
            node: modelData
            x: dia.place[modelData.id] ? dia.place[modelData.id].x : 0
            y: dia.place[modelData.id] ? dia.place[modelData.id].y : 0
            width: dia.colWidth
            headHeight: dia.cardHeight
            height: dia.heightOf(modelData)
        }
    }
}
