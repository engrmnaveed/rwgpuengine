# Part 4. Names and a look

> Proposals for the owner to choose from. Nothing here is decided. **No search for trademarks, domains or
> package names has been done**; the collisions named below are only the ones known to the writer. Check a
> name properly before it is used.

## What the name has to do

- Work as a repository, a command, and a word under an icon.
- Say that it belongs with rwgpuengine without being mistaken for the engine.
- Say something true about the app: it is where a person sees, steers and reviews work that agents do.
- Stay out of the way of a well-known product.

The owner named the engine after its technology (Rust + wgpu + engine) and asked for no family suffix. The
first name below follows that rule. The other four are words with a meaning of their own.

## Five names

| name | what it says | as a command | risk |
|---|---|---|---|
| **rwgpustudio** | The studio of rwgpu. "Studio" is the common word for a desktop tool in which something is made. Nobody has to learn what it is. | `rwgpustudio` | Hard to say aloud, as the engine's name is. Plain. |
| **Sandtable** | A sand table is the model landscape that planners stand around: they look at the whole, point, and decide the next move. That is the producer at this app. It also fits builders and strategy games. | `sandtable` | The word is used by planning and data companies; check it. |
| **Dailies** | In film, the dailies are each day's raw footage, which the director and producer watch to judge the work. The app shows what the agents made today, for judgment. | `dailies` | A common word in film tools. Says "review" more than "steer". |
| **Callboard** | In a theatre, the callboard is where the stage manager posts what happens next and who is called. The app is where the work is posted and called. | `callboard` | Less known outside theatre. |
| **Scenewright** | A wright is a maker (playwright, shipwright). The engine's games are made of scenes. | `scenewright` | Close to Playwright, the browser testing tool, in sound and spelling. |

**Recommendation: `rwgpustudio`.** It follows the rule the owner set for the engine, needs no explanation,
and is the least likely to collide. If the owner wants a word with a picture in it, **Sandtable** says most
about what the producer does.

Considered and dropped because a known project already has the name: Foreman, Gaffer, Cockpit, Conductor,
Helm, Brackets, Clapper.

## The mark

A table in the engine's text files begins with two square brackets: `[[shape]]`, `[[entity]]`. Everything
a game contains starts with that sign. The mark is a box standing between two pairs of brackets: text on
both sides, and the shape it describes in the middle.

![Sketch of the mark](brand/mark.svg)

This is a sketch to show the idea, not a finished drawing. The box is drawn the way the engine draws one:
three flat tones, the top lightest, with no outline.

## Two looks

![The two palettes](brand/palettes.svg)

### Proof sheet (recommended)

The app exists to show evidence, so it looks like the place where evidence is laid out: a photographer's
proof sheet, a lab notebook.

- **Colour.** Quiet chrome in ink and paper, so that the game's own colours are the brightest thing on the
  screen. One accent, river blue, for what can be clicked. Three state colours taken from the town:
  green for pass, roof red for fail, amber for waiting. A state is never shown by colour alone; it always
  has a word or a sign with it.
- **Type.** Three open-licence faces: Space Grotesk for headings, Inter for text, IBM Plex Mono for
  everything the engine prints: state hashes, diagnostic codes, file names, numbers. What the engine said
  is always in the mono face, so a reader can tell the app's words from the engine's.
- **Layout.** Playtests as a grid of pictures, like a proof sheet. Before and after always side by side.
  Dense where the producer scans (lists of playtests and problems), generous where they read.
- **Motion.** The engine moves in fixed steps and quarter turns, and so does the app: short moves of 120
  to 180 ms, no bounce, no drift. A picture that changed flashes its changed pixels once. Everything honours
  the system's setting for reduced motion.
- **Icons.** The engine's five shapes (box, roof, wedge, cylinder, cone), flat-shaded, are the alphabet for
  icons.
- **Light and dark** are both designed, not one inverted from the other.

### Daylight valley

The app looks like the games made with it: the grass, river, roof and wall colours of River Town on a dark
sky. Friendly, and clearly "a game thing". The risk: the app's chrome competes with the game in the live
view, and a pass or fail in green and red is harder to see among green and red.

**Recommendation: Proof sheet**, with the valley's colours kept for the content: the live view, the
pictures, the icons of templates.

## How it speaks

Plain words, short sentences, and the proof beside the claim.

| instead of | write |
|---|---|
| "All good!" | "7 playtests pass. State 7641be113609588e." |
| "Something went wrong." | "`scenes/main.toml`, line 41: unknown prefab `hause`. Create `prefabs/hause.toml`, or remove `prefab`." |
| "Magic update available" | "Engine 0.8.2 fixes one workaround in this project. Update?" |
| "AI is thinking..." | "The agent ran `rwgpu test`. 1 of 7 failed." |

The app never says "AI" where it can say what was done, and never says "magic".

## What is still to do

- Check the chosen name: GitHub, crates.io, the app stores, domains, trademarks in the owner's markets.
- Have the mark drawn properly, with versions for a small icon and for one colour.
- Test both palettes for contrast in light and dark before they are used.
