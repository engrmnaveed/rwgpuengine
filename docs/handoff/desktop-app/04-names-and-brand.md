# Part 4. Name and brand

> The owner has decided that the studio carries the brand of the firm, 16X Brains, as DiskUse16x does, and
> is not named after the engine, and on 2026-11-30 chose its name: **GameStudio16x**. **No search for
> trademarks, domains or package names has been done.** Check the name properly before it is used in
> public.

## The family, as DiskUse16x set it

DiskUse16x (<https://github.com/engrmnaveed/diskuse16x>) is the firm's first open-source desktop app. Its
identity, read from its repository on 2026-11-30:

| | DiskUse16x | so the studio |
|---|---|---|
| Display name | `DiskUse16x`: what it does, then `16x` | the same form |
| Command and repository | `diskuse16x`, with a short name `du16x` | lower case, with a short name |
| Company credit | "by 16X Brains", in the lockup and one line in the README | the same line, the same place |
| Colours | Navy `#102238`. Aqua `#4DF2CF` on dark. Teal `#086958` on light. Light text `#F2F8FF`. | the same four, as the base |
| Type | the system typeface in the app | see below |
| Mark | a disk in three sections, the largest in aqua | one thing the product makes, with its main part in aqua |
| Files | `Branding/` with an icon, a lockup and a social preview, all drawn by one script | the same, drawn by a script, never by hand |
| Rule | a state is told by a label as well as by colour | the same |

The firm's site (<https://16xbrains.com/>) is a deep teal-black ground (`#05171B`) with light text in Inter
and a green-teal accent. It writes the firm's name as "16xBrains"; DiskUse16x writes "16X Brains". Follow DiskUse16x unless
the owner says otherwise.

## The name

**GameStudio16x.** The command and the repository are `gamestudio16x`; the short name is `gs16x`; the credit
is "by 16X Brains". The owner chose it from the four names below, which are kept as the record of the
choice.

| name | command, short name | what it says | risk |
|---|---|---|---|
| **GameStudio16x** | `gamestudio16x`, `gs16x` | A studio for making games, by 16X Brains. The same shape as DiskUse16x: the job, then the family. | Narrow if the studio later builds things that are not games. |
| **Studio16x** | `studio16x`, `s16x` | The firm's studio. Games are what it builds first. | Says less. "Studio 16" is a common name for many things; check it. |
| **GameBuild16x** | `gamebuild16x`, `gb16x` | The owner's own words: a game-building studio. | Reads as a build tool, a compiler, more than a place to work. |
| **PlayStudio16x** | `playstudio16x`, `ps16x` | A studio for things people play. Wider than "game", friendlier. | "Play" names many stores and studios; check it with care. |

The recommendation was GameStudio16x: it follows the pattern exactly, and it says what the product is on
the day it ships. Studio16x was the name with more room, should the studio one day build things that are
not games.

The earlier proposals of this handover (`rwgpustudio`, Sandtable and others) are withdrawn: they named the
studio after the engine or apart from the firm.

## The mark

DiskUse16x's mark is the thing it measures: a disk, with its largest share in aqua. The studio's mark is
the thing it makes: **a block just placed**, drawn the way the engine draws one, in three flat tones with
the top face in aqua.

![Sketch of the mark](brand/mark.svg)

The block stands for the game being built, one piece at a time, and it stays true if the studio one day
builds with something other than this engine. This is a sketch to show the idea. The finished icon, lockup
and social preview are drawn by a script in the studio's `Branding/` folder, as DiskUse16x's are.

The lockup is the mark, the display name, and "by 16X Brains" beneath it.

## Colours

![The colours](brand/palettes.svg)

- **The family's four** carry the chrome: navy for dark surfaces, light text on it, aqua for the one thing
  that matters on a dark surface, teal for the same on a light one.
- **Aqua means live or passed.** The game that is running, the playtest that passed, the agent that is
  working. Controls are light on navy with an aqua ring when focused, so that a button is never mistaken
  for a state.
- **Three more states**, each with a word or a sign beside the colour: failed (coral), waiting for the
  producer (amber), not yet (slate).
- **The game keeps its own colours.** The live view, the pictures of playtests and the pictures of
  templates are the brightest things on the screen. The chrome stays quiet around them.
- Light and dark are both designed. Check every pair for contrast before use; the values in the picture
  are a starting point and have not been tested.

## Type

Inter for the studio's own words, as on the firm's site. A mono face (IBM Plex Mono, or the system's) for
everything the engine or an agent printed: state hashes, diagnostic codes, file names, commands, numbers. A
reader can then tell the studio's words from the engine's at a glance. Both faces have open licences.

## Layout and motion

- **Evidence laid out.** Playtests as a grid of pictures. Before and after always side by side. Dense
  where the producer scans (playtests, problems), generous where they read.
- **Motion in steps.** The engine moves in fixed steps and quarter turns, and so does the studio: short
  moves of 120 to 180 ms, no bounce, no drift. A picture that changed flashes its changed pixels once.
  Everything honours the system's setting for reduced motion.
- **Icons from shapes.** The engine's five shapes (box, roof, wedge, cylinder, cone), flat-shaded, are the
  alphabet for icons.

## How it speaks

The firm's own line is "Diagnose. Engineer. Prove." and the studio speaks the same way: plain words, short
sentences, and the proof beside the claim.

| instead of | write |
|---|---|
| "All good!" | "7 playtests pass. State 7641be113609588e." |
| "Something went wrong." | "`scenes/main.toml`, line 41: unknown prefab `hause`. Create `prefabs/hause.toml`, or remove `prefab`." |
| "Magic update available" | "Engine 0.8.2 fixes one workaround in this project. Update?" |
| "AI is thinking..." | "Claude Code ran `rwgpu test`. 1 of 7 failed." |

The studio names the agent that did a thing and says what it did. It never says "magic".

## The credit

One line near the top of the README and in the About window, in the form DiskUse16x uses: the product is a
project of its author, developed under the 16X Brains banner, with a link to the firm's site. The owner
supplies the wording.

## What is still to do

- Check the name: GitHub, crates.io, the app stores, domains, trademarks in the owner's markets.
- Write the script that draws the icon, the lockup and the social preview.
- Test the colours for contrast in light and dark.
