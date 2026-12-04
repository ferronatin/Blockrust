# Blockrust model spec

A model is one JSON object. `build_model` turns it into a Blockbench project
(`.bbmodel`) with bones, flat-shaded geometry, a generated palette texture and
animations. `edit_model` changes parts, colors and animations by name.

## Coordinates

- Units are Blockbench pixels: 16 units = 1 block (about 1 m). A fox is about
  12 long, a tree 30–60 tall, a house 40–80 wide.
- **y is up. The model stands on y = 0 and faces -Z** (its nose/face points to
  negative Z). Its right side is +X, its left side is -X.
- All positions are absolute model coordinates, also inside child parts.
- Rotations are degrees `[x, y, z]` in Blockbench's ZYX Euler order.

## Top level

```json
{
  "name": "Red Fox",
  "description": "optional note",
  "format": "auto",
  "shading": "gradient",
  "seed": 7,
  "palette": {"fur": "#e0763a", "cream": "#f6e3c4", "ink": "#2b2230"},
  "parts": [ ... ],
  "animations": [ ... ]
}
```

| key | meaning |
| --- | --- |
| `name` | Model name (also used for animation ids `animation.<name>.<anim>`). |
| `palette` | Named colors, `#rrggbb`. Shapes refer to them by name. Each color gets a light, dark and accent shade automatically. Shapes may also use a hex color directly. |
| `shading` | Default face coloring: `gradient` (default; tops light, bottoms dark), `flat` (one color) or `facets` (random light/dark/accent per face: rocks, crystals, foliage). Parts and shapes can override it. |
| `format` | `auto` (default): `bedrock` when the model only has plain boxes, else `free` (Blockbench "Generic Model", supports meshes). Force `bedrock` for Minecraft entities (boxes only). |
| `seed` | Seed for `jitter` and `facets` (change it to get a different random look). |

## Parts (bones)

```json
{"name": "head", "parent": "body", "pivot": [0, 9, -5], "rotation": [0, 0, 0],
 "mirror_x": false, "shading": "gradient", "shapes": [ ... ]}
```

- `name`: unique. Animations target parts by name.
- `parent`: optional part name. Children move with their parent when animated.
- `pivot`: the joint the part rotates around (shoulder, hip, neck, hinge...). Put
  it where the part attaches, not in its middle.
- `rotation`: rest rotation of the bone.
- `mirror_x: true` also creates a mirrored copy of this part **and all its child
  parts** on the other side (`leg_left` → `leg_right`, `ear_l` → `ear_r`,
  others get `_mirror`). Model the +X/-X side once.

## Shapes

Every shape has `type`, `color` (palette name or `#hex`) and optional `name`,
`shading`, `rotation`, `mirror_x` (mirrored copy inside the same part) and
`seed`.

### box

```json
{"type": "box", "from": [-3, 4, -5], "to": [3, 9, 5], "color": "fur"}
{"type": "box", "center": [0, 6.5, 0], "size": [6, 5, 10], "color": "fur",
 "rotation": [0, 0, 15], "origin": [0, 4, 0], "inflate": 0.2,
 "faces": {"up": "grass", "down": null}}
```

- `from`/`to` corners, or `center` + `size`.
- `rotation` turns the box around `origin` (default: its center).
- `faces` colors single faces (`north` = -Z/front, `south`, `east` = +X,
  `west`, `up`, `down`); `null` hides a face.
- Adding `taper` or `jitter` turns the box into a mesh (see below).

### sphere

```json
{"type": "sphere", "center": [0, 10, -6], "radius": 3, "subdivisions": 1, "color": "fur"}
{"type": "sphere", "center": [0, 6, 0], "size": [8, 6, 10], "color": "fur"}
```

Icosphere: `subdivisions` 0 = 20 faces (very faceted), 1 = 80 (default,
classic low-poly), 2 = 320 (smooth-ish). `size` makes an ellipsoid.

### cylinder, cone, pyramid, prism

```json
{"type": "cylinder", "base": [0, 0, 0], "radius": 2, "height": 12, "sides": 7, "color": "bark", "taper": 0.6}
{"type": "cone", "base": [0, 10, 0], "radius": 9, "height": 14, "sides": 7, "color": "leaves"}
{"type": "pyramid", "base": [0, 20, 0], "radius": 6, "height": -4, "color": "roof"}
```

- `base` is the center of the bottom face; the shape grows up by `height`
  (negative height grows downwards, e.g. icicles, beaks, hanging lamps).
- `sides`: 3–64 (cylinder/cone default 8, pyramid 4, prism 3). Odd numbers
  (5, 7) look more hand-made.
- `taper` (cylinders and boxes): top size factor; 0.6 = narrower top, 1.4 = flared.
- `scale`: `[x, y, z]` stretch, e.g. `[1, 1, 0.6]` for a flattened trunk.

### plane

```json
{"type": "plane", "center": [0, 0.01, 0], "size": [20, 20], "color": "grass"}
```

Flat on XZ; rotate it for walls or wings. Visible from both sides.

### mesh (free-form)

```json
{"type": "mesh", "origin": [0, 8, -7], "color": "beak",
 "vertices": [[-1, 0, 0], [1, 0, 0], [0, 0, -3], [0, 1, 0]],
 "faces": [[0, 2, 1], [0, 3, 2], [1, 2, 3], [0, 1, 3]]}
```

Vertices are relative to `origin`. Faces are triangles or quads (vertex
indices), listed counter-clockwise when seen from outside. Use it for beaks,
leaves, fins, wings, gems and anything the primitives can't make.

### Mesh options (sphere, cylinder, cone, pyramid, prism, plane, mesh, tapered/jittered box)

- `jitter`: moves every vertex randomly by up to this many units: turns clean
  primitives into rocks, bushes, clouds and terrain (0.2–1.0 is typical).
- `rotation`: turns the mesh around its base/center/origin.

## Animations

```json
{"name": "walk", "length": 1.0, "loop": true, "interpolation": "smooth",
 "bones": {
   "leg_left":  {"rotation": {"0": [25, 0, 0], "0.5": [-25, 0, 0], "1": [25, 0, 0]}},
   "leg_right": {"rotation": {"0": [-25, 0, 0], "0.5": [25, 0, 0], "1": [-25, 0, 0]}},
   "body":      {"position": {"0": [0, 0, 0], "0.25": [0, 0.6, 0], "0.5": [0, 0, 0], "0.75": [0, 0.6, 0], "1": [0, 0, 0]}},
   "tail":      {"rotation": "math.sin(q.anim_time * 360) * 15"}
 }}
```

- `bones` maps part names to channels `rotation` (degrees, added to the rest
  rotation), `position` (units, added) and `scale` (multiplied, 1 = unchanged).
- Keyframes map times in seconds to `[x, y, z]`. Values can be Molang strings
  (`"math.sin(q.anim_time * 720) * 10"`). A single string or array instead of
  keyframes animates continuously (a string drives the X axis).
- `interpolation`: `smooth` (default, Catmull-Rom), `linear`, `step`; per
  keyframe: `"0.5": {"value": [..], "interpolation": "linear"}`.
- `loop`: `true` (default), `false` (play once) or `"hold"` (stay on the last
  frame). `length` defaults to the last keyframe.
- For a seamless loop the last keyframe must equal the first.
- Rotation directions with the model facing -Z: positive X swings a hanging
  limb forward and raises the nose of a head; positive Y turns a head towards -X;
  positive Z tilts the top towards -X and raises an arm that points to +X (so
  mirrored arms/wings flap with opposite Z signs). Check with `render_preview`.

## Editing

`edit_model` takes any of:

```json
{"palette": {"fur": "#d9773b", "spots": "#ffffff"},
 "upsert_parts": [{"name": "hat", "parent": "head", "pivot": [0, 14, -5], "shapes": [...]}],
 "remove_parts": ["scarf"],
 "upsert_animations": [{"name": "idle", ...}],
 "remove_animations": ["walk"],
 "shading": "facets"}
```

Parts and animations are replaced whole by name. Removing a part also removes
its bone from every animation.
