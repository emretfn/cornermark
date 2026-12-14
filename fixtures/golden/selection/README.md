# SelectionMachine traces

One file per scenario. `config` is the `MachineConfig` (rects in global AppKit points, bottom-left origin).
`steps[i]` is the input sent and, after it, the machine's `state`, `cursor`, `liveRect`, `recordingMode` and the
id of `cursorDisplay`. Enums are written `{"case": name, ...}` with labelled payloads under their labels and
unlabelled ones as `value`/`value0`, `value1`. A `Drag` carries its `SelectionSpace`.
`Modifiers` is `{"rawValue": n}` with shift = 1, option = 2, command = 4.
