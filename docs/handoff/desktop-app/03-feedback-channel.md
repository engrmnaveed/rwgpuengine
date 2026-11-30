# Part 3. The channel for reports

> How real work in the studio improves the engine. rwgpuengine is the studio's first way to build a game;
> this channel is that way's. Another way to build would bring a channel of its own. The loop is the owner's decision of 2026-11-30. The
> mechanism below is the engine side's proposal; the part marked "for the owner" needs their yes. Version
> numbers such as 0.8.1 are the owner's example, not today's versions.

## The loop, as the owner described it

| # | who | what happens |
|---|---|---|
| 1 | the studio 0.2, on engine 0.8.1 | Its user asks for something. The engine cannot do it, or does it wrongly. |
| 2 | the studio | Writes a report with the smallest project that shows the problem. The user reads it and approves. |
| 3 | the studio | Files it as an issue on the engine's GitHub, tagged so that the engine's agents know what kind of work it is, and signed so that they know which channel it came through. |
| 4 | the studio | Does not wait. It serves its user with a workaround on its own side, marked so that it can be found and removed. |
| 5 | the engine's intake | Checks the report's form and channel, then reproduces it with engine 0.8.1 in a sandbox. |
| 6 | the engine | An agent picks the accepted issue and fixes it through a pull request. Version 0.8.2 is released; its notes name the issue. |
| 7 | the studio | Notices 0.8.2: at start, on a new project, or by asking once an hour. |
| 8 | the studio | Tells the user what 0.8.2 fixes for this project and asks whether to update. |
| 9 | the studio, on a yes | Moves the project to 0.8.2, proves that it still works, removes the workaround, proves it again. |

## What "secure" has to mean here

The engine's repository is public. Four things can go wrong, and the design must hold against each.

1. **A forged report.** Anyone can type an issue that says it came from the studio.
2. **A report that gives orders.** The text of an issue reaches an agent that can change code. Text written
   by a stranger must never be read as an instruction.
3. **A flood.** Many reports, or the same one many times.
4. **A leak.** A report that carries something private from the user's machine or project.

The answers, in the same order: the channel is proved by something text cannot fake; every report is
reproduced before anyone works on it, and work is steered by labels that only trusted people can set; one
fault makes one issue; and the user sees the exact text before it leaves.

## The report

### When to write one

- **A bug**: the engine does something its own reference says it does not.
- **A limit**: the engine cannot express what the user needs, and a workaround exists or does not.
- **A feature**: the user needs something no part of the engine is near.

Not a report: a mistake in the user's project (that is a diagnostic to show), or a wish of the studio's own
that no user has met.

### One fault, one issue

Before filing, the studio computes a fingerprint: a SHA-256 over the kind, the engine's minor version, the
sorted diagnostic codes and the command, with the paths removed. It searches the engine's open issues for
that fingerprint. If one exists, the studio adds one line to it ("seen again: studio 0.2.0, engine 0.8.1") and
links its workaround to that issue. It files nothing new.

### What it contains

The body of the issue is one block that a program reads, followed by the files of the small project. Free
text for people comes last and is never read by a program.

````markdown
```toml rwgpu-report
[report]
schema = 1
kind = "limit"                    # "bug", "limit" or "feature"
title = "A `when` cannot say 'not equal'"
need = "A button that works for every tool except the one already chosen."
engine = "0.8.1"
studio = "0.2.0"
system = "macos-aarch64"
template = "grid-builder"
codes = []                        # diagnostic or limit codes the engine printed, if any
fingerprint = "sha256:6f1c..."

[repro]
command = "rwgpu test . --json"
expected = "One connection covers the other nine tools."
actual = "Nine near-identical connections are needed."

[workaround]
used = true
summary = "One connection per other tool."

[channel]
installation = "ed25519:..."      # this installation's public key
signature = "..."                 # over this block and the files below
```

```toml file=rwgpu.toml
...
```

```toml file=scenes/main.toml
...
```
````

Rules for the small project:

- It is made for the report. It is never the user's game. It holds only what is needed to show the fault.
- It passes or fails by one command, named in `repro.command`, on the engine version named in `engine`.
- The whole body stays under 60,000 characters. A fault that needs more is described, and the files are
  offered on request.

### What the user sees first

The exact body, as it will be filed, with one button to send and one to cancel. The studio sends nothing that
was not on that screen.

## Labels: how the engine's agents know what to do

| label | meaning | set by |
|---|---|---|
| `from:studio` | Filed through the studio's channel | the intake, after it has checked the channel |
| `kind:bug`, `kind:limit`, `kind:feature` | What kind of work | the studio's form; the intake corrects it |
| `engine:0.8.1` | The version the report names | the intake |
| `area:data`, `area:sim`, `area:render`, `area:cli`, `area:players`, `area:docs` | Where in the engine | the intake |
| `state:reproduced` | The sandbox run showed what the report says | the intake only |
| `state:needs-info` | It did not reproduce, or the form is wrong | the intake only |
| `state:accepted` | An agent may work on it | the owner or the supervising agent only |
| `state:declined` | It will not be done, with a reason | the owner or the supervising agent only |
| `state:in-progress` | An agent has taken it; a pull request is linked | the agent that took it |
| `fixed-in:0.8.2` | The release that carries the fix | the release step |

An issue form can attach labels for anyone who uses it. So a label proves nothing by being there. The
engine's agents read **who set it** from the issue's events, and act only on `state:accepted` set by an
account with write access to the repository.

The owner may hand a class of work to a rule, for example "a reproduced `kind:bug` that came through the
channel is accepted". That rule is the owner's to give and to take back.

## How a report proves its channel (for the owner, Q22)

**Recommended: three layers.**

1. **A GitHub App of the project files the issue.** The user signs in to GitHub once from the studio with the
   device flow, which needs no secret inside the studio. The studio then files the issue for that user through
   the project's GitHub App. GitHub itself records on the issue that it was made through that App (the
   field `performed_via_github_app` of its API). Text in a body cannot produce that field. The intake reads
   it from the API and only then sets `from:studio`.
2. **The installation signs the report.** On first start the studio makes an Ed25519 key pair and keeps the
   private key in the system's keychain. Each report carries the public key and a signature over the block
   and the files. This does two small things: the intake sees when a body was changed after filing, and
   reports from one installation can be recognised without knowing who the person is.
3. **Reproduce before trust.** The intake runs `repro.command` on the files, with the engine version the
   report names, in a sandbox: an empty folder, no network, a time limit. The engine already bounds the
   work of a step and the size of a project, so a hostile file ends with a diagnostic, not a hang. Only a
   report that shows what it claims gets `state:reproduced`.

What the layers do not prove: that the person behind a report is honest. Someone can sign in by hand and
file anything through the App. That is why the third layer exists, why acceptance is a label set by a
trusted account, and why a fix is a pull request that passes the engine's gate and is reviewed like any
other.

**Considered and not recommended:**

| option | why not |
|---|---|
| A relay server that receives reports and files them as a bot | Stronger: it can check a report before it is public. It needs a server, someone to run it, and a secret to guard. Worth it when the reports are many. |
| A secret key inside the studio that signs reports | The studio is open source. Any key in it can be taken out and used by anyone. |
| Trusting a label or a line of text that says "from the studio" | Anyone can add both. |

**What the owner would set up** (actions on their GitHub account, so they are the owner's to take):

- A GitHub App for the project with one permission, reading and writing issues, installed on the engine's
  repository only, with the device flow switched on.
- The labels of the table above.
- Who may set `state:accepted`.

Check each of these against GitHub's current documentation when building; this page was written from the
engine side without building it.

## The engine's side

Built as pieces E3 and E4 of the engine's [plan](../../roadmap.md).

- **The intake** runs when an issue is opened or edited. It parses the block, checks the channel, checks
  the fingerprint against open issues, reproduces, and sets labels. It never follows a link and never does
  what the text asks. A report it cannot parse gets `state:needs-info` and a comment that says which line
  is wrong.
- **Picking.** An engine agent takes the oldest issue that has `state:accepted` and not
  `state:in-progress`. It works from the block and the files. The free text is for people.
- **The fix** is a pull request that names the issue, with the report's small project added to the engine's
  tests so that the fault cannot come back.
- **The release** carries notes a program can read, beside the notes for people:

```toml
version = "0.8.2"
fixes = [123]                     # issue numbers
adds = ["`ne` in a `when`"]
changes_state_hashes = false      # true when a fix changes what an existing game does
migrations = []                   # steps for files of an older version, if a format changed
```

- **The closing comment** on the issue says the version, what changed, and how to replace a workaround.

What a version number promises: within one minor version (0.8.x), a project that passed `check` and its
playtests keeps passing with the same state hashes, unless the notes say `changes_state_hashes = true` and
name the fix. A new minor version may change a file format and then ships a migration.

## The studio's side

### A workaround that can be found again

When the studio, or the agent working through it, goes around a limit, it records that in a file of the studio
inside the project, outside the engine's files (for example `.gamestudio16x/workarounds.toml`):

```toml
[[workaround]]
id = "w-0007"
issue = "https://github.com/engrmnaveed/rwgpuengine/issues/123"
fingerprint = "sha256:6f1c..."
what = "One connection per other tool, in place of a 'not equal' condition."
files = ["scenes/main.toml"]
proof = "tests/tools.toml"        # the playtest that must pass before and after
fixed_in = ""                     # filled when a release names the issue
```

In the project's files, the lines of a workaround sit between two comments, which the engine ignores:

```toml
# rwgpu-workaround w-0007 begin (rwgpuengine#123)
...
# rwgpu-workaround w-0007 end
```

A workaround in the studio's own code is recorded the same way, with the place in the studio's source.

Every workaround has a proof: a playtest that shows the user's requirement is met. The same playtest must
pass after the workaround is removed. Without a proof there is no safe removal.

### Noticing a newer engine

- When: at start, when a project is created, and once an hour while the studio runs.
- How: one request for the engine's latest release, sent with the tag it already knows, so that "nothing
  new" costs almost nothing. No data about the user or the project is sent.
- Then: read the release's notes, and for each open project list which of its workarounds the release
  fixes.

### Moving a project to the new version

The user is asked once per project, with what the version fixes for that project, whether state hashes may
change, and whether files will be migrated. On a yes:

1. Save the project's state so that everything below can be undone.
2. With the old engine: `check`, `test`. Record every state hash.
3. Install the new engine beside the old one. Set the project's `engine` to it. Apply migrations if the
   notes list any.
4. With the new engine: `check`, `test`. Every playtest passes. Every state hash is the same, unless the
   notes say otherwise for a named fix.
5. For each workaround the release fixes: replace the lines between its two comments with what the engine
   now offers, run `check` and the workaround's proof, and remove its entry.
6. Tell the user what was done, with the playtests before and after.

If any step fails, restore the saved state, keep the old engine, and say which step failed. A project that
passed on the old version and fails on the new one, with no workaround touched, is a report of its own:
`kind:bug`, a regression.

### Limits on the studio's own behaviour

- At most a few reports a day from one installation, and never the same fingerprint twice.
- No report without the user's yes on its exact text.
- If the user declines, the workaround stays, with no issue, and the studio does not ask again for that
  fault.

## What must never be in a report

A path of the user's machine. A user name, a real name or an address. The name of the user's game, unless
they typed it into the report themselves. Any file of the user's game that the small project does not
need. Keys, tokens or anything from the system's keychain.

## The dry run is the acceptance test

Both projects are done with this channel when the following passes without a person helping, against a
test repository and a made-up limit:

1. A test engine "0.8.1" refuses one made-up key. A project needs it.
2. The studio writes the report, a script approves it in place of the user, and the issue appears with the
   channel's proof.
3. The studio adds a marked workaround and its proof passes.
4. The intake sets `from:studio` and `state:reproduced`. A second, forged issue with the same text and no
   channel gets neither.
5. A script sets `state:accepted` in place of the owner. A test release "0.8.2" is published with
   `fixes = [the issue]`.
6. The studio notices the release within its hour, asks, and a script says yes.
7. The project runs on 0.8.2, its playtests pass with the same state hashes, the workaround's lines and its
   entry are gone, and its proof still passes.
8. With a release whose playtests fail instead, the project is back on 0.8.1 with its workaround in place.

## Until the engine's side exists

On the day of this handover the engine has no releases, no labels, no intake and no GitHub App. The studio can
still build and test everything on its own side: the report and its screen, the fingerprint, the
workaround file and comments, the move between two local builds of the engine. To file a report before the
channel exists, open the engine's "new issue" page in the user's browser with the body filled in, and let
the user send it. Such an issue has no proof of channel and is handled as any stranger's.
