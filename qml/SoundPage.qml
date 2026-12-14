// The sound of the computer: what is wrong first (one sentence and one action each), the sound services, then the chain
// of what plays, from the applications to the speakers, and the smaller chain of what records.
import QtQuick
import Fili.Doctor
import Fili.UI

Page {
    id: page
    required property var win
    readonly property var report: win.report
    readonly property var findings: report && report.findings ? report.findings : []

    component Heading: Text {
        width: parent ? parent.width : 0
        elide: Text.ElideRight
        font.family: FiliTheme.font
        font.pixelSize: FiliTheme.sizeList
        font.weight: FiliTheme.weightAccent
        color: FiliTheme.text
    }
    // A diagram, its column titles above it; it scrolls sideways when the window is narrower than its columns
    component Chain: Item {
        id: chain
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
                win: page.win
                diagram: chain.diagram
            }
        }
    }

    // ---- What is wrong ----------------------------------------------------------------------------------------------
    Column {
        width: parent.width
        spacing: FiliTheme.space2
        Row {
            spacing: FiliTheme.space2
            width: parent.width
            FiliIcon {
                id: verdictMark
                anchors.verticalCenter: parent.verticalCenter
                size: 20
                name: page.findings.length === 0 ? "check" : page.findings.some(f => f.state === "error") ? "circle-off" : "triangle"
                color: page.findings.length === 0 ? FiliTheme.success : page.findings.some(f => f.state === "error") ? FiliTheme.danger : FiliTheme.warning
                visible: page.report !== null && !page.report.error
            }
            Text {
                width: parent.width - verdictMark.width - parent.spacing
                anchors.verticalCenter: parent.verticalCenter
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                text: page.report === null ? Fili.tr("Checking the sound…")
                    : page.report.error ? Fili.tr("The sound could not be read: %1").replace("%1", page.report.error)
                    : page.findings.length === 0 ? Fili.tr("Nothing wrong found in the sound.")
                    : page.findings.length === 1 ? Fili.tr("One problem found.")
                    : Fili.tr("%1 problems found. The most serious comes first.").replace("%1", page.findings.length)
                font.family: FiliTheme.font
                font.pixelSize: FiliTheme.sizeTitle
                color: FiliTheme.text
            }
        }
        Repeater {
            model: page.findings
            FindingRow { required property var modelData; width: parent.width; win: page.win; finding: modelData }
        }
    }

    // ---- The services of the sound ------------------------------------------------------------------------------------
    Flow {
        width: parent.width
        spacing: FiliTheme.space2
        visible: page.report !== null && !!page.report.diagram
        Repeater {
            model: page.report && page.report.diagram ? page.report.diagram.services : []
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
                    onClicked: mouse => page.win.openActions(chip, mouse.x, mouse.y, chip.modelData.actions || [], "")
                    onContainsMouseChanged: containsMouse && chip.modelData.pid ? page.win.showTip(chip, Fili.tr("Process %1").replace("%1", chip.modelData.pid)) : page.win.hideTip(chip)
                }
            }
        }
    }

    // ---- What plays, what records -------------------------------------------------------------------------------------
    Column {
        width: parent.width
        spacing: FiliTheme.space2
        visible: page.report !== null && !!page.report.diagram && page.report.diagram.nodes.length > 0
        Heading { text: Fili.tr("What plays") }
        Chain { diagram: page.report ? page.report.diagram : null }
    }
    Column {
        width: parent.width
        spacing: FiliTheme.space2
        visible: page.report !== null && !!page.report.inputs && page.report.inputs.nodes.length > 0
        Heading { text: Fili.tr("What records") }
        Chain { diagram: page.report ? page.report.inputs : null }
    }

    // ---- Recently: what happened to the sound in the last days, newest first --------------------------------------------
    Column {
        id: recently
        readonly property var moments: page.win.recent && page.win.recent.moments ? page.win.recent.moments : []
        width: parent.width
        spacing: FiliTheme.space2
        visible: page.win.recent !== null
        Heading { text: Fili.tr("Recently") }
        Text {
            width: parent.width
            wrapMode: Text.Wrap
            text: recently.moments.length === 0 ? Fili.tr("Nothing happened to the sound in the last %1 days.").replace("%1", page.win.recent ? page.win.recent.days : 7)
                : Fili.tr("Restarts of the sound, wake-ups after sleep and changes made by Synoptique, in the last %1 days.").replace("%1", page.win.recent ? page.win.recent.days : 7)
            font.family: FiliTheme.font
            font.pixelSize: FiliTheme.size
            color: FiliTheme.textSecondary
        }
        Column {
            width: parent.width
            Repeater {
                model: recently.moments
                Item {
                    id: moment
                    required property var modelData
                    width: parent.width
                    height: Math.max(when.implicitHeight, what.implicitHeight) + 2 * FiliTheme.space1
                    FiliIcon {
                        id: mark
                        y: FiliTheme.space1 + 1
                        size: 14
                        name: moment.modelData.kind === "wake" ? "sun" : moment.modelData.kind === "action" ? "history" : "rotate-cw"
                        color: moment.modelData.kind === "crash-loop" ? FiliTheme.danger : moment.modelData.kind === "restart" ? FiliTheme.warning : FiliTheme.textSecondary
                    }
                    Text {
                        id: when
                        x: mark.width + FiliTheme.space2
                        y: FiliTheme.space1
                        width: 120
                        elide: Text.ElideRight
                        text: page.when(moment.modelData.t)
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
                        text: page.win.say(moment.modelData.template, moment.modelData.args)
                        font.family: FiliTheme.font
                        font.pixelSize: FiliTheme.size
                        color: FiliTheme.text
                    }
                }
            }
        }
        FiliButton {
            visible: !!page.win.recent && page.win.recent.sismographe
            label: Fili.tr("Open in Sismographe")
            onClicked: Fili.openSismographe()
        }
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
