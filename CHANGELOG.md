# Changelog

## 0.1.0

- The sound as a diagram with fixed columns (applications, routing, effects, outputs, cards, devices; and what records),
  plain names, details of a card with its technical names.
- Findings in one sentence each, the most serious first, with the action that repairs it; a confirmation before an action
  that interrupts something.
- Actions: set the default output, turn its sound on, send a stream to another output, restart the sound service, stop an
  extra process, turn a card on or switch a headset to music quality, forget or remove a stale output; an actions log, and
  undo of a change of the default output.
- Command line: `check`, `graph`, `fix`, `undo`, `log`; the window follows the sound graph while open, without polling.
