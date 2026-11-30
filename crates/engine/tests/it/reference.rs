//! Reference images: commands, the project round trip, linked files, corrupt data and exports.

use std::path::PathBuf;

use serde_json::{Value, json};
use texturecraft_engine::core::{Channel, Project};
use texturecraft_engine::geom::primitives;
use texturecraft_engine::{Session, execute};

/// A project on a plane with no references.
fn session() -> Session {
    Session::new_project("t", primitives::builtin("plane").unwrap(), "builtin:plane", None, 128).unwrap()
}

/// A `w` x `h` PNG whose pixel at (x, y) is `f(x, y)`.
fn png(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(w, h, |x, y| image::Rgba(f(x, y)));
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
    out
}

/// Left half red, right half 50% grey.
fn two_tone() -> Vec<u8> {
    png(4, 2, |x, _| if x < 2 { [255, 0, 0, 255] } else { [128, 128, 128, 255] })
}

/// A fresh scratch folder for one test.
fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tc_reference_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The references `reference.list` reports.
fn list(s: &mut Session) -> Vec<Value> {
    execute(s, "reference.list", &Value::Null).unwrap()["references"].as_array().unwrap().clone()
}

/// Embedded references round trip with the project.
#[test]
fn embedded_references_round_trip_with_the_project() {
    let mut s = session();
    let id = s.add_reference_bytes("/photos/Wood Grain.png", two_tone()).unwrap();
    execute(&mut s, "reference.set", &json!({"id": id, "flipH": true, "grayscale": true, "name": "Oak"})).unwrap();
    execute(&mut s, "reference.overlay", &json!({"reference": id, "opacity": 0.3, "x": 0.4, "y": 0.6, "scale": 0.7})).unwrap();

    let bytes = s.to_project_bytes().unwrap();
    let back = Session::from_project_bytes(&bytes).unwrap();
    assert_eq!(back.doc.project.references, s.doc.project.references);
    assert_eq!(back.doc.project.reference_overlay, s.doc.project.reference_overlay);
    let img = back.reference_image(id).expect("the embedded copy decodes after load");
    assert_eq!((img.width, img.height), (4, 2));
    let mut back = back;
    let r = &list(&mut back)[0];
    assert_eq!(
        (r["status"].as_str(), r["storage"].as_str(), r["name"].as_str(), r["flipH"].as_bool()),
        (Some("ok"), Some("embedded"), Some("Oak"), Some(true))
    );
    // The copy is not an Assets-list resource's business: it is hidden from "remove unused".
    execute(&mut back, "file.removeUnused", &Value::Null).unwrap();
    assert!(back.reference_image(id).is_some());
    assert_eq!(back.doc.resources.keys().filter(|k| k.starts_with("reference.")).count(), 1);
    assert!(execute(&mut back, "resource.list", &Value::Null).unwrap().as_array().unwrap().is_empty(), "not listed as an imported resource");
}

/// Projects without references load and stay clean.
#[test]
fn projects_without_references_load_and_stay_clean() {
    let s = session();
    let json = serde_json::to_value(&s.doc.project).unwrap();
    assert!(json.get("references").is_none() && json.get("reference_overlay").is_none(), "empty settings are not written");
    // A project written before references existed has neither key.
    let old: Project = serde_json::from_value(json).unwrap();
    assert!(old.references.is_empty() && old.reference_overlay.is_default());
    let back = Session::from_project_bytes(&s.to_project_bytes().unwrap()).unwrap();
    assert!(back.doc.project.references.is_empty());
}

/// Removing and undoing.
#[test]
fn removing_and_undoing() {
    let mut s = session();
    let id = s.add_reference_bytes("a.png", two_tone()).unwrap();
    execute(&mut s, "reference.overlay", &json!({"reference": id})).unwrap();
    execute(&mut s, "reference.remove", &json!({"id": id})).unwrap();
    assert!(list(&mut s).is_empty() && s.doc.project.reference_overlay.reference.is_none());
    assert!(!s.doc.resources.keys().any(|k| k.starts_with("reference.")), "the embedded copy goes with it");
    assert!(execute(&mut s, "reference.remove", &json!({"id": id})).is_err());
    execute(&mut s, "edit.undo", &Value::Null).unwrap();
    assert_eq!(list(&mut s).len(), 1);
    assert!(s.reference_image(id).is_some(), "undo brings the image back");
    assert_eq!(s.doc.project.reference_overlay.reference, Some(id));
}

/// Picking sets the brush color in linear light.
#[test]
fn picking_sets_the_brush_color_in_linear_light() {
    let mut s = session();
    let id = s.add_reference_bytes("a.png", two_tone()).unwrap();
    let r = execute(&mut s, "reference.pick", &json!({"id": id, "u": 0.9, "v": 0.5})).unwrap();
    assert_eq!(r["srgb"], "#808080");
    let lin = r["linear"][0].as_f64().unwrap();
    assert!((lin - 0.2158).abs() < 1e-3, "sRGB 128 is {lin} linear");
    assert!((s.tool.values[&Channel::BaseColor][0] as f64 - lin).abs() < 1e-6);
    // Flipped, the same spot shows the red half; `apply: false` leaves the brush alone.
    execute(&mut s, "reference.set", &json!({"id": id, "flipH": true})).unwrap();
    let r = execute(&mut s, "reference.pick", &json!({"id": id, "u": 0.9, "v": 0.5, "apply": false})).unwrap();
    assert_eq!(r["srgb"], "#ff0000");
    assert!((s.tool.values[&Channel::BaseColor][0] as f64 - lin).abs() < 1e-6);
    // A radius averages in linear light: the 3x2 window at the seam holds 2 red and 4 grey pixels.
    execute(&mut s, "reference.set", &json!({"id": id, "flipH": false})).unwrap();
    let r = execute(&mut s, "reference.pick", &json!({"id": id, "u": 0.5, "v": 0.5, "radius": 1, "apply": false})).unwrap();
    assert!((r["linear"][0].as_f64().unwrap() - (2.0 + 4.0 * 0.2158) / 6.0).abs() < 2e-3, "{r}");
    for bad in [json!({"id": id}), json!({"id": 999, "u": 0, "v": 0}), json!({"id": id, "u": "x", "v": 0})] {
        assert!(execute(&mut s, "reference.pick", &bad).is_err(), "{bad}");
    }
}

/// Corrupt images are refused or flagged never a panic.
#[test]
fn corrupt_images_are_refused_or_flagged_never_a_panic() {
    let mut s = session();
    for bytes in [Vec::new(), b"definitely not an image".to_vec(), two_tone()[..20].to_vec()] {
        assert!(s.add_reference_bytes("bad.png", bytes).is_err());
    }
    assert!(s.doc.project.references.is_empty() && s.doc.resources.is_empty(), "a refused image leaves no trace");
    // An embedded copy that turns up corrupt in a project file only flags its reference.
    let id = s.add_reference_bytes("ok.png", two_tone()).unwrap();
    let resource = s.doc.resources.keys().find(|k| k.starts_with("reference.")).cloned().unwrap();
    s.doc.resources.insert(resource, std::sync::Arc::new(vec![1, 2, 3, 4]));
    let back = Session::from_project_bytes(&s.to_project_bytes().unwrap()).unwrap();
    let mut back = back;
    let r = &list(&mut back)[0];
    assert_eq!((r["id"].as_u64(), r["status"].as_str()), (Some(id), Some("invalid")));
    assert!(r["error"].is_string());
    assert!(execute(&mut back, "reference.pick", &json!({"id": id, "u": 0.5, "v": 0.5})).is_err());
    // The project still works and saves again.
    back.to_project_bytes().unwrap();
}

/// Linked references use paths relative to the project and survive missing files.
#[test]
fn linked_references_use_paths_relative_to_the_project_and_survive_missing_files() {
    let dir = scratch("linked");
    let refs = dir.join("refs");
    std::fs::create_dir_all(&refs).unwrap();
    std::fs::write(refs.join("wood.png"), two_tone()).unwrap();
    let project = dir.join("job").join("model.tcraft");
    std::fs::create_dir_all(project.parent().unwrap()).unwrap();

    let mut s = session();
    let id = {
        let r = execute(&mut s, "reference.add", &json!({"path": refs.join("wood.png").display().to_string(), "storage": "linked"})).unwrap();
        assert_eq!(r["storage"], "linked");
        r["id"].as_u64().unwrap()
    };
    assert!(s.doc.resources.is_empty(), "a linked image is not copied into the project");
    // Unsaved project: the absolute path. Saving rewrites it relative to the project file.
    execute(&mut s, "file.save", &json!({"path": project.display().to_string()})).unwrap();
    let stored = list(&mut s)[0]["path"].as_str().unwrap().to_string();
    assert_eq!(stored, "../refs/wood.png");
    assert!(s.reference_image(id).is_some());

    // Reopen: resolved against the project's folder.
    let mut open = texturecraft_engine::file_cmds::open_path(&project.display().to_string()).unwrap();
    assert_eq!(list(&mut open)[0]["status"], "ok");

    // The whole tree moves together: still found.
    let moved = scratch("linked_moved");
    std::fs::rename(&dir, moved.join("t")).unwrap();
    let moved_project = moved.join("t").join("job").join("model.tcraft");
    let mut open = texturecraft_engine::file_cmds::open_path(&moved_project.display().to_string()).unwrap();
    assert_eq!(list(&mut open)[0]["status"], "ok");

    // The image goes missing: the project opens, the reference says so, and reload finds it again.
    let image = moved.join("t").join("refs").join("wood.png");
    let kept = std::fs::read(&image).unwrap();
    std::fs::remove_file(&image).unwrap();
    let mut open = texturecraft_engine::file_cmds::open_path(&moved_project.display().to_string()).unwrap();
    let r = list(&mut open)[0].clone();
    assert_eq!((r["status"].as_str(), r["storage"].as_str()), (Some("missing"), Some("linked")));
    assert!(r["error"].as_str().unwrap().contains("wood.png"));
    assert!(execute(&mut open, "reference.pick", &json!({"id": id, "u": 0.5, "v": 0.5})).is_err());
    open.to_project_bytes().unwrap();
    std::fs::write(&image, kept).unwrap();
    execute(&mut open, "reference.reload", &json!({})).unwrap();
    assert_eq!(list(&mut open)[0]["status"], "ok");
    // A linked file that is not an image is flagged, not fatal.
    std::fs::write(&image, b"garbage").unwrap();
    execute(&mut open, "reference.reload", &json!({"id": id})).unwrap();
    assert_eq!(list(&mut open)[0]["status"], "invalid");
    let _ = std::fs::remove_dir_all(&moved);
}

/// Saving in another folder keeps linked paths working.
#[test]
fn saving_in_another_folder_keeps_linked_paths_working() {
    let dir = scratch("saveas");
    std::fs::create_dir_all(dir.join("a")).unwrap();
    std::fs::create_dir_all(dir.join("b")).unwrap();
    std::fs::write(dir.join("pic.png"), two_tone()).unwrap();
    let (first, second) = (dir.join("a").join("p.tcraft"), dir.join("b").join("p.tcraft"));
    let mut s = session();
    let id = s.add_reference_file(&dir.join("pic.png").display().to_string(), true).unwrap();
    execute(&mut s, "file.save", &json!({"path": first.display().to_string()})).unwrap();
    assert_eq!(list(&mut s)[0]["path"], "../pic.png");
    execute(&mut s, "file.saveAs", &json!({"path": second.display().to_string()})).unwrap();
    assert_eq!(list(&mut s)[0]["path"], "../pic.png");
    // A copy elsewhere is written for its own folder.
    std::fs::create_dir_all(dir.join("x").join("y")).unwrap();
    let copy = dir.join("x").join("y").join("c.tcraft");
    execute(&mut s, "file.saveCopy", &json!({"path": copy.display().to_string()})).unwrap();
    let mut opened = texturecraft_engine::file_cmds::open_path(&copy.display().to_string()).unwrap();
    assert_eq!(list(&mut opened)[0]["path"], "../../pic.png");
    assert_eq!(list(&mut opened)[0]["status"], "ok");
    assert_eq!(opened.reference_image(id).map(|i| i.width), Some(4));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A project file cannot make a headless session read files.
#[test]
fn a_project_file_cannot_make_a_headless_session_read_files() {
    let dir = scratch("headless");
    std::fs::write(dir.join("pic.png"), two_tone()).unwrap();
    let mut s = session();
    s.add_reference_file(&dir.join("pic.png").display().to_string(), true).unwrap();
    let bytes = s.to_project_bytes().unwrap();
    // `from_project_bytes` is what the headless and MCP front ends use.
    let mut loaded = Session::from_project_bytes(&bytes).unwrap();
    let r = list(&mut loaded)[0].clone();
    assert_eq!(r["status"], "missing");
    assert!(r["error"].as_str().unwrap().contains("not read in this session"), "{r}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Hostile params are errors.
#[test]
fn hostile_params_are_errors() {
    let mut s = session();
    let id = s.add_reference_bytes("a.png", two_tone()).unwrap();
    for (cmd, p) in [
        ("reference.add", json!({})),
        ("reference.add", json!({"path": "/definitely/not/here.png"})),
        ("reference.add", json!({"path": "/etc/passwd"})),
        ("reference.add", json!({"resource": "nope"})),
        ("reference.add", json!({"resource": "nope", "storage": "weird"})),
        ("reference.set", json!({"id": u64::MAX})),
        ("reference.overlay", json!({"reference": 12345})),
        ("reference.overlay", json!({"reference": "x"})),
        ("reference.reload", json!({"id": 777})),
    ] {
        assert!(execute(&mut s, cmd, &p).is_err(), "{cmd} {p}");
    }
    // Numbers are clamped, never stored raw.
    execute(&mut s, "reference.overlay", &json!({"reference": id, "opacity": 9e9, "x": -1e30, "scale": 0})).unwrap();
    let o = &s.doc.project.reference_overlay;
    assert_eq!((o.opacity, o.center[0], o.scale), (1.0, -1.0, 0.02));
    // The cap on references.
    for _ in 0..texturecraft_engine::core::MAX_REFERENCES {
        let _ = s.add_reference_bytes("a.png", two_tone());
    }
    assert_eq!(s.doc.project.references.len(), texturecraft_engine::core::MAX_REFERENCES);
    assert!(s.add_reference_bytes("a.png", two_tone()).is_err());
}

/// References and the overlay never reach an export.
#[test]
fn references_and_the_overlay_never_reach_an_export() {
    let export = |s: &mut Session| -> Vec<(String, Vec<u8>)> {
        let sets: Vec<usize> = (0..s.set_count()).collect();
        let preset = s.export_preset("Document channels + Normal + AO").unwrap();
        let opts = texturecraft_engine::formats::export::ExportOptions::new(preset);
        s.export_files(&sets, &opts).unwrap().into_iter().map(|f| (f.name, f.bytes)).collect()
    };
    let mut plain = session();
    execute(&mut plain, "layer.add.fill", &json!({ "color": [0.8, 0.2, 0.1] })).unwrap();
    let before = export(&mut plain);
    assert!(!before.is_empty());
    let id = plain.add_reference_bytes("a.png", two_tone()).unwrap();
    execute(&mut plain, "reference.overlay", &json!({"reference": id, "opacity": 1.0, "scale": 2.0})).unwrap();
    assert_eq!(export(&mut plain), before);
}

/// A user image that happens to be named `reference.png` is an ordinary asset: it is listed, decoded,
/// kept by "remove unused" when a layer uses it, and survives a save and load.
#[test]
fn an_image_named_reference_png_stays_an_ordinary_asset() {
    let mut s = session();
    let name = s.import_resource_bytes("reference.png", two_tone()).unwrap();
    assert_eq!(name, "reference.png");
    assert!(s.images.contains_key("reference.png"), "decoded as an image");
    let listed = execute(&mut s, "resource.list", &Value::Null).unwrap();
    assert_eq!(listed.as_array().unwrap().len(), 1, "listed: {listed}");

    // After a save and load it is still an image (the old prefix test skipped it)
    let back = Session::from_project_bytes(&s.to_project_bytes().unwrap()).unwrap();
    assert!(back.images.contains_key("reference.png"), "decoded again after load");

    // A real reference next to it is hidden from the list; the asset is not
    let id = s.add_reference_bytes("wood.png", two_tone()).unwrap();
    let listed = execute(&mut s, "resource.list", &Value::Null).unwrap();
    assert_eq!(listed.as_array().unwrap().len(), 1, "only the asset: {listed}");
    execute(&mut s, "file.removeUnused", &Value::Null).unwrap();
    assert!(s.reference_image(id).is_some(), "the reference keeps its copy");
    // The cached pixels alone would hide a swept copy: the embedded bytes must still be there
    let copy = match &s.doc.project.references[0].source {
        texturecraft_engine::core::ReferenceSource::Embedded { resource } => resource.clone(),
        other => panic!("{other:?}"),
    };
    assert!(s.doc.resources.contains_key(&copy), "the sweep keeps the reference's embedded bytes");
    assert!(!s.doc.resources.contains_key("reference.png"), "the unused asset is swept like any other");
}

/// Opening a project whose references are linked must not log "not read in this session" for them:
/// the app reads them right after, and a headless session reports the status instead.
#[test]
fn opening_a_project_with_linked_references_logs_no_false_errors() {
    let dir = scratch("false_log");
    std::fs::write(dir.join("pic.png"), two_tone()).unwrap();
    let project = dir.join("p.tcraft");
    let mut s = session();
    s.add_reference_file(&dir.join("pic.png").display().to_string(), true).unwrap();
    execute(&mut s, "file.save", &json!({"path": project.display().to_string()})).unwrap();

    let open = texturecraft_engine::file_cmds::open_path(&project.display().to_string()).unwrap();
    assert!(open.log.iter().all(|l| !l.contains("not read in this session")), "{:?}", open.log);
    assert_eq!(open.reference_image(open.doc.project.references[0].id).map(|i| i.width), Some(4));

    let headless = Session::from_project_bytes(&s.to_project_bytes().unwrap()).unwrap();
    assert!(headless.log.iter().all(|l| !l.contains("not read in this session")), "{:?}", headless.log);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A resource already holding the name a new embedded copy would take is not overwritten.
#[test]
fn a_new_embedded_copy_never_overwrites_a_resource_of_the_same_name() {
    let mut s = session();
    let next = s.doc.project.next_id;
    let taken = format!("reference.{next}.pic.png");
    s.doc.resources.insert(taken.clone(), std::sync::Arc::new(b"user bytes".to_vec()));
    let id = s.add_reference_bytes("pic.png", two_tone()).unwrap();
    assert_eq!(id, next);
    assert_eq!(s.doc.resources.get(&taken).map(|b| b.as_slice()), Some(&b"user bytes"[..]), "the existing resource is untouched");
    assert!(s.reference_image(id).is_some());
    assert_eq!(s.doc.resources.len(), 2);
}

/// Decoded references share one memory budget: past it a reference keeps its place in the project
/// with an error status instead of growing the session without bound.
#[test]
fn decoded_references_are_held_to_a_memory_budget() {
    let mut s = session();
    let a = s.add_reference_bytes("a.png", two_tone()).unwrap();
    let b = s.add_reference_bytes("b.png", two_tone()).unwrap();
    // Each image is 4 x 2 x 4 = 32 bytes: a budget of 40 holds one
    s.references.clear();
    s.sync_references_within(40);
    assert!(s.reference_image(a).is_some());
    assert!(s.reference_image(b).is_none());
    let message = s.reference_error(b).map(|e| e.message().to_string()).unwrap_or_default();
    assert!(message.contains("budget"), "{message}");
    assert_eq!(s.doc.project.references.len(), 2, "the project keeps both");
}

/// `reference.add` with a `name` is one user action, so one undo takes the whole reference away
/// (it was an "Add reference" step plus a "Rename reference" step, so the first undo only renamed it).
#[test]
fn adding_a_named_reference_is_one_undo_step() {
    let mut s = session();
    let name = s.import_resource_bytes("wood.png", two_tone()).unwrap();
    let depth = s.history_labels().len();
    let added = execute(&mut s, "reference.add", &json!({"resource": name, "name": "  Oak  "})).unwrap();
    assert_eq!(added["name"], "Oak");
    assert_eq!(s.history_labels().len(), depth + 1, "{:?}", s.history_labels());
    execute(&mut s, "edit.undo", &Value::Null).unwrap();
    assert!(s.doc.project.references.is_empty(), "one undo removes the named reference");
}

/// A linked path that names something other than a regular file (a folder here; a FIFO or
/// `/dev/zero` on Unix, which would block or read for ever) is flagged without being read.
#[test]
fn a_linked_path_that_is_not_a_regular_file_is_never_read() {
    let dir = scratch("not_a_file");
    std::fs::write(dir.join("pic.png"), two_tone()).unwrap();
    std::fs::create_dir_all(dir.join("folder.png")).unwrap();
    let project = dir.join("p.tcraft");
    let mut s = session();
    let id = s.add_reference_file(&dir.join("pic.png").display().to_string(), true).unwrap();
    execute(&mut s, "file.save", &json!({"path": project.display().to_string()})).unwrap();
    // A hand-edited project points the link at a folder
    let mut targets = vec!["folder.png".to_string()];
    if cfg!(unix) {
        targets.push("/dev/zero".to_string());
    }
    for target in targets {
        let mut hostile = texturecraft_engine::file_cmds::open_path(&project.display().to_string()).unwrap();
        if let Some(r) = hostile.doc.project.references.iter_mut().find(|r| r.id == id) {
            r.source = texturecraft_engine::core::ReferenceSource::Linked { path: target.clone() };
        }
        execute(&mut hostile, "reference.reload", &json!({"id": id})).unwrap();
        let r = list(&mut hostile)[0].clone();
        assert_eq!(r["status"], "invalid", "{target}: {r}");
        assert!(r["error"].as_str().unwrap_or_default().contains("not a file"), "{target}: {r}");
        assert!(execute(&mut hostile, "reference.add", &json!({"path": dir.join(&target).display().to_string()})).is_err(), "{target}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Writes `session`'s snapshot (with `references` in place of its own) to `path`, as the desktop
/// autosave writes its copy into a folder of its own.
fn write_copy(session: &Session, references: Option<Vec<texturecraft_engine::core::Reference>>, path: &std::path::Path) {
    let mut snapshot = session.project_snapshot();
    if let Some(references) = references {
        snapshot.project.references = references;
    }
    texturecraft_engine::formats::RamReservation::for_save().unwrap().save(path, &snapshot).unwrap();
}

/// A copy opened from another folder (the autosave copy) finds its linked files only when the
/// links are written absolute: the project's own relative `../pic.png` points at nothing there.
#[test]
fn a_copy_in_another_folder_finds_linked_files_through_absolute_paths() {
    let dir = scratch("absolute_copy");
    std::fs::create_dir_all(dir.join("job")).unwrap();
    std::fs::create_dir_all(dir.join("autosave").join("deep")).unwrap();
    std::fs::write(dir.join("pic.png"), two_tone()).unwrap();
    let project = dir.join("job").join("p.tcraft");
    let mut s = session();
    let id = s.add_reference_file(&dir.join("pic.png").display().to_string(), true).unwrap();
    execute(&mut s, "file.save", &json!({"path": project.display().to_string()})).unwrap();
    assert_eq!(list(&mut s)[0]["path"], "../pic.png");

    let status = |copy: &std::path::Path| {
        let mut open = texturecraft_engine::file_cmds::open_path(&copy.display().to_string()).unwrap();
        list(&mut open)[0]["status"].as_str().unwrap_or_default().to_string()
    };
    let plain = dir.join("autosave").join("deep").join("plain.tcraft");
    write_copy(&s, None, &plain);
    assert_eq!(status(&plain), "missing", "the relative link is lost from the copy's folder");

    let absolute = dir.join("autosave").join("deep").join("absolute.tcraft");
    let references = s.references_absolute();
    let stored = match &references[0].source {
        texturecraft_engine::core::ReferenceSource::Linked { path } => path.clone(),
        other => panic!("{other:?}"),
    };
    assert!(std::path::Path::new(&stored).is_absolute(), "{stored}");
    write_copy(&s, Some(references), &absolute);
    assert_eq!(status(&absolute), "ok");
    // The session's own project keeps its relative path
    assert_eq!(list(&mut s)[0]["path"], "../pic.png");
    assert!(s.reference_image(id).is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A reference that was left out for want of room loads once another one is removed, with no
/// separate reload (it stayed an error until then).
#[test]
fn a_reference_skipped_for_the_budget_loads_when_room_is_freed() {
    let mut s = session();
    let a = s.add_reference_bytes("a.png", two_tone()).unwrap();
    let b = s.add_reference_bytes("b.png", two_tone()).unwrap();
    s.references.clear();
    s.sync_references_within(40);
    assert!(s.reference_image(a).is_some() && s.reference_image(b).is_none());
    execute(&mut s, "reference.remove", &json!({"id": a})).unwrap();
    assert!(s.reference_image(b).is_some(), "room is free now: {:?}", s.reference_error(b));
}

/// A corrupt image is not decoded again after every unrelated edit, only a budget skip is retried.
#[test]
fn a_corrupt_reference_is_not_retried_by_a_later_sync() {
    let mut s = session();
    let id = s.add_reference_bytes("a.png", two_tone()).unwrap();
    let resource = match &s.doc.project.references[0].source {
        texturecraft_engine::core::ReferenceSource::Embedded { resource } => resource.clone(),
        other => panic!("{other:?}"),
    };
    s.doc.resources.insert(resource, std::sync::Arc::new(b"not an image".to_vec()));
    s.references.clear();
    s.sync_references();
    assert!(s.reference_error(id).is_some());
    let logged = s.log.iter().count();
    s.sync_references();
    assert_eq!(s.log.iter().count(), logged, "nothing was decoded or logged again");
}

/// A linked add that fails must not switch on reading the project's links.
#[test]
fn a_refused_linked_add_does_not_enable_reading_links() {
    let dir = scratch("refused_link");
    std::fs::write(dir.join("bad.png"), b"not an image").unwrap();
    let mut s = session();
    assert!(!s.read_linked_files);
    assert!(s.add_reference_file(&dir.join("bad.png").display().to_string(), true).is_err());
    assert!(!s.read_linked_files, "the refused file granted nothing");
    std::fs::write(dir.join("good.png"), two_tone()).unwrap();
    s.add_reference_file(&dir.join("good.png").display().to_string(), true).unwrap();
    assert!(s.read_linked_files, "a linked add that worked follows links");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A linked path with `..` is read as it is stored, so a reload finds the very file the add read.
#[test]
fn a_linked_path_is_read_the_way_it_is_stored() {
    let dir = scratch("dotdot");
    std::fs::write(dir.join("pic.png"), two_tone()).unwrap();
    // `gone` does not exist: only the folded path `dir/pic.png` names a file
    let given = dir.join("gone").join("..").join("pic.png");
    let mut s = session();
    let id = s.add_reference_file(&given.display().to_string(), true).unwrap();
    assert!(s.reference_image(id).is_some());
    s.references.clear();
    s.sync_references();
    assert!(s.reference_image(id).is_some(), "a reload reads the same file: {:?}", s.reference_error(id));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Undoing the removal of a linked reference after Save As in another folder still finds its file.
#[test]
fn undoing_a_removed_link_after_save_as_keeps_pointing_at_the_file() {
    let dir = scratch("history_rebase");
    std::fs::create_dir_all(dir.join("a")).unwrap();
    std::fs::create_dir_all(dir.join("x").join("y")).unwrap();
    std::fs::write(dir.join("pic.png"), two_tone()).unwrap();
    let (first, second) = (dir.join("a").join("p.tcraft"), dir.join("x").join("y").join("p.tcraft"));
    let mut s = session();
    let id = s.add_reference_file(&dir.join("pic.png").display().to_string(), true).unwrap();
    execute(&mut s, "file.save", &json!({"path": first.display().to_string()})).unwrap();
    execute(&mut s, "reference.remove", &json!({"id": id})).unwrap();
    execute(&mut s, "file.saveAs", &json!({"path": second.display().to_string()})).unwrap();
    execute(&mut s, "edit.undo", &Value::Null).unwrap();
    let r = list(&mut s)[0].clone();
    assert_eq!(r["path"], "../../pic.png", "{r}");
    assert_eq!(r["status"], "ok", "{r}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two embedded references of a hand-edited project may name one resource: it stays until the last goes.
#[test]
fn a_shared_embedded_resource_outlives_the_first_reference_removed() {
    let mut s = session();
    let first = s.add_reference_bytes("a.png", two_tone()).unwrap();
    let mut twin = s.doc.project.references[0].clone();
    twin.id = first + 100;
    s.doc.project.references.push(twin.clone());
    s.doc.project.next_id = twin.id + 1;
    s.sync_references();
    let before = s.doc.resources.len();
    execute(&mut s, "reference.remove", &json!({"id": first})).unwrap();
    assert_eq!(s.doc.resources.len(), before, "the other reference still uses the copy");
    execute(&mut s, "reference.remove", &json!({"id": twin.id})).unwrap();
    assert_eq!(s.doc.resources.len(), before - 1, "the last one takes it along");
}

/// Picking a colour makes the brush paint plain values, not a still-selected brush material.
#[test]
fn picking_clears_the_brush_material() {
    let mut s = session();
    let id = s.add_reference_bytes("a.png", two_tone()).unwrap();
    s.tool.material = Some("some-material".into());
    execute(&mut s, "reference.pick", &json!({"id": id, "u": 0.1, "v": 0.5, "apply": false})).unwrap();
    assert!(s.tool.material.is_some(), "apply: false leaves the brush alone");
    execute(&mut s, "reference.pick", &json!({"id": id, "u": 0.1, "v": 0.5})).unwrap();
    assert!(s.tool.material.is_none());
}

/// A reload with an `id` that names nothing is an error and leaves every cached image alone.
#[test]
fn reloading_with_a_bad_id_changes_nothing() {
    let mut s = session();
    let id = s.add_reference_bytes("a.png", two_tone()).unwrap();
    for bad in [json!({"id": "typo"}), json!({"id": -1}), json!({"id": 999})] {
        assert!(execute(&mut s, "reference.reload", &bad).is_err(), "{bad}");
        assert!(s.reference_image(id).is_some(), "{bad}");
    }
    assert!(execute(&mut s, "reference.reload", &Value::Null).is_ok(), "no id still reloads all");
}

/// Opening a project from disk decodes an embedded reference once (a corrupt one logs once).
#[test]
fn opening_a_project_decodes_embedded_references_once() {
    let dir = scratch("decode_once");
    let project = dir.join("p.tcraft");
    let mut s = session();
    let id = s.add_reference_bytes("a.png", two_tone()).unwrap();
    let resource = match &s.doc.project.references[0].source {
        texturecraft_engine::core::ReferenceSource::Embedded { resource } => resource.clone(),
        other => panic!("{other:?}"),
    };
    s.doc.resources.insert(resource, std::sync::Arc::new(b"not an image".to_vec()));
    execute(&mut s, "file.save", &json!({"path": project.display().to_string()})).unwrap();
    let open = texturecraft_engine::file_cmds::open_path(&project.display().to_string()).unwrap();
    assert!(open.reference_error(id).is_some());
    assert_eq!(open.log.iter().filter(|l| l.contains("a.png")).count(), 1, "{:?}", open.log);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Replacing the mesh keeps the decoded reference images instead of decoding them again.
#[test]
fn replacing_the_mesh_keeps_the_decoded_references() {
    let obj = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nf 1/1 2/2 3/3 4/4\n";
    let mut s = Session::from_mesh_bytes("quad.obj", obj.as_bytes(), 128, "quad").unwrap();
    let id = s.add_reference_bytes("a.png", two_tone()).unwrap();
    let before = s.reference_image(id).unwrap();
    s.reimport_mesh(None, false).unwrap();
    let after = s.reference_image(id).unwrap();
    assert!(std::sync::Arc::ptr_eq(&before, &after), "the same decoded image moved to the new session");
}

/// The folder of a Save As is resolved (`..` folded out) before linked paths are rebased on it, so
/// `job/../out/p.tcraft` stores the same relative link as `out/p.tcraft`.
#[test]
fn saving_through_a_parent_component_still_stores_a_relative_link() {
    let dir = scratch("dotdot_save");
    for folder in ["job", "out", "refs"] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
    }
    std::fs::write(dir.join("refs").join("pic.png"), two_tone()).unwrap();
    let target = dir.join("job").join("..").join("out").join("p.tcraft");
    let mut s = session();
    s.add_reference_file(&dir.join("refs").join("pic.png").display().to_string(), true).unwrap();
    execute(&mut s, "file.save", &json!({"path": target.display().to_string()})).unwrap();
    assert_eq!(list(&mut s)[0]["path"], "../refs/pic.png");
    let opened = texturecraft_engine::file_cmds::open_path(&dir.join("out").join("p.tcraft").display().to_string()).unwrap();
    assert_eq!(opened.doc.project.references.len(), 1);
    assert!(matches!(&opened.doc.project.references[0].source, texturecraft_engine::core::ReferenceSource::Linked { path } if path == "../refs/pic.png"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A link added while a Save As runs is rebased when the session adopts the new folder, so it keeps
/// pointing at its file (the snapshot the worker saved did not hold it).
#[test]
fn a_link_added_during_save_as_follows_the_new_folder() {
    let dir = scratch("added_during_save");
    std::fs::create_dir_all(dir.join("a")).unwrap();
    std::fs::create_dir_all(dir.join("x").join("y")).unwrap();
    std::fs::write(dir.join("late.png"), two_tone()).unwrap();
    let (first, second) = (dir.join("a").join("p.tcraft"), dir.join("x").join("y").join("p.tcraft"));
    let mut s = session();
    execute(&mut s, "file.save", &json!({"path": first.display().to_string()})).unwrap();
    let task = s.save_task(&second.display().to_string(), true);
    // The user adds a linked reference while the worker is saving
    let late = s.add_reference_file(&dir.join("late.png").display().to_string(), true).unwrap();
    let output = task.run(None).unwrap();
    output.apply(&mut s);
    let r = list(&mut s)[0].clone();
    assert_eq!(r["path"], "../../late.png", "{r}");
    assert_eq!(r["status"], "ok", "{r}");
    s.references.clear();
    s.sync_references();
    assert!(s.reference_image(late).is_some(), "{:?}", s.reference_error(late));
    let _ = std::fs::remove_dir_all(&dir);
}

/// An id counter that cannot advance would give the next reference an id the project then rejects.
#[test]
fn adding_a_reference_is_refused_when_the_id_counter_is_exhausted() {
    let mut s = session();
    s.doc.project.next_id = u64::MAX;
    assert!(s.add_reference_bytes("a.png", two_tone()).is_err());
    assert!(s.doc.project.references.is_empty());
    assert!(s.doc.project.validate().is_ok());
    // One below the end still allocates the last usable id
    s.doc.project.next_id = u64::MAX - 1;
    let id = s.add_reference_bytes("a.png", two_tone()).unwrap();
    assert_eq!(id, u64::MAX - 1);
    assert!(s.doc.project.validate().is_ok(), "{:?}", s.doc.project.validate());
}

/// Edits that change nothing leave no undo step and do not mark the project modified.
#[test]
fn reference_edits_that_change_nothing_are_not_history() {
    let mut s = session();
    let id = s.add_reference_bytes("a.png", two_tone()).unwrap();
    s.modified = false;
    let label = s.undo_label().map(str::to_string);
    for (command, params) in
        [("reference.overlay", json!({})), ("reference.set", json!({"id": id})), ("reference.set", json!({"id": id, "flipH": false, "name": "a.png"}))]
    {
        execute(&mut s, command, &params).unwrap();
        assert!(!s.modified, "{command} {params}");
        assert_eq!(s.undo_label().map(str::to_string), label, "{command} {params}");
    }
    execute(&mut s, "reference.set", &json!({"id": id, "flipH": true})).unwrap();
    assert!(s.modified);
    assert_eq!(s.undo_label(), Some("Edit reference"));
    execute(&mut s, "reference.overlay", &json!({"reference": id})).unwrap();
    assert_eq!(s.undo_label(), Some("Reference overlay"));
}

/// `apply` is a Boolean or absent: another type is an error and never changes the brush.
#[test]
fn picking_with_a_non_boolean_apply_is_refused() {
    let mut s = session();
    let id = s.add_reference_bytes("a.png", two_tone()).unwrap();
    s.tool.material = Some("some-material".into());
    for apply in [json!("false"), json!(0)] {
        assert!(execute(&mut s, "reference.pick", &json!({"id": id, "u": 0.1, "v": 0.5, "apply": apply})).is_err(), "{apply}");
        assert!(s.tool.material.is_some(), "{apply}");
    }
}

/// A very long file name still gives an embedded copy a key the archive accepts on reopen.
#[test]
fn a_long_file_name_keeps_the_embedded_copy_key_within_the_limit() {
    let mut s = session();
    let name = format!("{}.png", "w".repeat(200));
    let id = s.add_reference_bytes(&name, two_tone()).unwrap();
    for key in s.doc.resources.keys() {
        assert!(key.len() <= texturecraft_engine::formats::MAX_RESOURCE_NAME_LEN, "{} bytes: {key}", key.len());
    }
    let back = Session::from_project_bytes(&s.to_project_bytes().unwrap()).unwrap();
    assert!(back.reference_image(id).is_some(), "{:?}", back.reference_error(id));
}

/// A resource that a fill uses stays an ordinary decoded image even when a hand-edited project also
/// names it as a reference's embedded copy.
#[test]
fn a_resource_shared_by_a_fill_and_a_reference_still_decodes_for_the_fill() {
    let mut s = session();
    let wood = s.import_resource_bytes("wood.png", two_tone()).unwrap();
    let layer = execute(&mut s, "layer.add.fill", &json!({"roughness": 0.3})).unwrap()["layer"].as_u64().unwrap();
    execute(&mut s, "layer.fill.set", &json!({"layer": layer, "channel": "baseColor", "image": wood})).unwrap();
    let id = s.add_reference_bytes("other.png", two_tone()).unwrap();
    // Point the reference at the fill's resource (the shape of an edited project file)
    s.doc.project.references[0].source = texturecraft_engine::core::ReferenceSource::Embedded { resource: wood.clone() };
    s.images.clear();
    s.references.clear();
    s.sync_images();
    assert!(s.images.contains_key(&wood), "the fill's image is decoded");
    assert!(s.reference_image(id).is_some(), "and so is the reference");
}
