// Window of Synoptique (fili-doctor): the sound of this computer as a diagram, from the applications to the speakers, with
// what is broken in plain words and the action that repairs it. The anatomy of every fili-* window (app-window.md of the
// filigrane-ui skill): sidebar (Sound, Actions), detail panel of the chosen piece on the right, footer with the result
// of the last action and its undo. Opening the window changes nothing: an action runs only on a click (src/bridge.rs, the
// same code as `fili-doctor fix`). While open it follows the sound graph (pw-dump --monitor), without polling.
// Shortcuts: Ctrl+1…7 pages, Ctrl+R check again, Ctrl+Z undo, Escape closes the details, Ctrl+B sidebar, Ctrl+W close.
import QtQuick
import QtQuick.Controls.Basic
import Fili.Doctor
import Fili.UI

ApplicationWindow {
    id: win
    // The kit reads the theme through the application's object. Evaluated first: the tokens must be right from the first binding
    readonly property bool kitReady: { FiliHost.backend = Fili; return true; }
    FontLoader { source: "qrc:/qt/qml/Fili/Doctor/fonts/Jost-Variable.ttf" }
    FontLoader { source: "qrc:/qt/qml/Fili/Doctor/fonts/JetBrainsMono-Variable.ttf" }
    FontLoader { source: "qrc:/qt/qml/Fili/Doctor/fonts/FiliIcons.ttf" }
    width: 1280
    height: 760
    minimumWidth: 640
    minimumHeight: 420
    visible: true
    color: FiliTheme.background
    title: "Synoptique"

    Doctor { id: doctor }
    FiliSidebarState { id: sideState; windowWidth: win.width }

    // ---- State ---------------------------------------------------------------------------------------------------
    // The last check of every domain, and the domain on screen (the last diagram looked at, on the Actions page)
    readonly property var reports: ({ sound: JSON.parse(doctor.report), wifi: JSON.parse(doctor.wifi), bluetooth: JSON.parse(doctor.bluetooth), power: JSON.parse(doctor.power), printing: JSON.parse(doctor.printing), calls: JSON.parse(doctor.calls) })
    readonly property var domains: ["sound", "wifi", "bluetooth", "power", "printing", "calls"]
    property string domain: "sound"
    readonly property var report: reports[domain]
    readonly property var history: JSON.parse(doctor.history)
    readonly property string undoable: doctor.undoable
    readonly property var recent: JSON.parse(doctor.recent)
    readonly property string running: doctor.running
    readonly property string logFile: doctor.logFile()
    readonly property var findings: report && report.findings ? report.findings : []
    function findingsOf(d) { const r = reports[d]; return r && r.findings ? r.findings : []; }
    readonly property var allFindings: domains.reduce((all, d) => all.concat(findingsOf(d)), [])
    readonly property var pages: [
        { id: "sound", label: Fili.tr("Sound"), icon: "speaker" },
        { id: "wifi", label: Fili.tr("Wi-Fi"), icon: "wifi" },
        { id: "bluetooth", label: Fili.tr("Bluetooth"), icon: "bluetooth" },
        { id: "power", label: Fili.tr("Power & heat"), icon: "thermometer" },
        { id: "printing", label: Fili.tr("Printing"), icon: "printer" },
        { id: "calls", label: Fili.tr("Calls"), icon: "video" },
        { id: "actions", label: Fili.tr("Actions"), icon: "history" }
    ]
    property string page: "sound"
    // The piece in the detail panel ("" = none)
    property string selectedId: ""
    readonly property var selected: {
        const r = reports[domainOf(selectedId)];
        if (selectedId === "" || !r)
            return null;
        const all = (r.diagram ? r.diagram.nodes : []).concat(r.inputs ? r.inputs.nodes : []);
        return all.find(n => n.id === selectedId) || null;
    }
    // The domain of a card, by the start of its id ("wifi:gateway"); the sound has no prefix of its own
    function domainOf(id) {
        return id.startsWith("wifi:") ? "wifi" : id.startsWith("bt:") ? "bluetooth"
            : id.startsWith("power:") ? "power" : id.startsWith("print:") ? "printing" : id.startsWith("call:") ? "calls" : "sound";
    }
    // The action waiting for its confirmation, and the result of the last one ({ok, label, said})
    property var asking: null
    property var result: null
    readonly property string heading: pages.find(p => p.id === page).label
    property bool showHeader: Fili.header()
    property bool showFooter: Fili.footer()
    property bool windowButtons: Fili.windowButtons()
    property bool attentionOn: Fili.attention()
    property string attentionText: ""
    readonly property bool attending: attentionOn && attentionText !== ""
    readonly property color onAccent: (0.299 * FiliTheme.accentColor.r + 0.587 * FiliTheme.accentColor.g + 0.114 * FiliTheme.accentColor.b) > 0.55 ? "#14181f" : "#ffffff"
    readonly property color tintHover: FiliTheme.alpha(onAccent, 0.2)
    // The footer comes back for an action, its result and its undo
    readonly property bool footerShown: showFooter || attending || running !== "" || result !== null

    // A sentence of the core in the user's language: its template translated, then its %1… filled (from the last, so %10 stays whole)
    function say(template, args) {
        let t = Fili.tr(template || "");
        const a = args || [];
        for (let i = a.length; i >= 1; i--)
            t = t.split("%" + i).join(Fili.tr(String(a[i - 1])));
        return t;
    }
    // The title of a card in the user's language: its words translated, a name kept
    function title(node) {
        if (!node)
            return "";
        return node.title_part ? say(node.title_part.template, node.title_part.args) : Fili.tr(node.title || "");
    }
    // The line under the title of a card, in the user's language: its parts translated one by one
    function subtitle(node) {
        if (node.sub_parts && node.sub_parts.length > 0)
            return node.sub_parts.map(p => say(p.template, p.args)).join(" · ");
        return node.subtitle ? Fili.tr(node.subtitle) : "";
    }
    function select(id) {
        selectedId = selectedId === id ? "" : id;
        if (selectedId !== "")
            page = domainOf(id);
    }
    function setPage(p) { page = p; }
    function check() { doctor.check(); }
    // A click on an action: at once when it interrupts nothing, else after the user read what it interrupts
    function ask(f) {
        if (f)
            askAction(f.action);
    }
    // The same for an action of a card; a greyed one (blocked) never runs
    function askAction(a) {
        if (!a || a.blocked !== "" || running !== "")
            return;
        if (a.interrupts === "" && !a.root)
            go(a);
        else {
            asking = a;
            confirm.open();
        }
    }
    // Hover text of an action: its whole label, then why it cannot run, or what it interrupts
    function actionTip(a) {
        if (!a)
            return "";
        const why = a.blocked !== "" ? say(a.blocked_template, a.blocked_args) : Fili.tr(a.interrupts);
        return say(a.label_template, a.label_args) + (why ? "\n" + why : "");
    }
    // Everything a card or a service can do, as a menu at (x, y) of `item`; the last entry opens the details, which say
    // why a greyed one cannot run
    property var menuActions: []
    property string menuOnOpen: ""
    property string menuNode: ""
    function openActions(item, x, y, actions, nodeId) {
        if (!actions || actions.length === 0)
            return;
        hideTip(item);
        menuActions = actions;
        menuNode = nodeId || "";
        const list = actions.map((a, i) => ({
            id: "a" + i,
            label: say(a.label_template, a.label_args),
            enabled: a.blocked === "" && running === "",
            iconName: a.blocked !== "" ? "lock" : "",
            hint: a.fixes !== "" ? Fili.tr("repair") : ""
        }));
        if (menuNode !== "") {
            list.push({ separator: true });
            list.push({ id: "details", label: actions.some(a => a.blocked !== "") ? Fili.tr("Why Some Are Unavailable…") : Fili.tr("Show the Details") });
        }
        const p = item.mapToItem(actionMenu.parent, x, y);
        actionMenu.open(p.x, p.y, list);
    }
    function show(id) {
        selectedId = id;
        page = domainOf(id);
    }
    function go(a) {
        result = { ok: true, label: say(a.label_template, a.label_args), said: "", undo: false };
        doctor.run(a.verb, JSON.stringify(a.args));
    }
    function checkedText() {
        if (doctor.checking && !report)
            return Fili.tr("Checking…");
        const d = new Date(doctor.checked * 1000);
        return Fili.tr("Checked at %1").replace("%1", d.toLocaleTimeString(Qt.locale(), "HH:mm:ss"));
    }
    function summary() {
        if (page === "actions")
            return history.length === 1 ? Fili.tr("1 change") : Fili.tr("%1 changes").replace("%1", history.length);
        const n = findings.length;
        return (n === 0 ? Fili.tr("Nothing wrong") : n === 1 ? Fili.tr("1 problem") : Fili.tr("%1 problems").replace("%1", n)) + " · " + checkedText();
    }
    function footerText() {
        if (running !== "")
            return Fili.tr("Working: %1…").replace("%1", result ? result.label : running);
        if (result && result.said !== "")
            return result.ok ? Fili.tr("Done: %1").replace("%1", result.label) : Fili.tr("Did not work: %1").replace("%1", result.said);
        return checkedText() + " · " + Fili.tr("follows the changes while open");
    }
    function quit() { Qt.quit(); }
    function attend(text) { attentionText = text || Fili.tr("Needs your attention"); alert(0); }
    function showTip(owner, text) { tooltip.show(owner, { text: text }); }
    function hideTip(owner) { tooltip.hide(owner); }
    function publishContext() {
        doctor.publishContext(JSON.stringify({
            page: page,
            selected: selected ? { id: selected.id, title: selected.title, details: selected.details } : null,
            findings: findings.map(f => ({ id: f.id, text: f.text, action: f.action ? f.action.label : "" }))
        }));
    }

    onActiveChanged: {
        if (active) {
            attentionText = "";
            // A stuck service makes no event: back to the window, check again when the last check is old
            if (Date.now() / 1000 - doctor.checked > 10)
                check();
        }
    }
    onPageChanged: {
        if (domains.indexOf(page) >= 0)
            domain = page;
        // The Wi-Fi page tests the connection when it opens (one ping, one name looked up)
        if (page === "wifi" && !shooting)
            doctor.probe();
        Qt.callLater(publishContext);
    }
    readonly property bool shooting: Qt.application.arguments.indexOf("--shot") >= 0
    // Nothing tells the doctor when the Wi-Fi or the Bluetooth change: their pages look again every 5 seconds while the
    // window is in front
    Timer {
        interval: 5000
        repeat: true
        running: win.active && (win.page === "wifi" || win.page === "bluetooth" || win.page === "power" || win.page === "printing" || win.page === "calls") && !win.shooting
        onTriggered: if (!doctor.checking && win.running === "") doctor.check()
    }
    onSelectedIdChanged: Qt.callLater(publishContext)
    // A card that left the diagram closes its details (once `selected` has followed the new report)
    function dropGone() {
        if (selectedId !== "" && selected === null && report !== null)
            selectedId = "";
    }
    onReportsChanged: {
        Qt.callLater(publishContext);
        Qt.callLater(dropGone);
        const mr = reports[domainOf(menuOnOpen)];
        if (menuOnOpen !== "" && mr && mr.diagram) {
            const id = menuOnOpen, n = mr.diagram.nodes.concat(mr.inputs ? mr.inputs.nodes : []).find(x => x.id === id);
            menuOnOpen = "";
            if (n)
                Qt.callLater(() => openActions(scene, scene.width / 2, scene.height / 3, n.actions, n.id));
        }
    }
    Component.onCompleted: {
        // `--page NAME`, `--node ID`: what the window opens on
        const args = Qt.application.arguments, value = n => { const i = args.indexOf(n); return i >= 0 && i + 1 < args.length ? args[i + 1] : ""; };
        if (pages.some(p => p.id === value("--page")))
            page = value("--page");
        if (value("--node") !== "") {
            selectedId = value("--node");
            page = domainOf(selectedId);
        }
        // `--menu ID`: the list of what a card can do, open once the report is in (to look at it, as --shot does)
        menuOnOpen = value("--menu");
        check();
        if (args.indexOf("--shot") < 0)
            doctor.follow(true);
    }
    Connections {
        target: doctor
        function onFinished(ok, said) {
            win.result = { ok: ok, label: win.result ? win.result.label : "", said: said };
            clearResult.restart();
            if (!ok)
                win.attend(Fili.tr("The action did not work"));
        }
    }
    // The result stays a while in the footer, then the footer goes back to its setting
    Timer { id: clearResult; interval: 15000; onTriggered: win.result = null }
    // `fili-doctor-window --shot FILE [MILLISECONDS]`: draws the window into a PNG and quits (documentation, tests without a screen)
    Timer {
        readonly property var args: Qt.application.arguments
        readonly property int at: args.indexOf("--shot")
        interval: at >= 0 && at + 2 < args.length && Number(args[at + 2]) > 0 ? Number(args[at + 2]) : 2500
        running: at >= 0 && at + 1 < args.length
        onTriggered: scene.grabToImage(r => { r.saveToFile(args[at + 1]); Qt.exit(0); })
    }
    Connections {
        target: Fili
        function onThemeChanged() {
            win.showHeader = Fili.header();
            win.showFooter = Fili.footer();
            win.attentionOn = Fili.attention();
        }
    }

    // ---- Commands: the menu of the fili-bar and the assistant (fili-doctor ctl) ----------------------------------------
    readonly property var actions: ({
        "about": { on: () => true, run: () => about.show() },
        "sound": { on: () => true, run: () => win.setPage("sound") },
        "wifi": { on: () => true, run: () => win.setPage("wifi") },
        "bluetooth": { on: () => true, run: () => win.setPage("bluetooth") },
        "power": { on: () => true, run: () => win.setPage("power") },
        "printing": { on: () => true, run: () => win.setPage("printing") },
        "calls": { on: () => true, run: () => win.setPage("calls") },
        // Checks again with one ping of the gateway and one name looked up
        "test": { on: () => !doctor.checking, run: () => { win.setPage("wifi"); doctor.probe(); } },
        "actions": { on: () => true, run: () => win.setPage("actions") },
        "refresh": { on: () => !doctor.checking, run: () => win.page === "wifi" ? doctor.probe() : win.check() },
        // `fix ID`: the action of a finding, confirmed in the window when it interrupts something
        "fix": { on: () => win.running === "" && win.allFindings.some(f => f.action && f.action.blocked === ""), run: arg => win.ask(win.allFindings.find(f => f.id === arg) || win.findings.find(f => f.action) || win.allFindings.find(f => f.action)) },
        "undo": { on: () => win.running === "" && win.undoable !== "", run: () => { win.result = { ok: true, label: Fili.tr("Undo"), said: "" }; doctor.run("undo", "[]"); } },
        "close-details": { on: () => win.selectedId !== "", run: () => win.selectedId = "" },
        "toggle-sidebar": { on: () => true, run: () => sideState.toggle() },
        "toggle-header": { on: () => true, run: () => win.showHeader = !win.showHeader },
        "toggle-footer": { on: () => true, run: () => win.showFooter = !win.showFooter },
        "attention": { on: () => true, run: () => win.attend("") },
        "attention-clear": { on: () => win.attentionText !== "", run: () => win.attentionText = "" },
        "debug": { on: () => true, run: () => debug.open = !debug.open },
        "toggle-window-buttons": { on: () => true, run: () => { win.windowButtons = !win.windowButtons; Fili.setWindowButtons(win.windowButtons); } },
        "window-actions": { on: () => win.windowButtons, run: () => windowPanel.visible ? windowPanel.close() : windowPanel.open() },
        "close": { on: () => true, run: () => win.quit() }
    })
    function runAction(name, arg) {
        const a = actions[name];
        if (!a)
            return { ok: false, error: "unknown action: " + name + " (fili-doctor ctl actions lists them)" };
        if (!a.on())
            return { ok: false, error: "action disabled now: " + name };
        a.run(arg || "");
        return { ok: true };
    }
    Connections {
        target: Fili
        function onCommand(id, verb, arg) {
            let answer;
            if (verb === "action") {
                const parts = arg.split(" ");
                answer = win.runAction(parts[0], parts.slice(1).join(" "));
            } else if (verb === "actions")
                answer = { ok: true, actions: Object.keys(win.actions).map(n => ({ name: n, enabled: win.actions[n].on() })) };
            else if (verb === "state")
                answer = { ok: true, page: win.page, selected: win.selectedId, checking: doctor.checking, running: win.running, findings: win.allFindings.map(f => f.id), undoable: win.undoable };
            else
                answer = { ok: false, error: "unknown command: " + verb };
            Fili.reply(id, JSON.stringify(answer));
        }
    }

    // ---- Shortcuts -----------------------------------------------------------------------------------------------
    Shortcut { sequence: "Ctrl+W"; onActivated: win.quit() }
    Shortcut { sequence: "Ctrl+Q"; onActivated: win.quit() }
    Shortcut { sequence: "Ctrl+1"; onActivated: win.runAction("sound") }
    Shortcut { sequence: "Ctrl+2"; onActivated: win.runAction("wifi") }
    Shortcut { sequence: "Ctrl+3"; onActivated: win.runAction("bluetooth") }
    Shortcut { sequence: "Ctrl+4"; onActivated: win.runAction("power") }
    Shortcut { sequence: "Ctrl+5"; onActivated: win.runAction("printing") }
    Shortcut { sequence: "Ctrl+6"; onActivated: win.runAction("calls") }
    Shortcut { sequence: "Ctrl+7"; onActivated: win.runAction("actions") }
    Shortcut { sequence: "Ctrl+R"; onActivated: win.runAction("refresh") }
    Shortcut { sequence: "F5"; onActivated: win.runAction("refresh") }
    Shortcut { sequence: "Ctrl+Z"; onActivated: win.runAction("undo") }
    Shortcut { sequence: "Escape"; enabled: !about.visible && !windowPanel.visible && !confirm.visible && !actionMenu.visible; onActivated: win.runAction("close-details") }
    Shortcut { sequence: "Ctrl+B"; onActivated: win.runAction("toggle-sidebar") }
    Shortcut { sequence: "Ctrl+Shift+L"; onActivated: win.runAction("debug") }
    Shortcut { sequence: "Ctrl+Shift+W"; enabled: win.windowButtons; onActivated: win.runAction("window-actions") }

    // Everything that is drawn sits in one item, so that a picture of the window can be taken (--shot)
    Item {
        id: scene
        anchors.fill: parent
        Rectangle { anchors.fill: parent; color: FiliTheme.background; z: -1 }

        // ---- Header ---------------------------------------------------------------------------------------------------
        Rectangle {
            id: toolbar
            width: parent.width
            height: win.showHeader ? FiliTheme.toolbarHeight : 0
            visible: win.showHeader
            color: win.attending ? FiliTheme.accentColor : FiliTheme.background
            MouseArea { anchors.fill: parent; z: -1; enabled: win.attending; onClicked: win.attentionText = "" }
            Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: FiliTheme.borderWidth; color: FiliTheme.divider }
            FiliSidebarToggle {
                id: sidebarButton
                side: sideState
                accented: win.attending
                ink: win.onAccent
                anchors { left: parent.left; leftMargin: FiliTheme.space3; verticalCenter: parent.verticalCenter }
            }
            Column {
                anchors { left: sidebarButton.right; leftMargin: FiliTheme.space3; right: refreshButton.left; rightMargin: FiliTheme.space3; verticalCenter: parent.verticalCenter }
                Text {
                    width: parent.width
                    elide: Text.ElideRight
                    textFormat: Text.PlainText
                    text: win.heading
                    font.family: FiliTheme.font
                    font.pixelSize: FiliTheme.sizeList
                    font.weight: FiliTheme.weightAccent
                    color: win.attending ? win.onAccent : FiliTheme.text
                }
                Text {
                    width: parent.width
                    elide: Text.ElideRight
                    text: win.summary()
                    font.family: FiliTheme.font
                    font.pixelSize: FiliTheme.sizeSmall
                    color: win.attending ? win.onAccent : FiliTheme.textSecondary
                }
            }
            Rectangle {
                id: closeButton
                visible: win.windowButtons
                anchors { right: parent.right; rightMargin: (toolbar.height - height) / 2; verticalCenter: parent.verticalCenter }
                width: 28
                height: 24
                radius: FiliTheme.radiusControl
                color: closeArea.pressed ? FiliTheme.danger : closeArea.containsMouse ? FiliTheme.alpha(FiliTheme.danger, 0.75) : "transparent"
                WindowGlyph { anchors.centerIn: parent; kind: "close"; width: 16; height: 16; color: closeArea.containsMouse ? "#ffffff" : win.attending ? win.onAccent : FiliTheme.text }
                MouseArea { id: closeArea; anchors.fill: parent; hoverEnabled: true; onClicked: win.quit() }
                Accessible.role: Accessible.Button
                Accessible.name: Fili.tr("Close window")
            }
            FiliWindowButton {
                id: windowButton
                visible: win.windowButtons
                panel: windowPanel
                anchors { right: closeButton.left; rightMargin: FiliTheme.space1; verticalCenter: parent.verticalCenter }
                ink: win.attending ? win.onAccent : FiliTheme.text
                hoverColor: win.attending ? win.tintHover : FiliTheme.hoverFill
            }
            FiliLiaButton {
                id: liaButton
                visible: Fili.liaAvailable()
                anchors { right: windowButton.visible ? windowButton.left : parent.right; rightMargin: windowButton.visible ? FiliTheme.space1 : FiliTheme.margin; verticalCenter: parent.verticalCenter }
                ink: win.attending ? win.onAccent : FiliTheme.text
            }
            FiliIconButton {
                id: refreshButton
                anchors { right: liaButton.visible ? liaButton.left : windowButton.visible ? windowButton.left : parent.right; rightMargin: liaButton.visible || windowButton.visible ? FiliTheme.space3 : FiliTheme.margin; verticalCenter: parent.verticalCenter }
                name: "refresh"
                tip: Fili.tr("Check again")
                hint: "Ctrl+R"
                ink: win.attending ? win.onAccent : FiliTheme.text
                onClicked: win.runAction("refresh")
            }
        }

        // ---- Sidebar --------------------------------------------------------------------------------------------------
        component PageRow: FiliSidebarRow {
            required property string pageId
            readonly property var entry: win.pages.find(p => p.id === pageId)
            width: parent.width
            label: entry.label
            iconName: entry.icon
            selected: win.page === pageId
            onClicked: win.setPage(pageId)
        }
        FiliSidebar {
            id: side
            anchors { top: toolbar.bottom; bottom: debug.top; left: parent.left }
            folded: sideState.folded
            FiliSidebarSection {
                width: parent.width
                title: Fili.tr("Diagrams")
                PageRow { pageId: "sound"; count: win.findingsOf("sound").length > 0 ? String(win.findingsOf("sound").length) : "" }
                PageRow { pageId: "wifi"; count: win.findingsOf("wifi").length > 0 ? String(win.findingsOf("wifi").length) : "" }
                PageRow { pageId: "bluetooth"; count: win.findingsOf("bluetooth").length > 0 ? String(win.findingsOf("bluetooth").length) : "" }
                PageRow { pageId: "power"; count: win.findingsOf("power").length > 0 ? String(win.findingsOf("power").length) : "" }
                PageRow { pageId: "printing"; count: win.findingsOf("printing").length > 0 ? String(win.findingsOf("printing").length) : "" }
                PageRow { pageId: "calls"; count: win.findingsOf("calls").length > 0 ? String(win.findingsOf("calls").length) : "" }
            }
            FiliSidebarSection {
                width: parent.width
                title: Fili.tr("History")
                PageRow { pageId: "actions" }
            }
        }

        // ---- Pages ----------------------------------------------------------------------------------------------------
        Item {
            id: pane
            anchors { top: toolbar.bottom; bottom: debug.top; left: side.right; right: details.visible ? details.left : parent.right }
            SoundPage { anchors.fill: parent; win: win; visible: win.page === "sound" }
            WifiPage { anchors.fill: parent; win: win; visible: win.page === "wifi" }
            BluetoothPage { anchors.fill: parent; win: win; visible: win.page === "bluetooth" }
            PowerPage { anchors.fill: parent; win: win; visible: win.page === "power" }
            PrintingPage { anchors.fill: parent; win: win; visible: win.page === "printing" }
            CallsPage { anchors.fill: parent; win: win; visible: win.page === "calls" }
            ActionsPage { anchors.fill: parent; win: win; visible: win.page === "actions" }
        }
        DetailPanel {
            id: details
            visible: win.selected !== null && win.page === win.domainOf(win.selectedId)
            anchors { top: toolbar.bottom; bottom: debug.top; right: parent.right }
            width: Math.min(320, Math.max(240, win.width * 0.28))
            win: win
            node: win.selected
        }

        FiliDebugPanel {
            id: debug
            anchors { bottom: statusbar.top; left: parent.left; right: parent.right }
        }

        // ---- Footer ---------------------------------------------------------------------------------------------------
        Rectangle {
            id: statusbar
            anchors.bottom: parent.bottom
            width: parent.width
            height: win.footerShown ? FiliTheme.statusHeight : 0
            visible: win.footerShown
            color: win.attending ? FiliTheme.accentColor : FiliTheme.backgroundDeep
            Rectangle { width: parent.width; height: FiliTheme.borderWidth; color: FiliTheme.divider }
            MouseArea { anchors.fill: parent; enabled: win.attending; onClicked: win.attentionText = "" }
            FiliSpinner {
                id: spinner
                size: 16
                visible: win.running !== "" || doctor.checking
                anchors { left: parent.left; leftMargin: FiliTheme.margin; verticalCenter: parent.verticalCenter }
            }
            Text {
                anchors { left: spinner.visible ? spinner.right : parent.left; leftMargin: spinner.visible ? FiliTheme.space2 : FiliTheme.margin; right: undoButton.visible ? undoButton.left : parent.right; rightMargin: FiliTheme.space3; verticalCenter: parent.verticalCenter }
                elide: Text.ElideRight
                text: win.attending ? win.attentionText : win.footerText()
                font.family: FiliTheme.font
                font.pixelSize: FiliTheme.sizeSmall
                font.weight: win.attending || (win.result && !win.result.ok) ? FiliTheme.weightAccent : Font.Normal
                color: win.attending ? win.onAccent : win.result && !win.result.ok && win.result.said !== "" ? FiliTheme.danger : FiliTheme.textSecondary
            }
            FiliButton {
                id: undoButton
                visible: win.undoable !== "" && win.running === "" && win.result !== null && win.result.ok && !win.attending
                anchors { right: parent.right; rightMargin: FiliTheme.space3; verticalCenter: parent.verticalCenter; verticalCenterOffset: 1 }
                iconName: "undo"
                label: Fili.tr("Undo")
                onClicked: win.runAction("undo")
            }
        }

        // ---- Confirmation of an action that interrupts something ---------------------------------------------------------
        FiliDialog {
            id: confirm
            title: win.asking ? win.say(win.asking.label_template, win.asking.label_args) : ""
            confirmLabel: win.asking ? win.say(win.asking.label_template, win.asking.label_args) : ""
            cancelLabel: Fili.tr("Cancel")
            onAccepted: { const a = win.asking; win.asking = null; if (a) win.go(a); }
            onRejected: win.asking = null
            Text {
                width: parent.width
                wrapMode: Text.Wrap
                text: win.asking ? Fili.tr(win.asking.interrupts) : ""
                visible: text !== ""
                font.family: FiliTheme.font
                font.pixelSize: FiliTheme.size
                color: FiliTheme.text
            }
            // An action as root says the command it runs
            Text {
                width: parent.width
                wrapMode: Text.Wrap
                text: win.asking && win.asking.root ? Fili.tr("Runs as administrator: %1").replace("%1", win.asking.command) : ""
                visible: text !== ""
                font.family: FiliTheme.font
                font.pixelSize: FiliTheme.sizeSmall
                color: FiliTheme.textSecondary
            }
        }
        FiliWindowPanel {
            id: windowPanel
            anchorRight: width - (toolbar.height - closeButton.height) / 2
            anchorTop: toolbar.height + 1
        }
        FiliAboutCard {
            id: about
            appName: "Synoptique"
            tagline: Fili.tr("The sound, the Wi-Fi, the Bluetooth, the power, the heat, the printing and the calls of this computer as diagrams, and what repairs them")
            iconSource: "qrc:/qt/qml/Fili/Doctor/icons/fili-doctor.svg"
        }
        FiliMenu {
            id: actionMenu
            onActivated: id => {
                if (id === "details")
                    win.show(win.menuNode);
                else
                    win.askAction(win.menuActions[parseInt(id.slice(1))]);
            }
        }
        FiliTooltip { id: tooltip }
    }
}
