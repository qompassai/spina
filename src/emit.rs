//! Emission: estate rig document + motion-clip/2 working documents +
//! sidecars + loss ledger. Bake model: evaluate the full Spine pose
//! (FK + IK + transform constraints) per frame, then re-derive each bone's
//! local TRS against its already-baked parent world matrix, so the emitted
//! clip reproduces the Spine world pose under plain FK. Anything the
//! motion-clip/2 channel model cannot carry is emitted in the sidecar and
//! named in the loss ledger — never dropped silently.

use crate::model::*;
use crate::pose::{sample_deform, Evaluator, LocalPose, Mat};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    let d = h.finalize();
    d.iter().map(|b| format!("{b:02x}")).collect()
}

fn wrap_deg(a: f32) -> f32 {
    let mut a = a % 360.0;
    if a > 180.0 {
        a -= 360.0;
    } else if a < -180.0 {
        a += 360.0;
    }
    a
}

/// Decompose a local matrix (parent-relative) into TRS + shear residual (deg).
/// Returns (x, y, rotationDeg, scaleX, scaleY, shearResidualDeg).
pub fn decompose(m: &Mat) -> (f32, f32, f32, f32, f32, f32) {
    let sx_raw = (m.a * m.a + m.c * m.c).sqrt();
    let sy = (m.b * m.b + m.d * m.d).sqrt();
    let det = m.det();
    let (sx, rot) = if det < 0.0 {
        (-sx_raw, (-m.c).atan2(-m.a).to_degrees())
    } else {
        (sx_raw, m.c.atan2(m.a).to_degrees())
    };
    let y_ang = m.d.atan2(m.b).to_degrees();
    let shear = wrap_deg(y_ang - (rot + 90.0)).abs();
    (m.tx, m.ty, rot, sx, sy, shear)
}

fn mode_name(m: u8) -> &'static str {
    match m {
        0 => "normal",
        1 => "onlyTranslation",
        2 => "noRotationOrReflection",
        3 => "noScale",
        4 => "noScaleOrReflection",
        _ => "unknown",
    }
}

fn blend_name(b: u8) -> &'static str {
    match b {
        0 => "normal",
        1 => "additive",
        2 => "multiply",
        3 => "screen",
        _ => "unknown",
    }
}

/// Sequence block emit (matrix build #7): count/start always;
/// digits/setup only when the source carried them (4.2 binary).
fn sequence_json(sq: &SequenceData) -> Value {
    let mut o = json!({ "count": sq.count, "start": sq.start });
    if let Some(d) = sq.digits {
        o["digits"] = json!(d);
    }
    if let Some(s) = sq.setup {
        o["setup"] = json!(s);
    }
    o
}

fn curve_json(c: &Curve) -> Value {
    match c {
        Curve::Linear => json!("linear"),
        Curve::Stepped => json!("stepped"),
        Curve::Bezier(b) => json!({ "bezier": b }),
        Curve::BezierMulti(m) => json!({ "bezierMulti": m }),
    }
}

fn attachment_json(a: &Attachment) -> Value {
    match a {
        Attachment::Region {
            path,
            x,
            y,
            rotation,
            scale_x,
            scale_y,
            width,
            height,
            color,
            sequence,
            seq_name,
        } => {
            let mut o = json!({
                "type": "region", "path": path, "x": x, "y": y,
                "rotation": rotation, "scaleX": scale_x, "scaleY": scale_y,
                "width": width, "height": height, "color": color
            });
            if let Some(sq) = sequence {
                o["sequence"] = sequence_json(sq);
            }
            if let Some(n) = seq_name {
                o["sequenceName"] = json!(n);
            }
            o
        }
        Attachment::Mesh {
            path,
            color,
            uvs,
            triangles,
            vertices,
            hull,
            edges,
            width,
            height,
            sequence,
        } => {
            let mut o = json!({
                "type": "mesh", "path": path, "color": color, "uvs": uvs,
                "triangles": triangles, "vertices": vertices_json(vertices),
                "hull": hull, "edges": edges, "width": width, "height": height
            });
            if let Some(sq) = sequence {
                o["sequence"] = sequence_json(sq);
            }
            o
        }
        Attachment::LinkedMesh {
            path,
            color,
            skin,
            parent,
            deform,
            width,
            height,
            seq_name,
        } => {
            let mut o = json!({
                "type": "linkedmesh", "path": path, "color": color, "parent": parent,
                "skin": skin, "deform": deform, "width": width, "height": height
            });
            if let Some(n) = seq_name {
                o["sequenceName"] = json!(n);
            }
            o
        }
        Attachment::BoundingBox {
            vertex_count,
            vertices,
            color,
        } => json!({
            "type": "boundingbox", "vertexCount": vertex_count,
            "vertices": vertices_json(vertices), "color": color
        }),
        Attachment::Path {
            closed,
            constant_speed,
            vertex_count,
            vertices,
            lengths,
            color,
        } => json!({
            "type": "path", "lengths": lengths, "closed": closed,
            "constantSpeed": constant_speed, "vertexCount": vertex_count,
            "vertices": vertices_json(vertices), "color": color
        }),
        Attachment::Point {
            x,
            y,
            rotation,
            color,
        } => json!({
            "type": "point", "x": x, "y": y, "rotation": rotation, "color": color
        }),
        Attachment::Clipping {
            end_slot,
            vertex_count,
            vertices,
            color,
        } => json!({
            "type": "clipping", "endSlotIndex": end_slot, "vertexCount": vertex_count,
            "vertices": vertices_json(vertices), "color": color
        }),
    }
}

fn vertices_json(v: &Vertices) -> Value {
    match v {
        Vertices::Unweighted(xy) => json!({ "weighted": false, "xy": xy }),
        Vertices::Weighted(infl) => {
            let list: Vec<Value> = infl
                .iter()
                .map(|v| {
                    let inner: Vec<Value> = v
                        .iter()
                        .map(|(b, x, y, w)| json!({"bone": b, "x": x, "y": y, "weight": w}))
                        .collect();
                    Value::Array(inner)
                })
                .collect();
            json!({ "weighted": true, "influences": list })
        }
    }
}

pub struct ClipOut {
    pub anim_name: String,
    pub clip: Value,
    pub sidecar: Value,
    pub losses: Vec<Value>,
}

pub struct TranscodeOut {
    pub rig: Value,
    pub rig_hash: String,
    pub clips: Vec<ClipOut>,
}

pub fn hierarchy_hash(skel: &SkeletonData) -> String {
    let mut bones = Vec::new();
    for b in &skel.bones {
        bones.push(json!({
            "name": b.name,
            "parent": b.parent.map(|p| skel.bones[p].name.clone())
        }));
    }
    let mut slots = Vec::new();
    for s in &skel.slots {
        slots.push(json!({ "name": s.name, "bone": skel.bones[s.bone].name }));
    }
    let hier = json!({ "bones": bones, "slots": slots });
    sha256_hex(serde_json::to_string(&hier).unwrap().as_bytes())
}

fn file_stem(path: &str) -> String {
    let base = path.rsplit('/').next().unwrap_or(path);
    match base.rfind('.') {
        Some(i) if i > 0 => base[..i].to_string(),
        _ => base.to_string(),
    }
}

pub fn rig_json(skel: &SkeletonData, source_file: &str, source_sha: &str) -> Value {
    let bones: Vec<Value> = skel
        .bones
        .iter()
        .map(|b| {
            json!({
                "name": b.name,
                "parent": b.parent.map(|p| skel.bones[p].name.clone()),
                "length": b.length,
                "transformMode": mode_name(b.transform_mode),
                "skinRequired": b.skin_required,
                "setup": {
                    "x": b.x, "y": b.y, "rotation": b.rotation,
                    "scaleX": b.scale_x, "scaleY": b.scale_y,
                    "shearX": b.shear_x, "shearY": b.shear_y
                }
            })
        })
        .collect();
    let slots: Vec<Value> = skel
        .slots
        .iter()
        .map(|s| {
            json!({
                "name": s.name, "bone": skel.bones[s.bone].name,
                "setupAttachment": s.attachment, "blend": blend_name(s.blend),
                "color": s.color, "dark": s.dark
            })
        })
        .collect();
    let skins: Vec<Value> = skel
        .skins
        .iter()
        .map(|skin| {
            let atts: Vec<Value> = skin
                .attachments
                .iter()
                .map(|(slot, placeholder, name, att)| {
                    json!({
                        "slot": skel.slots[*slot].name,
                        "placeholder": placeholder,
                        "name": name,
                        "attachment": attachment_json(att)
                    })
                })
                .collect();
            json!({
                "name": skin.name, "attachments": atts,
                "bones": skin.bones.iter().map(|b| skel.bones[*b].name.clone()).collect::<Vec<_>>()
            })
        })
        .collect();
    let ik: Vec<Value> = skel
        .ik
        .iter()
        .map(|c| {
            json!({
                "name": c.name, "order": c.order,
                "bones": c.bones.iter().map(|b| skel.bones[*b].name.clone()).collect::<Vec<_>>(),
                "target": skel.bones[c.target].name,
                "mix": c.mix, "softness": c.softness,
                "bendPositive": c.bend_positive, "compress": c.compress,
                "stretch": c.stretch, "uniform": c.uniform
            })
        })
        .collect();
    let transform: Vec<Value> = skel
        .transform
        .iter()
        .map(|c| {
            let mut o = json!({
                "name": c.name, "order": c.order, "bone": skel.bones[c.bone].name,
                "target": skel.bones[c.target].name,
                "rotateMix": c.rotate_mix, "translateMix": c.translate_mix,
                "scaleMix": c.scale_mix, "shearMix": c.shear_mix,
                "translateMixY": c.translate_mix_y, "scaleMixY": c.scale_mix_y,
                "offsetRotation": c.offset_rotation, "offsetX": c.offset_x,
                "offsetY": c.offset_y, "offsetScaleX": c.offset_scale_x,
                "offsetScaleY": c.offset_scale_y, "offsetShearY": c.offset_shear_y,
                "relative": c.relative, "local": c.local,
                "localSource": c.local_source, "localTarget": c.local_target
            });
            if let Some(pj) = &c.properties_json {
                o["properties"] = serde_json::from_str::<Value>(pj).unwrap_or(Value::Null);
            }
            o
        })
        .collect();
    let path: Vec<Value> = skel
        .path
        .iter()
        .map(|c| {
            json!({
                "name": c.name, "order": c.order,
                "bones": c.bones.iter().map(|b| skel.bones[*b].name.clone()).collect::<Vec<_>>(),
                "targetSlot": skel.slots[c.target_slot].name,
                "positionMode": c.position_mode, "spacingMode": c.spacing_mode,
                "rotateMode": c.rotate_mode, "offsetRotation": c.offset_rotation,
                "position": c.position, "spacing": c.spacing, "rotateMix": c.rotate_mix,
                "translateMix": c.translate_mix
            })
        })
        .collect();
    let physics: Vec<Value> = skel
        .physics
        .iter()
        .map(|c| {
            json!({
                "name": c.name, "order": c.order, "bone": skel.bones[c.bone].name,
                "x": c.x, "y": c.y, "rotate": c.rotate, "scaleX": c.scale_x,
                "shearX": c.shear_x, "limit": c.limit, "inertia": c.inertia,
                "strength": c.strength, "damping": c.damping, "mass": c.mass,
                "gravity": c.gravity, "windGlobal": c.wind_global, "fps": c.fps,
                "scaleY": c.scale_y, "massInverse": c.mass_inverse,
                "wind": c.wind, "mix": c.mix, "skinRequired": c.skin_required
            })
        })
        .collect();
    let slider: Vec<Value> = skel
        .slider
        .iter()
        .map(|c| {
            json!({
                "name": c.name, "order": c.order, "bone": skel.bones[c.bone].name,
                "property": c.property, "animation": c.animation, "time": c.time,
                "scale": c.scale, "local": c.local, "loop": c.loop_
            })
        })
        .collect();
    let events: Vec<Value> = skel
        .events
        .iter()
        .map(|e| {
            json!({
                "name": e.name, "int": e.int, "float": e.float,
                "string": e.string, "audio": e.audio,
                "volume": e.volume, "balance": e.balance
            })
        })
        .collect();
    json!({
        "format": "torogao-spine-rig/1",
        "name": file_stem(source_file),
        "source": { "file": source_file, "sha256": source_sha, "spineVersion": skel.version },
        "fps": skel.fps,
        "bounds": { "x": skel.x, "y": skel.y, "width": skel.width, "height": skel.height },
        "bones": bones, "slots": slots, "skins": skins,
        "constraints": { "ik": ik, "transform": transform, "path": path, "physics": physics, "slider": slider },
        "events": events
    })
}

fn rate_of(fps: f32) -> (i64, i64) {
    if fps <= 0.0 {
        return (30, 1);
    }
    if (fps - fps.round()).abs() < 1e-6 {
        return (fps.round() as i64, 1);
    }
    let num = (fps * 1000.0).round() as i64;
    let den = 1000i64;
    let g = gcd(num, den);
    (num / g, den / g)
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 {
        a.abs()
    } else {
        gcd(b, a % b)
    }
}

pub fn transcode(skel: &SkeletonData, source_file: &str, source_sha: &str) -> TranscodeOut {
    let rig_hash = hierarchy_hash(skel);
    let rig = rig_json(skel, source_file, source_sha);
    let ev = Evaluator::new(skel);
    let fps = if skel.fps > 0.0 { skel.fps } else { 30.0 };
    let (rate_num, rate_den) = rate_of(fps);
    let skel_name = file_stem(source_file);

    let mut clips = Vec::new();
    for anim in &skel.animations {
        let mut losses: Vec<Value> = Vec::new();
        let duration = anim.duration();
        let end_frame = ((duration * fps) as f64).ceil() as i64;
        let n_frames = (end_frame + 1).max(1);

        // bake frames: world pose -> local TRS under plain FK
        let mut baked: Vec<Vec<(f32, f32, f32, f32, f32)>> = vec![Vec::new(); skel.bones.len()];
        let mut max_shear = vec![0.0f32; skel.bones.len()];
        for f in 0..n_frames {
            let t = f as f32 / fps;
            let frame = ev.evaluate(anim, t);
            // Descendant propagation (IK-bake cure, IK-BAKE-CURE.md): derive
            // each bone's baked local against its parent's *already-baked*
            // world (plain-FK recomposition of the parent's decomposed TRS),
            // not against the evaluator's true parent world. Where the
            // parent's local matrix carries shear the TRS channels cannot
            // hold (e.g. a noScale bone under an IK-moved parent), the true
            // parent basis and the baked parent basis differ; deriving the
            // child against the true parent left the child up to ~114 Spine
            // units off under plain-FK recomposition (Bella fast_sex).
            // Deriving against the baked parent makes the child's local
            // compensate exactly, so every bone's baked *position* matches
            // the evaluator world position; only the bone's own basis keeps
            // the shear residual recorded in max_shear.
            // Bones are visited in skeleton order (parents precede children
            // in every Spine source format); a forward-referenced parent
            // falls back to the true parent world for that bone.
            let mut baked_world: Vec<Option<Mat>> = vec![None; skel.bones.len()];
            for (i, b) in skel.bones.iter().enumerate() {
                // Parent world the bake will actually reproduce: the parent's
                // baked world when already derived, else its true world.
                let parent_repro: Option<Mat> = match b.parent {
                    None => None,
                    Some(p) => Some(baked_world[p].unwrap_or(frame.world[p])),
                };
                let lm = match parent_repro {
                    None => frame.world[i],
                    Some(pw) => pw.inverse().mul(&frame.world[i]),
                };
                let (x, y, rot, sx, sy, shear) = decompose(&lm);
                baked[i].push((x, y, rot, sx, sy));
                if shear > max_shear[i] {
                    max_shear[i] = shear;
                }
                let local_mat = LocalPose {
                    x,
                    y,
                    rotation: rot,
                    scale_x: sx,
                    scale_y: sy,
                    shear_x: 0.0,
                    shear_y: 0.0,
                }
                .local_matrix();
                baked_world[i] = Some(match parent_repro {
                    Some(pw) => pw.mul(&local_mat),
                    None => local_mat,
                });
            }
        }
        for (i, s) in max_shear.iter().enumerate() {
            if *s > 0.05 {
                losses.push(json!({
                    "code": "SHEAR_DROPPED",
                    "bone": skel.bones[i].name,
                    "maxShearDegrees": s,
                    "note": "motion-clip/2 TRS channels cannot carry shear; world pose reproduced up to this residual"
                }));
            }
        }

        let mut channels: Vec<Value> = Vec::new();
        for (i, b) in skel.bones.iter().enumerate() {
            let setup = (b.x, b.y, b.rotation, b.scale_x, b.scale_y);
            let series = &baked[i];
            let constant = series.iter().all(|v| {
                (v.0 - setup.0).abs() < 1e-7
                    && (v.1 - setup.1).abs() < 1e-7
                    && (v.2 - setup.2).abs() < 1e-5
                    && (v.3 - setup.3).abs() < 1e-7
                    && (v.4 - setup.4).abs() < 1e-7
            });
            if constant {
                continue;
            }
            let (mut tk, mut rk, mut sk) = (Vec::new(), Vec::new(), Vec::new());
            for (f, v) in series.iter().enumerate() {
                let interp = if f + 1 == series.len() {
                    "step"
                } else {
                    "linear"
                };
                tk.push(json!({ "frame": f as i64, "value": [v.0, v.1, 0.0], "interp": interp }));
                let half = v.2.to_radians() / 2.0;
                rk.push(json!({
                    "frame": f as i64,
                    "value": [0.0, 0.0, half.sin(), half.cos()],
                    "interp": interp
                }));
                sk.push(json!({ "frame": f as i64, "value": [v.3, v.4, 1.0], "interp": interp }));
            }
            let target = |prop: &str| json!({ "kind": "joint", "name": b.name, "property": prop });
            channels.push(json!({ "target": target("translation"), "keys": tk }));
            channels.push(json!({ "target": target("rotation"), "keys": rk }));
            channels.push(json!({ "target": target("scale"), "keys": sk }));
        }

        // attachment parameter channels + vocabularies
        let mut slot_vocabs: Vec<(usize, Vec<Option<String>>)> = Vec::new();
        for (si, tls) in &anim.slots {
            let attach_keys = tls.iter().find_map(|tl| match tl {
                SlotTimeline::Attachment(k) => Some(k),
                _ => None,
            });
            let Some(attach_keys) = attach_keys else {
                continue;
            };
            let mut vocab: Vec<Option<String>> = Vec::new();
            let mut push_v = |v: &Option<String>, vocab: &mut Vec<Option<String>>| {
                if !vocab.iter().any(|x| x == v) {
                    vocab.push(v.clone());
                }
            };
            let setup_att = skel.slots[*si].attachment.clone();
            push_v(&setup_att, &mut vocab);
            for (_, v) in attach_keys {
                push_v(v, &mut vocab);
            }
            let mut keys_json = Vec::new();
            let mut cur: Option<usize> = None;
            for f in 0..n_frames {
                let t = f as f32 / fps;
                let mut val = setup_att.clone();
                for (kt, v) in attach_keys {
                    if *kt <= t {
                        val = v.clone();
                    } else {
                        break;
                    }
                }
                let idx = vocab.iter().position(|x| *x == val).unwrap_or(0);
                if cur != Some(idx) || f == 0 {
                    keys_json
                        .push(json!({ "frame": f as i64, "value": idx as f64, "interp": "step" }));
                    cur = Some(idx);
                }
            }
            channels.push(json!({
                "target": { "kind": "parameter", "name": format!("slot/{}/attachment", skel.slots[*si].name), "property": "value" },
                "keys": keys_json
            }));
            slot_vocabs.push((*si, vocab));
        }

        let mut clip_name = format!("{}:{}", skel_name, anim.name);
        if clip_name.len() > 128 {
            clip_name = clip_name.chars().take(128).collect();
        }
        let clip = json!({
            "format": "torogao-motion-clip/2",
            "name": clip_name,
            "rig": rig_hash,
            "rate": { "num": rate_num, "den": rate_den },
            "range": { "start": 0, "end": end_frame },
            "loop": Value::Null,
            "channels": channels,
            "op_log": [{
                "actor": "converter",
                "session": "spine-transcoder-20261207",
                "op": format!("spine transcode {} {}", source_file, anim.name),
                "seq": 0
            }]
        });

        // ---- sidecar ----
        let mut sidecar = Map::new();
        sidecar.insert("format".into(), json!("torogao-spine-clip-sidecar/1"));
        sidecar.insert("clip".into(), json!(clip_name));
        sidecar.insert(
            "attachmentVocab".into(),
            Value::Object(
                slot_vocabs
                    .iter()
                    .map(|(si, v)| (skel.slots[*si].name.clone(), json!(v)))
                    .collect(),
            ),
        );
        // deform
        if !anim.deform.is_empty() {
            let mut defs = Vec::new();
            for (skin_i, slot_i, ph, keys) in &anim.deform {
                if let Some(att) = crate::pose::resolve_mesh(skel, *skin_i, *slot_i, ph) {
                    let vcount = match att {
                        Attachment::Mesh { vertices, .. }
                        | Attachment::BoundingBox { vertices, .. }
                        | Attachment::Path { vertices, .. }
                        | Attachment::Clipping { vertices, .. } => vertices.count(),
                        _ => 0,
                    };
                    if vcount == 0 {
                        continue;
                    }
                    // Legacy 3.6–3.8 weighted-mesh deform is influence-
                    // indexed (F-DEFORM-2; 3.8.75 adjudicated 2026-12-08);
                    // sample in that space.
                    let legacy = matches!(skel.major_minor(), (3, 6) | (3, 7) | (3, 8));
                    let floats = att.deform_floats(legacy);
                    let mut frames = Vec::new();
                    for f in 0..n_frames {
                        let t = f as f32 / fps;
                        let arr = sample_deform(keys, t, floats);
                        if arr.iter().any(|v| *v != 0.0) {
                            frames.push(json!({ "frame": f as i64, "offsets": arr }));
                        }
                    }
                    let mut def = json!({
                        "skin": skel.skins[*skin_i].name,
                        "slot": skel.slots[*slot_i].name,
                        "attachment": ph,
                        "vertexCount": vcount,
                        "frames": frames
                    });
                    if floats != vcount * 2 {
                        // Legacy influence-space deform: the offsets
                        // arrays are influence-indexed, not vertex-indexed.
                        def["deformFloats"] = json!(floats);
                        def["deformSpace"] = json!("influence");
                    }
                    defs.push(def);
                }
            }
            if !defs.is_empty() {
                sidecar.insert("deform".into(), Value::Array(defs));
                losses.push(json!({
                    "code": "DEFORM_SIDECAR",
                    "note": "motion-clip/2 has no deform channel kind; baked deform offsets carried in the sidecar"
                }));
            }
        }
        // draw order
        if !anim.draw_order.is_empty() {
            let setup_order: Vec<usize> = (0..skel.slots.len()).collect();
            let mut entries = Vec::new();
            let mut cur: Vec<usize> = Vec::new();
            let mut draw_order_loss_recorded = false;
            for f in 0..n_frames {
                let t = f as f32 / fps;
                let mut order = setup_order.clone();
                let mut offsets: &Vec<(usize, i32)> = &Vec::new();
                let empty: Vec<(usize, i32)> = Vec::new();
                let _ = &empty;
                for (kt, offs) in &anim.draw_order {
                    if *kt <= t {
                        offsets = offs;
                    } else {
                        break;
                    }
                }
                if !offsets.is_empty() {
                    // Placement is validated before it is trusted: a
                    // target outside the slot range, a duplicated slot,
                    // or two slots claiming one cell means the offsets
                    // do not form a permutation. That case once panicked
                    // here (a surviving usize::MAX cell indexed the slot
                    // table) when the reader zigzag-decoded plain-i32
                    // draw-order offsets (EMIT-CURE.md); now the frame
                    // falls back to the setup order and the failure is
                    // named in the loss ledger, never silent.
                    let n = order.len();
                    let mut placed = vec![usize::MAX; n];
                    let mut used = vec![false; n];
                    let mut valid = true;
                    for (slot, off) in offsets {
                        let to = *slot as i64 + *off as i64;
                        if *slot >= n || to < 0 || to >= n as i64 {
                            valid = false;
                            break;
                        }
                        let to = to as usize;
                        if used[*slot] || placed[to] != usize::MAX {
                            valid = false;
                            break;
                        }
                        placed[to] = *slot;
                        used[*slot] = true;
                    }
                    if valid {
                        let mut rest = order.iter().filter(|s| !used[**s]).copied();
                        for cell in placed.iter_mut() {
                            if *cell == usize::MAX {
                                match rest.next() {
                                    Some(v) => *cell = v,
                                    None => {
                                        valid = false;
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    if valid {
                        order = placed;
                    } else if !draw_order_loss_recorded {
                        draw_order_loss_recorded = true;
                        losses.push(json!({
                            "code": "DRAW_ORDER_INVALID_OFFSETS",
                            "animation": anim.name,
                            "note": "draw-order offsets do not form a permutation of the slots; setup order emitted for the affected frames"
                        }));
                    }
                }
                if order != cur {
                    entries.push(json!({
                        "frame": f as i64,
                        "order": order.iter().map(|i| skel.slots[*i].name.clone()).collect::<Vec<_>>()
                    }));
                    cur = order;
                }
            }
            sidecar.insert("drawOrder".into(), Value::Array(entries));
            losses.push(json!({
                "code": "DRAW_ORDER_SIDECAR",
                "note": "motion-clip/2 has no draw-order channel kind; carried in the sidecar"
            }));
        }
        // events
        if !anim.events.is_empty() {
            let evs: Vec<Value> = anim
                .events
                .iter()
                .map(|(time, eidx, iv, fv, sv)| {
                    json!({
                        "frame": (*time * fps).round() as i64,
                        "time": time,
                        "name": skel.events.get(*eidx).map(|e| e.name.clone()).unwrap_or_default(),
                        "int": iv, "float": fv, "string": sv
                    })
                })
                .collect();
            sidecar.insert("events".into(), Value::Array(evs));
            losses.push(json!({
                "code": "EVENT_SIDECAR",
                "note": "motion-clip/2 has no event channel kind; carried in the sidecar"
            }));
        }
        // slot colors
        let color_slots: Vec<usize> = anim
            .slots
            .iter()
            .filter(|(_, tls)| {
                tls.iter().any(|tl| {
                    matches!(
                        tl,
                        SlotTimeline::Color(_)
                            | SlotTimeline::Rgb(_)
                            | SlotTimeline::Alpha(_)
                            | SlotTimeline::TwoColor(_)
                    )
                })
            })
            .map(|(si, _)| *si)
            .collect();
        if !color_slots.is_empty() {
            let mut per_slot = Vec::new();
            for si in &color_slots {
                let tls = &anim.slots[si];
                let setup_c = skel.slots[*si].color;
                let mut frames = Vec::new();
                for f in 0..n_frames {
                    let t = f as f32 / fps;
                    let mut c = setup_c;
                    for tl in tls {
                        match tl {
                            SlotTimeline::Color(k) => c = crate::pose::sample4(k, t, setup_c),
                            SlotTimeline::Rgb(k) => {
                                let k4: Vec<Key<[f32; 4]>> = k
                                    .iter()
                                    .map(|key| Key {
                                        time: key.time,
                                        value: [key.value[0], key.value[1], key.value[2], 0.0],
                                        curve: key.curve.clone(),
                                    })
                                    .collect();
                                let v = crate::pose::sample4(
                                    &k4,
                                    t,
                                    [setup_c[0], setup_c[1], setup_c[2], 0.0],
                                );
                                c = [v[0], v[1], v[2], c[3]];
                            }
                            SlotTimeline::Alpha(k) => {
                                c[3] = crate::pose::sample1(k, t, setup_c[3]);
                            }
                            _ => {}
                        }
                    }
                    frames.push(json!(c));
                }
                per_slot.push(json!({ "slot": skel.slots[*si].name, "frames": frames }));
            }
            sidecar.insert("slotColors".into(), Value::Array(per_slot));
            losses.push(json!({
                "code": "SLOT_COLOR_SIDECAR",
                "note": "motion-clip/2 has no slot-color channel kind; baked colors carried in the sidecar"
            }));
        }

        // sequences (4.3): carried in the sidecar under a named loss;
        // motion-clip/2 has no sequence channel kind.
        if !anim.sequences.is_empty() {
            let seqs: Vec<Value> = anim
                .sequences
                .iter()
                .map(|(skin_i, slot_i, ph, keys)| {
                    json!({
                        "skin": skel.skins[*skin_i].name,
                        "slot": skel.slots[*slot_i].name,
                        "attachment": ph,
                        "keys": keys.iter().map(|k| json!({
                            "time": k.time, "mode": k.mode, "index": k.index, "delay": k.delay
                        })).collect::<Vec<_>>()
                    })
                })
                .collect();
            sidecar.insert("sequences".into(), Value::Array(seqs));
            losses.push(json!({
                "code": "SEQUENCE_SIDECAR",
                "note": "motion-clip/2 has no sequence channel kind; sequence timelines carried in the sidecar"
            }));
        }
        if !anim.slider.is_empty() {
            losses.push(json!({
                "code": "SLIDER_NOT_BAKED",
                "note": "slider timelines drive a bone property from another animation's time; not modelled by the evaluator — carried in the rig, not baked"
            }));
        }
        for c in &skel.transform {
            if c.properties_json.is_some() {
                losses.push(json!({
                    "code": "TRANSFORM_PROPERTIES_UNMODELLED",
                    "constraint": c.name,
                    "note": "4.3 transform `properties` mapping carried verbatim in the rig; its semantics are not evaluated by the bake"
                }));
            }
        }

        // skeleton-level refusals/degradations, per animation
        for c in &skel.path {
            losses.push(json!({
                "code": "PATH_CONSTRAINT_NOT_BAKED",
                "constraint": c.name,
                "bones": c.bones.iter().map(|b| skel.bones[*b].name.clone()).collect::<Vec<_>>(),
                "note": "path constraints are not evaluated in v1; FK/IK content of this animation still transcodes"
            }));
        }
        for c in &skel.physics {
            losses.push(json!({
                "code": "PHYSICS_NOT_BAKED",
                "constraint": c.name,
                "note": "physics constraints are stateful simulation; not representable as baked curves without a sim — refused by name"
            }));
        }
        // physics timelines (matrix build #7, KSP-D09): the full key
        // series is carried in the sidecar; the bake still refuses by
        // name (PHYSICS_NOT_BAKED above) — data preserved, claim not
        // made. Supersedes the first-key-only PHYSICS_TIMELINE_PRESENT
        // presence record.
        if !anim.physics.is_empty() {
            let pts: Vec<Value> = anim
                .physics
                .iter()
                .map(|(ci, tls)| {
                    json!({
                        "constraint": skel.physics.get(*ci).map(|c| c.name.clone()).unwrap_or_default(),
                        "timelines": tls.iter().map(|tl| {
                            json!({
                                "property": tl.property,
                                "keys": tl.keys.iter().map(|k| {
                                    json!({ "time": k.time, "value": k.value, "curve": curve_json(&k.curve) })
                                }).collect::<Vec<_>>()
                            })
                        }).collect::<Vec<_>>()
                    })
                })
                .collect();
            sidecar.insert("physicsTimelines".into(), Value::Array(pts));
            losses.push(json!({
                "code": "PHYSICS_SIDECAR",
                "note": "motion-clip/2 has no physics channel kind; full physics timeline key series carried in the sidecar, values not baked"
            }));
        }
        for c in &skel.transform {
            if c.local {
                losses.push(json!({
                    "code": "TRANSFORM_CONSTRAINT_LOCAL_NOT_BAKED",
                    "constraint": c.name,
                    "note": "local-form transform constraint skipped by the bake"
                }));
            }
        }
        for c in &skel.ik {
            if c.softness > 0.0 {
                losses.push(json!({
                    "code": "IK_SOFTNESS_APPROXIMATED",
                    "constraint": c.name,
                    "softness": c.softness,
                    "note": "reach clamping is exact; the softening falloff curve is approximated"
                }));
            }
        }

        sidecar.insert("losses".into(), Value::Array(losses.clone()));
        clips.push(ClipOut {
            anim_name: anim.name.clone(),
            clip,
            sidecar: Value::Object(sidecar),
            losses,
        });
    }

    TranscodeOut {
        rig,
        rig_hash,
        clips,
    }
}
