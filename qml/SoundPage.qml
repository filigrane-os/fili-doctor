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

    Verdict {
        win: page.win
        report: page.report
        checkingText: Fili.tr("Checking the sound…")
        unreadText: Fili.tr("The sound could not be read: %1")
        healthyText: Fili.tr("Nothing wrong found in the sound.")
    }
    ServiceChips { win: page.win; report: page.report }

    // ---- What plays, what records -------------------------------------------------------------------------------------
    Column {
        width: parent.width
        spacing: FiliTheme.space2
        visible: page.report !== null && !!page.report.diagram && page.report.diagram.nodes.length > 0
        Heading { text: Fili.tr("What plays") }
        Chain { win: page.win; diagram: page.report ? page.report.diagram : null }
    }
    Column {
        width: parent.width
        spacing: FiliTheme.space2
        visible: page.report !== null && !!page.report.inputs && page.report.inputs.nodes.length > 0
        Heading { text: Fili.tr("What records") }
        Chain { win: page.win; diagram: page.report ? page.report.inputs : null }
    }

    // ---- Recently: what happened to the sound in the last days, newest first --------------------------------------------
    Recently {
        win: page.win
        moments: page.win.recent && page.win.recent.moments ? page.win.recent.moments : []
        emptyText: Fili.tr("Nothing happened to the sound in the last %1 days.")
        introText: Fili.tr("Restarts of the sound, wake-ups after sleep and changes made by Synoptique, in the last %1 days.")
    }
}
