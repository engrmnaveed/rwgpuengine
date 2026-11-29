# ADR 0032: The texts no page shows leave the web builds

- Status: accepted and built, 2026-11-30 (step 6 of the [3D proposal](../proposals/3d-architecture.md),
  piece 4, before the game: the web module was at 753,353 of its 800,000 bytes and step 7 needs room)
- Decided by: the piece's brief (the comparison below, measured by the supervisor; `wasm-opt` not taken;
  no Cargo feature unless one is needed) and this piece's own measurements on the same build.
  Nothing an agent or a page sees changed: no diagnostic, state hash, image hash or loader record; no
  budget limit moved.
- Builds on: [ADR 0017](0017-web-profile-and-budgets.md) (the web profile),
  [ADR 0009](0009-stable-diagnostics.md) (every code has an explanation), [ADR 0003](0003-toml-and-schema-registry.md)
  (one registry of formats, with a doc for each key), [ADR 0027](0027-events-at-scale-and-limits-on-work.md)
  (the table of limits), [ADR 0024](0024-web-player-on-webgpu.md) (the players' web download).

## Context

Four kinds of text are written for the `rwgpu` command alone: each code's explanation (`rwgpu explain
E0103`), each table's doc and each key's doc (the generated reference, `rwgpu explain entity`, the JSON
schemas for editors), each limit's doc (the reference's table of limits) and each event kind's doc
(`rwgpu explain events`). They were in the web modules too, because the tables that hold them are read by
the loader (a code's title, a key's type, a limit's number): the linker cannot drop one field of a table
it keeps. No file in `web/` or `players/` reads them. One of them is read outside the command: the hint
of a missing required key says the key's doc, and the loader's oracle pins that hint.

## Decision

**In a wasm build those texts are empty**, through one function in `rwgpuengine_core`:

```rust
pub const fn cli_text(text: &'static str) -> &'static str {
    if cfg!(target_arch = "wasm32") { "" } else { text }
}
```

It is evaluated where the constant is made (the `codes!` macro's `explain`, `opt`'s `doc`, each `Spec`'s
`doc`, each `Limit`'s `doc`), so the text never reaches the module. A **required** key keeps its doc in
every build (`req` does not call it). The event kinds' docs (`EVENT_DOCS`) were not in the module: only
the command reads that table, and the linker already left it out.

**`cargo xtask budgets` checks it stays so** (`xtask/src/cli_texts.rs`): it looks for every one of those
texts of 24 bytes or more (245 of them) in the built web module and fails if one is there, naming it; one
pass over the module, 0.4 s in a debug build. `cargo xtask gpu` checks the players' module the same way.
Before this change 238 of the 245 were found in the module; after it, none.

No Cargo feature: `cfg!(target_arch = "wasm32")` is the web build, and a native build that wanted the
texts gone (none does) would have to turn a feature on in every crate that holds them.

## Measured

Plain `cargo build -p rwgpuengine_web --target wasm32-unknown-unknown --profile web`, raw bytes, then
`gzip -9`. The supervisor's, on the commit before piece 6.3's last fixes:

| | raw | gzip |
|---|---|---|
| as it is | 752,640 | 277,078 |
| the codes' long explanations empty | 712,128 | 263,156 |
| and the fields' docs empty | 698,088 | 257,226 |
| `wasm-opt -Oz` on the module as built | 638,076 | 274,837 |

This piece's, on `ed3067c` (pieces 6.1 to 6.3 merged), each row adding to the one before; built as it is
built now:

| | raw | gzip | saved (raw) |
|---|---|---|---|
| as it is | 754,801 | 277,787 | |
| the codes' explanations empty | 714,097 | 263,897 | 40,704 |
| the optional keys' docs empty (required keys keep theirs) | 701,017 | 258,423 | 13,080 |
| the tables' docs empty (`Spec::doc`) | 693,489 | 255,161 | 7,528 |
| the limits' docs empty (`Limit::doc`) | 691,697 | 253,999 | 1,792 |
| the event kinds' docs | — | — | 0: not in the module |

In all, the web module is **63,104 bytes smaller (8.4 %), 23,788 gzipped**. As `cargo xtask budgets`
builds it (paths remapped, [ADR 0023](0023-release-builds-without-local-paths.md)) it is 690,249 bytes of
800,000; piece 6.3 left it at 753,353.

The players' web download (the four files of `cargo xtask web-player`, the budget row
`players.web_download_bytes`) went from **889,568 to 848,376 bytes** (`gzip -9`: 344,341 to 328,298); its
module from 785,102 to 743,910. An exported River Town folder is 871,646 bytes. It shrinks by 41,192
bytes, not 63,104: it is built by its own workspace and profile (ADR 0024); why the difference is that
size was not looked into.

`wasm-opt -Oz` saves a tenth raw but almost nothing once a host compresses (277,078 → 274,837), and it is
a tool every machine and CI job would need: not taken.

## Found, not taken

The table of codes, slugs and titles is in the module twice (runs of 2,262 and 1,948 bytes): `codes!`
makes constants, and a constant is copied where it is used. Titles are shown with diagnostics, so they
stay; making the codes statics would save about 2 KB. Not done here: it changes no text, and nothing
needs the room yet.

## Revisit when

- A page shows a code's explanation or a key's doc (a help panel in the web player): that text then
  stops going through `cli_text`, and the check's list loses it.
- The module nears its limit again: the duplicated table of codes above, then the loader's own messages.
