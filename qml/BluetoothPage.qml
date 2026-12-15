// The Bluetooth: what is wrong first, the bluetoothd service, then the chain from the sound of a headset (its profile,
// its codec, what plays) through the devices down to the controller.
import QtQuick
import Fili.Doctor
import Fili.UI

Page {
    id: page
    required property var win
    readonly property var report: win.reports.bluetooth

    Verdict {
        win: page.win
        report: page.report
        checkingText: Fili.tr("Checking the Bluetooth…")
        unreadText: Fili.tr("The Bluetooth could not be read: %1")
        healthyText: Fili.tr("Nothing wrong found in the Bluetooth.")
    }
    ServiceChips { win: page.win; report: page.report }
    Column {
        width: parent.width
        spacing: FiliTheme.space2
        visible: page.report !== null && !!page.report.diagram
        Heading { text: Fili.tr("From the sound to the controller") }
        Chain { win: page.win; diagram: page.report ? page.report.diagram : null }
    }

    // ---- Recently: devices connected, sound started or broken off, restarts of the last days ---------------------------
    Recently {
        win: page.win
        moments: page.win.recent && page.win.recent.bluetooth ? page.win.recent.bluetooth : []
        emptyText: Fili.tr("Nothing happened to the Bluetooth in the last %1 days.")
        introText: Fili.tr("Devices that connected or were lost, the reconnection after a wake-up, sound that started or broke off, wake-ups after sleep and changes made by Synoptique, in the last %1 days.")
    }
}
