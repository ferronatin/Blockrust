---
name: blockrust-lowpoly
description: Design, texture, animate and export beautiful Minecraft-style models (blocks, items, swords and tools, mobs and entities with pixel-art textures and animations) and smooth low-poly 3D models with the Blockrust MCP server or CLI. Use when asked to make, model, texture, animate or export a Minecraft model, block, item, sword, mob, entity, resource pack, add-on, GeckoLib mod asset, Blockbench/.bbmodel model, glTF, or a low-poly 3D asset.
---

# Blockrust: Minecraft-style and low-poly models

Blockrust turns a declarative JSON spec into a rigged, textured, animated
Blockbench model, renders previews so you can see your work, reviews its
quality, and exports ready-to-use Minecraft packs. Two styles:

- **Minecraft** (`"template"`, or `"style": "minecraft"` + `kind`): boxes
  only, whole pixels, pixel-art textures at 16 texels per block, painted mob
  lighting, Minecraft UV layouts, display presets, animation presets, Java
  resource packs, Bedrock add-ons and GeckoLib. The default for anything
  Minecraft: blocks, items, swords, tools, mobs.
- **Low-poly** (no `style`): smooth faceted shapes (spheres, cones,
  meshes) with flat palette shading, for games, renders and 3D printing.

"4D" means 3D plus animation: animate every mob and creature.

## Tools

Use whichever is available:

1. **MCP tools** (server `blockrust`): `get_guide`, `list_examples`,
   `get_example`, `build_model`, `edit_model`, `get_model`, `render_preview`,
   `review_model`, `make_variants`, `palette_from_image`, `save_model`,
   `open_model`, `export_model`, `open_in_app`.
2. **CLI** (`blockrust-mcp`): `build spec.json out.bbmodel --png
   preview.png`, `render out.bbmodel frames.png --view left --animation walk
   --times 0,0.25,0.5,0.75`, `review out.bbmodel`, `export out.bbmodel
   java_resource_pack pack --namespace mymod`, `example mc_capybara`. Look at
   the PNGs with your image viewer.

## Workflow

1. **Read the guide** before the first model: `references/minecraft.md` for
   Minecraft style (with MCP: `get_guide` with `topic: "minecraft"`), plus
   `references/spec.md` and `references/design-guide.md` for low-poly.
2. **Start from a template** whenever one fits (`quadruped` pig/cow/wolf/cat/
   bear, `biped` humanoid/villager/chibi/golem, `bird`, `fish`, `insect`
   bee/spider, `slime`, `item` sword/pickaxe/axe/shovel/hoe/gem, `block`
   crate/machine/pillar/chest/plant/slab/stairs/ore): vanilla proportions,
   face, mob lighting and animations come for free. Customise palette roles,
   `face`, `material`, `markings`, and add or replace parts by name. Open the
   closest example from `assets/minecraft/` for ideas. If the user shared a
   reference picture, run `palette_from_image` first.
3. **Plan** in a few lines: kind and edition, silhouette, 5–8 colours, which
   material each box uses, which faces get pixel art, bones and pivots,
   animations.
4. **Build** the whole model in one `build_model` call, animations included.
5. **Fix what the review says.** Every build result has a `review` (score and
   findings). Fix problems, then warnings, until the score is 90+.
6. **Critique the preview** yourself too: silhouette, readable face and
   sprite, contrast between neighbouring boxes, facing (entities look at -Z;
   items and blocks are shown from the south like in the inventory). Fix with
   `edit_model` (`upsert_parts` replaces parts by name). Do 2–3 passes.
7. **Check** `render_preview` from `back` and `left`; items/blocks with
   `display: "gui"` and `display: "thirdperson_righthand"`; every animation
   as a contact sheet.
8. **Deliver**: `save_model` (`.bbmodel`), then `export_model`:
   `java_resource_pack` (items/blocks, `.zip`), `bedrock_addon` (mobs with a
   spawn egg; items become animated attachables), `geckolib` (animated mobs
   and items for Java mods), `gltf`/`glb` (Blender, Unity, Godot). For colour
   variants, rarities, tool sets or block states use `make_variants`. Tell the
   user the paths and how to use them in game (the export result says how).

## Quality bar (Minecraft style)

- Vanilla-like proportions: 8×8×8 heads, 4-wide limbs, chunky bodies, 2-pixel
  eyes with a highlight; few boxes.
- Calm, readable textures: `hide`, `fur`, `feathers`, `scales`, `skin`,
  `cloth` for mobs (not `dirt`/`noise`), a lighter belly, a few markings;
  3–5 shades per material; one accent colour; original designs, not copies of
  Mojang's textures.
- Swords and tools: 16×16 sprite from bottom-left handle to top-right tip
  (the `item` template draws one), or a 3D model of boxes for "custom 3D"
  weapons. Use `texture_animation` (`shimmer`, `glow`) to make Java items come
  alive.
- Animations that read: limbs 25–40°, walks ~1 s, idles 2–4 s with breathing
  and ear flicks, attacks with a wind-up, loops that end where they start.
- Review score 90+.

## Errors

Build errors point at the exact spot (`parts[2] (head).shapes[0].faces.north:
art uses 'x' but "colors" does not define it`); fix it and rebuild. Java rules
(one rotation axis, multiples of 22.5°, no animations) are reported with the
fix to apply.
