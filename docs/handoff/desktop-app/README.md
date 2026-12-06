# Handover: the game studio

> Written on 2026-11-30 by the engine's supervising agent, on the owner's direction of that day, and
> rewritten the same day after the owner's second message about the studio. It is for the agent that will
> lead the studio, and for the owner. The Markdown files are the source. The PDFs beside them are copies
> for people, made from these files by `cargo xtask handoff-pdf`.

## What this is

rwgpuengine is an open-source game engine whose first users are coding agents: a game is text files, and
the engine is a command line that checks, runs, draws and inspects them.

The owner has decided that a **game-building studio** is built beside it: a desktop app, a separate
open-source project with its own repository and its own lead agent, **carrying the brand of the owner's
firm, 16X Brains**, as their app DiskUse16x does. The studio is where the person producing a game sees the
game, steers the agent and reviews what changed. Claude Code and Codex are built into it. rwgpuengine is
its first way to build a game, and it is made so that other ways can follow.

You, the agent leading the studio, have never seen the engine and do not share a session with the engine's
agents. This folder is everything you start from.

## The parts

| part | what it gives you |
|---|---|
| [1. The engine](01-the-engine.md) | What the engine is today, the contract the studio builds on, real output to parse, and what the engine cannot do yet. |
| [2. What to build](02-what-to-build.md) | The product: who it is for, its principles, ways to build, the agents built into it, its screens, its releases and how each is accepted. |
| [3. The channel for reports](03-feedback-channel.md) | How the studio reports to the engine's GitHub, how the engine trusts a report, how a workaround is kept and dropped, and the owner's dry run as the test of it all. |
| [4. Name and brand](04-names-and-brand.md) | The 16x family as DiskUse16x set it, names in that family, the mark, the colours, the voice. The owner has chosen the name: GameStudio16x. |
| [5. What the engine will have](05-what-the-engine-will-have.md) | Early notice of what is decided or planned in the engine and not built: templates and their kinds, budgets, releases, game code, full 3D. For each, what the studio should leave room for. |
| This page | Who decides what, how the two projects talk, and your first days. |

## Who decides what

| | |
|---|---|
| **Decided by the owner** | The studio is a separate open-source project, led by its own agent. It is branded with the firm, 16X Brains, in the way of DiskUse16x, and not named after the engine. It is a game-building studio now, and may support other ways to build later. Claude Code and Codex are built into it, each reachable by its command line or through the Claude desktop app. Under the hood it does things the engine's way: files are the truth, and it uses the engine's commands. It reports to the engine's GitHub through a secure channel. It works around an engine limit on its own side until the engine's next version, then asks its user to update the project and drops the workaround. It is told early what the engine plans, so that it can leave room. Its name is GameStudio16x and its licence is Apache-2.0. |
| **Proposed here, for the owner's yes** | How a report proves its channel (part 3). Who the producer is, the order of operating systems, what a person may edit by hand (part 2, "Decisions for the owner"). |
| **Yours** | The technology of the studio and everything inside it, chosen on measured numbers: the shell, the live view, how the engine and the agents are started, the layout of your repository. Part 2 lists options and what to measure. Record each choice with its numbers, as the engine does in its [decision records](../../decisions/README.md). |

## How the two projects talk

- **Through GitHub only.** You read the engine's repository and its releases. You write to it only as
  issues, in the form part 3 describes. You do not push to it and you do not share a session with its
  agents.
- **The engine's command line is the contract.** Never read the engine's internals to learn how to call
  it, and never depend on a file of its build. Ask the installed engine: `rwgpu help --json`, `rwgpu docs`,
  `rwgpu schema`. What those print for a version is the truth for that version.
- **When the contract is not enough, report it.** A missing command, a field you need in some JSON, a
  format that cannot say what your user wants: each is a report, and until it is fixed, a workaround on
  your side that you can remove later.
- **Part 5 is a forecast, not a contract.** It tells you where the engine is going so that your screens
  and your data have room. Build nothing against it until the installed engine offers it.

## Your first days

1. Read part 1, then build the engine from source and run its examples with `--json`. Do not start from
   this text alone: the installed engine's own output wins over anything written here.
2. Read parts 2 and 5 together. Sketch the screens with the areas of part 5 present and empty.
3. Read the repository of DiskUse16x (<https://github.com/engrmnaveed/diskuse16x>): its `Branding/`
   folder, its `PRD.md`, its `AGENTS.md` and its README. It is the firm's pattern for an open-source app
   and part 4 follows it.
4. Measure the options part 2 lists for the shell, the live view and the agents before choosing.
5. The owner has chosen the name: **GameStudio16x**, repository and command `gamestudio16x` (part 4).
   Check the name before anything is published under it; no search has been done.
6. Write your own `PRD.md` and `AGENTS.md` for the studio's repository. The rules of work at the end of
   part 2 are the owner's and carry over from the engine.
7. Build 0.1. Its acceptance test is in part 2.

## State of the engine on the day of this handover

Version 0.1.0, not yet released as a download: it is built from source. Six steps of its plan are built;
what exists is its first template, a builder on a grid. The engine's [vision](../../vision.md) and
[plan](../../roadmap.md) say where it goes next, and part 5 says what that means for the studio. A study of
full 3D was finished on 2026-11-30; its proposal waits for the owner, who asked for more realism than its
pictures show; studies of levels of realism followed, and the owner asked to go beyond the third. Part 5
says what that means for
the studio and changes again with the owner's answers.
