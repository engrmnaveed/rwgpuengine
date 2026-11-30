# Asset run B: five models from open-licence files

> A record of the open-world study ([proposal](../../open-world.md), section 3.3), 2026-11-30, left as the
> run handed it back. The run was paused by a usage limit from about 15:32 to 18:36; the times below have
> the pause taken out. The only edits: the run's temporary folder is written `RUN_FOLDER`, and its
> headings are moved two levels down.

A fresh subagent (Claude Fable 5.2, general purpose) with the `ow` tool and its help text. Working time about 14 min by its own clock (15.3 min to its hand-back by the transcript), 113 tool calls (59 commands, 52 reads), 198,609 tokens of context at the end. Its five manifests are in [import-manifests/](import-manifests/); no model or texture file is in the repository.

## The run's report, as handed back

All five models are in place and drawn, but `REPORT.md` is not in the folder: the Write tool refused a report file from a sub-agent, and I did not route around it. Its full text is at the end of this message, ready to save as `RUN_FOLDER/REPORT.md`.

#### Times

- Started: Mon Nov 30 15:26:40 PKT 2026
- Stopped by the limit: about 15:32
- Resumed at: Mon Nov 30 18:36:43 PKT 2026
- Finished: Mon Nov 30 18:45:00 PKT 2026
- Working time with the pause taken out: about 14 minutes (about 5.5 before, 8 min 17 s after).

#### The five sources and licences

All five came from OpenGameArt, all by Kenney. Each page states "License(s): CC0" with author "Kenney", and each archive's `License.txt` says "License: (Creative Commons Zero, CC0)".

| | file | source page | triangles | size as placed (m) |
|---|---|---|---|---|
| car | `hatchback-sports.glb` | https://opengameart.org/content/car-kit | 2,088 | 4.40 x 2.01 x 1.70 |
| house | `building-type-e.glb` | https://opengameart.org/content/city-kit-suburban | 1,731 | 6.33 x 8.00 x 7.00 |
| tree | `tree.glb` | https://opengameart.org/content/survival-kit | 226 | 2.61 x 2.74 x 7.00 |
| lamp | `light-curved.glb` | https://opengameart.org/content/city-kit-roads | 92 | 2.00 x 0.44 x 6.00 |
| person | `character-a.glb` | https://opengameart.org/content/blocky-characters | 72 | 0.52 x 1.04 x 1.75 |

Each stands on z = 0 with its front toward +x, checked in a `--view front` picture; the lamp's arm reaches +x after `turn = [180, 0, 0]`. They look like toys, not a real town: the car is 2.01 m wide and 1.70 m tall at 4.40 m long, and the person is a man made of six boxes.

#### Bytes downloaded

- **Model data:** 36,005,670 bytes (9 archives and 5 loose files).
- **Pages and API answers** for finding files and checking licences: 4,742,000 bytes.
- **Total:** 40,747,670 bytes. The largest single download was 10,537,521 bytes.
- **Files actually used:** 551,782 bytes, 1.5 % of the model data.

#### The three things that cost the most

1. **Finding a source a program can fetch from.** This took the whole first stretch, about 40 % of the time.
   - Kenney's own Download button asks `https://kenney.nl/download-link/ID` for a signed link, which answered `403 {"error":"forbidden"}` to `curl`; I did not work around it.
   - Quaternius links only to Google Drive folders or itch.io, and its packs are FBX, OBJ and Blend.
   - ambientCG has no fitting model.
   - Poly Haven fetches cleanly through its API but has no house, no person, only a covered car, and trees of 150,000 to 17 million triangles.
   - That left Kenney's kits as mirrored on OpenGameArt, which is why all five are one author's style.
2. **The tree.** It took four kits, 8 pictures and 14.6 MB.
   - Nature Kit's trees came out pale cyan: the file holds sRGB numbers in `baseColorFactor`, where glTF means linear. They also sit 5 cm under the ground.
   - Retro Urban Kit's tree is crossed cards with a cut-out texture, and `ow` draws transparent pixels solid.
   - The suburban kit's tree is a 42-triangle cone on a stick.
   - Survival Kit's conifer was the one used.
3. **`ow` reads glTF only, and a page does not say what an archive holds.**
   - "PSX Style Cars" (CC0) has cars of real proportions, but its 2.6 MB turned out to be `.obj` and `.blend` only.
   - The twelve other CC0 human entries on OpenGameArt are `.blend`, `.obj`, `.fbx` or unlabelled zips, so I downloaded none.
   - Within Kenney's kits I ran `ow model info` on nine cars to find the least stubby one, and tried two character kits.

#### Findings about `ow`

- The total line of `info` is wrong for textures: it printed "1398100 bytes of textures from files" for a 64 x 64 texture and for a 1024 x 1024 one.
- "bytes in N files beside it" counts a file twice when two images name it.
- A `.glb` copied without its `Textures/` folder passes `check` with "ok" and no warning (tried once, on the car).
- Nothing in a picture shows which way +x is, so every model needed an extra front view.
- A skinned figure is drawn in its rest pose, arms out.

#### The Poly Haven lamp

Poly Haven's "Street Lamp 02" was fetched and `ow` read it (`.gltf` with `.bin` and three 1024 JPEGs, 20,338 triangles). It is a wall lantern 1.68 m tall with no pole, so it is not one of the five. The standing "Street Lamp 01" is 30,610 triangles, over the limit, and was not downloaded.

#### Files are in RUN_FOLDER

- car/car.toml
- house/house.toml
- tree/tree.toml
- lamp/lamp.toml
- person/person.toml
- car.png
- house.png
- tree.png
- lamp.png
- person.png
- notes.txt
- lamp-polyhaven/ (the wall lantern, not placed)
- shots/ (22 other pictures)
- downloads/ (each archive in its own folder)
- pages/ (the pages the licences were read from)
- tools/glbinfo.py (a glTF header reader I wrote)

Each `.toml` sits beside its model in the model's own folder, because every Kenney kit names its texture `Textures/colormap.png` and they are different pictures.

---

#### Text for REPORT.md

```markdown
### Five models from open-licence files: what it took

#### Time

| | |
|---|---|
| started | Mon Nov 30 15:26:40 PKT 2026 |
| stopped by a limit (not by the task) | about 15:32 |
| resumed at | Mon Nov 30 18:36:43 PKT 2026 |
| finished | Mon Nov 30 18:45:00 PKT 2026 |

Working time, the pause taken out: about 5.5 min before the pause and 8 min 17 s after it, about 14 min in all.
The first stretch went on finding out which sources a program can fetch from at all; no model was
finished in it (the first car was drawn, not yet chosen).

#### Result

All five are glTF 2.0 `.glb` files with one texture beside them, each in its own folder with its `.toml`:
`car/car.toml`, `house/house.toml`, `tree/tree.toml`, `lamp/lamp.toml`, `person/person.toml`.
Pictures (default corner view, 640 x 480): `car.png`, `house.png`, `tree.png`, `lamp.png`, `person.png`.
All five came from one source in the end, OpenGameArt, and all five are by one author, Kenney.

| | file | triangles | texture | size as placed (m) | scale | turn |
|---|---|---|---|---|---|---|
| car | `hatchback-sports.glb` | 2,088 | 512 x 512 PNG | 4.40 x 2.01 x 1.70 | 1.5439 | 0 |
| house | `building-type-e.glb` | 1,731 | 512 x 512 PNG | 6.33 x 8.00 x 7.00 | 6.154 | 0 |
| tree | `tree.glb` | 226 | 512 x 512 PNG | 2.61 x 2.74 x 7.00 | 4.961 | 0 |
| lamp | `light-curved.glb` | 92 | 512 x 512 PNG | 2.00 x 0.44 x 6.00 | 8.889 | 180 |
| person | `character-a.glb` | 72 | 1024 x 1024 PNG | 0.52 x 1.04 x 1.75 | 0.6481 | 0 |

Every one stands on z = 0 and has its front toward +x, checked in a `--view front` picture (the tree has no
front; the lamp's arm reaches toward +x).

They look like toys, not like a real town. That is the style of the only author whose glTF files a program
could fetch. The car is the least stubby of the kit's nine cars and is still 2.01 m wide and 1.70 m tall at
4.40 m long. The leaves are mint green, the lamp is a plain bent pole, the person is a man made of six boxes.

#### Bytes

| | bytes |
|---|---|
| model data downloaded (9 archives and 5 loose files) | 36,005,670 |
| pages and API answers read to find files and check licences | 4,742,000 |
| all downloads | 40,747,670 |
| the files actually used (5 `.glb` and 5 textures) | 551,782 |

The largest single download was 10,537,521 bytes. Nothing was refused for size.

#### Per model

##### car

- Source page: https://opengameart.org/content/car-kit
- Licence as stated there: "License(s): CC0", author "Kenney". The archive's `License.txt` says
  "License: (Creative Commons Zero, CC0)". Kenney's own page, https://kenney.nl/assets/car-kit, says
  "License: Creative Commons CC0".
- File: `Models/GLB format/hatchback-sports.glb` and `Models/GLB format/Textures/colormap.png`
  from `kenney_car-kit_3.1.zip`.
- Downloaded: 4,814,237 bytes (the archive). Used: 197,804 + 12,371 = 210,175 bytes.
- `ow model info`:

      texture file: PNG 512 x 512, 12371 bytes as stored, 1398101 bytes on the GPU at that size with its smaller copies
      triangles 2088, vertices 3709, materials 1
      on the GPU: 173416 bytes of mesh, 1398100 bytes of textures from files
      it fills x -2.20..2.20  y -1.00..1.00  z -0.00..1.70  (size 4.40 x 2.01 x 1.70 m)

- Pictures drawn: 7 (5 looked at).
- What went wrong:
  - Kenney's own site refused the download (see sources), so the archive came from OpenGameArt.
  - The first car, `sedan.glb`, was 2.59 m wide and 2.24 m tall at 4.40 m long. I ran `ow model info` on
    nine cars of the kit to find the one with the most real proportions.
  - A second entry, "PSX Style Cars" (https://opengameart.org/content/psx-style-cars, CC0, GGBotNet),
    has cars of real proportions. I downloaded it (2,610,303 bytes) and it holds only `.obj`, `.blend`,
    `.png` and `.ogg`. `ow` reads glTF only, so it was not used and not unpacked.

##### house

- Source page: https://opengameart.org/content/city-kit-suburban
- Licence as stated there: "License(s): CC0", author "Kenney". `License.txt` in the archive says the same.
- File: `Models/GLB format/building-type-e.glb` and `Textures/colormap.png`
  from `kenney_city-kit-suburban_2.0.zip`.
- Downloaded: 3,038,740 bytes. Used: 145,512 + 11,784 = 157,296 bytes.
- `ow model info`:

      texture file: PNG 512 x 512, 11784 bytes as stored, 1398101 bytes on the GPU at that size with its smaller copies
      triangles 1731, vertices 2777, materials 1
      on the GPU: 131852 bytes of mesh, 1398100 bytes of textures from files
      it fills x -3.16..3.16  y -4.00..4.00  z 0.00..7.00  (size 6.33 x 8.00 x 7.00 m)

- Pictures drawn: 3 (2 looked at).
- What went wrong: nothing. It is a suburban two-storey house, not a terraced town house: the kit has
  no town house. Right the first time; the door faced +x without a turn.

##### tree

- Source page: https://opengameart.org/content/survival-kit
- Licence as stated there: "License(s): CC0", author "Kenney". `License.txt` in the archive says the same.
- File: `Models/GLB format/tree.glb` and `Textures/colormap.png` from `kenney_survival-kit.zip`.
- Downloaded: 1,948,174 bytes for the archive used. Used: 22,184 + 7,440 = 29,624 bytes.
  Two more archives were downloaded for a tree and not used: 10,537,521 and 2,161,463 bytes.
- `ow model info`:

      texture file: PNG 512 x 512, 7440 bytes as stored, 1398101 bytes on the GPU at that size with its smaller copies
      triangles 226, vertices 396, materials 1
      on the GPU: 18552 bytes of mesh, 1398100 bytes of textures from files
      it fills x -1.31..1.31  y -1.40..1.35  z 0.00..7.00  (size 2.61 x 2.74 x 7.00 m)

- Pictures drawn: 8 (6 looked at).
- What went wrong: this was the costliest of the five, four kits tried.
  - "Nature Kit" 2.1 (https://opengameart.org/content/nature-kit, CC0, 61 trees as `.glb`): the files
    have no texture, only material colours, and the leaves came out pale cyan. The file's
    `baseColorFactor` is `0.16, 0.79, 0.67`, which is the sRGB colour #29C9AB written where glTF means
    a linear value (a 2020 export by UniGLTF-1.27). `ow` reads it as the standard says. The trees also
    sit 5 cm under the ground (a node moved by -0.05).
  - "City Kit (Suburban)" `tree-large.glb`: correct colours, but 42 triangles, a cone on a stick.
  - "Retro Urban Kit" (https://opengameart.org/content/retro-urban-kit, CC0): `tree-large.glb` is
    16 triangles of crossed cards with a 64 x 64 cut-out picture of a tree. `ow` drew the transparent
    pixels solid, so the tree is a green box with a tree painted on each side.
  - "Survival Kit": a layered conifer of solid faces with the texture; used.

##### lamp

- Source page: https://opengameart.org/content/city-kit-roads
- Licence as stated there: "License(s): CC0", author "Kenney". `License.txt` in the archive says the same.
- File: `Models/GLB format/light-curved.glb` and `Textures/colormap.png`
  from `kenney_city-kit-roads_2.2.zip`.
- Downloaded: 2,852,289 bytes. Used: 9,492 + 11,428 = 20,920 bytes.
  A second lamp was downloaded from Poly Haven and not used: 1,870,246 bytes.
- `ow model info`:

      texture file: PNG 512 x 512, 11428 bytes as stored, 1398101 bytes on the GPU at that size with its smaller copies
      triangles 92, vertices 156, materials 1
      on the GPU: 7344 bytes of mesh, 1398100 bytes of textures from files
      it fills x -0.22..1.78  y -0.22..0.22  z 0.00..6.00  (size 2.00 x 0.44 x 6.00 m)

- Pictures drawn: 8 (5 looked at).
- What went wrong:
  - The arm reached toward -x; `turn = [180, 0, 0]` put it toward +x.
  - Poly Haven's "Street Lamp 02" (https://polyhaven.com/a/street_lamp_02, "CC0 License" on the page)
    was fetched as `.gltf` with its `.bin` and three 1024 x 1024 JPEGs. `ow` read it: 20,338 triangles,
    754,136 bytes of mesh. It is a lantern on a wall bracket, 1.68 m tall, with no pole, which its name
    does not say. It is left in `lamp-polyhaven/` as it came, not placed. The standing one, "Street Lamp
    01", is 3.87 m tall and 30,610 triangles by Poly Haven's API, over the limit; not downloaded.

##### person

- Source page: https://opengameart.org/content/blocky-characters
- Licence as stated there: "License(s): CC0", author "Kenney". `License.txt` in the archive says the same.
- File: `Models/GLB format/character-a.glb` and `Textures/texture-a.png`
  from `kenney_blocky-characters_2.0.zip`.
- Downloaded: 2,148,510 bytes. Used: 113,596 + 20,171 = 133,767 bytes.
  One more archive was downloaded for a person and not used: 4,024,187 bytes.
- `ow model info`:

      nodes 8, primitives 6, materials 1, skins 0, animations 27
      texture file: PNG 1024 x 1024, 20171 bytes as stored, 5592405 bytes on the GPU at that size with its smaller copies
      note: the file asks for KHR_materials_unlit; it is ignored
      triangles 72, vertices 143, materials 1
      on the GPU: 6584 bytes of mesh, 1398100 bytes of textures from files
      it fills x -0.26..0.26  y -0.52..0.52  z 0.00..1.75  (size 0.52 x 1.04 x 1.75 m)

- Pictures drawn: 8 (5 looked at).
- What went wrong:
  - "Mini Characters" (https://opengameart.org/content/mini-characters, CC0, Kenney) came first:
    771 triangles, 2 skins, 32 animations. `ow` read it and drew its rest pose: arms straight out, and
    a head half the body's height. At 1.75 m tall it would be 2.0 m from hand to hand. Not used.
  - The one used is a man of six boxes, 1.04 m across the arms at 1.75 m tall. Its texture is the
    largest of the five, 1024 x 1024.
  - Twelve other CC0 human entries on OpenGameArt offer `.blend`, `.obj`, `.fbx`, `.7z` or a zip whose
    page does not say glTF; none was downloaded.

#### Per source

| source | without an account | how a program fetches | used |
|---|---|---|---|
| OpenGameArt | yes | an archive at a direct address | all five |
| Kenney | pages yes, download refused | a signed link from an endpoint, 403 for `curl` | no |
| Poly Haven | yes | an API that gives direct addresses | tried, not used |
| Quaternius | pages yes | a Google Drive folder, or itch.io | no |
| ambientCG | yes | an API | nothing fitting |

- **OpenGameArt** (opengameart.org). No API. The search is a page address with filters:
  `art-search-advanced?keys=WORD&field_art_type_tid[]=10&field_art_licenses_tid[]=4` (3D art, CC0).
  Each entry page states the author and the licence, and links its files at
  `https://opengameart.org/sites/default/files/NAME`. A page shows a file's name and size but not what
  an archive holds, so the format is known only after the download. Many CC0 entries are `.blend` or
  `.obj` only. Kenney's kits are there under his own account, with the version in the file name.
- **Kenney** (kenney.nl). The asset page states the licence. Its Download button asks
  `https://kenney.nl/download-link/ID` for a signed address, where ID is the hex of `assets/NAME`.
  For `curl` with a plain agent that answered `403 {"error":"forbidden"}`. I did not work around it.
- **Poly Haven** (api.polyhaven.com). No key; it asks for a user agent that names the client.
  `/assets?t=models` lists 522 models (550,533 bytes), `/info/ID` gives triangles and dimensions,
  `/files/ID` gives for each resolution the `.gltf`, its `.bin` and its textures as direct addresses on
  `dl.polyhaven.org`, each with size and md5 (the `.bin`'s md5 matched). The cleanest of the five to
  fetch from, and the worst fit: scanned props. No house and no person; the only car is one under a
  cover; trees run from 150,000 to 17 million triangles.
- **Quaternius** (quaternius.com). Each pack page says "License CC0". The Download button opens a
  Google Drive folder, or itch.io for the newer kits: no direct address, and hosts outside the allowed
  list. The packs I looked at (cars, buildings, streets, nature, people) are FBX, OBJ and Blend. Skipped.
- **ambientCG** (ambientcg.com). `api/v2/full_json?q=WORD&limit=N` needs no key. For car, house, lamp
  and person it has no 3D model; for tree, one tree stump. My first call asked for `type=3DModel` and
  got all 2,943 assets back, 1,226,887 bytes of materials.

#### What slowed me down

In `ow`:

- **It reads glTF only.** Most CC0 models of real proportions on OpenGameArt are `.obj` or `.blend`.
  This decided the style of all five more than anything else.
- **Nothing shows which way +x is in a picture.** The corner view has no arrow and no scale mark. I drew
  a `--view front` picture of every model to learn its front.
- **The total line of `info` is wrong for textures.** "on the GPU: ... 1398100 bytes of textures from
  files" was printed for a 64 x 64 texture (21,845 bytes by the line above it) and for a 1024 x 1024
  one (5,592,405). For Poly Haven's lamp with four 1024 textures it said 5,592,400.
- **"bytes in N files beside it" counts a file twice** when two images name it: 2,167,531 bytes in
  5 files for Poly Haven's lamp, which has 4 files of 1,863,817 bytes.
- **A missing texture passes `check`.** A `.glb` copied without its `Textures/` folder gave
  "ok ... (197804 bytes)" with no warning. I tried this once, on the car, and did not draw it.
- **No cut-out.** Transparent pixels of a texture are drawn solid, so trees made of cards cannot be used.
- **A skinned figure is drawn in its rest pose**, arms out, with no word about it in `info` beyond
  "skins 2, animations 32".
- `scale` has to be worked out by hand from the size line; a "make it N metres tall" key would have
  saved one run per model.

In the files:

- Kenney's kits keep the texture outside the `.glb`, at `Textures/colormap.png`, and every kit's
  `colormap.png` is a different picture. Five models from five kits need five folders.
- Each archive holds the same models three or four times (FBX, OBJ, GLB, more in the older kit). The
  five models used are 1.5 % of the bytes downloaded.
- The older kit (Nature Kit, 2020) differs from the newer ones in three ways at once: folder name
  (`GLTF format`), no texture, and colours written in the wrong space.
- Stylised proportions: a real length gives an unreal width and height.

#### What is in the folder

- `car/`, `house/`, `tree/`, `lamp/`, `person/`: the model, its texture, its `.toml`.
- `car.png`, `house.png`, `tree.png`, `lamp.png`, `person.png`: the five pictures.
- `lamp-polyhaven/`: Poly Haven's wall lantern, read by `ow`, not placed and not one of the five.
- `shots/`: the 22 other pictures kept from the way there.
- `downloads/NAME/`: each archive in its own folder, unpacked there (the one with no glTF is not unpacked).
- `pages/`: the pages and API answers the licences were read from.
- `tools/glbinfo.py`: a reader I wrote for a glTF file's header (triangles, images, extensions).
- `notes.txt`: notes taken on the way.

Nothing downloaded was run. Nothing was installed. No account, key or form was used.
```
