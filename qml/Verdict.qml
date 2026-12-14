// What is wrong: one sentence for the whole domain, then one row per finding (its cause and the action that repairs it)
import QtQuick
import Fili.Doctor
import Fili.UI

Column {
    id: verdict
    required property var win
    property var report: null
    readonly property var findings: report && report.findings ? report.findings : []
    property string checkingText
    property string unreadText
    property string healthyText
    width: parent ? parent.width : 0
    spacing: FiliTheme.space2
    Row {
        spacing: FiliTheme.space2
        width: parent.width
        FiliIcon {
            id: verdictMark
            anchors.verticalCenter: parent.verticalCenter
            size: 20
            name: verdict.findings.length === 0 ? "check" : verdict.findings.some(f => f.state === "error") ? "circle-off" : "triangle"
            color: verdict.findings.length === 0 ? FiliTheme.success : verdict.findings.some(f => f.state === "error") ? FiliTheme.danger : FiliTheme.warning
            visible: verdict.report !== null && !verdict.report.error
        }
        Text {
            width: parent.width - verdictMark.width - parent.spacing
            anchors.verticalCenter: parent.verticalCenter
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            text: verdict.report === null ? verdict.checkingText
                : verdict.report.error ? verdict.unreadText.replace("%1", verdict.report.error)
                : verdict.findings.length === 0 ? verdict.healthyText
                : verdict.findings.length === 1 ? Fili.tr("One problem found.")
                : Fili.tr("%1 problems found. The most serious comes first.").replace("%1", verdict.findings.length)
            font.family: FiliTheme.font
            font.pixelSize: FiliTheme.sizeTitle
            color: FiliTheme.text
        }
    }
    Repeater {
        model: verdict.findings
        FindingRow { required property var modelData; width: parent.width; win: verdict.win; finding: modelData }
    }
}
