// Calls: what is wrong first, the portal, then one row each for the camera, the microphone and the screen sharing
// from the driver to the applications that use them.
import QtQuick
import Fili.Doctor
import Fili.UI

Page {
    id: page
    required property var win
    readonly property var report: win.reports.calls

    Verdict {
        win: page.win
        report: page.report
        checkingText: Fili.tr("Checking the calls…")
        unreadText: Fili.tr("The calls could not be read: %1")
        healthyText: Fili.tr("Nothing wrong found for calls.")
    }
    ServiceChips { win: page.win; report: page.report }
    Column {
        width: parent.width
        spacing: FiliTheme.space2
        visible: page.report !== null && !!page.report.diagram
        Heading { text: Fili.tr("From the devices to the call") }
        Chain { win: page.win; diagram: page.report ? page.report.diagram : null }
    }

    // ---- Recently: the processor slowed down, sleep that failed, wake-ups and changes of the last days -----------------
    Recently {
        win: page.win
        moments: page.win.recent && page.win.recent.calls ? page.win.recent.calls : []
        emptyText: Fili.tr("No change to the microphones in the last %1 days.")
        introText: Fili.tr("The changes made by Synoptique to the microphones, in the last %1 days.")
    }
}
