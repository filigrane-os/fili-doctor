// Printing: what is wrong first, the print service, then one row per printer from its jobs through the queue
// the driver and the connection to the printer.
import QtQuick
import Fili.Doctor
import Fili.UI

Page {
    id: page
    required property var win
    readonly property var report: win.reports.printing

    Verdict {
        win: page.win
        report: page.report
        checkingText: Fili.tr("Checking the printing…")
        unreadText: Fili.tr("The printing could not be read: %1")
        healthyText: Fili.tr("Nothing wrong found in the printing.")
    }
    ServiceChips { win: page.win; report: page.report }
    Column {
        width: parent.width
        spacing: FiliTheme.space2
        visible: page.report !== null && !!page.report.diagram
        Heading { text: Fili.tr("From a job to the printer") }
        Chain { win: page.win; diagram: page.report ? page.report.diagram : null }
    }

    // ---- Recently: the processor slowed down, sleep that failed, wake-ups and changes of the last days -----------------
    Recently {
        win: page.win
        moments: page.win.recent && page.win.recent.printing ? page.win.recent.printing : []
        emptyText: Fili.tr("Nothing was printed in the last %1 days.")
        introText: Fili.tr("The jobs that printed, were canceled or failed, and the changes made by Synoptique, in the last %1 days.")
    }
}
