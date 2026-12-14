// The Wi-Fi: what is wrong first, the iwd service, then the chain from the names (what a page needs first) down to the
// card. The gateway and the names are tested (one ping, one lookup) when the page opens and on "Test the connection".
import QtQuick
import Fili.Doctor
import Fili.UI

Page {
    id: page
    required property var win
    readonly property var report: win.reports.wifi

    Verdict {
        win: page.win
        report: page.report
        checkingText: Fili.tr("Checking the Wi-Fi…")
        unreadText: Fili.tr("The Wi-Fi could not be read: %1")
        healthyText: Fili.tr("Nothing wrong found in the Wi-Fi.")
    }
    // The button follows the chip of iwd
    ServiceChips {
        win: page.win
        report: page.report
        FiliButton {
            label: Fili.tr("Test the Connection")
            onClicked: page.win.runAction("test")
        }
    }
    Column {
        width: parent.width
        spacing: FiliTheme.space2
        visible: page.report !== null && !!page.report.diagram
        Heading { text: Fili.tr("From the names to the card") }
        Chain { win: page.win; diagram: page.report ? page.report.diagram : null }
    }

    // ---- Recently: drops, networks joined, wake-ups and changes of the last days ---------------------------------------
    Recently {
        win: page.win
        moments: page.win.recent && page.win.recent.wifi ? page.win.recent.wifi : []
        emptyText: Fili.tr("Nothing happened to the Wi-Fi in the last %1 days.")
        introText: Fili.tr("Drops of the Wi-Fi, networks joined, wake-ups after sleep and changes made by Synoptique, in the last %1 days.")
    }
}
