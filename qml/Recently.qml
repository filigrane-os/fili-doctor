// "Recently" under a diagram: what happened in the last days, newest first (history.rs), one line a moment with its
// mark, its day and what happened; "Open in Sismographe" when it is installed.
import QtQuick
import Fili.Doctor
import Fili.UI

Column {
    id: band
    required property var win
    property var moments: []
    // "%1" is the number of days
    property string emptyText
    property string introText
    readonly property int days: win.recent ? win.recent.days : 7

    width: parent.width
    spacing: FiliTheme.space2
    visible: win.recent !== null
    Heading { text: Fili.tr("Recently") }
    Text {
        width: parent.width
        wrapMode: Text.Wrap
        text: (band.moments.length === 0 ? band.emptyText : band.introText).replace("%1", band.days)
        font.family: FiliTheme.font
        font.pixelSize: FiliTheme.size
        color: FiliTheme.textSecondary
    }
    Column {
        width: parent.width
        Repeater {
            model: band.moments
            Item {
                id: moment
                required property var modelData
                width: parent.width
                height: Math.max(when.implicitHeight, what.implicitHeight) + 2 * FiliTheme.space1
                FiliIcon {
                    id: mark
                    y: FiliTheme.space1 + 1
                    size: 14
                    name: band.icon(moment.modelData.kind)
                    color: band.tone(moment.modelData.kind)
                }
                Text {
                    id: when
                    x: mark.width + FiliTheme.space2
                    y: FiliTheme.space1
                    width: 120
                    elide: Text.ElideRight
                    text: band.when(moment.modelData.t)
                    font.family: FiliTheme.font
                    font.pixelSize: FiliTheme.size
                    font.features: { "tnum": 1 }
                    color: FiliTheme.textSecondary
                }
                Text {
                    id: what
                    x: when.x + when.width + FiliTheme.space2
                    y: FiliTheme.space1
                    width: parent.width - x
                    wrapMode: Text.Wrap
                    maximumLineCount: 2
                    elide: Text.ElideRight
                    textFormat: Text.PlainText
                    text: band.win.say(moment.modelData.template, moment.modelData.args)
                    font.family: FiliTheme.font
                    font.pixelSize: FiliTheme.size
                    color: FiliTheme.text
                }
            }
        }
    }
    FiliButton {
        visible: !!band.win.recent && band.win.recent.sismographe
        label: Fili.tr("Open in Sismographe")
        onClicked: Fili.openSismographe()
    }

    function icon(kind) {
        switch (kind) {
        case "wake": return "sun";
        case "action": return "history";
        case "drop": case "join": return "wifi";
        case "connect": return "bluetooth";
        case "play": case "break": return "headphones";
        case "throttle": return "thermometer";
        case "sleep-failed": return "moon";
        case "printed": case "failed": return "printer";
        case "canceled": return "x";
        default: return "rotate-cw";
        }
    }
    function tone(kind) {
        if (kind === "crash-loop" || kind === "break" || kind === "failed")
            return FiliTheme.danger;
        if (kind === "restart" || kind === "drop" || kind === "throttle" || kind === "sleep-failed")
            return FiliTheme.warning;
        return FiliTheme.textSecondary;
    }
    // "Today 12:28", "Yesterday 19:35", "Fri 11 Dec 17:36"
    function when(t) {
        const d = new Date(t * 1000);
        const day = new Date(d.getFullYear(), d.getMonth(), d.getDate());
        const now = new Date();
        const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
        const ago = Math.round((today - day) / 86400000);
        const time = Qt.formatTime(d, "HH:mm");
        if (ago === 0)
            return Fili.tr("Today %1").replace("%1", time);
        if (ago === 1)
            return Fili.tr("Yesterday %1").replace("%1", time);
        // The names of the day and month in the language of the window, not of the system: English when it has no catalog
        const english = Fili.tr("Yesterday %1") === "Yesterday %1";
        return Qt.locale(english ? "en_GB" : "").toString(d, "ddd d MMM") + " " + time;
    }
}
