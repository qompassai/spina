//! spina operations: the library surface every face drives.
//!
//! The CLI (src/main.rs), the MCP server (src/mcp.rs), the A2A
//! server (src/a2a.rs), and the TUI (src/tui.rs) all call these
//! functions; there are no face-specific forks of the operations.
//! Clean-room estate tool (lane spine-transcoder-20261207).

use crate::emit;
use crate::emit::sha256_hex;
use crate::model;
use crate::model::*;
use crate::pose::{self, Evaluator, LocalPose};
use crate::read_json;
use crate::read_skel;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::process::exit;

pub fn load(path: &str) -> Result<(Vec<u8>, SkeletonData), String> {
    let bytes = fs::read(path).map_err(|e| format!("SPN-IO: {path}: {e}"))?;
    let first = bytes.iter().copied().find(|b| !b.is_ascii_whitespace());
    // JSON is UTF-8 text starting with '{'; a binary skeleton whose
    // 8-byte hash happens to start with 0x7B ('{') — shopkeeper.skel
    // is one — must not be misrouted to the JSON reader (its hash and
    // path strings are not valid UTF-8). Byte-adjudicated,
    // FUCKSTONE-DELTA.md §3h.
    let text = if first == Some(b'{') {
        std::str::from_utf8(&bytes).ok()
    } else {
        None
    };
    let skel = if let Some(text) = text {
        read_json::read_json(text)?
    } else {
        read_skel::read_skel(&bytes)?
    };
    Ok((bytes, skel))
}

pub fn census_one(path: &str) -> Value {
    match load(path) {
        Ok((bytes, s)) => json!({
            "file": path, "ok": true, "bytes": bytes.len(),
            "sha256": sha256_hex(&bytes),
            "version": s.version, "fps": s.fps,
            "bones": s.bones.len(), "slots": s.slots.len(),
            "skins": s.skins.len(), "animations": s.animations.len(),
            "ik": s.ik.len(), "transform": s.transform.len(), "slider": s.slider.len(),
            "path": s.path.len(), "physics": s.physics.len(),
            "events": s.events.len(),
            "animNames": s.animations.iter().map(|a| a.name.clone()).collect::<Vec<_>>()
        }),
        Err(e) => json!({ "file": path, "ok": false, "error": e }),
    }
}

fn slug(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub fn transcode_file(path: &str, outdir: &str) -> Result<Value, String> {
    let (bytes, skel) = load(path)?;
    let sha = sha256_hex(&bytes);
    let out = emit::transcode(&skel, path, &sha);
    fs::create_dir_all(format!("{outdir}/clips")).map_err(|e| format!("SPN-IO: {e}"))?;
    let write = |p: String, v: &Value| -> Result<(), String> {
        let text = serde_json::to_string_pretty(v).map_err(|e| format!("SPN-EMIT: {e}"))?;
        fs::write(&p, text).map_err(|e| format!("SPN-IO: {p}: {e}"))
    };
    write(format!("{outdir}/rig.json"), &out.rig)?;
    let mut summary_clips = Vec::new();
    for c in &out.clips {
        let s = slug(&c.anim_name);
        write(format!("{outdir}/clips/{s}.clip.json"), &c.clip)?;
        write(format!("{outdir}/clips/{s}.sidecar.json"), &c.sidecar)?;
        summary_clips.push(json!({
            "animation": c.anim_name,
            "channels": c.clip["channels"].as_array().map(|a| a.len()).unwrap_or(0),
            "losses": c.losses
        }));
    }
    let summary = json!({
        "file": path, "sha256": sha, "version": skel.version,
        "rigHash": out.rig_hash,
        "bones": skel.bones.len(), "slots": skel.slots.len(),
        "animations": summary_clips
    });
    write(format!("{outdir}/summary.json"), &summary)?;
    Ok(summary)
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

/// Verifier-clause checks on one parsed skeleton:
/// (a) FK keyframe agreement — at each source keyframe time, the evaluator's
///     FK pose must reproduce setup+key value (bones untouched by constraints).
/// (b) Deform agreement — sampled deform at keyframe times == expanded keys.
/// (c) Bake consistency — decomposed local TRS recomposed under plain FK
///     reproduces the evaluator's world positions (measures shear loss).
pub fn verify_skeleton(skel: &SkeletonData) -> Value {
    let ev = Evaluator::new(skel);
    let mut affected: BTreeSet<usize> = BTreeSet::new();
    for c in &skel.ik {
        for b in &c.bones {
            affected.insert(*b);
        }
    }
    for c in &skel.transform {
        affected.insert(c.bone);
    }
    let mut anim_reports = Vec::new();
    for anim in &skel.animations {
        let mut fk_checks = 0usize;
        let mut fk_max_err = 0.0f32;
        let mut fk_skipped = 0usize;
        for (bi, tls) in &anim.bones {
            if affected.contains(bi) {
                fk_skipped += 1;
                continue;
            }
            let b = &skel.bones[*bi];
            for tl in tls {
                let mut check = |t: f32,
                                 got: f32,
                                 want: f32,
                                 angular: bool,
                                 checks: &mut usize,
                                 max_err: &mut f32| {
                    let e = if angular {
                        wrap_deg(got - want).abs()
                    } else {
                        (got - want).abs()
                    };
                    *checks += 1;
                    if e > *max_err {
                        *max_err = e;
                    }
                };
                match tl {
                    BoneTimeline::Rotate(k) => {
                        for key in k {
                            let (local, _) = ev.fk_local(anim, key.time);
                            check(
                                key.time,
                                local[*bi].rotation - b.rotation,
                                key.value,
                                true,
                                &mut fk_checks,
                                &mut fk_max_err,
                            );
                        }
                    }
                    BoneTimeline::Translate(k) => {
                        for key in k {
                            let (local, _) = ev.fk_local(anim, key.time);
                            check(
                                key.time,
                                local[*bi].x - b.x,
                                key.value.0,
                                false,
                                &mut fk_checks,
                                &mut fk_max_err,
                            );
                            check(
                                key.time,
                                local[*bi].y - b.y,
                                key.value.1,
                                false,
                                &mut fk_checks,
                                &mut fk_max_err,
                            );
                        }
                    }
                    BoneTimeline::Scale(k) => {
                        for key in k {
                            let (local, _) = ev.fk_local(anim, key.time);
                            if b.scale_x != 0.0 {
                                check(
                                    key.time,
                                    local[*bi].scale_x / b.scale_x,
                                    key.value.0,
                                    false,
                                    &mut fk_checks,
                                    &mut fk_max_err,
                                );
                            }
                            if b.scale_y != 0.0 {
                                check(
                                    key.time,
                                    local[*bi].scale_y / b.scale_y,
                                    key.value.1,
                                    false,
                                    &mut fk_checks,
                                    &mut fk_max_err,
                                );
                            }
                        }
                    }
                    BoneTimeline::Shear(k) => {
                        for key in k {
                            let (local, _) = ev.fk_local(anim, key.time);
                            check(
                                key.time,
                                local[*bi].shear_x - b.shear_x,
                                key.value.0,
                                true,
                                &mut fk_checks,
                                &mut fk_max_err,
                            );
                            check(
                                key.time,
                                local[*bi].shear_y - b.shear_y,
                                key.value.1,
                                true,
                                &mut fk_checks,
                                &mut fk_max_err,
                            );
                        }
                    }
                    BoneTimeline::TranslateX(k) => {
                        for key in k {
                            let (local, _) = ev.fk_local(anim, key.time);
                            check(
                                key.time,
                                local[*bi].x - b.x,
                                key.value,
                                false,
                                &mut fk_checks,
                                &mut fk_max_err,
                            );
                        }
                    }
                    BoneTimeline::TranslateY(k) => {
                        for key in k {
                            let (local, _) = ev.fk_local(anim, key.time);
                            check(
                                key.time,
                                local[*bi].y - b.y,
                                key.value,
                                false,
                                &mut fk_checks,
                                &mut fk_max_err,
                            );
                        }
                    }
                    BoneTimeline::ScaleX(k) => {
                        for key in k {
                            let (local, _) = ev.fk_local(anim, key.time);
                            if b.scale_x != 0.0 {
                                check(
                                    key.time,
                                    local[*bi].scale_x / b.scale_x,
                                    key.value,
                                    false,
                                    &mut fk_checks,
                                    &mut fk_max_err,
                                );
                            }
                        }
                    }
                    BoneTimeline::ScaleY(k) => {
                        for key in k {
                            let (local, _) = ev.fk_local(anim, key.time);
                            if b.scale_y != 0.0 {
                                check(
                                    key.time,
                                    local[*bi].scale_y / b.scale_y,
                                    key.value,
                                    false,
                                    &mut fk_checks,
                                    &mut fk_max_err,
                                );
                            }
                        }
                    }
                    BoneTimeline::ShearX(k) => {
                        for key in k {
                            let (local, _) = ev.fk_local(anim, key.time);
                            check(
                                key.time,
                                local[*bi].shear_x - b.shear_x,
                                key.value,
                                true,
                                &mut fk_checks,
                                &mut fk_max_err,
                            );
                        }
                    }
                    BoneTimeline::ShearY(k) => {
                        for key in k {
                            let (local, _) = ev.fk_local(anim, key.time);
                            check(
                                key.time,
                                local[*bi].shear_y - b.shear_y,
                                key.value,
                                true,
                                &mut fk_checks,
                                &mut fk_max_err,
                            );
                        }
                    }
                    BoneTimeline::Inherit(_) => {}
                }
            }
        }
        // deform agreement
        let mut def_checks = 0usize;
        let mut def_max_err = 0.0f32;
        // Legacy 3.6–3.8 weighted-mesh deform lives in influence space
        // (F-DEFORM-2; 3.8.75 adjudicated 2026-12-08); the space length
        // comes from the attachment.
        let legacy = matches!(skel.major_minor(), (3, 6) | (3, 7) | (3, 8));
        for (skin_i, slot_i, ph, keys) in &anim.deform {
            if let Some(att) = pose::resolve_mesh(skel, *skin_i, *slot_i, ph) {
                let floats = att.deform_floats(legacy);
                if floats == 0 {
                    continue;
                }
                for key in keys {
                    let sampled = pose::sample_deform(keys, key.time, floats);
                    for (i, v) in key.vertices.iter().enumerate() {
                        let idx = key.offset + i;
                        if idx < floats {
                            def_checks += 1;
                            let e = (sampled[idx] - v).abs();
                            if e > def_max_err {
                                def_max_err = e;
                            }
                        }
                    }
                }
            }
        }
        // bake consistency
        let fps = if skel.fps > 0.0 { skel.fps } else { 30.0 };
        let duration = anim.duration();
        let end_frame = ((duration * fps) as f64).ceil() as i64;
        let step = ((end_frame + 1) / 17).max(1);
        let mut bake_max_pos_err = 0.0f32;
        let mut f = 0i64;
        while f <= end_frame {
            let t = f as f32 / fps;
            let frame = ev.evaluate(anim, t);
            // Mirror the emitter's bake exactly (IK-BAKE-CURE.md): locals are
            // derived sequentially against each parent's already-baked world
            // (descendant propagation), then recomposed under plain FK.
            let mut locals: Vec<LocalPose> = Vec::with_capacity(skel.bones.len());
            let mut baked_world: Vec<Option<pose::Mat>> = vec![None; skel.bones.len()];
            for (i, b) in skel.bones.iter().enumerate() {
                let parent_repro: Option<pose::Mat> = match b.parent {
                    None => None,
                    Some(p) => Some(baked_world[p].unwrap_or(frame.world[p])),
                };
                let lm = match parent_repro {
                    None => frame.world[i],
                    Some(pw) => pw.inverse().mul(&frame.world[i]),
                };
                let (x, y, rot, sx, sy, _) = emit::decompose(&lm);
                let lp = LocalPose {
                    x,
                    y,
                    rotation: rot,
                    scale_x: sx,
                    scale_y: sy,
                    shear_x: 0.0,
                    shear_y: 0.0,
                };
                baked_world[i] = Some(match parent_repro {
                    Some(pw) => pw.mul(&lp.local_matrix()),
                    None => lp.local_matrix(),
                });
                locals.push(lp);
            }
            let recomposed = Evaluator::compose_plain(skel, &locals);
            for i in 0..skel.bones.len() {
                let e = ((recomposed[i].tx - frame.world[i].tx).powi(2)
                    + (recomposed[i].ty - frame.world[i].ty).powi(2))
                .sqrt();
                if e > bake_max_pos_err {
                    bake_max_pos_err = e;
                }
            }
            f += step;
        }
        anim_reports.push(json!({
            "animation": anim.name,
            "fkChecks": fk_checks, "fkMaxErr": fk_max_err, "fkSkippedBones": fk_skipped,
            "deformChecks": def_checks, "deformMaxErr": def_max_err,
            "deformTimelines": anim.deform.len(),
            "deformKeyframes": anim.deform.iter().map(|d| d.3.len()).sum::<usize>(),
            "bakeMaxPosErr": bake_max_pos_err
        }));
    }
    json!({
        "version": skel.version, "bones": skel.bones.len(), "slots": skel.slots.len(),
        "animations": anim_reports
    })
}

pub fn verify_file(path: &str) -> Result<Value, String> {
    let (_, skel) = load(path)?;
    Ok(verify_skeleton(&skel))
}

/// Independent-oracle comparison: bone names in order vs a teardown dump
/// (the Elven Watcher teardown's text dump lists bones in skeleton order).
pub fn oracle_file(path: &str, dump_path: &str) -> Result<Value, String> {
    let (_, skel) = load(path)?;
    let dump = fs::read_to_string(dump_path).map_err(|e| format!("SPN-IO: {e}"))?;
    // The teardown dump format is lane-produced text; extract candidate bone
    // names heuristically: lines under a "bones" heading, else compare counts
    // of names that appear in both. We do the strict thing the dump supports:
    // every parsed bone name must appear in the dump, in the same order.
    let mut pos = 0usize;
    let mut matched = 0usize;
    let mut missing: Vec<String> = Vec::new();
    for b in &skel.bones {
        if let Some(rel) = dump[pos..].find(&b.name) {
            pos += rel + b.name.len();
            matched += 1;
        } else {
            missing.push(b.name.clone());
        }
    }
    Ok(json!({
        "file": path, "bones": skel.bones.len(),
        "orderedNameMatches": matched, "missing": missing
    }))
}

// ---------- selftest: verifier-clause positive controls ----------

struct B {
    v: Vec<u8>,
}
impl B {
    fn new() -> Self {
        B { v: Vec::new() }
    }
    fn byte(&mut self, b: u8) {
        self.v.push(b);
    }
    fn varint(&mut self, mut n: u32) {
        loop {
            let mut b = (n & 0x7F) as u8;
            n >>= 7;
            if n != 0 {
                b |= 0x80;
            }
            self.v.push(b);
            if n == 0 {
                break;
            }
        }
    }
    fn string(&mut self, s: &str) {
        self.varint((s.len() + 1) as u32);
        self.v.extend_from_slice(s.as_bytes());
    }
    fn null_string(&mut self) {
        self.varint(0);
    }
    fn f32(&mut self, f: f32) {
        self.v.extend_from_slice(&f.to_be_bytes());
    }
    fn int(&mut self, i: i32) {
        self.v.extend_from_slice(&i.to_be_bytes());
    }
    fn short(&mut self, s: u16) {
        self.v.extend_from_slice(&s.to_be_bytes());
    }
}

/// Hand-constructed minimal Spine 4.2 binary, built from the published
/// format documentation as corrected by the byte-adjudicated 4.2
/// layout (FUCKSTONE-DELTA.md): 2 bones (root -> tip), one rotate
/// timeline on tip (0deg @0s -> 90deg @1s, linear). Known values by
/// construction.

/// Hand-constructed minimal DEVIANT 4.1 binary (the Elven Watcher
/// writer family): 2 bones (root -> tip), one rotate timeline on
/// tip with the deviant layout — header varint after the frame
/// count, no inline curves, curves deferred by one key (bezier
/// (0.333,0,0.667,90) for key 1 stored after key 2; linear for
/// key 2 stored after key 3). Keys: 0deg @0s, 90deg @1s, 0deg @2s.
/// Known values by construction: rotation@0.5 = 45 (symmetric
/// bezier), rotation@1.5 = 45 (linear midpoint).
fn fixture_skel_41_deviant() -> Vec<u8> {
    let mut b = B::new();
    b.v.extend_from_slice(&[0u8; 8]); // hash
    b.string("4.1.21");
    b.f32(0.0);
    b.f32(0.0);
    b.f32(100.0);
    b.f32(50.0); // x y w h
    b.byte(0); // nonessential = false
    b.varint(0); // shared strings
    b.varint(2); // bones
    b.string("root");
    b.f32(0.0);
    b.f32(0.0);
    b.f32(0.0);
    b.f32(1.0);
    b.f32(1.0);
    b.f32(0.0);
    b.f32(0.0);
    b.f32(0.0); // rotation x y scale shear length
    b.byte(0); // transform mode
    b.byte(0); // skin required
    b.string("tip");
    b.varint(1); // parent = root (encoded +1)
    b.f32(0.0);
    b.f32(10.0);
    b.f32(0.0);
    b.f32(1.0);
    b.f32(1.0);
    b.f32(0.0);
    b.f32(0.0);
    b.f32(50.0);
    b.byte(0);
    b.byte(0);
    b.varint(1); // slots
    b.string("slot0");
    b.varint(1); // bone = tip
    b.int(-1); // color
    b.int(-1); // dark = none
    b.varint(0); // attachment = null
    b.byte(0); // blend
    b.varint(0); // ik
    b.varint(0); // transform
    b.varint(0); // path
    b.varint(0); // default skin attachment slots
    b.varint(0); // skins
    b.varint(0); // events
    b.varint(1); // animations
    b.string("walk");
    b.varint(1); // total timelines (4.1 leading varint)
    b.varint(0); // slot timelines
    b.varint(1); // bone timelines
    b.varint(1); // bone = tip
    b.varint(1); // timeline count
    b.byte(0); // rotate
    b.varint(3); // frames
    b.varint(2); // header: 2 bezier curves x 1 channel (deviant)
    b.f32(0.0);
    b.f32(0.0); // key 1: t=0 angle 0
    b.f32(1.0);
    b.f32(90.0); // key 2: t=1 angle 90
    b.byte(2); // key 1 curve (deferred): bezier
    b.f32(0.333);
    b.f32(0.0);
    b.f32(0.667);
    b.f32(90.0);
    b.f32(2.0);
    b.f32(0.0); // key 3: t=2 angle 0
    b.byte(1); // key 2 curve (deferred): linear
    b.varint(0); // ik timelines
    b.varint(0); // transform timelines
    b.varint(0); // path timelines
    b.varint(0); // deform skins
    b.varint(0); // draw order
    b.varint(0); // anim events
    b.v
}

/// Hand-constructed DEVIANT 4.1 binary carrying the reader-completion
/// skin grammar: a sequence NAME refstring after a region's color and
/// after a linked mesh's deform flag (before its width/height pair).
/// The region's refstring is non-null ("seqName"); the linked mesh's
/// is null. A stock-only reader desyncs on the region's refstring
/// byte (it reads it as the next attachment's placeholder ref).
fn fixture_skel_41_deviant_skin() -> Vec<u8> {
    let mut b = B::new();
    b.v.extend_from_slice(&[0u8; 8]); // hash
    b.string("4.1.21");
    b.f32(0.0);
    b.f32(0.0);
    b.f32(100.0);
    b.f32(50.0); // x y w h
    b.byte(1); // nonessential = true
    b.f32(30.0); // fps
    b.string(""); // images
    b.string(""); // audio
    b.varint(4); // shared strings
    b.string("meshA");
    b.string("regionA");
    b.string("seqName");
    b.string("parentMesh");
    b.varint(1); // bones
    b.string("root");
    b.f32(0.0);
    b.f32(0.0);
    b.f32(0.0);
    b.f32(1.0);
    b.f32(1.0);
    b.f32(0.0);
    b.f32(0.0);
    b.f32(0.0);
    b.byte(0); // transform mode
    b.byte(0); // skin required
    b.int(-1); // bone color (nonessential)
    b.varint(1); // slots
    b.string("slot0");
    b.varint(0); // bone = root
    b.int(-1); // color
    b.int(-1); // dark = none
    b.varint(0); // attachment = null
    b.byte(0); // blend
    b.varint(0); // ik
    b.varint(0); // transform
    b.varint(0); // path
                 // default skin
    b.varint(1); // slot entries
    b.varint(0); // slot 0
    b.varint(2); // attachments
                 // att 1: region, deviant seqref -> "seqName"
    b.varint(2); // placeholder = regionA
    b.varint(0); // name = placeholder
    b.byte(0); // region
    b.varint(2); // path = regionA
    b.f32(0.0); // rotation
    b.f32(1.0); // x
    b.f32(2.0); // y
    b.f32(1.0); // scaleX
    b.f32(1.0); // scaleY
    b.f32(30.0); // width
    b.f32(40.0); // height
    b.int(-1); // color
    b.varint(3); // deviant seqref = seqName
                 // att 2: linked mesh, deviant seqref = null
    b.varint(1); // placeholder = meshA
    b.varint(0); // name = placeholder
    b.byte(3); // linkedmesh
    b.varint(1); // path = meshA
    b.int(-1); // color
    b.varint(0); // skin = default
    b.varint(4); // parent = parentMesh
    b.byte(0); // deform = false
    b.varint(0); // deviant seqref = null
    b.f32(50.0); // width
    b.f32(60.0); // height
                 // named skins
    b.varint(1); // skin count
    b.varint(1); // name = meshA
    b.varint(0); // skin bones
    b.varint(0); // skin ik
    b.varint(0); // skin transform
    b.varint(0); // skin path
    b.varint(1); // slot entries
    b.varint(0); // slot 0
    b.varint(1); // attachments
                 // att: region, deviant seqref = null
    b.varint(2); // placeholder = regionA
    b.varint(0); // name = placeholder
    b.byte(0); // region
    b.varint(2); // path = regionA
    b.f32(0.0);
    b.f32(5.0);
    b.f32(6.0);
    b.f32(1.0);
    b.f32(1.0);
    b.f32(10.0);
    b.f32(12.0);
    b.int(-1); // color
    b.varint(0); // deviant seqref = null
    b.varint(0); // events
    b.varint(0); // animations
    b.v
}

/// Real specimen values: H001 (Elven Watcher) animation "All", the
/// "Ear" mesh deform timeline, keys 1 and 2 — 56 influence-space
/// floats each, byte-identical in the specimen (extracted by the
/// independent Python byte parse, probe25 lineage, 2026-12-08).
const EAR_DEFORM_BITS: [u32; 56] = [
    3221582144, 3195662336, 3202871552, 3176759296, 1025662976, 3202915648, 3212504704, 1025630208,
    3182374912, 1064971040, 1039141888, 3147497472, 1072303936, 3180785664, 1072607936, 3180982272,
    1067862848, 3176562688, 3187332096, 1000472576, 3212650880, 1025720320, 3182477312, 1065116640,
    3203243008, 3177103360, 1025925120, 3203288000, 3222369184, 3196596224, 3229026368, 3202828288,
    3232028768, 3206173696, 3232080640, 3206222336, 3228832416, 3202646016, 3228460800, 3202298880,
    3221354880, 3195234304, 3200615936, 3174645760, 1024081920, 3200652992, 3213746880, 1027014656,
    3183869952, 1066235088, 1067667328, 3176308736, 1008541696, 3117416448, 1067513152, 3176112128,
];

/// Hand-constructed DEVIANT 4.1 binary carrying the reader-completion
/// deform grammar (the 4.2 binary deform layout under a 4.1 header):
/// per timeline a type byte, a header varint, and keys of [time,
/// previous key's deferred curve, (count, start, floats) block;
/// count 0 = empty key]. Key values are H001's real "Ear" timeline
/// (see EAR_DEFORM_BITS): key 0 empty @2.0333s, key 1 a full
/// 56-float window @2.3667s behind a deferred bezier in absolute
/// units (2.0892594, 0, 2.311852, 0.25334445), key 2 the same window
/// @4.1333s behind a deferred stepped curve.
fn fixture_skel_41_deviant_deform() -> Vec<u8> {
    let mut b = B::new();
    b.v.extend_from_slice(&[0u8; 8]); // hash
    b.string("4.1.21");
    b.f32(0.0);
    b.f32(0.0);
    b.f32(100.0);
    b.f32(50.0); // x y w h
    b.byte(0); // nonessential = false
    b.varint(1); // shared strings
    b.string("Ear");
    b.varint(1); // bones
    b.string("root");
    b.f32(0.0);
    b.f32(0.0);
    b.f32(0.0);
    b.f32(1.0);
    b.f32(1.0);
    b.f32(0.0);
    b.f32(0.0);
    b.f32(0.0);
    b.byte(0); // transform mode
    b.byte(0); // skin required
    b.varint(1); // slots
    b.string("slot0");
    b.varint(0); // bone = root
    b.int(-1); // color
    b.int(-1); // dark = none
    b.varint(0); // attachment = null
    b.byte(0); // blend
    b.varint(0); // ik
    b.varint(0); // transform
    b.varint(0); // path
                 // default skin: one unweighted mesh named "Ear"
    b.varint(1); // slot entries
    b.varint(0); // slot 0
    b.varint(1); // attachments
    b.varint(1); // placeholder = Ear
    b.varint(0); // name = placeholder
    b.byte(2); // mesh
    b.varint(1); // path = Ear
    b.int(-1); // color
    b.varint(3); // vertex count
    for f in [0.0f32, 0.0, 1.0, 0.0, 0.0, 1.0] {
        b.f32(f); // uvs
    }
    b.varint(3); // triangle indices
    b.short(0);
    b.short(1);
    b.short(2);
    b.byte(0); // unweighted
    for f in [0.0f32, 0.0, 10.0, 0.0, 0.0, 10.0] {
        b.f32(f); // vertices
    }
    b.varint(3); // hull
    b.byte(0); // extra byte
    b.varint(0); // edges
    b.varint(0); // skins
    b.varint(0); // events
    b.varint(1); // animations
    b.string("All");
    b.varint(1); // total timelines (4.1 leading varint)
    b.varint(0); // slot timelines
    b.varint(0); // bone timelines
    b.varint(0); // ik timelines
    b.varint(0); // transform timelines
    b.varint(0); // path timelines
                 // deform timelines (4.2 layout)
    b.varint(1); // deform skins
    b.varint(0); // skin index
    b.varint(1); // slots
    b.varint(0); // slot 0
    b.varint(1); // timelines
    b.varint(1); // attachment name = Ear
    b.byte(0); // type = deform
    b.varint(3); // frames
    b.varint(3); // header (the specimen's value)
                 // key 0: empty @2.0333s
    b.f32(f32::from_bits(0x40022223));
    b.varint(0); // count 0 = empty key
                 // key 1: full window @2.3667s, deferred bezier for key 0
    b.f32(f32::from_bits(0x40177778));
    b.byte(2); // curve type = bezier
    b.f32(f32::from_bits(0x4005b66d));
    b.f32(0.0);
    b.f32(f32::from_bits(0x4013f562));
    b.f32(f32::from_bits(0x3e81b65d));
    b.varint(56); // count
    b.varint(0); // start
    for bits in EAR_DEFORM_BITS {
        b.f32(f32::from_bits(bits));
    }
    // key 2: same window @4.1333s, deferred stepped curve for key 1
    b.f32(f32::from_bits(0x40844445));
    b.byte(1); // curve type = stepped (4.2 mapping)
    b.varint(56); // count
    b.varint(0); // start
    for bits in EAR_DEFORM_BITS {
        b.f32(f32::from_bits(bits));
    }
    b.varint(0); // draw order
    b.varint(0); // anim events
    b.v
}

fn fixture_skel_42() -> Vec<u8> {
    let mut b = B::new();
    b.v.extend_from_slice(&[0u8; 8]); // hash
    b.string("4.2.38");
    b.f32(0.0);
    b.f32(0.0);
    b.f32(100.0);
    b.f32(50.0); // x y w h
    b.f32(100.0); // referenceScale (4.2 header, byte-proven on corpus)
    b.byte(1); // nonessential
    b.f32(30.0); // fps
    b.null_string(); // images
    b.null_string(); // audio
    b.varint(0); // shared strings
    b.varint(2); // bones
                 // bone 0: root
    b.string("root");
    b.f32(0.0); // rotation
    b.f32(0.0);
    b.f32(0.0); // x y
    b.f32(1.0);
    b.f32(1.0); // scale
    b.f32(0.0);
    b.f32(0.0); // shear
    b.f32(0.0); // length
    b.byte(0); // transform mode
    b.byte(0); // skin required
    b.int(0); // color (nonessential)
    b.null_string(); // icon (4.2 bone trailer, byte-proven on corpus)
    b.byte(1); // trailer bool
               // bone 1: tip
    b.string("tip");
    b.varint(1); // parent = index 0 (encoded +1)
    b.f32(0.0);
    b.f32(10.0);
    b.f32(0.0);
    b.f32(1.0);
    b.f32(1.0);
    b.f32(0.0);
    b.f32(0.0);
    b.f32(50.0); // length
    b.byte(0);
    b.byte(0);
    b.int(0);
    b.null_string(); // icon (4.2 bone trailer)
    b.byte(1); // trailer bool
    b.varint(1); // slots
                 // slot 0: on tip, no attachment, normal blend, 4.2 trailer bool
    b.string("slot0");
    b.varint(1); // bone index 1 (tip)
    b.int(-1); // color ffffffff (stored as i32 bits)
    b.int(-1); // dark color: -1 = none
    b.varint(0); // attachment: null ref string
    b.byte(0); // blend mode: normal
    b.byte(1); // 4.2 slot trailer bool (byte-proven on Fuckstone)
    b.varint(0); // ik
    b.varint(0); // transform
    b.varint(0); // path
    b.varint(1); // physics (4.2) — planted control values (matrix build #7)
    b.string("phys0");
    b.varint(0); // order
    b.varint(1); // bone: tip (index 1, stored plainly in the physics body)
    b.byte(0x8B); // mask1: skinRequired (0x01) + x (0x02) + rotate (0x08) + massInverse-in-group2 (0x80)
    b.f32(11.0); // x
    b.f32(22.0); // rotate
    b.byte(0x3C); // mask2: inertia (0x04) + strength (0x08) + damping (0x10) + wind/gravity (0x20)
    b.f32(0.5); // inertia
    b.f32(100.0); // strength
    b.f32(0.85); // damping
    b.f32(0.25); // massInverse (mask1 0x80)
    b.f32(3.0); // wind
    b.f32(-9.0); // gravity
    b.byte(0x80); // mask3: mix follows
    b.f32(0.75); // mix
    b.varint(1); // default skin: 1 slot with attachments
    b.varint(0); // slot index 0
    b.varint(1); // attachment count
    b.varint(0); // placeholder: null refstring
    b.byte(0x48); // region (type 0) + sequence (0x40) + name refstring (0x08)
    b.varint(0); // name refstring: null (name falls back to placeholder)
                 // sequence block (count, start, digits, setup) — the Arena_manager
                 // oracle sample values for light_charge, by construction here
    b.varint(39);
    b.varint(0);
    b.varint(5);
    b.varint(0);
    b.f32(1.0); // x
    b.f32(2.0); // y
    b.f32(1.0); // scaleX
    b.f32(1.0); // scaleY
    b.f32(10.0); // width
    b.f32(20.0); // height
    b.varint(0); // skins
    b.varint(0); // events
    b.varint(1); // animations
    b.string("walk");
    b.varint(1); // total timelines (4.2 leading varint, byte-proven on corpus)
    b.varint(0); // slot timelines
    b.varint(1); // bone timelines
    b.varint(1); // bone index 1 (tip)
    b.varint(1); // timeline count
    b.byte(0); // rotate
    b.varint(2); // frames
    b.varint(0); // timeline header: 0 bezier curves x 1 channel (4.2 H2 scheme)
    b.f32(0.0);
    b.f32(0.0); // key 1: t=0 angle 0
    b.f32(1.0);
    b.f32(90.0); // key 2: t=1 angle 90
    b.byte(0); // key 1's curve, stored deferred after key 2: 0 = linear (4.2 mapping)
    b.varint(0); // ik timelines
    b.varint(0); // transform timelines
    b.varint(0); // path timelines
    b.varint(1); // physics timelines (4.2) — planted control (matrix build #7)
    b.varint(0); // constraint index 0 (phys0)
    b.varint(1); // sub-timeline count
    b.byte(1); // sub-type 1 = strength
    b.varint(3); // frames
    b.varint(0); // timeline header: 0 bezier curves x 1 channel (H2)
    b.f32(0.0);
    b.f32(10.0); // key 1: t=0, strength 10
    b.f32(0.5);
    b.f32(20.0); // key 2: t=0.5, strength 20
    b.byte(0); // key 1's deferred curve: linear
    b.f32(1.0);
    b.f32(30.0); // key 3: t=1, strength 30
    b.byte(0); // key 2's deferred curve: linear
    b.varint(1); // deform skins — carries the sequence timeline control
    b.varint(0); // skin index 0
    b.varint(1); // slot count
    b.varint(0); // slot index 0
    b.varint(1); // timeline count
    b.varint(0); // attachment placeholder: null refstring
    b.byte(1); // timeline type 1 = sequence
    b.varint(2); // frames
    b.f32(0.25);
    b.int(50); // key 1: (index 3 << 4) | mode 2 (loop)
    b.f32(0.5); // delay
    b.f32(0.75);
    b.int(113); // key 2: (index 7 << 4) | mode 1 (once)
    b.f32(0.125); // delay
    b.varint(0); // draw order
    b.varint(0); // anim events
    b.v
}

/// The 32 deform floats of a real 3.8.75 specimen, as f32 bit patterns:
/// Bar_spine_Miya.skel, animation Miya_Manual_Result_Hand, attachment
/// `jinai_nai`, frame at t=1/6 (offset 42 in a 78-float influence
/// space). Extracted byte-exact from the payload 2026-12-08.
const SKEL38_DEFORM_BITS: [u32; 32] = [
    0x41084880, 0x41c42740, 0x418f1040, 0x41975d80, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
    0x40934200, 0xc0c15800, 0x40824700, 0xc1dd4900, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x424a62c0, 0x40067400,
    0x42a8a980, 0xc0133800, 0x42855b30, 0xc1821180, 0x426a2820, 0x40281e00, 0x429a0ca0, 0xc109f880,
];

/// Hand-constructed minimal Spine 3.8.75 binary carrying one deform
/// timeline whose middle frame reproduces the real `jinai_nai` frame
/// above (36-vertex weighted mesh, 39 influences: 33 vertices with one
/// influence, 3 with two). Under the pre-cure (end, start) framing the
/// middle frame under-reads by 42 floats and the file desyncs into the
/// trailing sections; under the adjudicated (count, offset) framing it
/// parses EOF-exact.
fn fixture_skel_38_deform() -> Vec<u8> {
    let mut b = B::new();
    b.string("x"); // hash (3.8: string hash)
    b.string("3.8.75"); // version
    b.f32(0.0);
    b.f32(0.0);
    b.f32(100.0);
    b.f32(50.0); // x y w h
    b.byte(0); // nonessential = false
    b.varint(1); // shared strings
    b.string("jinai_nai");
    b.varint(1); // bones
    b.string("root");
    b.f32(0.0); // rotation
    b.f32(0.0);
    b.f32(0.0); // x y
    b.f32(1.0);
    b.f32(1.0); // scale
    b.f32(0.0);
    b.f32(0.0); // shear
    b.f32(0.0); // length
    b.byte(0); // transform mode
    b.byte(0); // skin required
    b.varint(1); // slots
    b.string("s0");
    b.varint(0); // bone 0 (root)
    b.int(-1); // color
    b.int(-1); // dark: none
    b.varint(0); // attachment: null ref string
    b.byte(0); // blend mode: normal
    b.varint(0); // ik
    b.varint(0); // transform
    b.varint(0); // path
                 // default skin attachments
    b.varint(1); // slots with attachments
    b.varint(0); // slot 0
    b.varint(1); // attachments
    b.varint(1); // placeholder -> "jinai_nai"
    b.varint(1); // name -> "jinai_nai"
    b.byte(2); // mesh
    b.varint(1); // path -> "jinai_nai"
    b.int(-1); // color
    b.varint(36); // vertex count
    for _ in 0..72 {
        b.f32(0.0); // uvs
    }
    b.varint(3); // triangles: 3 shorts
    b.short(0);
    b.short(1);
    b.short(2);
    b.byte(1); // weighted vertices
    for v in 0..36 {
        let n = if v < 33 { 1 } else { 2 };
        b.varint(n);
        for _ in 0..n {
            b.varint(0); // bone 0
            b.f32(0.0);
            b.f32(0.0);
            b.f32(1.0); // x y weight
        }
    }
    b.varint(4); // hull
    b.varint(0); // named skins
    b.varint(0); // events
    b.varint(1); // animations
    b.string("Miya_Manual_Result_Hand");
    b.varint(0); // slot timelines
    b.varint(0); // bone timelines
    b.varint(0); // ik timelines
    b.varint(0); // transform timelines
    b.varint(0); // path timelines
    b.varint(1); // deform skins
    b.varint(0); // skin 0
    b.varint(1); // deform slots
    b.varint(0); // slot 0
    b.varint(1); // deform timelines
    b.varint(1); // attachment -> "jinai_nai"
    b.varint(3); // frames
                 // frame 0: t=0, empty key, bezier (the specimen's own curve values)
    b.f32(0.0);
    b.varint(0); // count 0: no offset varint, no floats
    b.byte(2);
    b.f32(0.25);
    b.f32(0.0);
    b.f32(0.75);
    b.f32(1.0);
    // frame 1: t=1/6, offset 42, the specimen's 32 floats, bezier
    b.f32(f32::from_bits(0x3e2aaaab));
    b.varint(32); // count
    b.varint(42); // offset
    for bits in SKEL38_DEFORM_BITS {
        b.f32(f32::from_bits(bits));
    }
    b.byte(2);
    b.f32(0.25);
    b.f32(0.0);
    b.f32(0.75);
    b.f32(1.0);
    // frame 2: t=1/3, empty key, no curve (last)
    b.f32(f32::from_bits(0x3eaaaaab));
    b.varint(0);
    b.varint(0); // draw order
    b.varint(0); // anim events
    b.v
}

/// Hand-constructed 4.2 binary whose single animation carries one
/// draw-order key with offsets stored in the format's plain-i32
/// varint form (EMIT-CURE.md): slot 0 offset +2 (one-byte varint 2),
/// slot 2 offset -2 (five-byte two's-complement varint 4294967294).
/// Correct placement over 4 slots: [s2, s1, s0, s3]. Under the
/// pre-cure zigzag decode the values read as +1 / -1, both targets
/// collide on cell 1, a usize::MAX cell survives placement, and the
/// old emit panicked indexing the slot table with it.
fn fixture_skel_42_draworder() -> Vec<u8> {
    let mut b = B::new();
    b.v.extend_from_slice(&[0u8; 8]); // hash
    b.string("4.2.38");
    b.f32(0.0);
    b.f32(0.0);
    b.f32(100.0);
    b.f32(50.0); // x y w h
    b.f32(100.0); // referenceScale
    b.byte(1); // nonessential
    b.f32(30.0); // fps
    b.null_string(); // images
    b.null_string(); // audio
    b.varint(0); // shared strings
    b.varint(2); // bones
                 // bone 0: root (same encoding as fixture_skel_42)
    b.string("root");
    b.f32(0.0);
    b.f32(0.0);
    b.f32(0.0);
    b.f32(1.0);
    b.f32(1.0);
    b.f32(0.0);
    b.f32(0.0);
    b.f32(0.0);
    b.byte(0);
    b.byte(0);
    b.int(0);
    b.null_string();
    b.byte(1);
    // bone 1: tip
    b.string("tip");
    b.varint(1);
    b.f32(0.0);
    b.f32(10.0);
    b.f32(0.0);
    b.f32(1.0);
    b.f32(1.0);
    b.f32(0.0);
    b.f32(0.0);
    b.f32(50.0);
    b.byte(0);
    b.byte(0);
    b.int(0);
    b.null_string();
    b.byte(1);
    b.varint(4); // slots s0..s3, all on tip
    for name in ["s0", "s1", "s2", "s3"] {
        b.string(name);
        b.varint(1); // bone index 1 (tip)
        b.int(-1); // color
        b.int(-1); // dark color
        b.varint(0); // attachment: null
        b.byte(0); // blend: normal
        b.byte(1); // 4.2 slot trailer bool
    }
    b.varint(0); // ik
    b.varint(0); // transform
    b.varint(0); // path
    b.varint(0); // physics
    b.varint(0); // default skin attachments
    b.varint(0); // skins
    b.varint(0); // events
    b.varint(1); // animations
    b.string("swap");
    b.varint(1); // total timelines
    b.varint(0); // slot timelines
    b.varint(0); // bone timelines
    b.varint(0); // ik timelines
    b.varint(0); // transform timelines
    b.varint(0); // path timelines
    b.varint(0); // physics timelines
    b.varint(0); // deform skins
    b.varint(1); // draw order keys
    b.f32(0.0); // key time
    b.varint(2); // changes
    b.varint(0); // slot 0
    b.varint(2); // offset +2, plain varint
    b.varint(2); // slot 2
    b.varint(4294967294); // offset -2, plain varint (two's complement)
    b.varint(0); // anim events
    b.v
}

const CONTROL_JSON: &str = r#"{
  "skeleton": { "spine": "4.2.38", "x": 0, "y": 0, "width": 100, "height": 50, "fps": 30 },
  "bones": [
    { "name": "root" },
    { "name": "tip", "parent": "root", "x": 10, "length": 50 }
  ],
  "slots": [],
  "animations": {
    "walk": {
      "bones": {
        "tip": { "rotate": [ { "time": 0, "value": 0 }, { "time": 1, "value": 90 } ] },
        "root": { "translate": [ { "time": 0, "x": 0, "y": 0 }, { "time": 1, "x": 10, "y": 20 } ] }
      }
    }
  }
}"#;

/// One selftest control's outcome, in run order.
pub struct SelftestReport {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

/// Run the verifier-clause positive controls, collecting every
/// report instead of printing. The CLI prints them in this order;
/// the MCP `selftest` tool returns them as data.
pub fn run_selftest() -> Vec<SelftestReport> {
    let mut reports: Vec<SelftestReport> = Vec::new();
    let mut report = |name: &str, ok: bool, detail: String| {
        reports.push(SelftestReport {
            name: name.to_string(),
            ok,
            detail,
        });
    };

    // Control 1: hand-authored JSON, known values.
    match read_json::read_json(CONTROL_JSON) {
        Ok(skel) => {
            let ev = Evaluator::new(&skel);
            let anim = &skel.animations[0];
            let (local, _) = ev.fk_local(anim, 0.5);
            let tip = skel.bone_index("tip").unwrap();
            let root = skel.bone_index("root").unwrap();
            let ok = (local[tip].rotation - 45.0).abs() < 1e-4
                && (local[root].x - 5.0).abs() < 1e-4
                && (local[root].y - 10.0).abs() < 1e-4;
            report(
                "json-control-values",
                ok,
                format!(
                    "tip.rotation@0.5={} root=({},{}) want 45/(5,10)",
                    local[tip].rotation, local[root].x, local[root].y
                ),
            );
            // transcode + channel check + twin-run
            let out1 = emit::transcode(&skel, "control.json", "00");
            let out2 = emit::transcode(&skel, "control.json", "00");
            let twin = serde_json::to_string(&out1.clips[0].clip).unwrap()
                == serde_json::to_string(&out2.clips[0].clip).unwrap()
                && out1.rig_hash == out2.rig_hash;
            report(
                "twin-run-identical",
                twin,
                format!("rigHash={}", out1.rig_hash),
            );
            let clip = &out1.clips[0].clip;
            let chans = clip["channels"].as_array().unwrap();
            let mut found = false;
            for ch in chans {
                if ch["target"]["name"] == json!("tip")
                    && ch["target"]["property"] == json!("rotation")
                {
                    let keys = ch["keys"].as_array().unwrap();
                    let k15 = keys.iter().find(|k| k["frame"] == json!(15)).unwrap();
                    let z = k15["value"][2].as_f64().unwrap();
                    let w = k15["value"][3].as_f64().unwrap();
                    found = (z - 0.38268343).abs() < 1e-5 && (w - 0.92387953).abs() < 1e-5;
                }
            }
            report(
                "json-control-clip-channel",
                found,
                "frame15 tip quat must be sin/cos(22.5deg)".into(),
            );
        }
        Err(e) => report("json-control-values", false, e),
    }

    // Control 2: hand-constructed 4.2 binary fixture, known values.
    let fixture = fixture_skel_42();
    match read_skel::read_skel(&fixture) {
        Ok(skel) => {
            let ev = Evaluator::new(&skel);
            let anim = &skel.animations[0];
            let (local, _) = ev.fk_local(anim, 0.5);
            let tip = skel.bone_index("tip").unwrap();
            let ok = skel.version == "4.2.38"
                && skel.bones.len() == 2
                && skel.slots.len() == 1
                && skel.slots[0].name == "slot0"
                && (local[tip].rotation - 45.0).abs() < 1e-4;
            report(
                "skel42-control-values",
                ok,
                format!(
                    "version={} bones={} slots={} tip.rotation@0.5={} want 4.2.38/2/1/45",
                    skel.version,
                    skel.bones.len(),
                    skel.slots.len(),
                    local[tip].rotation
                ),
            );
        }
        Err(e) => report("skel42-control-values", false, e),
    }

    // Control 2b (matrix build #7, KSP-D07/D09 planted control): the
    // same hand-built 4.2 fixture carries one physics constraint with
    // distinct mask-encoded values, one sequence attachment block
    // (Arena oracle sample values), a 3-key physics sub-timeline and
    // a 2-key sequence timeline — all known by construction. The
    // pre-extension model dropped every one of these (setup body
    // consumed, first-key-only physics timelines, sequences dropped
    // unledgered); this control fails on that model and passes only
    // when all four constructs round-trip.
    match read_skel::read_skel(&fixture) {
        Ok(skel) => {
            let feq =
                |a: Option<f32>, want: f32| a.map(|x| (x - want).abs() < 1e-6).unwrap_or(false);
            let pd = &skel.physics[0];
            let setup_ok = skel.physics.len() == 1
                && feq(pd.x, 11.0)
                && feq(pd.rotate, 22.0)
                && pd.y.is_none()
                && pd.scale_x.is_none()
                && pd.shear_x.is_none()
                && pd.scale_y.is_none()
                && feq(pd.inertia, 0.5)
                && feq(pd.strength, 100.0)
                && feq(pd.damping, 0.85)
                && feq(pd.mass_inverse, 0.25)
                && feq(pd.wind, 3.0)
                && feq(pd.gravity, -9.0)
                && feq(pd.mix, 0.75)
                && pd.skin_required;
            let seq_att_ok = matches!(
                &skel.skins[0].attachments[0].3,
                Attachment::Region { sequence: Some(sq), .. }
                    if sq.count == 39 && sq.start == 0 && sq.digits == Some(5) && sq.setup == Some(0)
            );
            let anim = &skel.animations[0];
            let phys_tl_ok = anim.physics.len() == 1
                && anim.physics[0].1.len() == 1
                && anim.physics[0].1[0].property == "strength"
                && anim.physics[0].1[0].keys.len() == 3
                && (anim.physics[0].1[0].keys[2].value - 30.0).abs() < 1e-6
                && (anim.physics[0].1[0].keys[1].time - 0.5).abs() < 1e-6;
            let seq_tl_ok = anim.sequences.len() == 1
                && anim.sequences[0].3.len() == 2
                && anim.sequences[0].3[0].index == 3
                && anim.sequences[0].3[0].mode == "loop"
                && (anim.sequences[0].3[0].delay - 0.5).abs() < 1e-6
                && anim.sequences[0].3[1].index == 7
                && anim.sequences[0].3[1].mode == "once";
            // emit round-trip: rig carries the setup values, the clip
            // sidecar carries both timeline series.
            let out = emit::transcode(&skel, "fixture.skel", "00");
            let rig_phys = &out.rig["constraints"]["physics"][0];
            let emit_ok = rig_phys["inertia"] == json!(0.5)
                && rig_phys["massInverse"] == json!(0.25)
                && rig_phys["mix"] == json!(0.75)
                && out.clips[0].sidecar.get("physicsTimelines").is_some()
                && out.clips[0].sidecar.get("sequences").is_some();
            report(
                "skel42-physics-sequence-values",
                setup_ok && seq_att_ok && phys_tl_ok && seq_tl_ok && emit_ok,
                format!("setup={setup_ok} seqAtt={seq_att_ok} physTl={phys_tl_ok} seqTl={seq_tl_ok} emit={emit_ok} (want all true)"),
            );
        }
        Err(e) => report("skel42-physics-sequence-values", false, e),
    }

    // Control 2b: 3.8.75 binary deform (count, offset) grammar — the
    // matrix-5 cure. The fixture's middle frame carries a real
    // specimen's values (Bar_spine_Miya `jinai_nai`, above); the
    // influence-space length (78) is asserted through the verify
    // agreement count, which drops to 30 if the space is misread as
    // per-vertex (72).
    match read_skel::read_skel(&fixture_skel_38_deform()) {
        Ok(skel) => {
            let anim = &skel.animations[0];
            let keys = &anim.deform[0].3;
            let vals: Vec<f32> = SKEL38_DEFORM_BITS
                .iter()
                .map(|x| f32::from_bits(*x))
                .collect();
            let k1 = keys.get(1);
            let key_ok = skel.version == "3.8.75"
                && anim.deform.len() == 1
                && keys.len() == 3
                && keys[0].vertices.is_empty()
                && k1
                    .map(|k| k.offset == 42 && k.vertices == vals)
                    .unwrap_or(false)
                && keys[2].vertices.is_empty();
            let sampled = pose::sample_deform(keys, f32::from_bits(0x3e2aaaab), 78);
            let mut want = vec![0.0f32; 78];
            want[42..74].copy_from_slice(&vals);
            let sample_ok = sampled == want;
            let vrep = verify_skeleton(&skel);
            let arep = &vrep["animations"][0];
            let agree_ok = arep["deformChecks"].as_u64() == Some(32)
                && arep["deformMaxErr"].as_f64() == Some(0.0);
            report(
                "skel38-deform-control",
                key_ok && sample_ok && agree_ok,
                format!(
                    "offset={} span={} deformChecks={} deformMaxErr={} want 42/32/32/0",
                    k1.map(|k| k.offset).unwrap_or(usize::MAX),
                    k1.map(|k| k.vertices.len()).unwrap_or(usize::MAX),
                    arep["deformChecks"],
                    arep["deformMaxErr"]
                ),
            );
        }
        Err(e) => report("skel38-deform-control", false, e),
    }

    // Control: deviant 4.1 binary fixture (Elven Watcher writer
    // family), known values by construction. A reader without the
    // deviant grammar desyncs on this fixture (stock layout reads
    // the header varint as a key time) — this is the positive
    // control that would have caught the Elven refusal class.
    let dev_fixture = fixture_skel_41_deviant();
    match read_skel::read_skel(&dev_fixture) {
        Ok(skel) => {
            let ev = Evaluator::new(&skel);
            let anim = &skel.animations[0];
            let (local, _) = ev.fk_local(anim, 0.5);
            let tip = skel.bone_index("tip").unwrap();
            let r05 = local[tip].rotation;
            let (local2, _) = ev.fk_local(anim, 1.5);
            let r15 = local2[tip].rotation;
            let ok =
                skel.version == "4.1.21" && (r05 - 45.0).abs() < 1e-3 && (r15 - 45.0).abs() < 1e-3;
            report(
                "skel41-deviant-control-values",
                ok,
                format!(
                    "version={} tip.rotation@0.5={} @1.5={} want 4.1.21/45/45",
                    skel.version, r05, r15
                ),
            );
        }
        Err(e) => report("skel41-deviant-control-values", false, e),
    }

    // Control: deviant 4.1 skin sequence-refstrings (reader
    // completion, gap 3). The fixture's region carries a non-null
    // sequence name; its linked mesh carries a null one. A reader
    // without the deviant skin grammar desyncs on this fixture.
    match read_skel::read_skel(&fixture_skel_41_deviant_skin()) {
        Ok(skel) => {
            let dflt = &skel.skins[0];
            let region = dflt
                .attachments
                .iter()
                .find(|(_, _, _, a)| matches!(a, model::Attachment::Region { .. }));
            let linked = dflt
                .attachments
                .iter()
                .find(|(_, _, _, a)| matches!(a, model::Attachment::LinkedMesh { .. }));
            let region_ok = matches!(region.map(|(_, _, _, a)| a),
                Some(model::Attachment::Region { seq_name: Some(s), width, .. }) if s == "seqName" && *width == 30.0);
            let linked_ok = matches!(linked.map(|(_, _, _, a)| a),
                Some(model::Attachment::LinkedMesh { seq_name: None, parent, width, .. }) if parent == "parentMesh" && *width == 50.0);
            let named = &skel.skins[1];
            let named_ok = named.name == "meshA"
                && matches!(named.attachments.first().map(|(_, _, _, a)| a),
                    Some(model::Attachment::Region { seq_name: None, x, .. }) if *x == 5.0);
            let emit_ok = {
                let out = emit::transcode(&skel, "control.json", "00");
                serde_json::to_string(&out.rig)
                    .unwrap_or_default()
                    .contains("\"sequenceName\":\"seqName\"")
            };
            report(
                "skel41-deviant-skin-control",
                region_ok && linked_ok && named_ok && emit_ok,
                format!("region={region_ok} linked={linked_ok} named={named_ok} emit={emit_ok} want all true"),
            );
        }
        Err(e) => report("skel41-deviant-skin-control", false, e),
    }

    // Control: deviant 4.1 deform timelines in the 4.2 layout
    // (reader completion, gap 2), carrying H001's real "Ear" key
    // values (EAR_DEFORM_BITS). A reader without the ported grammar
    // refuses this fixture's deform section by name.
    match read_skel::read_skel(&fixture_skel_41_deviant_deform()) {
        Ok(skel) => {
            let anim = &skel.animations[0];
            let vals: Vec<f32> = EAR_DEFORM_BITS.iter().map(|x| f32::from_bits(*x)).collect();
            let keys = &anim.deform[0].3;
            let bezier_ok = matches!(keys[0].curve,
                model::Curve::Bezier(c) if (c[0] - 2.0892594).abs() < 1e-6 && c[1] == 0.0
                    && (c[2] - 2.311852).abs() < 1e-6 && (c[3] - 0.25334445).abs() < 1e-6);
            let ok = skel.version == "4.1.21"
                && anim.deform.len() == 1
                && keys.len() == 3
                && keys[0].vertices.is_empty()
                && bezier_ok
                && keys[1].offset == 0
                && keys[1].vertices == vals
                && matches!(keys[1].curve, model::Curve::Stepped)
                && keys[2].vertices == vals;
            report(
                "skel41-deviant-deform-control",
                ok,
                format!(
                    "timelines={} keys={} k0empty={} k1span={} bezier={bezier_ok} want 1/3/true/56/true",
                    anim.deform.len(), keys.len(), keys[0].vertices.is_empty(), keys[1].vertices.len()
                ),
            );
        }
        Err(e) => report("skel41-deviant-deform-control", false, e),
    }

    // Control: a real 4.3 binary specimen header (hero-pro.skel:
    // 8-byte hash + "4.3.75-beta") refuses with the narrowed
    // SPN-READ-VERSION-43BINARY cause (reader completion, gap 1).
    let hero43: [u8; 22] = [
        125, 179, 172, 230, 254, 131, 54, 21, // hash
        12, 52, 46, 51, 46, 55, 53, 45, 98, 101, 116, 97, // "4.3.75-beta"
        0, 0,
    ];
    match read_skel::read_skel(&hero43) {
        Err(e) => report(
            "skel43-binary-refusal",
            e.starts_with("SPN-READ-VERSION-43BINARY"),
            e,
        ),
        Ok(_) => report(
            "skel43-binary-refusal",
            false,
            "parsed a 4.3 binary header".into(),
        ),
    }

    // Control 3: truncated file refuses by name.
    let truncated = &fixture[..fixture.len() / 2];
    match read_skel::read_skel(truncated) {
        Err(e) => report("truncated-refuses", e.starts_with("SPN-READ"), e),
        Ok(_) => report("truncated-refuses", false, "parsed a truncated file".into()),
    }
    // Control 4: trailing garbage refuses by name.
    let mut trailed = fixture.clone();
    trailed.extend_from_slice(&[1, 2, 3]);
    match read_skel::read_skel(&trailed) {
        Err(e) => report("trailing-refuses", e.starts_with("SPN-READ-TRAILING"), e),
        Ok(_) => report("trailing-refuses", false, "parsed trailing garbage".into()),
    }

    // Control 5: descendant propagation in the bake (IK-BAKE-CURE.md).
    // Fixture by construction: root scale (2,1) -> p2 rotated 30deg (its
    // world basis is sheared) -> mid with transformMode noScale (its local
    // matrix against p2 carries shear the TRS channels drop) -> tip at
    // x=80 under mid. Deriving tip's local against mid's TRUE world (the
    // pre-cure bake) must misplace tip by >1 unit (the planted defect, in
    // miniature); the shipped bake (verify_skeleton mirrors emit) must
    // place every bone within 1e-3.
    const PROP_JSON: &str = r#"{
      "skeleton": { "spine": "4.2.38", "x": 0, "y": 0, "width": 100, "height": 50, "fps": 30 },
      "bones": [
        { "name": "root", "scaleX": 2, "scaleY": 1 },
        { "name": "p2", "parent": "root", "x": 10, "rotation": 30 },
        { "name": "mid", "parent": "p2", "x": 50, "rotation": 25, "transform": "noScale" },
        { "name": "tip", "parent": "mid", "x": 80, "y": 40 }
      ],
      "slots": [],
      "animations": {
        "pose": { "bones": { "p2": { "rotate": [ { "time": 0, "value": 0 }, { "time": 1, "value": 20 } ] } } }
      }
    }"#;
    match read_json::read_json(PROP_JSON) {
        Ok(skel) => {
            let ev = Evaluator::new(&skel);
            let anim = &skel.animations[0];
            let mut old_max = 0.0f32;
            for t in [0.0f32, 0.5, 1.0] {
                let frame = ev.evaluate(anim, t);
                let mut locals: Vec<LocalPose> = Vec::with_capacity(skel.bones.len());
                for (i, b) in skel.bones.iter().enumerate() {
                    let lm = match b.parent {
                        None => frame.world[i],
                        Some(p) => frame.world[p].inverse().mul(&frame.world[i]),
                    };
                    let (x, y, rot, sx, sy, _) = emit::decompose(&lm);
                    locals.push(LocalPose {
                        x,
                        y,
                        rotation: rot,
                        scale_x: sx,
                        scale_y: sy,
                        shear_x: 0.0,
                        shear_y: 0.0,
                    });
                }
                let recomposed = Evaluator::compose_plain(&skel, &locals);
                for i in 0..skel.bones.len() {
                    let e = ((recomposed[i].tx - frame.world[i].tx).powi(2)
                        + (recomposed[i].ty - frame.world[i].ty).powi(2))
                    .sqrt();
                    if e > old_max {
                        old_max = e;
                    }
                }
            }
            let vrep = verify_skeleton(&skel);
            let new_max = vrep["animations"][0]["bakeMaxPosErr"]
                .as_f64()
                .unwrap_or(999.0) as f32;
            report(
                "bake-descendant-propagation",
                old_max > 1.0 && new_max < 1e-3,
                format!("pre-cure derivation maxErr={old_max:.4} (must be >1), shipped bake maxErr={new_max:.6} (must be <1e-3)"),
            );
        }
        Err(e) => report("bake-descendant-propagation", false, e),
    }

    // Control 6: draw-order offset decode + placement (EMIT-CURE.md).
    // The fixture's stored offsets are plain-i32 varints (+2, -2). The
    // pre-cure chain — zigzag decode + unvalidated placement, replicated
    // in-line below — collides both targets on cell 1 and leaves a
    // usize::MAX cell (the emit.rs:571 panic, in miniature). The shipped
    // reader must decode [(0, +2), (2, -2)] and the shipped emit must
    // produce the order [s2, s1, s0, s3] without panicking.
    let do_fixture = fixture_skel_42_draworder();
    match read_skel::read_skel(&do_fixture) {
        Ok(skel) => {
            let anim = &skel.animations[0];
            let decoded_ok = anim.draw_order.len() == 1
                && anim.draw_order[0].1 == vec![(0usize, 2i32), (2usize, -2i32)];
            let zig = |v: i32| (v >> 1) ^ -(v & 1);
            let mut placed = vec![usize::MAX; 4];
            let mut used = vec![false; 4];
            for (s, o) in [(0usize, 2i32), (2usize, -2i32)] {
                let to = (s as i32 + zig(o)) as usize;
                if to < placed.len() {
                    placed[to] = s;
                    used[s] = true;
                }
            }
            let mut rest = (0..4).filter(|s| !used[*s]);
            for cell in placed.iter_mut() {
                if *cell == usize::MAX {
                    if let Some(v) = rest.next() {
                        *cell = v;
                    }
                }
            }
            let old_leaves_max = placed.contains(&usize::MAX);
            let out = emit::transcode(&skel, "do42.skel", "00");
            let order_ok =
                out.clips[0].sidecar["drawOrder"][0]["order"] == json!(["s2", "s1", "s0", "s3"]);
            report(
                "draworder-plain-offset-decode",
                decoded_ok && old_leaves_max && order_ok,
                format!(
                    "decoded_ok={decoded_ok} pre-cure replica leaves usize::MAX={old_leaves_max} emitted order ok={order_ok} want [s2,s1,s0,s3]"
                ),
            );
        }
        Err(e) => report("draworder-plain-offset-decode", false, e),
    }

    // Controls 7-10: legacy 3.6/3.7 acceptance (F-DEFORM-2).
    // Hand-authored 3.6.50 fixture with planted values: a 4-vertex mesh
    // whose deform timeline carries a full-zero key (no offset, no
    // vertices), a sparse key (offset 2, vertices [3,4]) and a full key
    // ([1..8]); a multi-bone transform constraint (expansion delta); a
    // clipping attachment whose `end` names slot "quad" (end-resolution
    // delta); a rotate timeline in the pre-4.2 `angle` form.
    const LEGACY36_JSON: &str = r#"{
      "skeleton": { "spine": "3.6.50", "hash": "x", "width": 10, "height": 10, "images": "./" },
      "bones": [
        { "name": "root" },
        { "name": "tip", "parent": "root", "x": 10, "length": 50 }
      ],
      "slots": [
        { "name": "quad", "bone": "tip", "attachment": "quad" },
        { "name": "clip", "bone": "root", "attachment": "clip" },
        { "name": "w", "bone": "tip", "attachment": "wmesh" }
      ],
      "transform": [
        { "name": "pair", "order": 1, "bones": ["root", "tip"], "target": "tip", "rotateMix": 0.5 }
      ],
      "skins": {
        "default": {
          "quad": {
            "quad": { "type": "mesh", "uvs": [0,0, 1,0, 1,1, 0,1], "triangles": [0,1,2, 0,2,3],
                      "vertices": [0,0, 10,0, 10,10, 0,10], "hull": 4, "edges": [0,1, 1,2, 2,3, 3,0],
                      "width": 10, "height": 10 }
          },
          "clip": {
            "clip": { "type": "clipping", "end": "quad", "vertexCount": 2, "vertices": [0,0, 10,0], "color": "ffffffff" }
          },
          "w": {
            "wmesh": { "type": "mesh", "uvs": [0,0, 1,0], "triangles": [0,1,0],
                       "vertices": [1, 0,0,0,1, 2, 0,10,0,0.5, 1,10,0,0.5], "hull": 2, "edges": [],
                       "width": 10, "height": 10 }
          }
        }
      },
      "animations": {
        "bend": {
          "bones": { "tip": { "rotate": [ { "time": 0, "angle": 0 }, { "time": 1, "angle": 30 } ] } },
          "deform": { "default": { "quad": { "quad": [
            { "time": 0 },
            { "time": 0.5, "offset": 2, "vertices": [3, 4] },
            { "time": 1, "vertices": [1, 2, 3, 4, 5, 6, 7, 8] }
          ] }, "w": { "wmesh": [
            { "time": 0 },
            { "time": 1, "offset": 4, "vertices": [7, 8] }
          ] } } }
        }
      }
    }"#;
    match read_json::read_json(LEGACY36_JSON) {
        Ok(skel) => {
            let anim = &skel.animations[0];
            let ev = Evaluator::new(&skel);
            let (local, _) = ev.fk_local(anim, 0.5);
            let tip = skel.bone_index("tip").unwrap();
            let rot_ok = (local[tip].rotation - 15.0).abs() < 1e-4;
            let def = anim.deform.iter().find(|d| d.2 == "quad").unwrap();
            let s05 = pose::sample_deform(&def.3, 0.5, 8);
            let s10 = pose::sample_deform(&def.3, 1.0, 8);
            // Weighted-mesh influence-space control: the wmesh key sits
            // at offset 4 of a 6-float influence space (3 influences);
            // in vertex space (4 floats) it would fall entirely outside.
            let wdef = anim.deform.iter().find(|d| d.2 == "wmesh").unwrap();
            let w10 = pose::sample_deform(&wdef.3, 1.0, 6);
            let def_ok = anim.deform.len() == 2
                && s05 == vec![0.0, 0.0, 3.0, 4.0, 0.0, 0.0, 0.0, 0.0]
                && s10 == vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]
                && w10 == vec![0.0, 0.0, 0.0, 0.0, 7.0, 8.0];
            let vrep = verify_skeleton(&skel);
            let arep = &vrep["animations"][0];
            let agree_ok = arep["deformChecks"].as_u64() == Some(12)
                && arep["deformMaxErr"].as_f64() == Some(0.0);
            let tc_ok = skel.transform.len() == 2
                && skel
                    .transform
                    .iter()
                    .map(|c| c.bone)
                    .collect::<BTreeSet<_>>()
                    == [0usize, 1usize].into_iter().collect::<BTreeSet<_>>();
            let clip_ok = skel.skins[0].attachments.iter().any(|(_, _, _, a)| {
                matches!(a, Attachment::Clipping { end_slot, .. } if *end_slot == skel.slot_index("quad").unwrap())
            });
            report(
                "legacy36-deform-control",
                rot_ok && def_ok && agree_ok && tc_ok && clip_ok,
                format!(
                    "rot@0.5={} (want 15) deform@0.5={s05:?} deformChecks={} deformMaxErr={} transformEntries={} clipEndResolved={clip_ok}",
                    local[tip].rotation,
                    arep["deformChecks"], arep["deformMaxErr"], skel.transform.len()
                ),
            );
        }
        Err(e) => report("legacy36-deform-control", false, e),
    }
    // 3.7 specimen-version parse control.
    const LEGACY37_JSON: &str = r#"{
      "skeleton": { "spine": "3.7.42-beta", "hash": "x", "width": 10, "height": 10 },
      "bones": [ { "name": "root" } ],
      "slots": [],
      "animations": { "a": { "bones": { "root": { "rotate": [ { "time": 0, "angle": 0 }, { "time": 1, "angle": 90 } ] } } } }
    }"#;
    match read_json::read_json(LEGACY37_JSON) {
        Ok(skel) => {
            let ev = Evaluator::new(&skel);
            let (local, _) = ev.fk_local(&skel.animations[0], 0.5);
            report(
                "legacy37-parse-control",
                skel.version == "3.7.42-beta" && (local[0].rotation - 45.0).abs() < 1e-4,
                format!(
                    "version={} root.rotation@0.5={} want 3.7.42-beta/45",
                    skel.version, local[0].rotation
                ),
            );
        }
        Err(e) => report("legacy37-parse-control", false, e),
    }
    // Negative control A: a still-unaccepted version refuses by name.
    const V35_JSON: &str = r#"{ "skeleton": { "spine": "3.5.37" }, "bones": [] }"#;
    match read_json::read_json(V35_JSON) {
        Err(e) => report(
            "legacy-version-refusal",
            e.starts_with("SPN-READ-VERSION"),
            e,
        ),
        Ok(_) => report("legacy-version-refusal", false, "parsed a 3.5 file".into()),
    }
    // Negative control B: a legacy file with an unadjudicated delta
    // refuses by name rather than misreading — two planted deltas:
    // an unadjudicated root key, and an unadjudicated attachment type.
    const DELTA_KEY_JSON: &str = r#"{
      "skeleton": { "spine": "3.6.50", "hash": "x", "width": 10, "height": 10 },
      "bones": [ { "name": "root" } ],
      "physics": []
    }"#;
    const DELTA_ATT_JSON: &str = r#"{
      "skeleton": { "spine": "3.6.50", "hash": "x", "width": 10, "height": 10 },
      "bones": [ { "name": "root" } ],
      "slots": [ { "name": "s", "bone": "root", "attachment": "m" } ],
      "skins": { "default": { "s": { "m": { "type": "linkedmesh", "parent": "m" } } } }
    }"#;
    let d1 = read_json::read_json(DELTA_KEY_JSON);
    let d2 = read_json::read_json(DELTA_ATT_JSON);
    let delta_ok = matches!(&d1, Err(e) if e.starts_with("SPN-JSON-LEGACY-DELTA"))
        && matches!(&d2, Err(e) if e.starts_with("SPN-JSON-LEGACY-DELTA"));
    report(
        "legacy-delta-refusal",
        delta_ok,
        format!(
            "root-key delta: {:?}; attachment-type delta: {:?}",
            d1.err(),
            d2.err()
        ),
    );

    // Controls 11-20: Spine 4.3 JSON acceptance (F-DEFORM-1, design
    // gate plan P1-P10). All fixtures are estate-authored minimal 4.3
    // files with planted known values; each kills its named hazard.
    // P1 (H1/H6): deform under `attachments`, sparse + setup-pose keys.
    const V43_DEFORM_JSON: &str = r#"{
      "skeleton": { "spine": "4.3.75-beta", "hash": "x", "width": 10, "height": 10 },
      "bones": [ { "name": "root" } ],
      "slots": [ { "name": "quad", "bone": "root", "attachment": "quad" } ],
      "skins": [ { "name": "default", "attachments": { "quad": { "quad": {
        "type": "mesh", "uvs": [0,0, 1,0, 1,1, 0,1], "triangles": [0,1,2, 0,2,3],
        "vertices": [0,0, 10,0, 10,10, 0,10], "hull": 4, "width": 10, "height": 10 } } } } ],
      "animations": { "bend": { "attachments": { "default": { "quad": { "quad": { "deform": [
        { "time": 0 },
        { "time": 1, "offset": 2, "vertices": [3, 4] }
      ] } } } } } }
    }"#;
    match read_json::read_json(V43_DEFORM_JSON) {
        Ok(skel) => {
            let anim = &skel.animations[0];
            let vrep = verify_skeleton(&skel);
            let arep = &vrep["animations"][0];
            let side = emit::transcode(&skel, "p1.json", "00");
            let side_ok = side.clips[0].sidecar["deform"][0]["frames"]
                .as_array()
                .map(|fs| {
                    fs.iter()
                        .any(|fr| fr["offsets"] == json!([0.0, 0.0, 3.0, 4.0, 0.0, 0.0, 0.0, 0.0]))
                })
                .unwrap_or(false);
            report(
                "v43-p1-deform-attachments",
                anim.deform.len() == 1 && anim.deform[0].3.len() == 2
                    && arep["deformChecks"].as_u64() == Some(2)
                    && arep["deformMaxErr"].as_f64() == Some(0.0) && side_ok,
                format!("timelines={} keys={} deformChecks={} deformMaxErr={} sidecarExpanded={side_ok}", anim.deform.len(), anim.deform.first().map(|d| d.3.len()).unwrap_or(0), arep["deformChecks"], arep["deformMaxErr"]),
            );
        }
        Err(e) => report("v43-p1-deform-attachments", false, e),
    }
    // P1b negative: a root `deform` key planted beside attachments-deform
    // must not double-count under v43.
    const V43_DEFORM_BOTH_JSON: &str = r#"{
      "skeleton": { "spine": "4.3.75-beta", "hash": "x", "width": 10, "height": 10 },
      "bones": [ { "name": "root" } ],
      "slots": [ { "name": "quad", "bone": "root", "attachment": "quad" } ],
      "skins": [ { "name": "default", "attachments": { "quad": { "quad": {
        "type": "mesh", "uvs": [0,0, 1,0], "triangles": [0,1,0],
        "vertices": [0,0, 10,0], "hull": 2, "width": 10, "height": 10 } } } } ],
      "animations": { "bend": {
        "deform": { "default": { "quad": { "quad": [ { "time": 0, "vertices": [9, 9] } ] } } },
        "attachments": { "default": { "quad": { "quad": { "deform": [ { "time": 0, "vertices": [1, 2] } ] } } } }
      } }
    }"#;
    match read_json::read_json(V43_DEFORM_BOTH_JSON) {
        Ok(skel) => {
            let anim = &skel.animations[0];
            report(
                "v43-p1b-deform-no-double-count",
                anim.deform.len() == 1 && anim.deform[0].3[0].vertices == vec![1.0, 2.0],
                format!(
                    "timelines={} want 1 (attachments form only)",
                    anim.deform.len()
                ),
            );
        }
        Err(e) => report("v43-p1b-deform-no-double-count", false, e),
    }
    // P2 (H1): unified constraints list, one of each type, shuffled order.
    const V43_CONSTRAINTS_JSON: &str = r#"{
      "skeleton": { "spine": "4.3.75-beta", "hash": "x", "width": 10, "height": 10 },
      "bones": [ { "name": "root" }, { "name": "tip", "parent": "root" } ],
      "slots": [ { "name": "s0", "bone": "tip" } ],
      "constraints": [
        { "type": "slider", "name": "sl1", "bone": "tip", "property": "rotate", "animation": "a", "time": 2, "scale": 0.5, "local": true, "loop": true },
        { "type": "physics", "name": "ph1", "bone": "tip", "damping": 0.25, "mass": 3 },
        { "type": "path", "name": "pa1", "slot": "s0", "bones": ["tip"], "rotateMode": "chain" },
        { "type": "transform", "name": "tr1", "source": "root", "bones": ["tip"], "mixX": 0.5 },
        { "type": "ik", "name": "ik1", "target": "root", "bones": ["tip"] }
      ],
      "skins": [],
      "animations": {}
    }"#;
    match read_json::read_json(V43_CONSTRAINTS_JSON) {
        Ok(skel) => {
            let rig = serde_json::to_string(&emit::rig_json(&skel, "p2.json", "00")).unwrap();
            let ok = skel.slider.len() == 1
                && skel.slider[0].order == 0
                && skel.physics.len() == 1
                && skel.physics[0].order == 1
                && skel.physics[0].damping == Some(0.25)
                && skel.physics[0].mass == Some(3.0)
                && skel.path.len() == 1
                && skel.path[0].order == 2
                && skel.path[0].target_slot == 0
                && skel.transform.len() == 1
                && skel.transform[0].order == 3
                && skel.ik.len() == 1
                && skel.ik[0].order == 4
                && ["sl1", "ph1", "pa1", "tr1", "ik1"]
                    .iter()
                    .all(|n| rig.contains(n));
            report(
                "v43-p2-unified-constraints",
                ok,
                format!("counts slider={} physics={} path={} transform={} ik={} orders=({},{},{},{},{})", skel.slider.len(), skel.physics.len(), skel.path.len(), skel.transform.len(), skel.ik.len(),
                    skel.slider.first().map(|c| c.order).unwrap_or(99), skel.physics.first().map(|c| c.order).unwrap_or(99), skel.path.first().map(|c| c.order).unwrap_or(99), skel.transform.first().map(|c| c.order).unwrap_or(99), skel.ik.first().map(|c| c.order).unwrap_or(99)),
            );
        }
        Err(e) => report("v43-p2-unified-constraints", false, e),
    }
    // P3 (H2): transform setup + timeline in 4.3 spellings, mixes != 1.0.
    const V43_TRANSFORM_JSON: &str = r#"{
      "skeleton": { "spine": "4.3.75-beta", "hash": "x", "width": 10, "height": 10 },
      "bones": [ { "name": "root" }, { "name": "tip", "parent": "root" } ],
      "slots": [],
      "constraints": [
        { "type": "transform", "name": "tr", "source": "root", "bones": ["tip"],
          "mixRotate": 0.25, "mixX": 0.5, "mixY": 0.75, "mixScaleX": 0.125, "mixScaleY": 0.375, "mixShearY": 0.625 }
      ],
      "animations": { "a": { "transform": { "tr": [
        { "time": 0, "mixRotate": 0.11, "mixX": 0.22, "mixY": 0.33, "mixScaleX": 0.44, "mixScaleY": 0.55, "mixShearY": 0.66 }
      ] } } }
    }"#;
    match read_json::read_json(V43_TRANSFORM_JSON) {
        Ok(skel) => {
            let c = &skel.transform[0];
            let k = &skel.animations[0].transform[0].1[0];
            let ok = c.target == 0
                && c.rotate_mix == 0.25
                && c.translate_mix == 0.5
                && c.translate_mix_y == 0.75
                && c.scale_mix == 0.125
                && c.scale_mix_y == 0.375
                && c.shear_mix == 0.625
                && k.rotate_mix == 0.11
                && k.translate_mix == 0.22
                && k.translate_mix_y == 0.33
                && k.scale_mix == 0.44
                && k.scale_mix_y == 0.55
                && k.shear_mix == 0.66;
            report(
                "v43-p3-transform-spellings",
                ok,
                format!("setup=({},{},{},{},{},{}) tl=({},{},{},{},{},{}) want (0.25,0.5,0.75,0.125,0.375,0.625)/(0.11,0.22,0.33,0.44,0.55,0.66)",
                    c.rotate_mix, c.translate_mix, c.translate_mix_y, c.scale_mix, c.scale_mix_y, c.shear_mix,
                    k.rotate_mix, k.translate_mix, k.translate_mix_y, k.scale_mix, k.scale_mix_y, k.shear_mix),
            );
        }
        Err(e) => report("v43-p3-transform-spellings", false, e),
    }
    // P4 (H3): linkedmesh `source` != its own key name.
    const V43_LINKED_JSON: &str = r#"{
      "skeleton": { "spine": "4.3.75-beta", "hash": "x", "width": 10, "height": 10 },
      "bones": [ { "name": "root" } ],
      "slots": [ { "name": "s0", "bone": "root", "attachment": "child" } ],
      "skins": [ { "name": "default", "attachments": { "s0": { "child": {
        "type": "linkedmesh", "source": "parentmesh", "width": 5, "height": 5 } } } } ],
      "animations": {}
    }"#;
    match read_json::read_json(V43_LINKED_JSON) {
        Ok(skel) => {
            let ok = skel.skins[0].attachments.iter().any(|(_, _, _, a)| {
                matches!(a, Attachment::LinkedMesh { parent, .. } if parent == "parentmesh")
            });
            report(
                "v43-p4-linkedmesh-source",
                ok,
                "parent must resolve to planted source 'parentmesh'".into(),
            );
        }
        Err(e) => report("v43-p4-linkedmesh-source", false, e),
    }
    // P5 (H4): rgba2 two-colour timeline with planted colours.
    const V43_RGBA2_JSON: &str = r#"{
      "skeleton": { "spine": "4.3.75-beta", "hash": "x", "width": 10, "height": 10 },
      "bones": [ { "name": "root" } ],
      "slots": [ { "name": "s0", "bone": "root" } ],
      "animations": { "a": { "slots": { "s0": { "rgba2": [
        { "time": 0, "light": "ff0000ff", "dark": "0000ff80" }
      ] } } } }
    }"#;
    match read_json::read_json(V43_RGBA2_JSON) {
        Ok(skel) => {
            let tls = &skel.animations[0].slots[&0];
            let ok = tls.iter().any(|tl| matches!(tl, SlotTimeline::TwoColor(ks)
                if ks.len() == 1 && ks[0].value.0 == [1.0, 0.0, 0.0, 1.0]
                    && (ks[0].value.1[2] - 1.0).abs() < 1e-6 && (ks[0].value.1[3] - 128.0 / 255.0).abs() < 1e-6));
            report(
                "v43-p5-rgba2",
                ok,
                "TwoColor timeline with planted light/dark must be produced".into(),
            );
        }
        Err(e) => report("v43-p5-rgba2", false, e),
    }
    // P6 (H5): per-property curves. translate 8-number curve: segment 0
    // (0,1,0,1) gives alpha 0.99122 at midpoint, segment 1 (1,0,1,0)
    // gives 0.00878 — hand-computed Bézier values. rotate 4-number
    // curve (0,1,0,1) gives 89.2098 of 90 degrees at midpoint.
    const V43_CURVE_JSON: &str = r#"{
      "skeleton": { "spine": "4.3.75-beta", "hash": "x", "width": 10, "height": 10 },
      "bones": [ { "name": "root" } ],
      "slots": [],
      "animations": { "a": { "bones": { "root": {
        "translate": [ { "time": 0, "x": 0, "y": 0, "curve": [0, 1, 0, 1, 1, 0, 1, 0] }, { "time": 1, "x": 10, "y": 20 } ],
        "rotate": [ { "time": 0, "value": 0, "curve": [0, 1, 0, 1] }, { "time": 1, "value": 90 } ]
      } } } }
    }"#;
    match read_json::read_json(V43_CURVE_JSON) {
        Ok(skel) => {
            let ev = Evaluator::new(&skel);
            let (local, _) = ev.fk_local(&skel.animations[0], 0.5);
            let tls = &skel.animations[0].bones[&0];
            let carriage_ok = tls.iter().any(|tl| {
                matches!(tl, BoneTimeline::Translate(ks)
                if matches!(&ks[0].curve, Curve::BezierMulti(v) if v.len() == 2))
            });
            let ok = carriage_ok
                && (local[0].x - 9.9122).abs() < 1e-3
                && (local[0].y - 0.1756).abs() < 1e-3
                && (local[0].rotation - 89.2098).abs() < 1e-3;
            report(
                "v43-p6-per-property-curves",
                ok,
                format!("midpoint=({:.4},{:.4}) rot={:.4} want (9.9122,0.1756)/89.2098, carriage={carriage_ok}", local[0].x, local[0].y, local[0].rotation),
            );
        }
        Err(e) => report("v43-p6-per-property-curves", false, e),
    }
    // P7: unknown constraint type refuses by name.
    const V43_BAD_CONSTRAINT_JSON: &str = r#"{
      "skeleton": { "spine": "4.3.75-beta", "hash": "x", "width": 10, "height": 10 },
      "bones": [ { "name": "root" } ],
      "constraints": [ { "type": "spring", "name": "nope", "bone": "root" } ]
    }"#;
    match read_json::read_json(V43_BAD_CONSTRAINT_JSON) {
        Err(e) => report(
            "v43-p7-unknown-constraint-refusal",
            e.starts_with("SPN-JSON-CONSTRAINT"),
            e,
        ),
        Ok(_) => report(
            "v43-p7-unknown-constraint-refusal",
            false,
            "parsed an unknown constraint type".into(),
        ),
    }
    // P8: slider constraint + timeline parse, rig carriage, named loss.
    const V43_SLIDER_JSON: &str = r#"{
      "skeleton": { "spine": "4.3.75-beta", "hash": "x", "width": 10, "height": 10 },
      "bones": [ { "name": "root" } ],
      "slots": [],
      "constraints": [ { "type": "slider", "name": "sl", "bone": "root", "property": "rotate", "animation": "spin", "time": 2, "scale": 0.5 } ],
      "animations": { "a": { "slider": { "sl": { "mix": [ {}, { "time": 1, "value": 0 } ] } } } }
    }"#;
    match read_json::read_json(V43_SLIDER_JSON) {
        Ok(skel) => {
            let out = emit::transcode(&skel, "p8.json", "00");
            let rig = serde_json::to_string(&out.rig).unwrap();
            let loss_ok = out.clips[0]
                .losses
                .iter()
                .any(|l| l["code"] == json!("SLIDER_NOT_BAKED"));
            let ok = skel.slider.len() == 1
                && skel.slider[0].property == "rotate"
                && skel.animations[0].slider.len() == 1
                && skel.animations[0].slider[0].1.len() == 2
                && rig.contains("\"slider\"")
                && loss_ok;
            report(
                "v43-p8-slider",
                ok,
                format!(
                    "slider={} timelines={} lossEmitted={loss_ok}",
                    skel.slider.len(),
                    skel.animations[0].slider.len()
                ),
            );
        }
        Err(e) => report("v43-p8-slider", false, e),
    }
    // P9: sequence attachment {count,start} + sequence timeline.
    const V43_SEQUENCE_JSON: &str = r#"{
      "skeleton": { "spine": "4.3.75-beta", "hash": "x", "width": 10, "height": 10 },
      "bones": [ { "name": "root" } ],
      "slots": [ { "name": "s0", "bone": "root", "attachment": "m" } ],
      "skins": [ { "name": "default", "attachments": { "s0": { "m": {
        "type": "mesh", "uvs": [0,0, 1,0], "triangles": [0,1,0], "vertices": [0,0, 10,0],
        "hull": 2, "width": 10, "height": 10, "sequence": { "count": 7, "start": 2 } } } } } ],
      "animations": { "a": { "attachments": { "default": { "s0": { "m": { "sequence": [
        { "mode": "loop", "index": 3, "delay": 0.25 }
      ] } } } } } }
    }"#;
    match read_json::read_json(V43_SEQUENCE_JSON) {
        Ok(skel) => {
            let att_ok = skel.skins[0].attachments.iter().any(|(_, _, _, a)| {
                matches!(a, Attachment::Mesh { sequence, .. } if *sequence == Some(SequenceData { count: 7, start: 2, digits: None, setup: None }))
            });
            let out = emit::transcode(&skel, "p9.json", "00");
            let side = &out.clips[0].sidecar;
            let ok = att_ok
                && skel.animations[0].sequences.len() == 1
                && side["sequences"][0]["keys"][0]["index"] == json!(3)
                && out.clips[0]
                    .losses
                    .iter()
                    .any(|l| l["code"] == json!("SEQUENCE_SIDECAR"));
            report(
                "v43-p9-sequence",
                ok,
                format!(
                    "attachmentSequence={att_ok} timelines={} sidecarIndex={}",
                    skel.animations[0].sequences.len(),
                    side["sequences"][0]["keys"][0]["index"]
                ),
            );
        }
        Err(e) => report("v43-p9-sequence", false, e),
    }
    // P10: skeleton without fps defaults to 30 and bakes at 30 fps.
    match read_json::read_json(V43_DEFORM_JSON) {
        Ok(skel) => {
            let out = emit::transcode(&skel, "p10.json", "00");
            let rate = &out.clips[0].clip["rate"];
            report(
                "v43-p10-fps-default",
                skel.fps == 30.0 && rate["num"] == json!(30) && rate["den"] == json!(1),
                format!("fps={} rate={}/{}", skel.fps, rate["num"], rate["den"]),
            );
        }
        Err(e) => report("v43-p10-fps-default", false, e),
    }

    reports
}

// ---------- inspect: one skeleton at reading grain ----------

fn attachment_kind(att: &Attachment) -> &'static str {
    match att {
        Attachment::Region { .. } => "region",
        Attachment::Mesh { .. } => "mesh",
        Attachment::LinkedMesh { .. } => "linkedmesh",
        Attachment::BoundingBox { .. } => "boundingbox",
        Attachment::Path { .. } => "path",
        Attachment::Point { .. } => "point",
        Attachment::Clipping { .. } => "clipping",
    }
}

fn attachment_sequence(att: &Attachment) -> Option<&SequenceData> {
    match att {
        Attachment::Region { sequence, .. } => sequence.as_ref(),
        Attachment::Mesh { sequence, .. } => sequence.as_ref(),
        _ => None,
    }
}

/// Detailed structural inspection of one skeleton file: header,
/// bones with parents and setup transforms, slots, skins with
/// attachment kinds, constraint names, and per-animation timeline
/// census. The reader's model, at the grain a human or an agent
/// actually asks about.
pub fn inspect_file(path: &str) -> Result<Value, String> {
    let (bytes, s) = load(path)?;
    let bones: Vec<Value> = s
        .bones
        .iter()
        .map(|b| {
            json!({
                "name": b.name,
                "parent": b.parent.map(|p| s.bones[p].name.clone()),
                "x": b.x, "y": b.y, "rotation": b.rotation,
                "scaleX": b.scale_x, "scaleY": b.scale_y,
                "shearX": b.shear_x, "shearY": b.shear_y,
                "length": b.length
            })
        })
        .collect();
    let slots: Vec<Value> = s
        .slots
        .iter()
        .map(|sl| {
            json!({
                "name": sl.name,
                "bone": s.bones[sl.bone].name,
                "attachment": sl.attachment
            })
        })
        .collect();
    let skins: Vec<Value> = s
        .skins
        .iter()
        .map(|sk| {
            let atts: Vec<Value> = sk
                .attachments
                .iter()
                .map(|(slot_i, placeholder, name, att)| {
                    json!({
                        "slot": s.slots[*slot_i].name,
                        "placeholder": placeholder,
                        "name": name,
                        "type": attachment_kind(att),
                        "sequence": attachment_sequence(att).map(|sq| json!({
                            "count": sq.count, "start": sq.start,
                            "digits": sq.digits, "setup": sq.setup
                        }))
                    })
                })
                .collect();
            json!({ "name": sk.name, "attachments": atts })
        })
        .collect();
    let animations: Vec<Value> = s
        .animations
        .iter()
        .map(|a| {
            json!({
                "name": a.name,
                "duration": a.duration(),
                "boneTimelines": a.bones.values().map(|v| v.len()).sum::<usize>(),
                "slotTimelines": a.slots.values().map(|v| v.len()).sum::<usize>(),
                "ikTimelines": a.ik.len(),
                "transformTimelines": a.transform.len(),
                "pathTimelines": a.path.len(),
                "physicsTimelines": a.physics.len(),
                "sliderTimelines": a.slider.len(),
                "deformTimelines": a.deform.len(),
                "sequenceTimelines": a.sequences.len(),
                "drawOrderKeys": a.draw_order.len(),
                "eventKeys": a.events.len()
            })
        })
        .collect();
    Ok(json!({
        "file": path, "bytes": bytes.len(), "sha256": sha256_hex(&bytes),
        "version": s.version, "hash": s.hash,
        "x": s.x, "y": s.y, "width": s.width, "height": s.height,
        "fps": s.fps, "referenceScale": s.reference_scale,
        "bones": bones, "slots": slots, "skins": skins,
        "ik": s.ik.iter().map(|c| c.name.clone()).collect::<Vec<_>>(),
        "transform": s.transform.iter().map(|c| c.name.clone()).collect::<Vec<_>>(),
        "path": s.path.iter().map(|c| c.name.clone()).collect::<Vec<_>>(),
        "physics": s.physics.iter().map(|c| c.name.clone()).collect::<Vec<_>>(),
        "slider": s.slider.iter().map(|c| c.name.clone()).collect::<Vec<_>>(),
        "events": s.events.iter().map(|e| e.name.clone()).collect::<Vec<_>>(),
        "animations": animations
    }))
}

// ---------- compare: the gate_compare surface ----------

/// The physics fields the oracle comparison scores, in the
/// gate_compare.py of record's order.
const COMPARE_FIELDS: [&str; 13] = [
    "x",
    "y",
    "rotate",
    "scaleX",
    "shearX",
    "scaleY",
    "inertia",
    "strength",
    "damping",
    "massInverse",
    "wind",
    "gravity",
    "mix",
];

fn close_f(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => (x - y).abs() < 2e-4,
        _ => false,
    }
}

fn read_json_file(p: &std::path::Path) -> Result<Value, String> {
    let text = fs::read_to_string(p).map_err(|e| format!("SPN-IO: {}: {e}", p.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("SPN-EMIT: {}: {e}", p.display()))
}

/// The gate_compare surface as a library operation: score a
/// transcode output tree (`outroot/<name>/{rig.json, clips/*.sidecar.json,
/// summary.json}`, the layout `transcode_file` writes per source name)
/// against an oracle directory of Spine-editor JSON exports
/// (`oracle_dir/<name>.json`). Same fields, same tolerance (2e-4),
/// same counters as gate_compare.py; the oracle path is a parameter
/// here rather than the script's hard-coded seat path.
pub fn compare_dirs(outroot: &str, oracle_dir: &str) -> Result<Value, String> {
    let mut stats = json!({
        "phys_fields_match": 0, "phys_fields_mismatch": 0, "phys_fields_oracle": 0,
        "seq_att_match": 0, "seq_att_mismatch": 0, "seq_att_found": 0,
        "phys_tl_keys": 0, "seq_tl_keys": 0, "files": 0, "phys_not_baked": 0
    });
    let bump = |stats: &mut Value, key: &str, n: u64| {
        stats[key] = json!(stats[key].as_u64().unwrap_or(0) + n);
    };
    let mut entries: Vec<_> = fs::read_dir(oracle_dir)
        .map_err(|e| format!("SPN-IO: {oracle_dir}: {e}"))?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let opath = entry.path();
        let name = opath.file_stem().unwrap().to_string_lossy().to_string();
        let rigp = std::path::Path::new(outroot).join(&name).join("rig.json");
        if !rigp.exists() {
            continue;
        }
        let oj = read_json_file(&opath)?;
        let rig = read_json_file(&rigp)?;
        bump(&mut stats, "files", 1);
        // physics fields
        let mine: std::collections::BTreeMap<&str, &Value> = rig["constraints"]["physics"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|c| c["name"].as_str().map(|n| (n, c)))
                    .collect()
            })
            .unwrap_or_default();
        if let Some(oracle_phys) = oj["physics"].as_array() {
            for oc in oracle_phys {
                let mc = oc["name"].as_str().and_then(|n| mine.get(n));
                for f in COMPARE_FIELDS {
                    if oc.get(f).is_some() {
                        bump(&mut stats, "phys_fields_oracle", 1);
                        if mc.is_some_and(|m| {
                            close_f(
                                m.get(f).and_then(Value::as_f64),
                                oc.get(f).and_then(Value::as_f64),
                            )
                        }) {
                            bump(&mut stats, "phys_fields_match", 1);
                        } else {
                            bump(&mut stats, "phys_fields_mismatch", 1);
                        }
                    }
                }
            }
        }
        // sequence attachments: oracle keyed by attachment name
        let mut oseq: std::collections::BTreeMap<&str, (Value, Value, Value, Value)> =
            std::collections::BTreeMap::new();
        if let Some(skins) = oj["skins"].as_array() {
            for sk in skins {
                if let Some(atts) = sk["attachments"].as_object() {
                    for slot_atts in atts.values() {
                        if let Some(inner) = slot_atts.as_object() {
                            for (nm, a) in inner {
                                if let Some(sq) = a.get("sequence") {
                                    oseq.insert(
                                        nm.as_str(),
                                        (
                                            sq["count"].clone(),
                                            sq["start"].clone(),
                                            sq.get("digits").cloned().unwrap_or(Value::Null),
                                            sq.get("setup").cloned().unwrap_or(Value::Null),
                                        ),
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
        let mut found = 0u64;
        if let Some(skins) = rig["skins"].as_array() {
            for sk in skins {
                if let Some(atts) = sk["attachments"].as_array() {
                    for att in atts {
                        if let Some(sq) = att["attachment"].get("sequence") {
                            found += 1;
                            let got = (
                                sq["count"].clone(),
                                sq["start"].clone(),
                                sq.get("digits").cloned().unwrap_or(Value::Null),
                                sq.get("setup").cloned().unwrap_or(Value::Null),
                            );
                            let want = att["name"].as_str().and_then(|n| oseq.get(n));
                            if want == Some(&got) {
                                bump(&mut stats, "seq_att_match", 1);
                            } else {
                                bump(&mut stats, "seq_att_mismatch", 1);
                            }
                        }
                    }
                }
            }
        }
        bump(&mut stats, "seq_att_found", found);
        // sidecar timeline keys
        let clips_dir = std::path::Path::new(outroot).join(&name).join("clips");
        if let Ok(rd) = fs::read_dir(&clips_dir) {
            for ce in rd.filter_map(|e| e.ok()) {
                let cp = ce.path();
                if cp.extension().is_some_and(|x| x == "json")
                    && cp.to_string_lossy().ends_with(".sidecar.json")
                {
                    let s = read_json_file(&cp)?;
                    if let Some(pts) = s["physicsTimelines"].as_array() {
                        for pt in pts {
                            if let Some(tls) = pt["timelines"].as_array() {
                                for tl in tls {
                                    bump(
                                        &mut stats,
                                        "phys_tl_keys",
                                        tl["keys"].as_array().map(|k| k.len() as u64).unwrap_or(0),
                                    );
                                }
                            }
                        }
                    }
                    if let Some(sqs) = s["sequences"].as_array() {
                        for sq in sqs {
                            bump(
                                &mut stats,
                                "seq_tl_keys",
                                sq["keys"].as_array().map(|k| k.len() as u64).unwrap_or(0),
                            );
                        }
                    }
                }
            }
        }
        // PHYSICS_NOT_BAKED losses from the summary
        let summ = read_json_file(
            &std::path::Path::new(outroot)
                .join(&name)
                .join("summary.json"),
        )?;
        if let Some(anims) = summ["animations"].as_array() {
            for a in anims {
                if let Some(losses) = a["losses"].as_array() {
                    for l in losses {
                        if l["code"] == json!("PHYSICS_NOT_BAKED") {
                            bump(&mut stats, "phys_not_baked", 1);
                        }
                    }
                }
            }
        }
    }
    Ok(stats)
}
