//! "Project whole image": bake the Projection tool's stencil from the current camera onto the
//! visible surface in one step, with the brush's culling and angle fade (so grazing surfaces do
//! not stretch the image), the quick mask limit and the tool's material.

use serde_json::{Value, json};
use texturecraft_compose::PaintTarget;
use texturecraft_core::Channel;
use texturecraft_paint::{CommitSource, ProjectCtx, Staging, commit_layer, commit_mask, project_coverage};

use crate::commands::{CommandSpec, always, bad};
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
        "{viewport?: [w,h] (pixels, 16..16384 a side; default the session view), backfaceCulling?: bool (default the brush's), angleFade?: [from, to] degrees (default the brush's), occlusion?: bool (default true: hidden surfaces stay clean)} — bakes the stencil (tool.stencil) from the current camera onto the surface into the selected layer or mask, one undo step; baseColorOnly (tool.stencil) limits it to the base color",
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

/// Smallest side of the `viewport` param, in pixels: the least the stroke commands accept
const MIN_VIEWPORT_SIDE: f64 = 16.0;
/// Largest side of the `viewport` param, in pixels: the most the stroke commands keep
const MAX_VIEWPORT_SIDE: f64 = 16384.0;

/// The optional `viewport` `[w, h]` in pixels (each 16..=16384): Ok(None) when absent, an error
/// when malformed or out of range. The stroke commands fall back to the session's viewport
/// instead; here that would project from a camera frame the caller did not ask for.
fn viewport_param(p: &Value) -> Result<Option<texturecraft_geom::glam::Vec2>> {
    let value = match p.get("viewport") {
        None | Some(Value::Null) => return Ok(None),
        Some(value) => value,
    };
    let size = value.as_array().and_then(|size| match size.as_slice() {
        [w, h] => Some((w.as_f64()?, h.as_f64()?)),
        _ => None,
    });
    let Some((w, h)) = size else { return Err(bad(COMMAND, "viewport must be [width, height], two numbers of pixels")) };
    let in_range = |side: f64| (MIN_VIEWPORT_SIDE..=MAX_VIEWPORT_SIDE).contains(&side);
    if !in_range(w) || !in_range(h) {
        return Err(bad(COMMAND, format!("viewport sides must be between {MIN_VIEWPORT_SIDE} and {MAX_VIEWPORT_SIDE} pixels")));
    }
    Ok(Some(texturecraft_geom::glam::Vec2::new(w as f32, h as f32)))
}

/// Bake the stencil from the current camera onto the surface (see the command's params)
fn project(s: &mut Session, p: &Value) -> Result<Value> {
    // Every param is checked before anything is computed, so a refused call changes nothing
    let viewport = viewport_param(p)?.unwrap_or(s.viewport);
    let culling_param = bool_param(p, "backfaceCulling")?;
    let fade_param = angle_fade_param(p)?;
    let occlusion = bool_param(p, "occlusion")?.unwrap_or(true);

    // Like strokes and fills, nothing is painted while a bake preview shows the baked maps
    s.refuse_while_baking()?;
    if s.stroke_active() {
        return Err(EngineError::Other("finish the stroke before projecting an image".into()));
    }
    if s.quick_mask.editing {
        return Err(EngineError::Other("leave the quick mask to project an image".into()));
    }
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
    let orthographic_to_eye = s.camera.ortho.then(|| -s.camera.forward());
    let ctx =
        ProjectCtx { mesh: &mesh, bvh: &bvh, gbuf: &gbuf, depth: depth.as_deref(), orthographic_to_eye, eye, backface_culling: culling, angle_fade: fade };
    project_coverage(&mut canvas, &ctx, &stencil);
    if canvas.dirty.is_empty() {
        return Err(EngineError::Other("the image does not cover any visible surface from this camera".into()));
    }
    let opacity = s.tool.brush.opacity;
    // Nothing would be painted, so refuse before `paint_target` adds a mask or paint effect
    if opacity <= 0.0 {
        return Err(EngineError::Other("the brush opacity is 0, so the projection would paint nothing".into()));
    }
    let size = (canvas.alpha.width(), canvas.alpha.height());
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A missing or null viewport means the session's; a usable one is taken as given.
    #[test]
    fn a_viewport_in_range_is_taken_and_none_means_the_sessions() {
        assert_eq!(viewport_param(&json!({})).unwrap(), None);
        assert_eq!(viewport_param(&json!({"viewport": null})).unwrap(), None);
        let edges = viewport_param(&json!({"viewport": [MIN_VIEWPORT_SIDE, MAX_VIEWPORT_SIDE]})).unwrap();
        assert_eq!(edges, Some(texturecraft_geom::glam::Vec2::new(16.0, 16384.0)));
    }

    /// A malformed or out-of-range viewport is an error naming the command, never a silent
    /// projection from the session's own camera frame.
    #[test]
    fn a_malformed_viewport_is_refused_not_replaced() {
        for bad in [
            json!({"viewport": [0, 0]}),
            json!({"viewport": [15.9, 600]}),
            json!({"viewport": [800, 16385]}),
            json!({"viewport": [800]}),
            json!({"viewport": [800, 600, 1]}),
            json!({"viewport": ["800", 600]}),
            json!({"viewport": "800x600"}),
            json!({"viewport": {"w": 800, "h": 600}}),
        ] {
            let error = viewport_param(&bad).unwrap_err().to_string();
            assert!(error.contains(COMMAND) && error.contains("viewport"), "{bad}: {error}");
        }
    }

    /// Every parameter is optional, so a key can run the command: the viewport bounds must sit
    /// inside the parameter's own description, not become a top-level entry that looks required.
    #[test]
    fn the_projection_can_be_bound_to_a_key() {
        let specs = specs();
        assert!(specs.iter().all(CommandSpec::bindable), "tool.stencil.project has only optional params");
    }
}
