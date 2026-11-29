//! "Project whole image": bake the Projection tool's stencil from the current camera onto the
//! visible surface in one step, with the brush's culling and angle fade (so grazing surfaces do
//! not stretch the image), the quick mask limit and the tool's material.

use serde_json::{Value, json};
use texturecraft_compose::PaintTarget;
use texturecraft_core::Channel;
use texturecraft_paint::{CommitSource, ProjectCtx, Staging, commit_layer, commit_mask, project_coverage};

use crate::commands::{CommandSpec, always, bad};
use crate::tool_cmds::viewport_of;
use crate::{EngineError, Result, Session, cmd};

/// The command's id (`cmd!` wants a literal), for its parameter errors
const COMMAND: &str = "tool.stencil.project";

/// Largest angle-fade bound: the angle from the view direction at which a surface is edge-on
const MAX_ANGLE_FADE_DEGREES: f64 = 90.0;

/// The command's specs
pub fn specs() -> Vec<CommandSpec> {
    vec![cmd!(
        "tool.stencil.project",
        "Project whole image",
        [],
        None,
        "{viewport?: [w,h], backfaceCulling?: bool (default the brush's), angleFade?: [from, to] degrees (default the brush's), occlusion?: bool (default true: hidden surfaces stay clean)} — bakes the stencil (tool.stencil) from the current camera onto the surface into the selected layer or mask, one undo step; baseColorOnly (tool.stencil) limits it to the base color",
        always,
        project
    )]
}

/// The optional boolean `key`: Ok(None) when absent, an error when present but not a boolean
fn bool_param(p: &Value, key: &str) -> Result<Option<bool>> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(bad(COMMAND, format!("{key} must be true or false"))),
    }
}

/// The optional `angleFade` `[from, to]` in degrees (0..=90, `from` not past `to`): Ok(None) when absent, an error when malformed
fn angle_fade_param(p: &Value) -> Result<Option<(f32, f32)>> {
    let value = match p.get("angleFade") {
        None | Some(Value::Null) => return Ok(None),
        Some(value) => value,
    };
    let bounds = value.as_array().and_then(|bounds| match bounds.as_slice() {
        [from, to] => Some((from.as_f64()?, to.as_f64()?)),
        _ => None,
    });
    let Some((from, to)) = bounds else { return Err(bad(COMMAND, "angleFade must be [from, to], two numbers of degrees")) };
    let in_range = |degrees: f64| (0.0..=MAX_ANGLE_FADE_DEGREES).contains(&degrees);
    if !in_range(from) || !in_range(to) {
        return Err(bad(COMMAND, format!("angleFade degrees must be between 0 and {MAX_ANGLE_FADE_DEGREES}")));
    }
    if from > to {
        return Err(bad(COMMAND, "angleFade must start before it ends: [from, to] with from <= to"));
    }
    Ok(Some((from as f32, to as f32)))
}

/// Bake the stencil from the current camera onto the surface (see the command's params)
fn project(s: &mut Session, p: &Value) -> Result<Value> {
    // Every param is checked before anything is computed, so a refused call changes nothing
    let culling_param = bool_param(p, "backfaceCulling")?;
    let fade_param = angle_fade_param(p)?;
    let occlusion = bool_param(p, "occlusion")?.unwrap_or(true);

    // Like strokes and fills, nothing is painted while a bake preview shows the baked maps
    s.refuse_while_baking()?;
    if s.quick_mask.editing {
        return Err(EngineError::Other("leave the quick mask to project an image".into()));
    }
    let viewport = viewport_of(s, p);
    let mut stencil = s.capture_stencil(viewport).ok_or_else(|| EngineError::Other("no stencil image: pick one first (tool.stencil {image})".into()))?;
    let ts = s.ts();
    let (gbuf, mut canvas) = s.fill_canvas(ts)?;
    let b = &s.tool.brush;
    let culling = culling_param.unwrap_or(b.backface_culling);
    let fade = fade_param.unwrap_or(b.angle_fade);
    let depth = if occlusion { Some(s.eye_depth(viewport)) } else { None };
    let mesh = s.mesh.clone();
    let bvh = s.bvh.clone();
    let eye = s.camera.eye();
    let ctx = ProjectCtx { mesh: &mesh, bvh: &bvh, gbuf: &gbuf, depth: depth.as_deref(), eye, backface_culling: culling, angle_fade: fade };
    project_coverage(&mut canvas, &ctx, &stencil);
    if canvas.dirty.is_empty() {
        return Err(EngineError::Other("the image does not cover any visible surface from this camera".into()));
    }
    let size = (canvas.alpha.width(), canvas.alpha.height());
    let opacity = s.tool.brush.opacity;
    let base_color_only = s.tool.stencil.as_ref().is_some_and(|st| st.base_color_only);
    let tiles = canvas.dirty.len();
    s.edit("Project whole image", |s| {
        let target = s.paint_target()?;
        // A layer takes the image's colors; a mask takes its gray
        stencil.colors = matches!(target, PaintTarget::Layer(_));
        let stencil_fn = |x: u32, y: u32| {
            let pos = gbuf.surface(&mesh, (y * gbuf.width + x) as usize)?.pos;
            stencil.paint_world(pos)
        };
        let src =
            CommitSource { alpha: &canvas.alpha, tiles: &canvas.dirty, opacity, erase: false, per_texel: Some(&stencil_fn), carried: None, carried_mask: None };
        let mut values = s.stroke_values(target);
        if base_color_only {
            values.retain(|c, _| *c == Channel::BaseColor);
        }
        if values.is_empty() && matches!(target, PaintTarget::Layer(_)) {
            return Err(EngineError::Other("no channel enabled to paint: enable channels in the tool's material".into()));
        }
        let gray = s.mask_gray();
        match target {
            PaintTarget::Layer(id) => commit_layer(&mut s.doc.pixels, id, size, &values, src, &mut Staging::default()),
            PaintTarget::Mask(eid) => commit_mask(&mut s.doc.pixels, eid, size, &gray, src, &mut Staging::default()),
        }
        Ok(())
    })?;
    Ok(json!({"tiles": tiles}))
}
