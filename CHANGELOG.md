# Changelog

## 0.6.1

- Menus: one taller than the window scrolls, a submenu without room beside its menu takes its place with a row to go back,
  and the arrow keys skip separators and unavailable entries in submenus too (fili-ui kit v0.46.0).

## 0.6.0

- Themes may bring ornaments ([decor] of the theme file, see the noel theme): snow, a frame and figures around the window, in the sidebar, on dialogs and buttons. A window that is already open takes them, and gives them back, when the theme changes. Nothing changes under a theme without them (fili-ui kit v0.43.1).

## 0.5.0

- Bluetooth "Recently": a device that was lost ("MX Master disconnected for 25 s", or still disconnected) and what the
  reconnection after a wake-up did (several failed tries, or a device that never came back). Filigrane's hooks write
  both to the system log (`fili-bt`, `fili-bt-autoconnect`); the kernel's connections count only before the first line.
- Bluetooth finding: a paired keyboard or mouse that has not come back within 30 minutes of a wake-up (not in the first
  minute), with a button to connect it.

## 0.4.0

- Power & heat as a diagram (Power source → Limits → Processor → Heat → Cooling) from /sys: the charger and the
  battery (charge, health, cycles), the power limit against what the processor is made for, the energy preference, the
  processor's speed and load, the program that keeps it busy, its temperature and the disk's, the fans and the service
  that drives them. Findings: the processor slowing itself down to cool, too hot, a power limit above the chip, a busy
  program while hot, fans stopped or at their slowest while warm, a battery that runs down on the charger, does not
  charge, is low or worn, sleep that failed. Repairs: set the power limit (root, confirmed), quit the busy program,
  restart the fan service (root, confirmed). "Recently": the times the processor slowed down (Sismographe), sleep that
  failed (the kernel), wake-ups and changes. Shortcut Ctrl+4; Actions moves to Ctrl+7.
- Printing as a diagram (Jobs → Queue → Driver → Connection → Printer, one row per printer) from CUPS's commands, as
  the user. Findings: CUPS stopped, no printer or no default, a queue stopped or refusing jobs, a driver program
  missing, the printer's own reasons (paper, jam, door, ink or toner), low ink or toner, a printer that does not answer
  or is unplugged while jobs wait, held and stuck jobs, Avahi stopped. Repairs: resume a queue, let it take jobs, make
  it the default (undoable), print a test page, cancel or release a job, restart CUPS, Avahi or cups-browsed (root,
  confirmed). "Recently": the jobs that printed, were canceled or failed. Shortcut Ctrl+5.
- Calls as a diagram (Driver → Device → Path → Applications: one row for the camera, one for the microphone, one for
  sharing the screen). Findings: PipeWire down, no camera, a camera this account may not open, no microphone, a monitor
  as the default input, a muted or very low microphone, no screen-sharing backend or one set but not installed, a
  portal that does not know the desktop, no compositor. Repairs: turn the microphone on, record from another one,
  restart the sound. "Recently": the changes made to the microphones. Shortcut Ctrl+6.
- Power & heat is "Énergie et chaleur" in French, short enough for the sidebar.
- Card titles and the words under them are translated in the window piece by piece.

## 0.3.0

- "Recently" on the Wi-Fi and Bluetooth pages too: the drops of the Wi-Fi with their reason and how long they lasted, the
  networks joined (iwd's log), the devices that connected, the Bluetooth sound that started or broke off, the restarts of
  bluetoothd, the wake-ups and the changes of each domain; `fili-doctor recent [DOMAIN] [--json]`.
- Wi-Fi: an Internet box (a connection opened to the test name: "names found but no Internet" is now its own finding),
  the link speed on the card, the channel and both speeds in the details of the network, the global IPv6 addresses.
- Bluetooth: the kind of each device beside its battery, its profiles (A2DP, HFP, AVRCP, HID…) and whether it is trusted;
  the controller says how many devices are connected; the Sound column stays for a headset that is not connected.

## 0.2.0

- The Wi-Fi as a diagram (Name resolution → Gateway → Address → Network → Card) from iwd, `ip` and /etc/resolv.conf,
  with one ping of the gateway and one name looked up when asked; repairs: reconnect, connect to a known network, turn
  the Wi-Fi on, restart iwd (root, confirmed); a blocked radio or power saving says the command to run.
- The Bluetooth as a diagram (Sound → Devices → Controller) from BlueZ and the sound graph; repairs: reconnect a device,
  connect, turn the Bluetooth on, switch the profile of a headset, restart bluetoothd (root, confirmed); the Bluetooth
  sound that broke off in the last hour, from the log of the sound guard.
- `check`, `graph` and `--incident` take a domain (`sound`, `wifi`, `bluetooth`); the window has a page for each
  (Ctrl+1, Ctrl+2, Ctrl+3; Actions moves to Ctrl+4), and the confirmation of a root action shows its command.
- Kit fili-ui 0.38.0 (Wi-Fi, globe, router, network, keyboard and mouse icons).

- "Recently" under the diagrams: the restarts of the sound guard, the wake-ups after sleep (Sismographe) and the changes
  made by Synoptique over the last 7 days, with "Open in Sismographe"; `fili-doctor recent [--json]`.
- `fili-doctor check --incident`: what is wrong becomes a notification of `fili-incident`, with "Repair" that opens the
  sound diagram (`shell/incident/fili-doctor.toml`); `fili-audio-guard` runs it after restarting the sound.

## 0.1.0

- The sound as a diagram with fixed columns (applications, routing, effects, outputs, cards, devices; and what records),
  plain names, details of a card with its technical names.
- Findings in one sentence each, the most serious first, with the action that repairs it; a confirmation before an action
  that interrupts something.
- Actions: set the default output, turn its sound on, send a stream to another output, restart the sound service, stop an
  extra process, turn a card on or switch a headset to music quality, forget or remove a stale output; an actions log, and
  undo of a change of the default output.
- Command line: `check`, `graph`, `fix`, `undo`, `log`; the window follows the sound graph while open, without polling.
- Actions on every card: a button under it (its repair, its only action or "Actions…"), a right click with all it can do,
  greyed with the reason and what would let it run.
- Following the graph ignores the programs that only talk to PipeWire (`pw-dump`, `wpctl`): a check no longer starts
  another one, in a loop.
