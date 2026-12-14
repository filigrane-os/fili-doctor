// What the doctor changed, newest first, from the window, Lia or the command line alike (the actions log), and the undo
// of the last change that has one.
import QtQuick
import Fili.Doctor
import Fili.UI

Page {
    id: page
    required property var win
    readonly property var entries: win.history

    Column {
        width: parent.width
        spacing: FiliTheme.space2
        Text {
            width: parent.width
            wrapMode: Text.Wrap
            text: page.entries.length === 0 ? Fili.tr("Nothing changed yet. Every action of Synoptique is written here, with the way to undo it.")
                : Fili.tr("Every change made by Synoptique, from this window, Lia or the command line. The newest comes first.")
            font.family: FiliTheme.font
            font.pixelSize: FiliTheme.size
            color: FiliTheme.textSecondary
        }
        Row {
            spacing: FiliTheme.space2
            FiliButton {
                visible: page.win.undoable !== ""
                iconName: "undo"
                label: Fili.tr("Undo the Last Change")
                enabledState: page.win.running === ""
                onClicked: page.win.runAction("undo")
            }
            FiliButton {
                visible: page.entries.length > 0
                label: Fili.tr("Open the Log")
                onClicked: Fili.openPath(page.win.logFile)
            }
        }
    }
    Column {
        width: parent.width
        Repeater {
            model: page.entries
            Item {
                required property var modelData
                width: parent.width
                height: line.height + 2 * FiliTheme.space2
                Column {
                    id: line
                    y: FiliTheme.space2
                    width: parent.width
                    spacing: 2
                    Text {
                        width: parent.width
                        elide: Text.ElideRight
                        textFormat: Text.PlainText
                        text: modelData.time + "   " + modelData.what
                        font.family: FiliTheme.mono
                        font.pixelSize: FiliTheme.sizeSmall
                        color: FiliTheme.textSecondary
                    }
                    Text {
                        width: parent.width
                        wrapMode: Text.Wrap
                        textFormat: Text.PlainText
                        text: modelData.said
                        font.family: FiliTheme.font
                        font.pixelSize: FiliTheme.size
                        color: FiliTheme.text
                    }
                }
                Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: FiliTheme.borderWidth; color: FiliTheme.divider }
            }
        }
    }
}
