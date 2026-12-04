# Low-poly art direction

What separates a charming low-poly model from a pile of boxes is a strong
silhouette, deliberate proportions, a small harmonious palette and motion
with weight. Work through these in order.

## 1. Silhouette first

- Decide what the model must read as from 20 meters away, in black. Exaggerate
  the 2–3 features that identify it: a fox's huge tail and pointy ears, a
  penguin's round belly and tiny wings, a pine's stacked cones.
- Stylize: big heads (30–45% of the body height for cute creatures), chunky
  bodies, short limbs, oversized hands/feet/ears/tails. Realistic proportions
  look stiff at low poly counts.
- Vary shape sizes: one big mass (body), medium masses (head, tail), small
  accents (eyes, nose, buttons). Avoid everything being the same size.
- Overlap and tuck shapes into each other (a head sinks 1–2 units into the
  body, legs start inside the belly). Visible gaps and parts that only touch
  at an edge look broken.
- Asymmetry adds life to props and nature: tilt a mushroom cap by 5–10°,
  rotate rocks, give trees a leaning trunk. Keep creatures symmetric and add
  life with pose and animation instead.

## 2. Build with few, purposeful shapes

- Creatures: 8–25 shapes. Props: 3–12. Scenes/buildings: 15–40.
- Spheres (subdivisions 1) for heads, bellies, bushes; boxes for bodies and
  architecture; cylinders with 5–8 sides for limbs and trunks (add `taper`);
  cones/pyramids for ears, beaks, roofs, tree layers, spikes; `mesh` for
  anything special.
- Odd side counts (5, 7) and slight rotations look hand-made; 4 and 8 sides
  look technical. Use 3–6 sides for small details.
- `jitter` (0.2–0.8) makes nature feel organic: rocks, foliage, clouds, snow.
  Don't jitter faces, eyes or architecture.
- Eyes: small dark boxes or spheres (subdivisions 0) slightly in front of the
  face, often with a tiny white highlight box. Place them wide apart and low on
  the head for cuteness.
- Ground creatures on y = 0 (feet touch it). Floating models (fish, birds in
  flight, crystals) hover a little above it.

## 3. Palette and shading

- 4–8 colors. Pick one dominant hue (60%), one secondary (30%), one accent
  (10%, eyes/nose/flowers/gems), plus a near-black and an off-white.
- Avoid pure black (#000) and pure white (#fff): use #2b2230-ish inks and
  #f4ecdc-ish creams. Slightly desaturated main colors with one saturated
  accent look premium.
- Nice ranges: warm fox `#e0763a / #f6e3c4 / #2b2230`; forest `#3f7d4e /
  #6aa84f / #7a5236`; candy `#ff8fab / #ffd6a5 / #9bf6ff`; snow `#e8f1f8 /
  #9ab6d4 / #3d4a6b`; sunset `#ff9e6d / #c86b85 / #4c3a6d`.
- Default `gradient` shading lightens tops and darkens bottoms with
  hue-shifted shades (warm lights, cool shadows): use it for most things.
  Use `facets` for crystals, rocks, leaves and water, `flat` for small details
  and dark inks.
- Use per-face colors on boxes (`faces`) for grass tops, roof edges and
  painted signs.

## 4. Pivots and hierarchy

- Every part that moves is its own part, pivoted at its joint: neck at the
  base of the head, shoulders, hips, tail root, wing root, door hinge, lid.
- Typical creature tree: `body` (root, pivot at the hips/center of mass) →
  `head` → `ear_left`, `jaw`...; `body` → `leg_front_left`... (use
  `mirror_x`); `body` → `tail` → `tail_tip`.
- Keep static decorations in the part they move with (eyes in `head`).

## 5. Animation with weight

- Always add an `idle` loop (2–4 s): breathing (body scale/position ±2–4%),
  a slow head tilt, ear flicks, tail sway. Even plants and props can sway or
  bob.
- Walk cycle (0.8–1.2 s): legs swing ±20–35° in opposite pairs (front-left
  with back-right), body bobs twice per cycle (0.3–0.8 units), head counters
  the bob slightly, tail lags behind.
- Offset timing between connected parts (tail tip 0.1 s after tail root) for
  follow-through. Ease with `smooth` interpolation; use `linear` only for
  mechanical motion and spins.
- Exaggerate: 15–30° is visible; 2–5° reads as noise. But keep breathing subtle.
- Make loops seamless: the last keyframe equals the first.

## 6. Check your work

After every build, look at the preview and ask:

1. Does the silhouette read immediately? Is the main feature exaggerated enough?
2. Any gaps, floating pieces, z-fighting (two faces at the same place) or parts
   poking through where they shouldn't?
3. Does it stand on the ground and face -Z (front view shows its face)?
4. Is the palette harmonious, with enough contrast between neighbours?
5. Animations: render a contact sheet of each one (4–8 frames). Do limbs swing
   around the right pivots? Is there follow-through?

Fix with `edit_model` (replace just the parts that need work) and look again.
Two or three refinement passes make the difference between OK and beautiful.
