# Changelog

## Unreleased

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
