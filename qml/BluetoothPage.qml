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
}
