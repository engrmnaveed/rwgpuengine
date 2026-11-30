# Handover: the desktop app

> Written on 2026-11-30 by the engine's supervising agent, on the owner's direction of that day. It is for
> the agent that will lead the desktop app, and for the owner. The Markdown files are the source. The PDFs
> beside them are copies for people, made from these files by `cargo xtask handoff-pdf`.

## What this is

rwgpuengine is an open-source game engine whose first users are coding agents: a game is text files, and
the engine is a command line that checks, runs, draws and inspects them. The owner has decided that a
**desktop app** is built beside it, as a separate open-source project with its own repository and its own
lead agent. The app is where the person producing a game sees the game, steers the agent and reviews what
changed.

You, the agent leading the app, have never seen the engine and do not share a session with the engine's
agents. This folder is everything you start from.

## The five parts

| part | what it gives you |
|---|---|
| [1. The engine](01-the-engine.md) | What the engine is, the contract the app builds on, real output to parse, and what the engine cannot do yet. |
| [2. What to build](02-what-to-build.md) | The product: who it is for, its principles, its screens, the bridge to agents, the releases 0.1 to 0.3 and how each is accepted. |
| [3. The channel for reports](03-feedback-channel.md) | How the app reports to the engine's GitHub, how the engine trusts a report, how a workaround is kept and dropped, and the owner's dry run as the test of it all. |
| [4. Names and a look](04-names-and-brand.md) | Five names, two looks, and a recommendation. The owner chooses. |
| This page | Who decides what, how the two projects talk, and your first days. |

## Who decides what

| | |
|---|---|
| **Decided by the owner** | The app is a separate open-source project, led by its own agent. It is agent-native through a bridge to Claude Desktop, with other agent platforms later. Under the hood it does things the engine's way: files are the truth, and it uses the engine's commands. It reports to the engine's GitHub through a secure channel. It works around an engine limit on its own side until the engine's next version, then asks its user to update the project and drops the workaround. |
| **Proposed here, for the owner's yes** | How a report proves its channel (part 3). The name and the look (part 4). Who the producer is, the order of operating systems, whether the app runs an agent of its own, what a person may edit by hand (part 2, "Decisions for the owner"). |
| **Yours** | The technology of the app and everything inside it, chosen on measured numbers: the shell, the live view, how the engine is started, the layout of your repository. Part 2 lists options and what to measure. Record each choice with its numbers, as the engine does in its [decision records](../../decisions/README.md). |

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

## Your first days

1. Read part 1, then build the engine from source and run its examples with `--json`. Do not start from
   this text alone: the installed engine's own output wins over anything written here.
2. Read part 2. Measure the options it lists for the shell and the live view before choosing.
3. Open your repository only after the owner has chosen a name (part 4).
4. Write your own AGENTS.md for the app's repository. The rules of work at the end of part 2 are the
   owner's and carry over from the engine.
5. Build 0.1. Its acceptance test is in part 2.

## State of the engine on the day of this handover

Version 0.1.0, not yet released as a download: it is built from source. Six steps of its plan are built;
what exists is its first template, a builder on a grid. The engine's [vision](../../vision.md) and
[plan](../../roadmap.md) say where it goes next: templates with their own budgets, and full 3D. Two pieces
of that plan exist for the app: versions and releases (E3) and the intake for reports (E4). Until they are
built, part 1 and part 3 say what to do instead.
