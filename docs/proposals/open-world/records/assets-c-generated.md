# Asset run C: models from a generative model, with no account

> A record of the open-world study ([proposal](../../open-world.md), section 3.3), 2026-11-30, left as the
> run handed it back. The run was paused by a usage limit from about 15:32 to 18:36; the times below have
> the pause taken out. The only edits: the run's temporary folder is written `RUN_FOLDER`, and its
> headings are moved two levels down.

A fresh subagent (Claude Fable 5.2, general purpose) with the `ow` tool, web search and web fetch. Working time 13.5 min by the transcript, 95 tool calls (57 page fetches, 7 searches, 21 commands), 187,862 tokens of context at the end. No file it downloaded is in the repository.

## The run's report, as handed back

#### Conclusion in five lines

1. With no account, a program can get a model today, but only about three a day and only poor ones: the public Shap-E demo Space on Hugging Face answered plain `curl` and gave a car, a town house and a tree in 4 to 6 s each.
2. The fourth request (the street lamp) was refused: `You have exceeded your ZeroGPU quota (60s requested vs. 0s left)`. Every running text-to-3D Space found is on that same shared quota, so I stopped; the person was never asked for.
3. What came back is not a game asset: 100,620 to 172,572 triangles each, 2.0 to 3.5 MB, colour per vertex only (no UV, texture, material, normals or rig). `ow` reads and draws all three, but white, because it does not draw `COLOR_0`.
4. Meshy, Tripo, Rodin, fal and Replicate each answered HTTP 401 with no key. With a key the five things cost about 1 to 4 USD: Tripo 1.00 USD, Tencent HY 3D free inside 200 new-account credits or 2.50 USD, fal 1.88 to 2.25 USD. Meshy and Rodin sell API access only inside a monthly plan (20 USD and 120 USD).
5. Open weights (TRELLIS, TRELLIS.2, TripoSR are MIT) need an NVIDIA GPU with 6 to 24 GB by their own pages and mostly an image first, so they were outside this try.

#### Times

- Started: Mon Nov 30 15:26:39 PKT 2026
- Stopped by the limit: about 15:32 PKT (last request 15:32:25)
- Resumed at: Mon Nov 30 18:36:45 PKT 2026
- Ended: Mon Nov 30 18:43:03 PKT 2026
- Part 2 working time: 15:30:26 to 15:32:25 and 18:36:45 to 18:38:41, about 4 of the 30 minutes; 24 of the 40 requests.

#### Model files obtained

Yes, 3 of 5: car, town house, tree. Street lamp and person: none.

#### REPORT.md was not written

The Write tool refused the file: "Subagents should return findings as text, not write report files." I did not write it another way. The full report is below for you to save as `REPORT.md`. Everything else is in the folder `RUN_FOLDER`:

- `downloads/shap-e-car/`, `downloads/shap-e-house/`, `downloads/shap-e-tree/`: each `.glb`, its `.toml`, and three pictures (`-corner.png`, `-front.png`, `-left.png`)
- `part2-requests.log`: every request with time, status, duration and bytes
- `tools/req.sh`, `tools/shape.sh`, `tools/resp/`: the two request scripts and every answer as received

---

### 3D models from a generative model, with no account: desk study and one try

| | |
|---|---|
| started | Mon Nov 30 15:26:39 PKT 2026 |
| stopped by a limit (not by the task) | about 15:32 PKT (last request 15:32:25) |
| resumed at | Mon Nov 30 18:36:45 PKT 2026 |
| ended | Mon Nov 30 18:43:03 PKT 2026 |
| part 2, working time | 15:30:26 to 15:32:25 and 18:36:45 to 18:38:41: about 4 minutes of the 30 allowed |
| part 2, requests | 24 of the 40 allowed |
| model files obtained | 3 of the 5 wanted (car, town house, tree); street lamp and person refused by a quota |

Every figure below was read on 2026-11-30 on the page whose address is given. Where a page carries its own date, the date is given. "not found" means no page I read says it. Arithmetic of mine is marked "(my arithmetic)".

#### Part 1: desk study

##### A. Hosted generators

| name, who runs it | input | output formats | what a result is like | licence of outputs, as stated | account or key | price per model, as published |
|---|---|---|---|---|---|---|
| **Meshy** (Meshy LLC) | text, image | glb, obj (with mtl), fbx, stl, usdz, 3mf by API; the pricing FAQ adds Blend | `target_polycount` default 30,000 (range 100 to 300,000) with remesh; Smart Topology models default 15,000 (`meshy-t2.5`) or 4,000 (`meshy-t2`). Texture 2k default, 4k and 8k on request; PBR maps only when `enable_pbr` is true. Rigging and animation are separate paid tasks | Free plan: CC BY 4.0. Paid: "Commercial-ready private license"; FAQ: you "own all assets you create with Meshy" | Account and Bearer key. "You need a paid plan to create and manage API keys"; "pro tier or above"; a task on the free plan returns 402 | Text to 3D: preview 20 credits (`meshy-7.1`, `meshy-6`) or 5 (lite and t2 models), plus refine 10 credits at 2K/4K: 30 credits textured. Image to 3D with 2K texture: 30. Rigging 5, animation 3 per action. USD per API credit: not found. Pro plan 20 USD a month (10 USD billed yearly), 1,000 credits; Free plan 100 credits, no API |
| **Tripo** (Tripo AI) | text, image, several views | GLB, FBX, OBJ, USDZ "and other mainstream formats" | Face count adapts when `face_limit` is omitted; limit 1,500,000 triangles (v3.1); `smart_low_poly` 500 to 20,000; quad output 10,000 faces by default, then FBX. Texture and PBR on by default; texture size in pixels: not found (`extreme` is "8K"). Rigging is a separate task | Terms, last updated July 11, 2025: free users, "Tripo retains all rights"; "Paid Users generally have all rights"; section 3.2 allows "lawful commercial or non-commercial purposes" | Account and Bearer key | "1 credit = $0.01 USD". Text to 3D: 10 credits untextured, 20 credits (0.20 USD) standard texture. Image to 3D: 20 and 30. Add-ons: HD texture +10, smart low-poly +10, quad +5. Auto rig 25, animation retarget 10 each. Free credits: not found |
| **Rodin** (Hyper3D; pricing page contact hello@deemos.com) | text (`prompt`), or 1 to 5 images | glb, fbx, usdz named on the official page read; obj and stl: not found there | Tiers `Gen-2.5-Extreme-Low` to `Gen-2.5-Extreme-High`; face counts per tier: not found; the top tier "also returns an additional mesh with up to 10M faces". Textures 2K default, 4K with `uhd_texture` or `HighPack`. Rig: not found | Creator: "Unlimited export and any use"; "Paid plans include broader export and usage rights"; ownership: not stated | Account and Bearer key from the API dashboard; "full API access" listed under Business | Base generation 0.5 credits (Gen-2, Gen-2.5), +0.5 Extreme-High, +2.0 extreme-high texture. Business 120 USD a month, "About 416 models"; Creator 30 USD a month, no API listed. Free plan lists "$1.5 per credit": 0.75 USD a generation (my arithmetic). The page also showed "Prices can't be shown right now" |
| **Hunyuan3D, hosted** (Tencent HY 3D Global, Tencent Cloud) | text (`Prompt`) or image | not found (files come through `ResultFile3Ds`) | Options LowPoly, PBR, custom face count; typical counts: not found. Auto Rigging is a separate API | not found | Tencent Cloud account, service activated | Professional 25 credits a call (normal texture), LowPoly 30, geometry 15, PBR +10, face count +10. Express 15. Auto Rigging 10. 0.02 USD a credit postpaid: 0.50 or 0.30 USD a model (my arithmetic); 1,000 prepaid credits 15 USD. 200 free credits per user on first activation, valid 1 year; failed tasks not charged. Updated 2026-05-08 |
| **Stability AI API** (Stable Fast 3D, SPAR3D) | image only | glb | `texture_resolution` 512, 1024, 2048 (default 1024); `vertex_count` -1 (no limit, default) to 20,000; `remesh` none, triangle, quad | not found (model licence in table B) | API key in the `authorization` header | Stable Fast 3D 10 credits (0.10 USD), SPAR3D 4 credits (0.04 USD); "1 credit = $0.01"; 25 free credits for a new account |
| **fal.ai** (hosts others' models) | per model | GLB; Hunyuan3D v3 also OBJ | Rodin v2 sample: 1024 x 1024 textures; otherwise not found | tagged "Commercial use"; no licence named | "Sign in to run"; with no key the API answered 401 | TRELLIS.2: 0.25 / 0.30 / 0.35 USD (512 / 1024 / 1536), image only. Hunyuan3D v2: 0.16 USD white mesh, 0.48 USD textured, image only. Hunyuan3D v3 text to 3D: 0.225 geometry, 0.375 normal, 0.45 LowPoly, +0.15 per option. Rodin v2: 0.40 USD |
| **Replicate** (hosts others' models) | per model | GLB | `firtoz/trellis` (a fan's deployment): textured GLB from an image, about 28 s on A100 80GB. `tencent/hunyuan3d-2`: about 118 s on L40S | TRELLIS: MIT; Hunyuan3D-2: none named | with no token the API answered 401 | `firtoz/trellis` "approximately $0.038" (26 runs per 1 USD); `tencent/hunyuan3d-2` "approximately $0.11" (9 runs per 1 USD) |
| **3D AI Studio** | text, image | GLB, OBJ, FBX, STL, USDZ, PLY | not found | "Use them commercially in games, products, or client work" | account; API key: not stated | text to 3D 20 credits, image to 3D 20; Basic 19 USD a month, 1,000 credits |
| **Hugging Face Spaces** (public demos on the shared "ZeroGPU") | per Space | per Space | per model | per model | none for a public Space; daily GPU quota: unauthenticated 2 minutes, free account 5, PRO 40 | free inside the quota; beyond it PRO, Team, Enterprise pay "$1 per 10 minutes" |

Addresses:

- Meshy: https://www.meshy.ai/pricing (shows a sale dated Nov 23 to Dec 2, 2026) · https://docs.meshy.ai/en/api/pricing · https://docs.meshy.ai/en/api/text-to-3d · https://docs.meshy.ai/en/api/quick-start · https://www.meshy.ai/api
- Tripo: https://developers.tripo3d.ai/ · https://developers.tripo3d.ai/en/pricing · https://developers.tripo3d.ai/en/docs/generation-text-to-model/standard · https://developers.tripo3d.ai/en/terms (July 11, 2025). https://www.tripo3d.ai/pricing answered HTTP 403, so the web plans are "not found".
- Rodin: https://docs.hyper3d.ai/ · https://docs.hyper3d.ai/en/api-specification/rodin-gen2-5 · https://docs.hyper3d.ai/en/api-specification/rodin-gen2 · https://docs.hyper3d.ai/en/get-started/features · https://hyper3d.ai/pricing?lang=en
- Tencent HY 3D: https://www.tencentcloud.com/document/product/1284/75281 (2026-05-08) · https://www.tencentcloud.com/document/product/1284/75301 (2026-01-19)
- Stability AI: https://docs.stability.ai/pricing · https://docs.stability.ai/api-reference/3d/stable-fast-3d
- fal.ai: https://fal.ai/models/fal-ai/trellis-2 · https://fal.ai/models/fal-ai/hunyuan3d/v2 · https://fal.ai/models/fal-ai/hunyuan3d-v3/text-to-3d · https://fal.ai/models/fal-ai/hyper3d/rodin/v2
- Replicate: https://replicate.com/firtoz/trellis · https://replicate.com/tencent/hunyuan3d-2
- 3D AI Studio: https://www.3daistudio.com/pricing
- Hugging Face: https://huggingface.co/docs/hub/spaces-zerogpu · https://www.gradio.app/guides/querying-gradio-apps-with-curl

##### B. Open-weight models

None of these pages mentions a rig or an animation.

| name, who made it | input | output | size, speed | licence of the weights | hardware the page asks for |
|---|---|---|---|---|---|
| **Hunyuan3D-2.0** (Tencent) | image; its own server is described as "Image/Text to 3D" | mesh saved as glb or obj; texture by a second model | shape 1.1B parameters, paint 1.3B; mini 0.6B, multiview 1.1B | "Tencent Hunyuan 3D 2.0 Community License Agreement", January 21, 2025. "Does not apply in the European Union, United Kingdom and South Korea"; above 1 million monthly active users a licence must be requested; "Tencent claims no rights in Outputs You generate"; outputs may not improve another AI model | "6 GB VRAM for shape generation and 16 GB for shape and texture generation in total" |
| **Hunyuan3D-2.1** (Tencent) | image | mesh with PBR texture | shape 3.3B, paint 2B; released Jun 13, 2025 | "Tencent Hunyuan 3D 2.1 Community License Agreement", June 13, 2025; same clauses | "10 GB VRAM for shape generation, 21GB for texture generation and 29GB for shape and texture generation in total" |
| **TRELLIS** (Microsoft) | text or image | GLB, Gaussians as PLY, radiance fields. Example export: `simplify=0.95` ("Ratio of triangles to remove"), `texture_size=1024` | image-large 1.2B; text-base 342M, text-large 1.1B, text-xlarge 2.0B. The README advises an image first: the text models are "less creative and detailed" | MIT for the models and most of the code | "An NVIDIA GPU with at least 16GB of memory is necessary"; Linux only |
| **TRELLIS.2** (Microsoft) | image only | GLB with PBR | 4B; on an H100 about 3 s (512), 17 s (1024), 60 s (1536) | MIT | "An NVIDIA GPU with at least 24GB of memory is necessary"; Linux only |
| **Stable Fast 3D** (Stability AI) | image | GLB: textured, UV-unwrapped, roughness and metallic | "under one second" | Stability AI Community License: free commercial use below 1,000,000 USD annual revenue. Gated: needs a Hugging Face account and token | "about 6GB VRAM"; CPU and experimental MPS backends |
| **SPAR3D** (Stability AI) | image | GLB, textured, UV-unwrapped | under one second; paper Jan 8, 2025 | same Community License; gated | "By default, SPAR3D consumes 10.5GB of VRAM"; low-VRAM mode "roughly 7GB" |
| **TripoSR** (Tripo AI and Stability AI) | image | mesh with vertex colours; `--bake-texture` for a texture. File format: not stated | "less than 0.5 seconds on an NVIDIA A100 GPU" | MIT (code, models, demo) | "about 6GB VRAM" |
| **Shap-E** (OpenAI) | text or image | an implicit function that "can be rendered as both textured meshes and neural radiance fields" | paper May 3, 2023 | MIT | not stated |

Addresses:

- Hunyuan3D-2.0: https://github.com/Tencent-Hunyuan/Hunyuan3D-2 · https://raw.githubusercontent.com/Tencent-Hunyuan/Hunyuan3D-2/main/LICENSE
- Hunyuan3D-2.1: https://github.com/Tencent-Hunyuan/Hunyuan3D-2.1 · https://raw.githubusercontent.com/Tencent-Hunyuan/Hunyuan3D-2.1/main/LICENSE
- TRELLIS: https://github.com/microsoft/TRELLIS · https://raw.githubusercontent.com/microsoft/TRELLIS/main/README.md
- TRELLIS.2: https://github.com/microsoft/TRELLIS.2
- Stable Fast 3D: https://huggingface.co/stabilityai/stable-fast-3d · https://github.com/Stability-AI/stable-fast-3d
- SPAR3D: https://huggingface.co/stabilityai/stable-point-aware-3d · https://github.com/Stability-AI/stable-point-aware-3d
- TripoSR: https://github.com/VAST-AI-Research/TripoSR
- Shap-E: https://github.com/openai/shap-e · https://huggingface.co/openai/shap-e

##### What the study did not settle

- USD per Meshy API credit, and whether a plan's monthly credits pay for API calls.
- Rodin: face counts per tier, the full list of formats, the price of a credit on the Business plan.
- Typical triangle counts of a finished model for Tripo, Rodin and Tencent: their pages give limits and options only.
- The licence of outputs for Tencent's hosted API, Stability's API, fal and Replicate.
- Tripo's free credits and web plans (the page refused the fetch).

#### Part 2: one try

Rules kept: no account, login, key, payment, form or CAPTCHA. Only `curl` with its own user agent (`curl/8.7.1`). Nothing installed; nothing downloaded was executed. Each request carried only the short description; the Shap-E endpoint also takes three numbers, sent at the demo's defaults (seed 0, guidance 15, steps 64).

Descriptions sent:

- car: `a small four-door car, low-poly game asset`
- town house: `a two-storey town house with a pitched roof, low-poly game asset`
- tree: `a broadleaf street tree, low-poly game asset`
- street lamp: `a street lamp on a tall post, low-poly game asset`
- person: never sent; the quota refused first

##### Request by request

| # | time (PKT) | service | what was asked | status | time taken | answer |
|---|---|---|---|---|---|---|
| 1 | 15:30:34 | Hugging Face hub | is `hysts/Shap-E` running? | 200 | 1.2 s | running, on `zero-a10g` |
| 2 | 15:30:35 | Hugging Face hub | Spaces named "TextTo3D" | 200 | 1.2 s | 30 listed; 1 running (`yonnel/text-to-3d_flux_trellis`, `zero-a10g`), the rest in error or paused |
| 3 | 15:30:37 | Hugging Face hub | is `tencent/Hunyuan3D-2` running? | 200 | 0.9 s | running, on `zero-a10g` |
| 4 | 15:30:46 | Shap-E Space | its API description (`/gradio_api/info`) | 200 | 1.2 s | endpoint `/text-to-3d`: prompt, seed, guidance scale, steps; returns a model file |
| 5 | 15:30:48 | Hunyuan3D-2 Space | its API description | 404 | 1.1 s | `{"detail":"Not Found"}`; not pursued |
| 6 | 15:30:56 | Shap-E Space | POST `/call/text-to-3d`, the car | 200 | 0.9 s | an event id |
| 7 | 15:31:01 | Shap-E Space | GET the result | 200 | 0.9 s | `event: complete`, address of a .glb; at most 6 s after the POST |
| 8 | 15:31:08 | Shap-E Space | download the car's .glb | 200 | 2.1 s | 2,038,744 bytes |
| 9 | 15:31:41 | Shap-E Space | POST, the town house | 200 | 1.2 s | an event id |
| 10 | 15:31:42 | Shap-E Space | GET the result | 200 | 3.7 s | `event: complete`; 5 s after the POST |
| 11 | 15:31:46 | Shap-E Space | download the house's .glb | 200 | 2.0 s | 3,452,248 bytes |
| 12 | 15:31:52 | Shap-E Space | POST, the tree | 200 | 0.9 s | an event id |
| 13 | 15:31:53 | Shap-E Space | GET the result | 200 | 3.4 s | `event: complete`; 4 s after the POST |
| 14 | 15:31:56 | Shap-E Space | download the tree's .glb | 200 | 2.0 s | 2,013,236 bytes |
| 15 | 15:31:59 | Shap-E Space | POST, the street lamp | 200 | 1.1 s | an event id |
| 16 | 15:32:00 | Shap-E Space | GET the result | 200 | 1.2 s | `event: error`, the refusal below. Stopped with this service |
| 17 | 15:32:23 | Hugging Face hub | Spaces named "3d", by likes | 200 | 1.5 s | every running text-to-3D Space is on `zero-a10g`: the same quota |
| 18 | 15:32:25 | Hugging Face hub | Spaces named "shap-e" | 200 | 1.2 s | no other Shap-E demo |
| | about 15:32 | | paused by a limit; resumed 18:36:45 | | | |
| 19 | 18:38:14 | Meshy API | POST text-to-3d, the lamp, no key | 401 | 1.3 s | `{"message":"Missing API key"}` |
| 20 | 18:38:15 | Tripo API | POST text-to-model, the lamp, no key | 401 | 2.6 s | `{"code":2,"status":"error","message":"Authentication required","suggestion":"Check if your credentials is valid"}` |
| 21 | 18:38:18 | Rodin API | POST `/api/v2/rodin`, the lamp, no key | 401 | 2.4 s | `{"error":"UNAUTHORIZED","message":"Active API key is required."}` |
| 22 | 18:38:20 | fal queue | POST `hunyuan3d-v3/text-to-3d`, the lamp, no key | 401 | 1.9 s | `{"detail":"Cannot access application \"fal-ai/hunyuan3d-v3-text-to-3d\". Authentication is required to access this application."}` |
| 23 | 18:38:22 | Replicate API | POST a prediction of `tencent/hunyuan3d-2`, the lamp, no token | 401 | 1.5 s | `{"title":"Unauthenticated","detail":"You did not pass an authentication token","status":401}` |
| 24 | 18:38:29 | Hugging Face hub | source of `jainarham/trellis-3d-api`, the one 3D demo not on the shared GPU | 200 | 2.1 s | it relays to `microsoft/TRELLIS.2` and to image Spaces: the same quota behind a relay. Not called |

The refusal in full (request 16):

```
event: error
data: {"error": "You have exceeded your ZeroGPU quota (60s requested vs. 0s left). Try again in 0:00:00. Authenticate with a Hugging Face token for more quota - https://huggingface.co/settings/tokens", "duration": 10, "visible": true, "title": "ZeroGPU quota exceeded"}
```

After it I made no further request to any Space on the shared GPU, and did not retry after the pause.

The quota's page says an unauthenticated caller has 2 minutes of GPU a day. Three generations of 4 to 6 seconds emptied it here. I did not find out why. "60s requested" suggests each call reserves 60 seconds, and the quota may be counted per network address shared with other people; both are guesses.

##### The three files

All three pass `ow model check`. Generation time is wall time from the POST to the finished result.

| thing | file | bytes | triangles | vertices | textures | rig, animation | mesh on the GPU | generation |
|---|---|---|---|---|---|---|---|---|
| car | `downloads/shap-e-car/car.glb` | 2,038,744 | 101,884 | 50,944 | 0 files | skins 0, animations 0 | 3,260,368 bytes | at most 6 s |
| town house | `downloads/shap-e-house/house.glb` | 3,452,248 | 172,572 | 86,272 | 0 files | skins 0, animations 0 | 5,521,744 bytes | 5 s |
| tree | `downloads/shap-e-tree/tree.glb` | 2,013,236 | 100,620 | 50,298 | 0 files | skins 0, animations 0 | 3,219,360 bytes | 4 s |

What the files are, from their glTF headers:

- One mesh, written by `trimesh`, with `POSITION` and `COLOR_0` only. No normals, UV, material or image.
- Colour is per vertex and dark: mean RGB 62, 24, 23 (car), 62, 45, 29 (house), 8, 12, 4 (tree).
- Each is centred on the origin and about 2 units on its longest side (car as delivered: 1.98 x 0.93 x 0.73), so it stands half under the ground until the `.toml` gives `scale` and `at`. I set the car to 4.17 m long, the house to 7.04 m high, the tree to 5.94 m high.

What the pictures show:

- **Car**: a boxy saloon with four wheel bumps; no windows or doors, soft edges. Recognisable.
- **Town house**: a gabled house with a dormer and a step; wavy walls and a hole torn in one wall.
- **Tree**: a layered cone on a short trunk; a conifer, though a broadleaf tree was asked for.
- All three are drawn plain white. **`ow` does not draw `COLOR_0`**, and it reports "materials 1" for a file that has none. A generated model that carries its colour per vertex loses it in `ow`.

#### What an agent can do today

**With no account.** Call a public demo Space on Hugging Face with `curl`. It works and is fast, but the shared GPU allowed three Shap-E generations, and the text-to-3D model reachable that way is from 2023. The better open models are on the same Spaces and quota, and most take an image, which this try was not allowed to send.

**With a free Hugging Face account and token, no payment.** 5 minutes of GPU a day by the same page. Not tried: it needs an account.

**With a paid key.** The five things, textured (all arithmetic mine, from the published per-call figures):

| service | the five things | the person, rigged | what must exist first |
|---|---|---|---|
| Tripo API | 5 x 20 credits = 1.00 USD (low-poly add-on +0.50 USD) | +25 credits = 0.25 USD | account, key, credits bought in 1 USD steps |
| Tencent HY 3D, Professional | 5 x 25 = 125 credits: free inside the 200 credits of a new account, otherwise 2.50 USD | +10 credits = 0.20 USD | a Tencent Cloud account |
| Tencent HY 3D, Express | 5 x 15 credits = 1.50 USD | as above | as above |
| fal, Hunyuan3D v3 text to 3D | 5 x 0.375 = 1.88 USD (LowPoly 2.25 USD) | not offered on that page | account and key |
| fal, Rodin v2 | 5 x 0.40 = 2.00 USD | not found | account and key |
| Meshy API | 5 x 30 = 150 credits | +5 (rig) +3 (one animation) | Pro plan, 20 USD a month, 1,000 credits; USD per API credit not found |
| Rodin's own API | 5 x 0.5 = 2.5 credits | not found | Business plan, 120 USD a month |
| Stability, Stable Fast 3D | 5 x 0.10 = 0.50 USD, each from an image (the image is extra) | no | a key; 25 free credits cover two |

**With open weights on one's own GPU.** No price per model and MIT for TRELLIS, TRELLIS.2 and TripoSR, but an NVIDIA GPU with 16 to 24 GB on Linux by their pages, and an image first for the good ones.
