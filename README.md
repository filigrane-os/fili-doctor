# Synoptique (fili-doctor)

The sound, the Wi-Fi, the Bluetooth, the power and heat, the printing and the calls of a [Filigrane](https://github.com/filigrane-os/filigrane) computer as live
diagrams: from the applications to the speakers, from the names to the Wi-Fi card, from a headset to the Bluetooth
controller. When something is broken, the faulty link is marked, the cause is said in one plain sentence, and one button
repairs it.

Two programs:

- `fili-doctor`: the checks and the actions on the command line. It never loads Qt and runs no daemon: it reads
  `pw-dump`, the runit services, the state of WirePlumber, iwd and BlueZ (system bus) when asked, and changes something only on an action.
- `fili-doctor-window`: the window, opened by `fili-doctor` without a command (or `synoptique`).

## Window

Fixed columns, read left to right: applications, routing, effects, outputs, cards, devices; and below, what records.
A card is level with what feeds it, so the picture is the same every time. A broken link is dashed in red with its word on
it. A card opens its details: what it is, what is wrong with it, and its technical names (PipeWire node, card, route).
Under each card, its action: the repair when something is wrong with it, else what it can do ("Actions…" when there
are several). A right click (or the Menu key) lists everything a card or a service can do; what cannot run now is greyed
with a lock, and its details say why and what would let it run ("Nothing is plugged into the headphones: plug them in
first").

The Wi-Fi page reads right to left: Internet, Name resolution, Gateway, Address, Network, Card (with its link speed); the
first broken box is the cause and the boxes to its left only wait. Its tests that send something (one ping of the gateway,
one name looked up, one connection opened to it) run when the page opens and on "Test the Connection". The Bluetooth page:
the sound of a headset (profile, codec, what plays; "plays when connected" when it is not), the devices (kind, battery,
profiles), the controller (how many are connected). The Power & heat page: the charger and the battery, the power limit
against what the processor is made for, the energy preference, the processor (speed, load, the program that keeps it
busy), its temperature and the disk's, the fans (speed, share of their range) and the service that drives them. The
Printing page, one row per printer: the jobs waiting, the queue (ready, printing, stopped, default), the driver, the
connection (network or USB, whether the printer answers) and the printer (its model, ink or toner left), from CUPS's
commands, as the user. The Calls page, from the driver to the applications: the camera (its driver, the device and
whether this account may open it, PipeWire, the applications that film), the microphone (the card, the default input
with its volume, the applications that listen) and the screen sharing (the compositor, the portal's backend, the
portal, the applications that share the screen).

Under each diagram, "Recently" tells the last 7 days: the restarts of the sound guard, the drops of the Wi-Fi and the
networks joined (iwd's log), the devices that connected and the Bluetooth sound that started or broke off (bluetoothd's
and the kernel's logs, the sound guard), the times the processor slowed itself down to cool (Sismographe) and the sleep
that failed (the kernel), the jobs that printed, were canceled or failed (CUPS), the changes to the microphones, the wake-ups after sleep (Sismographe)
and the changes made by Synoptique.

Opening the window changes nothing. While it is open, it follows the sound graph (`pw-dump --monitor`), without polling;
the Wi-Fi, Bluetooth, Power & heat, Printing and Calls pages look again every 5 seconds while the window is in front.
An action that interrupts something (restarting the sound, stopping a process) says so and waits for a confirmation. The
page Actions lists every change made, from the window, Lia or the command line; a change of the default output can be
undone.

Arguments: `--page sound|wifi|bluetooth|power|printing|calls|actions`, `--node ID`, `--menu ID` (what that card can do), `--no-header`, `--no-footer`.

## Command line

    fili-doctor check [DOMAIN] [--json]       what is wrong (exit 0 healthy, 1 finding, 2 cannot check)
    fili-doctor check [DOMAIN] --incident     and notify it (fili-incident), with "Repair"
    fili-doctor graph [DOMAIN] [--json]       the diagram the window draws
    fili-doctor fix FINDING [--yes]           runs the action of a finding (its id or kind, from check)
    fili-doctor undo                          takes back the last change of the default output
    fili-doctor log                           the actions run, and how to undo them
    fili-doctor recent [DOMAIN] [--json]      the last 7 days: restarts, drops, connections, wake-ups, changes

The actions themselves (`set-default`, `unmute`, `move-stream`, `restart-sound`, `stop-process`, `set-profile`,
`forget-output`, `remove-output`; `wifi-connect`, `wifi-reconnect`, `wifi-power`, `wifi-power-save`, `unblock-wifi`,
`restart-iwd`; `bt-connect`, `bt-disconnect`, `bt-reconnect`, `bt-power`, `unblock-bluetooth`, `restart-bluetoothd`;
`power-limit`, `quit-process`, `restart-fans`; `printer-resume`, `printer-accept`, `printer-default`, `printer-test`,
`job-cancel`, `job-release`, `restart-print-service`) are commands too: `fili-doctor help` lists them. DOMAIN is `sound`
(the default), `wifi`, `bluetooth`, `power`, `printing` or `calls`. The actions that run as root (`restart-iwd`,
`restart-bluetoothd`, `restart-fans`, `restart-print-service`: `sudo sv restart`; `power-limit`: `sudo tee` on the RAPL limit, until the next start) need `--yes` and
say the command they run. `quit-process` closes only a program of this user. Every action is written to
`~/.local/state/filigrane/fili-doctor/actions.log`.

## What it finds

The sound manager stopped or stuck, a second PipeWire or WirePlumber, no default output, a default output that is
virtual, muted or at volume 0, an output that WirePlumber renamed so its effects (the speaker DSP of a MacBook) no longer
load, a stream playing to an output that is gone, a card turned off, a Bluetooth headset left in call quality, a card
held by another program.

Wi-Fi: iwd stopped, the radio blocked or switched off, no card, the Wi-Fi off, not connected while a known network is in
range, no address, no gateway, an address left over from another network, a gateway that does not answer, names not
found, names found but no way out to the Internet, no name server, a weak signal, power saving on while a Bluetooth
headset plays.

Bluetooth: bluetoothd stopped, the radio blocked or switched off, no controller, the Bluetooth off, a headset connected
that the sound does not see, Bluetooth sound that broke off in the last hour (from the log of the sound guard), a low
battery.

Power & heat: the processor slowing itself down to cool, a processor close to the temperature where it stops itself or
hot, a power limit above what the processor is made for (the firmware of some Macs sets 100 W on a 28 W chip), a program
that keeps the processor busy while it is hot, the program that drives the fans stopped, fans at their slowest while the
processor is warm, a battery that runs down on the charger or does not charge, a low or worn battery, sleep that failed.

Printing: CUPS stopped or not enabled, no printer or none by default, a queue stopped or refusing jobs, a driver
program not installed, out of paper, jammed, a door open, out of or low on ink or toner, a printer that does not answer
or is not plugged in while jobs wait for it (off with nothing to print is fine), a job held or stuck, Avahi stopped
while a printer found on the network needs it.

Calls: PipeWire not answering, no camera, a camera this account may not open (not in the video group), no microphone,
a default input that is an output's monitor (calls hear the computer), a microphone muted or very low, no portal or no
backend that can share the screen, a backend set in `portals.conf` but not installed, a portal started without knowing
the desktop, no Wayland compositor.

## Build

`make dev run` builds and opens the window from the sources; `make check` runs every check; `sudo make install` installs.
Rust, Qt 6 (declarative, SVG) and the kit [`fili-ui`](https://github.com/filigrane-os/fili-ui), pinned in `Cargo.toml`.

## Versions

| Version | Window CPU (idle) | Window RAM |
|---|---:|---:|
| 0.1.0 | 0 % | 184 MB (+ 7 MB for `pw-dump --monitor`) |
| 0.2.0 | 0 % | 174 MB (+ 7 MB for `pw-dump --monitor`) |
| 0.3.0 | 0 % | 194 MB (+ 7 MB for `pw-dump --monitor`) |
| 0.4.0 | 0 % | 220 MB (+ 7 MB for `pw-dump --monitor`) |
| 0.5.0 | 0 % | 135 MB (+ 7 MB for `pw-dump --monitor`) |
