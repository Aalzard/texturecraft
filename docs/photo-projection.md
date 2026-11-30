# Painting a photo onto the model from the camera

What TextureCraft offers, and how to use it (all steps are commands, so agents can do the same).

## What is already there

| Need | Already there |
|---|---|
| Load a photo | `resource.import` (File > Import resources, or Import... in the tool properties) |
| Place it over the viewport | The Stencil section of a brush tool's Properties (`tool.stencil`): image slot, tiling, scale, rotation, position; hold S to move/turn/scale with the mouse; overlay opacity preview |
| Paint it through the brush | Projection strokes (`tool.stroke`) paint the image's colors; every other brush tool paints through the image's gray. Both follow brush size, hardness, flow, opacity, symmetry, camera visibility (hidden surfaces stay clean), backface culling, angle fade, layer masks and the quick mask |
| Other tools | Geometry decals (`layer.add.decal`: an image fixed on the surface, as a layer), fill projections (`layer.fill.projection`: uv, triplanar, planar, spherical, cylindrical) and Clone (copies paint inside the texture, not an image) |

## What this adds

- `tool.stencil.project` and the **Project whole image** button in the Stencil section: bakes the
  whole stencil from the current camera in one undo step, with the brush's culling and angle fade
  (`paint::view_weight`), so surfaces seen at a grazing angle fade out instead of stretching the
  photo. Into a layer it paints the image's colors; into a mask, the image's gray. It is not
  available while the quick mask is edited.
- **Base color only** (`baseColorOnly`): the photo paints the base color alone; off, the tool's
  other enabled channels are painted too, with the photo's alpha as their coverage. It applies to
  Projection strokes and to the one-click projection.

Painter's own Projection tool has no whole-image bake: this is an addition, not part of the
reference behaviour. It reuses the stencil, the brush's culling and fade settings and the layer
commit code of the existing tools and changes none of their results.

## What it does not do

- It paints the current texture set only, like the fills: a model with several sets takes the
  photo one set at a time (select the set, project again).
- Brush size, hardness, flow and symmetry do not apply; the brush's opacity, backface culling and
  angle fade do, and `backfaceCulling`, `angleFade` (degrees, `[from, to]` with 0 <= from <= to <= 90)
  and `occlusion` override the last two for one call. Bad values are refused, not replaced.
- Base color only is not remembered across restarts and a cleared stencil forgets it.
- On a 4096 x 4096 set the bake takes about 1.3 s on the interface thread (0.3 s at 2048,
  0.1 s at 1024; measured on the development machine).

## Still open

- The stencil is a flat 2D image. There is no perspective-corrected "camera match" and no
  seam-aware blending when you project from several cameras.
- Angle fade uses the interpolated surface normal; very coarse meshes fade per triangle.
