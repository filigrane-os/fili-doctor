// The power and the heat: what is wrong first, the services that drive the fans, then the chain from the power source
// through the limits and the processor to the heat and the fans.
import QtQuick
import Fili.Doctor
import Fili.UI

Page {
    id: page
    required property var win
    readonly property var report: win.reports.power

    Verdict {
        win: page.win
        report: page.report
        checkingText: Fili.tr("Checking the power and the heat…")
        unreadText: Fili.tr("The power and the heat could not be read: %1")
        healthyText: Fili.tr("Nothing wrong found in the power and the heat.")
    }
    ServiceChips { win: page.win; report: page.report }
    Column {
        width: parent.width
        spacing: FiliTheme.space2
        visible: page.report !== null && !!page.report.diagram
        Heading { text: Fili.tr("From the power source to the fans") }
        Chain { win: page.win; diagram: page.report ? page.report.diagram : null }
    }

    // ---- Recently: the processor slowed down, sleep that failed, wake-ups and changes of the last days -----------------
    Recently {
        win: page.win
        moments: page.win.recent && page.win.recent.power ? page.win.recent.power : []
        emptyText: Fili.tr("Nothing happened to the power and the heat in the last %1 days.")
        introText: Fili.tr("Times the processor slowed itself down to cool, sleep that failed, wake-ups and changes made by Synoptique, in the last %1 days.")
    }
}
