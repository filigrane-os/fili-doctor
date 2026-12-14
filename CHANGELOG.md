# Changelog

## Unreleased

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
