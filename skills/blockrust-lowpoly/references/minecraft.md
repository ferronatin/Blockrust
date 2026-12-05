# Minecraft-style models

Set `"style": "minecraft"` and a `kind` to build models that look like they
belong in Minecraft: everything is boxes, every box is whole pixels, and
every face is pixel art at the game's texel density (1 texel per unit, 16
per block). Textures are generated from materials and ASCII art and packed
into one atlas with Minecraft's UV layouts.

Make original designs. Take inspiration from the game's look, but don't copy
Mojang's textures or mobs pixel for pixel.

**The fastest route to a model that looks right: start from a template**
(below), change colours, face and markings, add a few parts, then let
`review_model` (it also rides along with every build) tell you what still
looks off.

## Kinds

| kind | edition (default) | format | coordinates | UV |
| --- | --- | --- | --- | --- |
| `block` | `java` → Java block model; `bedrock` → Bedrock block | `java_block` / `bedrock_block` | Java: the block is `0..16` on every axis | per face |
| `item` | `java` → Java item model; `bedrock` → Bedrock geometry | `java_block` / `bedrock` | Java: `0..16`, centred at `8, 8, 8` | per face |
| `entity` | `bedrock` → Bedrock entity; `java` → modded entity | `bedrock` / `modded_entity` | feet at `y = 0`, centred on `x = 0, z = 0`, faces **-Z** | box UV |

Java rules (checked): a box rotates on **one axis**, by **-45, -22.5, 22.5 or 45**
degrees; everything stays inside `-16..32`; Java blocks/items **cannot be
animated** (use an entity, or `edition: bedrock` for animated items).

## Templates (start here)

A template is a ready-made body with vanilla proportions, a face, painted
mob lighting and fitting animations. Customise it instead of starting from
an empty spec:

```json
{"name": "Mushroom Cow", "template": "quadruped", "build": "cow",
 "palette": {"main": "#b8312f", "belly": "#e8d8c4"},
 "face": "cute", "markings": {"type": "spots", "color": "white"},
 "parts": [
   {"name": "head", "add_shapes": [{"type": "box", "from": [-1, 23, -13], "to": [1, 25, -11], "color": "white", "material": "solid"}]},
   {"name": "mushroom", "parent": "body", "pivot": [2, 20, 2], "shapes": [{"type": "box", "from": [0, 20, 0], "to": [4, 23, 4], "color": "main", "material": "solid", "faces": {"up": {"art": [".w..", "...w", "w...", "..w."], "colors": {"w": "white"}}}}]}
 ],
 "remove": ["tail"],
 "extra_animations": [{"name": "wag", "preset": "wag", "tail": ["tail"]}]}
```

| template | builds | what you get |
| --- | --- | --- |
| `quadruped` | `pig`, `cow`, `wolf`, `cat`, `bear` | body, head with face and snout, ears, 4 legs, tail; walk, idle, graze, look_around |
| `biped` | `humanoid`, `villager`, `chibi`, `golem` | head (hair cap), body, arms, legs; walk, idle, attack |
| `bird` | `chicken`, `parrot` | feathered body, head, beak, wings, legs, tail; walk, fly, idle |
| `fish` | `cod`, `tropical` | scaled body, head with side eyes, tail and fins; swim, idle |
| `insect` | `bee`, `spider` | striped body + glass wings / 8 splayed legs; fly or walk, idle, attack |
| `slime` | `slime` | cute cube; hop, idle |
| `item` | `sword`, `pickaxe`, `axe`, `shovel`, `hoe`, `gem` | original 16×16 sprite with outline, light edge and handle, handheld display |
| `block` | `crate`, `machine`, `pillar`, `chest`, `plant`, `slab`, `stairs`, `ore` | full block / furniture / crossed-plane plant |

Template keys:
- `build`: the variant (default: the first one).
- `palette` roles, all optional (missing ones are derived from `main`):
  `main`, `dark` (limbs, shading), `belly` (underside, snout), `accent`
  (beak, guard, ore, flowers), `eye` (glowing eyes), `ink` (pupils), `white`,
  `nose`, `horn`, `hair`, `trim` (outline/darkest), `wood`, `wood_dark`.
- `face`: `normal`, `cute` (big eyes + blush), `angry` (brows), `sleepy`,
  `glow` (eye-colour eyes: spiders, golems, spirits), `beady` (1 px), `none`.
- `material`: the coat (default per build: `hide`, `fur`, `feathers`,
  `scales`, `skin`...). `markings` and `belly` (true/false) as below.
- `parts`: merged **by name** with the template's parts: keys you give
  replace the template's, `shapes` replaces the shapes, `add_shapes` appends;
  new names add parts. `remove`: part names to drop.
- `animations` replaces the template's; `extra_animations` adds to them.

Template part names: `body`, `head`, `ear_right`/`ear_left`,
`leg_front_right`... (quadrupeds), `leg_right`/`leg_left`,
`arm_right`/`arm_left` (bipeds), `wing_right`/`wing_left`, `tail`, `fin_*`.
Mirrored parts (`_left`) come from `mirror_x` on the `_right` part.

## Top level

```json
{
  "style": "minecraft",
  "kind": "entity",
  "name": "Capybara",
  "palette": {"fur": "#9b6a43", "ink": "#1d1410", "white": "#f6f1e7"},
  "colors": {"#": "ink", "w": "white"},
  "display": "handheld",
  "texture_size": 64,
  "seed": 3,
  "parts": [ ... ],
  "animations": [ ... ]
}
```

- `colors`: default characters for ASCII art (`"#": "ink"`). Values can be a
  palette name, a hex colour, `transparent`, or a shade of a palette colour:
  `"fur-1"`, `"fur+2"` (darker / lighter steps of the generated ramp).
- `display` (blocks/items): `block`, `item` (flat items), `handheld` (tools and
  weapons, default for items) or your own `{"gui": {"rotation": [..],
  "translation": [..], "scale": [..]}, ...}`.
- `texture_size`: minimum atlas size (16, 32, 64...). The atlas grows as needed.

Parts work as in the low-poly spec (`name`, `parent`, `pivot`, `rotation`,
`mirror_x`). For entities, `mirror_x` mirrors a part and its children **and
reuses the same texture region mirrored** (`mirror_uv`), exactly like
vanilla legs and arms.

## Shapes

### box

```json
{"type": "box", "from": [-4, 8, -16], "to": [4, 16, -7], "color": "fur",
 "material": "fur", "border": "bevel", "inflate": 0.25,
 "rotation": [0, 0, 22.5], "origin": [0, 12, -11],
 "faces": {
   "north": {"art": ["........", ".#w..w#.", ".##..##."], "at": [0, 1]},
   "up": {"material": "grass_top", "color": "moss"},
   "down": null
 }}
```

- Sizes must be whole pixels (a warning tells you otherwise). `inflate`
  grows the box without changing its texture (armor layers, hair, fur).
- `material`: the face pattern; `color` its base colour; `accent` a second
  colour; `border`: `bevel` (light top-left, dark bottom-right: crisp
  blocks and metal), `dark` (outline: items and cute mobs), `light`; `noise`:
  0 (clean) to 2 (busy), default 1.
- `faces.<dir>`: a material name string, an object with `material` /
  `color` / `accent` / `border` and/or `art`, or `null` to hide the face.
  `art` rows are drawn over the material (`.` and space keep the pattern).
  Without `at`, art is centred on the face. Face sizes: north/south `w × h`,
  east/west `d × h`, up/down `w × d` (w = x size, h = y size, d = z size).
- Faces of the same size and material share their pixels (like a block that
  uses one texture on every side); set `"vary_faces": true` for variety.

**Mob textures** (what makes an entity look vanilla instead of like a dirt
block with a face):
- `shading`: painted lighting, on by default for entities (lighter top,
  bright rim on the top row of side faces, darker lower rows and underside).
  `"none"` turns it off (glass, wings), a number scales it (0.5 softer).
- `belly`: `"belly"` or `{"color": "belly", "height": 0.35}`: lighter
  underside and lower sides with a dithered edge.
- `markings`: one or a list of `{"type": ..., "color": ..., "amount": 1}`:
  `spots` (cow patches), `bands` (bee/tiger stripes across the body),
  `back` (dorsal stripe), `speckles`, `socks` (darker feet), `cap` (hair or
  a cap: the top, upper sides, more at the back, ragged fringe).
- `transparent: true`: start the faces empty (only `art` shows): flowers,
  crossed-plane plants, decals.

### sprite (items)

```json
{"type": "sprite", "art": [
  "............###.",
  "...........#ssr#",
  "..."
], "colors": {"#": "outline", "s": "shine", "r": "ruby"}}
```

Extrudes pixel art one pixel deep, one box per horizontal run of pixels,
exactly like Minecraft's `item/generated`: the south face shows the art, the
north face the mirror image, and the side faces the edge pixels. Items are
centred in the block (16×16 art fills `0..16`). Options: `thickness`, `pixel`
(size of one art pixel), `at` (bottom-left-front corner), `rotation`,
`origin`. In entities a sprite is centred on `x = 0` at the bone's feet: put
it in a hand bone to hold it.

### Materials

| material | looks like | uses `accent` for |
| --- | --- | --- |
| `solid` | flat colour with rare speckles | |
| `noise`, `dirt`, `sand`, `netherrack` | speckled ground | |
| `stone`, `obsidian` | soft stone blotches | obsidian glints |
| `cobblestone` | rounded stones with dark gaps | |
| `planks` | 4-px boards, seams, grain | |
| `log` / `log_top` | bark stripes / rings | bark ring colour |
| `bricks`, `stone_bricks` | offset bricks | mortar |
| `leaves`, `grass_top`, `slime` | clustered foliage | |
| `grass_side` | dirt with a hanging grass fringe | dirt colour |
| `ore` | stone with ore clusters (base = ore) | stone colour |
| `wool` | woven fabric | |
| `metal` | brushed metal: light top, dark bottom, glint | |
| `gem` | diagonal facets | |
| `hide` | smooth mob skin, soft patches (pigs, cows, frogs) | |
| `fur` | soft vertical clumps of strands (wolves, cats, bears) | |
| `feathers` | overlapping feather rows with shadowed edges | |
| `scales` | overlapping scales | |
| `chitin` | glossy plates with a highlight and seams (insects, shells) | |
| `cloth` | fine weave with seams (shirts, robes, capes) | |
| `skin` | almost flat (faces, hands) | |
| `glass` | framed, with streaks | |
| `checker`, `stripes` | two-colour patterns | second colour |
| `gradient` | light top to dark bottom | |

## Animation presets

Instead of (or as well as) keyframes, an animation can name a preset and
the bones it drives. Explicit `bones` merge on top of the preset.

```json
{"name": "walk", "preset": "walk", "legs": ["leg_front_right", "leg_front_left", "leg_back_right", "leg_back_left"],
 "arms": ["arm_right", "arm_left"], "body": "body", "head": "head", "tail": ["tail", "tail_tip"],
 "speed": 1.0, "amplitude": 1.0}
```

| preset | what it does | needs |
| --- | --- | --- |
| `walk`, `run` | limbs swing (quadrupeds in diagonal pairs, bipeds alternate, arms opposite to legs), body bobs, bipeds sway their hips, head nods, ears and tail lag behind | `legs` (+ `arms`, `body`, `head`, `tail`, `ears`; `axis: "y"` for sideways legs like spiders) |
| `idle` | breathing, head looks around, arms and tail sway, ears flick, wings and fins rest | any of `body`, `head`, `arms`, `tail`, `ears`, `wings`, `fins` |
| `graze` | head down to the ground, two nibbles, back up; tail swishes | `head` (+ `body`, `tail`) |
| `wag` | fast tail wag, segments lag | `tail` |
| `swim` | body sways, tail whips opposite a beat late, fins paddle | `body` (+ `tail`, `fins`) |
| `sit` | sits down and stays (front legs straight, back legs folded) | `body`, `legs` (+ `head`) |
| `look` | head turns left and right | `head` |
| `fly` | wings flap, body bobs, legs tucked | `wings` (+ `body`, `legs`) |
| `attack` | anticipation (wind-up with a body twist), a fast strike that overshoots, settle; or a head lunge | `arms` or `head` (+ `body`) |
| `swing` | weapon swing of a held item bone | `bones` or `arms` |
| `hop` | squash, jump, stretch, land (slimes, frogs) | `body` |
| `spin`, `bob`, `showcase` | turntable spin / float for items and blocks | `bones` or `body` |
| `death` | falls over and stays down | `body` |

Sides are found from each bone's pivot (x > 0 is the model's right), so
names don't matter. `speed` scales the tempo, `amplitude` the angles,
`length` overrides the duration.

## Art direction for Minecraft-style models

**Proportions.** Use the game's chunky building blocks: heads 8×8×8 (big
mobs 10×10×10), bodies 8–12 wide, legs 4×6×4 (quadrupeds) or 4×12×4
(bipeds), arms 4×12×4, small animals ~half that. Faces get 2-pixel eyes
with a 1-pixel highlight; snouts and noses are separate small boxes that
stick out 1–3 px. Keep the box count low: mobs 6–20 boxes, items 3–15 or a
sprite, blocks 1–12.

**Pixel art.**
- Use 3–5 shades per material; the materials generate them with warm
  highlights and cool shadows. Add your own shades with `name+1` / `name-1`.
- Readable at 16 px: strong silhouettes, a dark outline (`#`) around sprites,
  one bright highlight line on blades and gems, darker pixels where parts
  meet.
- Swords and tools: draw the 16×16 sprite diagonally from bottom-left
  (handle) to top-right (tip), 2–3 px wide blade with an outline, a light
  edge on the upper side and a darker edge below, a cross guard 3–5 px
  wide, a 1–2 px pommel.
- Blocks: one material per face family (top / side / bottom), `bevel` on
  crafted blocks (bricks, metal, crates), `noise` 0.5–0.8 for calm
  surfaces. Decorations go in `art` on top of the material.
- Mobs: `fur`, `skin`, `scales` or `wool` bodies; faces drawn with `art` on
  the north face of the head; a slightly darker colour on legs and the belly
  (bottom faces are darker automatically).
- Colour: 5–8 palette colours, one accent (eyes, gems, flowers), near-black
  ink (`#1d1410`-ish) instead of pure black.

**Animation.** Minecraft motion is snappy and readable: limbs swing 25–40°,
walk cycles last 0.8–1.2 s, idles 2–4 s with subtle breathing, attacks
0.4–0.7 s. Every mob gets `idle` and `walk`; add `attack`, `fly`, `look`
or `hop` when they fit.

## Animated textures

`"texture_animation": {"effect": "glow", "frames": 8, "frametime": 2}` makes
the texture a flipbook (`.png` strip + `.png.mcmeta`) in Java packs and
GeckoLib: works on Java items and blocks, which cannot move. Effects:
`glow` (bright/saturated pixels pulse: ores, gems, runes), `pulse` (whole
texture), `shimmer` (a glint sweeps across: blades), `hue` (rainbow),
`flicker` (fire, lanterns). Options: `only` (`bright` or `all`),
`strength`, `interpolate`.

## Reference images

When the user shares a picture, call `palette_from_image` (a file path or
base64) for its exact colours mapped to template roles, then read the
proportions from the image yourself.

## Checking

1. Every `build_model` / `edit_model` result has a `review` (score 0-100 and
   findings); `review_model` gives the full report. Fix `problem`s, then
   `warning`s (flat or noisy textures, low contrast, a mob without a face,
   pivots away from joints, z-fighting, floating cubes, sinking into the
   ground, limbs that never move). Aim for 90+.
2. `render_preview` with `views: ["front", "three_quarter", "back"]`. Items
   and Java blocks are shown from the south like the game's inventory.
3. Items/blocks: `render_preview` with `display: "gui"` and
   `display: "thirdperson_righthand"` to check how they sit in slots and hands.
4. Entities: render each animation as a contact sheet.

## Variants and sets

`make_variants` builds several versions at once and previews them side by
side: colour variants and rarities (`"variants": [{"name": "Frost Sword",
"palette": {"main": "#9fe3ff"}}, ...]`, any spec key can change), a full
tool set from one material (`"set": "tools", "material_name": "ruby",
"palette": {...}`), or block states (each variant gets a `"state"`, export
with `"property": "open"` → one blockstate with `open=closed`/`open=open`).
`export` packs them all together.

## Shipping

- `java_resource_pack`: folder + `.zip` (model, texture [+ `.mcmeta`],
  `items/<id>.json` for 1.21.4+, blockstate for blocks, `pack.mcmeta`).
- `bedrock_addon`: folder + `.mcaddon`. Mobs: geometry, texture, animations,
  client entity, wandering AI and spawn egg. **Items become attachables**:
  the 3D model shows in the hand and plays its animations (animated swords
  and wands on Bedrock).
- `geckolib`: assets for a Fabric/Forge/NeoForge mod with GeckoLib 4 plus
  Model/Renderer/Entity or Item classes: **animated mobs and animated items
  on Java**.
- `gltf` / `glb`: Blender, Unity, Godot, three.js, with bones and baked
  animations (16 px = 1 m).
- `save_model`: the `.bbmodel` (opens in Blockrust and Blockbench).
