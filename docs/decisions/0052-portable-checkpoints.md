# 0052. Portable checkpoints from recorded input

2026-12-20. Accepted for E11.

## Context

A construction edit can evict a car, change a route and change what a household pays at midnight.
Reversing the road tiles alone would leave the accounts and the traffic in a different city.
The [determinism contract](0005-determinism-model.md) lets a fresh session reproduce these effects.

## Decision

Store an ordered [checkpoint header](../reference/formats.md#portable-checkpoints) and the external
inputs needed to reach its frame. Keep full seed and float bits. The game supplies its systems again.
A fingerprint covers project settings, the selected scene and playtest, and prefab files, in path order
with CRLF normalized to LF. Cargo files, unrelated tests and machine paths stay out. The game name
and optional code version must match exactly. Register the game crate's own package version with
`Game::with_version` and bump it when rules change. Without a version bump, replay can only detect
changes that affect state up to the save point.

The runtime loads the same script in a fresh session and replays external input once. The script, game
camera changes and follow rules run in their ordinary step order. A camera gesture can follow the last
step. Verify the world and camera separately, including the follow offset, before replacing live play.
A checksum detects file damage. It cannot establish who produced a file.

Journal lines use single spaces and decimal unsigned integers. Coordinates, zoom and angles use the
raw bits of finite 32-bit floats. Each row begins with the zero-based frame.

- `c view turn zoom pan_x pan_y` applies a camera move. Views 0, 1 and 2 mean keep, iso and perspective.
- `i pressed down taps held` supplies two action masks and two counts, followed by x and y for each tap
  and then each held point. Omit idle steps. Camera moves for that frame come first.
- After all inputs, `s tap` identifies a permanently skipped construction and `r tap` an undone one
  still available for redo. Each tap index is in that frame's combined scripted and live list.

The game consumes both endpoints, checks whether the finishing tap is enabled and marks a successful
edit. Undo suppresses the last such edit and replays to the same frame. Redo restores it. Reject an
edit if a different set of successful strokes would result, for example when a refused stroke would
now succeed. A new successful construction closes the previous redo branch.

## Consequences

Loading or editing costs a replay from frame zero. The [limits](../reference/formats.md#runtime-rules)
bound both bytes and frames. Play continues past them, while a checkpoint fails with E0318.
A future longer game may need independently verified intermediate snapshots.

Format 1 is the first save format. A compatible newer patch can read an earlier save following
[the release policy](0045-versions-and-releases.md). Re-saving after verification migrates the
header. Other engine series, unknown formats and hash-changing patches require the original build.
A failed restore preserves the current game.
