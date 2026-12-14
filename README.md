# Synoptique (fili-doctor)

The sound of a [Filigrane](https://github.com/filigrane-os/filigrane) computer as a live diagram, from the applications
to the speakers. When something is broken, the faulty link is marked, the cause is said in one plain sentence, and one
button repairs it. Wi-Fi and Bluetooth come next, as diagrams of their own.

Two programs:

- `fili-doctor`: the checks and the actions on the command line. It never loads Qt and runs no daemon: it reads
  `pw-dump`, the runit services and the state of WirePlumber when asked, and changes something only on an action.
- `fili-doctor-window`: the window, opened by `fili-doctor` without a command (or `synoptique`).

## Window

Fixed columns, read left to right: applications, routing, effects, outputs, cards, devices; and below, what records.
A card is level with what feeds it, so the picture is the same every time. A broken link is dashed in red with its word on
it. A card opens its details: what it is, what is wrong with it, and its technical names (PipeWire node, card, route).
Under each card, its action: the repair when something is wrong with it, else what it can do ("Actions…" when there
are several). A right click (or the Menu key) lists everything a card or a service can do; what cannot run now is greyed
with a lock, and its details say why and what would let it run ("Nothing is plugged into the headphones: plug them in
first").

Opening the window changes nothing. While it is open, it follows the sound graph (`pw-dump --monitor`), without polling.
An action that interrupts something (restarting the sound, stopping a process) says so and waits for a confirmation. The
page Actions lists every change made, from the window, Lia or the command line; a change of the default output can be
undone.

Arguments: `--page sound|actions`, `--node ID`, `--menu ID` (what that card can do), `--no-header`, `--no-footer`.

## Command line

    fili-doctor check [--json]                what is wrong (exit 0 healthy, 1 finding, 2 cannot check)
    fili-doctor check --incident              and notify it (fili-incident), with "Repair"
    fili-doctor graph [--json]                the diagram the window draws
    fili-doctor fix FINDING [--yes]           runs the action of a finding (its id or kind, from check)
    fili-doctor undo                          takes back the last change of the default output
    fili-doctor log                           the actions run, and how to undo them
    fili-doctor recent [--json]               the last 7 days of the sound: restarts, wake-ups, changes

The actions themselves (`set-default`, `unmute`, `move-stream`, `restart-sound`, `stop-process`, `set-profile`,
`forget-output`, `remove-output`) are commands too: `fili-doctor help` lists them. Every action is written to
`~/.local/state/filigrane/fili-doctor/actions.log`.

## What it finds

The sound manager stopped or stuck, a second PipeWire or WirePlumber, no default output, a default output that is
virtual, muted or at volume 0, an output that WirePlumber renamed so its effects (the speaker DSP of a MacBook) no longer
load, a stream playing to an output that is gone, a card turned off, a Bluetooth headset left in call quality, a card
held by another program.

## Build

`make dev run` builds and opens the window from the sources; `make check` runs every check; `sudo make install` installs.
Rust, Qt 6 (declarative, SVG) and the kit [`fili-ui`](https://github.com/filigrane-os/fili-ui), pinned in `Cargo.toml`.

## Versions

| Version | Window CPU (idle) | Window RAM |
|---|---:|---:|
| 0.1.0 | 0 % | 184 MB (+ 7 MB for `pw-dump --monitor`) |
