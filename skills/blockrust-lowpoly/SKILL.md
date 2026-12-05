---
name: blockrust-lowpoly
description: Design, texture, animate and export beautiful Minecraft-style models (blocks, items, swords and tools, mobs and entities with pixel-art textures and animations) and smooth low-poly 3D models with the Blockrust MCP server or CLI. Use when asked to make, model, texture, animate or export a Minecraft model, block, item, sword, mob, entity, resource pack, add-on, Blockbench/.bbmodel model, or a low-poly 3D asset.
---

# Blockrust: Minecraft-style and low-poly models

Blockrust turns a declarative JSON spec into a rigged, textured, animated
Blockbench model, renders previews so you can see your work, and exports
ready-to-use Minecraft packs. Two styles:

- **Minecraft** (`"style": "minecraft"` + `kind`): boxes only, whole pixels,
  pixel-art textures at 16 texels per block, Minecraft UV layouts, display
  presets, animation presets, Java resource packs and Bedrock add-ons. This is
  the default for anything Minecraft: blocks, items, swords, tools, mobs.
- **Low-poly** (no `style`): smooth faceted shapes (spheres, cones,
  meshes) with flat palette shading, for games, renders and 3D printing.

"4D" means 3D plus animation: animate every mob and creature.

## Tools

Use whichever is available:

1. **MCP tools** (server `blockrust`): `get_guide`, `list_examples`,
   `get_example`, `build_model`, `edit_model`, `get_model`, `render_preview`,
   `save_model`, `open_model`, `export_model`, `open_in_app`.
2. **CLI** (`blockrust-mcp`): `blockrust-mcp build spec.json out.bbmodel --png
   preview.png`, `blockrust-mcp render out.bbmodel frames.png --view left
   --animation walk --times 0,0.25,0.5,0.75`, `blockrust-mcp example
   mc_capybara`. Look at the PNGs with your image viewer.

## Workflow

1. **Read the guide** before the first model: `references/minecraft.md` for
   Minecraft style (with MCP: `get_guide` with `topic: "minecraft"`), plus
   `references/spec.md` and `references/design-guide.md` for low-poly. Open the
   closest example from `assets/minecraft/` (ruby_sword, war_hammer,
   amethyst_ore, lantern_block, capybara, mini_golem, glow_moth) or
   `assets/examples/`.
2. **Plan** in a few lines: kind and edition (Java item/block, Bedrock
   entity), the silhouette with vanilla-like proportions, 5–8 palette colours,
   which material each box uses, which faces get pixel art, the bones and
   their pivots, and the animations.
3. **Build** the whole model in one `build_model` call, animations included
   (presets `walk`, `idle`, `attack`, `fly`, `look`, `hop`... or keyframes).
4. **Critique the preview** against the guide: silhouette, whole-pixel sizes,
   readable faces and sprites, outlines, contrast between neighbouring
   boxes, feet on the ground, facing (entities look at -Z; items and blocks are
   shown from the south like in the inventory). Fix with `edit_model`
   (`upsert_parts` replaces parts by name). Do 2–3 passes.
5. **Check** `render_preview` from `back` and `left`; items/blocks with
   `display: "gui"` and `display: "thirdperson_righthand"`; every animation as
   a contact sheet.
6. **Deliver**: `save_model` (`.bbmodel`), then `export_model`
   `java_resource_pack` (items/blocks: folder + `.zip` for
   `.minecraft/resourcepacks`) or `bedrock_addon` (entities: `.mcaddon` with
   resource + behaviour packs and a spawn egg). Tell the user the paths and
   how to use them in game (the export result says how).

## Quality bar (Minecraft style)

- Vanilla-like proportions: 8×8×8 heads, 4-wide limbs, chunky bodies, 2-pixel
  eyes with a highlight; few boxes.
- Pixel art with 3–5 shades per material, a dark outline on sprites, bevels on
  crafted blocks and metal, one accent colour; original designs, not copies of
  Mojang's textures.
- Swords and tools: 16×16 sprite from bottom-left handle to top-right tip, or
  a 3D model of boxes for "custom 3D" weapons.
- Animations that read: limbs 25–40°, walks ~1 s, idles 2–4 s, loops that end
  where they start.

## Errors

Build errors point at the exact spot (`parts[2] (head).shapes[0].faces.north:
art uses 'x' but "colors" does not define it`); fix it and rebuild. Java rules
(one rotation axis, multiples of 22.5°, no animations) are reported with the
fix to apply.
