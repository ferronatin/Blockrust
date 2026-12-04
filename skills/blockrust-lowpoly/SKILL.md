---
name: blockrust-lowpoly
description: Design and build beautiful animated low-poly 3D models (creatures, plants, props, buildings) as Blockbench .bbmodel, OBJ or Minecraft Bedrock files with the Blockrust MCP server or CLI. Use when asked to make, model, sculpt, animate or export a low-poly / voxel-style / Blockbench / Minecraft-style 3D model or asset.
---

# Blockrust low-poly models

Blockrust turns a declarative JSON spec (parts → shapes → palette colors →
animations) into a rigged, textured, animated Blockbench model, and renders
previews so you can see and refine your work. "4D" requests mean 3D plus
animation: always animate.

## Tools

Use whichever is available, in this order:

1. **MCP tools** (server `blockrust`): `get_guide`, `list_examples`,
   `get_example`, `build_model`, `edit_model`, `get_model`, `render_preview`,
   `save_model`, `open_model`, `export_model`, `open_in_app`.
2. **CLI** (`blockrust-mcp` on PATH or in `target/release/`):
   `blockrust-mcp build spec.json out.bbmodel --png preview.png [--obj out.obj]`,
   `blockrust-mcp render out.bbmodel frames.png --view left --animation walk --times 0,0.25,0.5,0.75`,
   `blockrust-mcp example fox`. Write the spec to a file, build, then look at
   the PNG with your image viewing tool.

## Workflow

1. **Read the references** before the first model in a session:
   `references/design-guide.md` (art direction) and `references/spec.md`
   (spec format). With MCP, `get_guide` returns both. Look at one example in
   `assets/examples/` close to the request (fox, penguin, pine_tree,
   mushroom_house, crystal).
2. **Plan briefly** (in your head or one short message): the silhouette and
   the 2–3 exaggerated features, a 4–8 color palette, the part hierarchy with
   pivots at the joints, and which animations (always `idle`; plus `walk`,
   `fly`, `sway`, `spin`... as fitting).
3. **Build the whole model in one `build_model` call** with every part and
   animation. Units are 1/16 block, y up, the model faces -Z and stands on y = 0.
4. **Critique the preview** honestly against the checklist in the design
   guide (silhouette, gaps, ground contact, facing, palette contrast). Fix with
   `edit_model` (`upsert_parts` replaces whole parts by name). Do 2–3 passes.
5. **Check other angles and motion**: `render_preview` with
   `views: ["back", "left"]`, then each animation as a contact sheet
   (`animation: "walk"`). Fix pivots that rotate around the wrong point.
6. **Deliver**: `save_model` to a sensible path (e.g. `models/<name>.bbmodel`)
   and export what the user needs (`obj` for Blender/engines,
   `bedrock_geometry` + `bedrock_animation` for Minecraft — boxes only, set
   `"format": "bedrock"` — or `png` for a picture). Tell the user the paths
   and how to open the file (Blockrust or Blockbench). If they want to watch
   it live, `open_in_app` opens the desktop editor, which reloads on every edit.

## Quality bar

- Stylized proportions (big head, chunky body), overlapping shapes, no gaps.
- Small harmonious palette, no pure black/white, one accent color.
- Smooth looping animations with offsets and follow-through, angles large
  enough to read (15–35°), loops that end where they start.
- Name parts clearly (`leg_front_left`, `tail_tip`), model one side and use
  `mirror_x`.

## Errors

Build errors name the exact spec path (`parts[3] (tail).shapes[0]: missing
"radius"`): fix that spot and rebuild. Warnings (below ground, too many
colors) are worth fixing too.
