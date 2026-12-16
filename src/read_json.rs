//! Clean-room Spine JSON reader (3.8 / 4.1 / 4.2 schemas).
//! Facts: Esoteric's published JSON-format documentation (Register R1),
//! version deltas pinned by the estate's fathom grammar fixtures (R10) and
//! verified against corpus payloads. No runtime code was consulted.

use crate::model::*;
use serde_json::Value;

/// Cap preallocation hints from untrusted counts (see read_skel::cap).
fn cap(n: usize) -> usize {
    n.min(1_000_000)
}

fn f(v: &Value, key: &str, default: f32) -> f32 {
    v.get(key)
        .and_then(|x| x.as_f64())
        .map(|x| x as f32)
        .unwrap_or(default)
}
fn s<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(|x| x.as_str())
}
fn b(v: &Value, key: &str, default: bool) -> bool {
    v.get(key).and_then(|x| x.as_bool()).unwrap_or(default)
}
fn arr<'a>(v: &'a Value, key: &str) -> Option<&'a Vec<Value>> {
    v.get(key).and_then(|x| x.as_array())
}
fn parse_color(hex: &str) -> [f32; 4] {
    let h = |i: usize| -> f32 {
        hex.get(i..i + 2)
            .and_then(|p| u8::from_str_radix(p, 16).ok())
            .map(|v| v as f32 / 255.0)
            .unwrap_or(1.0)
    };
    if hex.len() >= 8 {
        [h(0), h(2), h(4), h(6)]
    } else if hex.len() >= 6 {
        [h(0), h(2), h(4), 1.0]
    } else {
        [1.0, 1.0, 1.0, 1.0]
    }
}
fn curve_of(k: &Value) -> Curve {
    match k.get("curve") {
        None => Curve::Linear,
        Some(Value::String(t)) if t == "stepped" => Curve::Stepped,
        Some(Value::Array(a)) if a.len() == 4 => Curve::Bezier([
            a[0].as_f64().unwrap_or(0.0) as f32,
            a[1].as_f64().unwrap_or(0.0) as f32,
            a[2].as_f64().unwrap_or(1.0) as f32,
            a[3].as_f64().unwrap_or(1.0) as f32,
        ]),
        Some(Value::Number(n)) => {
            // slot-color style: curve = cx1, siblings c2/c3/c4
            Curve::Bezier([
                n.as_f64().unwrap_or(0.0) as f32,
                f(k, "c2", 0.0),
                f(k, "c3", 1.0),
                f(k, "c4", 1.0),
            ])
        }
        _ => Curve::Linear,
    }
}
/// Per-property curve carriage (F-DEFORM-1, v43 only): array curves of
/// length 4/8/12/16 become one Bézier segment per animated property.
/// The non-v43 `curve_of` above keeps its length-4-only behaviour —
/// widening it for earlier versions is a separately-gated question
/// (§5.1(4) of the design) and is NOT folded in here.
fn curve_of_multi(k: &Value) -> Curve {
    match k.get("curve") {
        Some(Value::Array(a)) if a.len() > 4 && a.len() % 4 == 0 => {
            let segs: Vec<[f32; 4]> = a
                .chunks(4)
                .map(|c| {
                    [
                        c[0].as_f64().unwrap_or(0.0) as f32,
                        c[1].as_f64().unwrap_or(0.0) as f32,
                        c[2].as_f64().unwrap_or(1.0) as f32,
                        c[3].as_f64().unwrap_or(1.0) as f32,
                    ]
                })
                .collect();
            Curve::BezierMulti(segs)
        }
        _ => curve_of(k),
    }
}
fn curve_pick(k: &Value, multi: bool) -> Curve {
    if multi {
        curve_of_multi(k)
    } else {
        curve_of(k)
    }
}

fn transform_mode(name: &str) -> u8 {
    match name {
        "onlyTranslation" => 1,
        "noRotationOrReflection" => 2,
        "noScale" => 3,
        "noScaleOrReflection" => 4,
        _ => 0,
    }
}
fn blend_mode(name: &str) -> u8 {
    match name {
        "additive" => 1,
        "multiply" => 2,
        "screen" => 3,
        _ => 0,
    }
}

pub fn read_json(text: &str) -> Result<SkeletonData, String> {
    let root: Value = serde_json::from_str(text).map_err(|e| format!("SPN-JSON-PARSE: {e}"))?;
    let skel_j = root
        .get("skeleton")
        .ok_or("SPN-JSON-SCHEMA: missing skeleton")?;
    let version = s(skel_j, "spine").unwrap_or("").to_string();
    if version.is_empty() {
        return Err("SPN-JSON-SCHEMA: missing skeleton.spine version".into());
    }
    let (maj, min) = {
        let mut it = version.split('.');
        (
            it.next().and_then(|x| x.parse::<u32>().ok()).unwrap_or(0),
            it.next().and_then(|x| x.parse::<u32>().ok()).unwrap_or(0),
        )
    };
    // Legacy 3.6/3.7 acceptance (F-DEFORM-2): specimen-adjudicated only.
    // The 9 staged legacy specimens (3.6.07-beta x5, 3.6.18-beta, 3.6.50,
    // 3.6.52, 3.7.42-beta) were diffed key-by-key against this reader's
    // grammar; every structural delta is either handled in the legacy
    // path below or refused by name via audit_legacy_json. No other
    // unaccepted version is widened.
    let legacy = maj == 3 && (min == 6 || min == 7);
    // F-DEFORM-1: the 4.3 arm is additive and exact-minor, a disjoint
    // union member beside the 4.2 and legacy arms — never a widening
    // of either. 4.4+ continues to refuse by name.
    let v43 = maj == 4 && min == 3;
    if !((maj == 3 && min == 8)
        || legacy
        || (maj == 4 && (min == 0 || min == 1 || min == 2))
        || v43)
    {
        return Err(format!(
            "SPN-READ-VERSION: unsupported Spine version {version}"
        ));
    }
    if legacy {
        audit_legacy_json(&root)?;
    }
    let v42 = maj == 4 && min == 2;

    let mut skel = SkeletonData {
        version: version.clone(),
        hash: s(skel_j, "hash").unwrap_or("").to_string(),
        x: f(skel_j, "x", 0.0),
        y: f(skel_j, "y", 0.0),
        width: f(skel_j, "width", 0.0),
        height: f(skel_j, "height", 0.0),
        fps: f(skel_j, "fps", 30.0),
        reference_scale: f(skel_j, "referenceScale", 1.0),
        bones: vec![],
        slots: vec![],
        ik: vec![],
        transform: vec![],
        path: vec![],
        physics: vec![],
        slider: vec![],
        skins: vec![],
        events: vec![],
        animations: vec![],
    };

    // bones
    if let Some(bones) = arr(&root, "bones") {
        for bj in bones {
            let name = s(bj, "name").unwrap_or("").to_string();
            let parent = s(bj, "parent").and_then(|p| skel.bone_index(p));
            let mode = s(bj, "transform")
                .or_else(|| s(bj, "inherit"))
                .unwrap_or("normal");
            skel.bones.push(BoneData {
                name,
                parent,
                length: f(bj, "length", 0.0),
                x: f(bj, "x", 0.0),
                y: f(bj, "y", 0.0),
                rotation: f(bj, "rotation", 0.0),
                scale_x: f(bj, "scaleX", 1.0),
                scale_y: f(bj, "scaleY", 1.0),
                shear_x: f(bj, "shearX", 0.0),
                shear_y: f(bj, "shearY", 0.0),
                transform_mode: transform_mode(mode),
                skin_required: b(bj, "skin", false),
            });
        }
    }
    // slots
    if let Some(slots) = arr(&root, "slots") {
        for sj in slots {
            let bone = s(sj, "bone").and_then(|n| skel.bone_index(n)).unwrap_or(0);
            skel.slots.push(SlotData {
                name: s(sj, "name").unwrap_or("").to_string(),
                bone,
                color: s(sj, "color").map(parse_color).unwrap_or([1.0; 4]),
                dark: s(sj, "dark").map(parse_color),
                attachment: s(sj, "attachment").map(|x| x.to_string()),
                blend: s(sj, "blend").map(blend_mode).unwrap_or(0),
            });
        }
    }
    // ik
    if let Some(iks) = arr(&root, "ik") {
        for ij in iks {
            let bones = arr(ij, "bones")
                .map(|a| {
                    a.iter()
                        .filter_map(|n| n.as_str().and_then(|n| skel.bone_index(n)))
                        .collect()
                })
                .unwrap_or_default();
            skel.ik.push(IkData {
                name: s(ij, "name").unwrap_or("").to_string(),
                order: ij.get("order").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                skin_required: b(ij, "skin", false),
                bones,
                target: s(ij, "target")
                    .and_then(|n| skel.bone_index(n))
                    .unwrap_or(0),
                mix: f(ij, "mix", 1.0),
                softness: f(ij, "softness", 0.0),
                bend_positive: b(ij, "bendPositive", true),
                compress: b(ij, "compress", false),
                stretch: b(ij, "stretch", false),
                uniform: b(ij, "uniform", false),
            });
        }
    }
    // transform constraints
    if let Some(tcs) = arr(&root, "transform") {
        for tj in tcs {
            // Legacy delta (F-DEFORM-2): in 3.6/3.7 a transform constraint
            // carries a bones LIST and applies to every bone in it (2 of 14
            // legacy specimens' constraints: 2 bones and 4 bones). The model
            // holds one bone per constraint, so the legacy path expands a
            // multi-bone constraint into one entry per bone (same name and
            // parameters); transform timelines then register on every
            // same-named entry (see read_animation_json). Taking only the
            // first bone — the non-legacy behaviour — would silently drop
            // the rest.
            let bone_list: Vec<usize> = if legacy {
                arr(tj, "bones")
                    .map(|a| {
                        a.iter()
                            .filter_map(|n| n.as_str().and_then(|n| skel.bone_index(n)))
                            .collect()
                    })
                    .filter(|v: &Vec<usize>| !v.is_empty())
                    .or_else(|| {
                        s(tj, "bone")
                            .and_then(|n| skel.bone_index(n))
                            .map(|i| vec![i])
                    })
                    .unwrap_or_else(|| vec![0])
            } else {
                vec![arr(tj, "bones")
                    .and_then(|a| a.first())
                    .and_then(|n| n.as_str())
                    .or_else(|| s(tj, "bone"))
                    .and_then(|n| skel.bone_index(n))
                    .unwrap_or(0)]
            };
            for bone in bone_list {
                skel.transform.push(TransformData {
                    name: s(tj, "name").unwrap_or("").to_string(),
                    order: tj.get("order").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                    skin_required: b(tj, "skin", false),
                    bone,
                    target: s(tj, "target")
                        .and_then(|n| skel.bone_index(n))
                        .unwrap_or(0),
                    local: b(tj, "local", false),
                    relative: b(tj, "relative", false),
                    offset_rotation: f(tj, "rotation", 0.0),
                    offset_x: f(tj, "x", 0.0),
                    offset_y: f(tj, "y", 0.0),
                    offset_scale_x: f(tj, "scaleX", 0.0),
                    offset_scale_y: f(tj, "scaleY", 0.0),
                    offset_shear_y: f(tj, "shearY", 0.0),
                    rotate_mix: f(tj, "rotateMix", 1.0),
                    translate_mix: f(tj, "translateMix", 1.0),
                    scale_mix: f(tj, "scaleMix", 1.0),
                    shear_mix: f(tj, "shearMix", 1.0),
                    translate_mix_y: f(tj, "translateMix", 1.0),
                    scale_mix_y: f(tj, "scaleMix", 1.0),
                    local_source: b(tj, "local", false),
                    local_target: false,
                    properties_json: None,
                });
            }
        }
    }
    // path constraints
    if let Some(pcs) = arr(&root, "path") {
        for pj in pcs {
            let bones = arr(pj, "bones")
                .map(|a| {
                    a.iter()
                        .filter_map(|n| n.as_str().and_then(|n| skel.bone_index(n)))
                        .collect()
                })
                .unwrap_or_default();
            skel.path.push(PathData {
                name: s(pj, "name").unwrap_or("").to_string(),
                order: pj.get("order").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                skin_required: b(pj, "skin", false),
                bones,
                target_slot: s(pj, "target")
                    .and_then(|n| skel.slot_index(n))
                    .unwrap_or(0),
                position_mode: match s(pj, "positionMode") {
                    Some("fixed") => 0,
                    _ => 1,
                },
                spacing_mode: match s(pj, "spacingMode") {
                    Some("fixed") => 1,
                    Some("percent") => 2,
                    _ => 0,
                },
                rotate_mode: match s(pj, "rotateMode") {
                    Some("chain") => 1,
                    Some("chainScale") => 2,
                    _ => 0,
                },
                offset_rotation: f(pj, "rotation", 0.0),
                position: f(pj, "position", 0.0),
                spacing: f(pj, "spacing", 0.0),
                rotate_mix: f(pj, "rotateMix", 1.0),
                translate_mix: f(pj, "translateMix", 1.0),
            });
        }
    }
    // physics constraints (4.2 JSON): fields carried when present
    // (matrix build #7, KSP-D09 — previously name/order/bone only).
    // JSON `mass` here is the Spine JSON field; the 4.2 binary's
    // massInverse is a separate model field and is not conflated.
    if let Some(phs) = arr(&root, "physics") {
        for pj in phs {
            let opt = |key: &str| -> Option<f32> {
                pj.get(key).and_then(|x| x.as_f64()).map(|x| x as f32)
            };
            let mut pd = PhysicsData::basic(
                s(pj, "name").unwrap_or("").to_string(),
                pj.get("order").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                s(pj, "bone").and_then(|n| skel.bone_index(n)).unwrap_or(0),
            );
            pd.x = opt("x");
            pd.y = opt("y");
            pd.rotate = opt("rotate");
            pd.scale_x = opt("scaleX");
            pd.shear_x = opt("shearX");
            pd.scale_y = opt("scaleY");
            pd.inertia = opt("inertia");
            pd.strength = opt("strength");
            pd.damping = opt("damping");
            pd.mass_inverse = opt("massInverse");
            pd.wind = opt("wind");
            pd.gravity = opt("gravity");
            pd.mix = opt("mix");
            pd.skin_required = b(pj, "skin", false);
            skel.physics.push(pd);
        }
    }
    // Unified constraints list (4.3 only, F-DEFORM-1): root `constraints`
    // carries every constraint class as typed entries; NO 4.3 file
    // carries the legacy separate root keys, so a reader that only
    // reads those keys sees zero constraints (hazard H1). List
    // position is the constraint order (specimens carry no `order`
    // key, 0/232). An unknown `type` refuses by name — never a skip.
    if v43 {
        if let Some(list) = arr(&root, "constraints") {
            for (pos, cj) in list.iter().enumerate() {
                let ty = s(cj, "type").unwrap_or("");
                let name = s(cj, "name").unwrap_or("").to_string();
                let order = pos as u32;
                match ty {
                    "ik" => {
                        let bones = arr(cj, "bones")
                            .map(|a| {
                                a.iter()
                                    .filter_map(|n| n.as_str().and_then(|n| skel.bone_index(n)))
                                    .collect()
                            })
                            .unwrap_or_default();
                        skel.ik.push(IkData {
                            name,
                            order,
                            skin_required: b(cj, "skin", false),
                            bones,
                            target: s(cj, "target")
                                .and_then(|n| skel.bone_index(n))
                                .unwrap_or(0),
                            mix: f(cj, "mix", 1.0),
                            softness: f(cj, "softness", 0.0),
                            bend_positive: b(cj, "bendPositive", true),
                            compress: b(cj, "compress", false),
                            stretch: b(cj, "stretch", false),
                            uniform: b(cj, "uniform", false),
                        });
                    }
                    "transform" => {
                        // 4.3 field rework: target bone is `source`;
                        // mixes are mixRotate/mixX/mixY/mixScaleX/
                        // mixScaleY/mixShearY (per-axis); the local
                        // bools split into localSource/localTarget;
                        // `properties` is carried verbatim, never
                        // evaluated (TRANSFORM_PROPERTIES_UNMODELLED).
                        let bone = arr(cj, "bones")
                            .and_then(|a| a.first())
                            .and_then(|n| n.as_str())
                            .or_else(|| s(cj, "bone"))
                            .and_then(|n| skel.bone_index(n))
                            .unwrap_or(0);
                        let local_source = b(cj, "localSource", false);
                        let local_target = b(cj, "localTarget", false);
                        skel.transform.push(TransformData {
                            name,
                            order,
                            skin_required: b(cj, "skin", false),
                            bone,
                            target: s(cj, "source")
                                .and_then(|n| skel.bone_index(n))
                                .unwrap_or(0),
                            local: local_source || local_target,
                            relative: false,
                            offset_rotation: f(cj, "rotation", 0.0),
                            offset_x: f(cj, "x", 0.0),
                            offset_y: f(cj, "y", 0.0),
                            offset_scale_x: f(cj, "scaleX", 0.0),
                            offset_scale_y: f(cj, "scaleY", 0.0),
                            offset_shear_y: f(cj, "shearY", 0.0),
                            rotate_mix: f(cj, "mixRotate", 1.0),
                            translate_mix: f(cj, "mixX", 1.0),
                            scale_mix: f(cj, "mixScaleX", 1.0),
                            shear_mix: f(cj, "mixShearY", 1.0),
                            translate_mix_y: f(cj, "mixY", 1.0),
                            scale_mix_y: f(cj, "mixScaleY", 1.0),
                            local_source,
                            local_target,
                            properties_json: cj.get("properties").map(|v| v.to_string()),
                        });
                    }
                    "path" => {
                        let bones = arr(cj, "bones")
                            .map(|a| {
                                a.iter()
                                    .filter_map(|n| n.as_str().and_then(|n| skel.bone_index(n)))
                                    .collect()
                            })
                            .unwrap_or_default();
                        skel.path.push(PathData {
                            name,
                            order,
                            skin_required: b(cj, "skin", false),
                            bones,
                            // 4.3 target slot key is `slot`, not `target`.
                            target_slot: s(cj, "slot")
                                .and_then(|n| skel.slot_index(n))
                                .unwrap_or(0),
                            position_mode: match s(cj, "positionMode") {
                                Some("fixed") => 0,
                                _ => 1,
                            },
                            spacing_mode: match s(cj, "spacingMode") {
                                Some("fixed") => 1,
                                Some("percent") => 2,
                                _ => 0,
                            },
                            rotate_mode: match s(cj, "rotateMode") {
                                Some("chain") => 1,
                                Some("chainScale") => 2,
                                _ => 0,
                            },
                            offset_rotation: f(cj, "rotation", 0.0),
                            position: f(cj, "position", 0.0),
                            spacing: f(cj, "spacing", 0.0),
                            rotate_mix: f(cj, "rotateMix", 1.0),
                            translate_mix: f(cj, "translateMix", 1.0),
                        });
                    }
                    "physics" => {
                        let opt = |key: &str| -> Option<f32> {
                            cj.get(key).and_then(|x| x.as_f64()).map(|x| x as f32)
                        };
                        skel.physics.push(PhysicsData {
                            name,
                            order,
                            bone: s(cj, "bone").and_then(|n| skel.bone_index(n)).unwrap_or(0),
                            x: opt("x"),
                            y: opt("y"),
                            rotate: opt("rotate"),
                            scale_x: opt("scaleX"),
                            shear_x: opt("shearX"),
                            limit: opt("limit"),
                            inertia: opt("inertia"),
                            strength: opt("strength"),
                            damping: opt("damping"),
                            mass: opt("mass"),
                            gravity: opt("gravity"),
                            wind_global: opt("windGlobal"),
                            fps: opt("fps"),
                            scale_y: None,
                            mass_inverse: None,
                            wind: None,
                            mix: None,
                            skin_required: b(cj, "skin", false),
                        });
                    }
                    "slider" => {
                        skel.slider.push(SliderData {
                            name,
                            order,
                            bone: s(cj, "bone").and_then(|n| skel.bone_index(n)).unwrap_or(0),
                            property: s(cj, "property").unwrap_or("").to_string(),
                            animation: s(cj, "animation").unwrap_or("").to_string(),
                            time: f(cj, "time", 0.0),
                            scale: f(cj, "scale", 1.0),
                            local: b(cj, "local", false),
                            loop_: b(cj, "loop", false),
                        });
                    }
                    other => {
                        return Err(format!(
                            "SPN-JSON-CONSTRAINT: unknown 4.3 constraint type {other}"
                        ));
                    }
                }
            }
        }
    }
    // skins
    match root.get("skins") {
        Some(Value::Array(list)) => {
            for sj in list {
                let mut skin = Skin {
                    name: s(sj, "name").unwrap_or("default").to_string(),
                    bones: arr(sj, "bones")
                        .map(|a| {
                            a.iter()
                                .filter_map(|n| n.as_str().and_then(|n| skel.bone_index(n)))
                                .collect()
                        })
                        .unwrap_or_default(),
                    ik: arr(sj, "ik")
                        .map(|a| {
                            a.iter()
                                .filter_map(|n| {
                                    n.as_str()
                                        .and_then(|n| skel.ik.iter().position(|c| &c.name == n))
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                    transform: arr(sj, "transform")
                        .map(|a| {
                            a.iter()
                                .filter_map(|n| {
                                    n.as_str().and_then(|n| {
                                        skel.transform.iter().position(|c| &c.name == n)
                                    })
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                    path: arr(sj, "path")
                        .map(|a| {
                            a.iter()
                                .filter_map(|n| {
                                    n.as_str()
                                        .and_then(|n| skel.path.iter().position(|c| &c.name == n))
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                    physics: arr(sj, "physics")
                        .map(|a| {
                            a.iter()
                                .filter_map(|n| {
                                    n.as_str().and_then(|n| {
                                        skel.physics.iter().position(|c| &c.name == n)
                                    })
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                    attachments: vec![],
                };
                if let Some(atts) = sj.get("attachments").and_then(|x| x.as_object()) {
                    read_skin_attachments(&skel, &mut skin, atts, legacy, v43)?;
                }
                skel.skins.push(skin);
            }
        }
        Some(Value::Object(map)) => {
            // 3.8 map form: {skinName: {slotName: {attName: {...}}}}
            let mut names: Vec<&String> = map.keys().collect();
            names.sort_by_key(|n| if n.as_str() == "default" { 0 } else { 1 });
            for name in names {
                let mut skin = Skin {
                    name: name.clone(),
                    bones: vec![],
                    ik: vec![],
                    transform: vec![],
                    path: vec![],
                    physics: vec![],
                    attachments: vec![],
                };
                if let Some(atts) = map[name].as_object() {
                    read_skin_attachments(&skel, &mut skin, atts, legacy, v43)?;
                }
                skel.skins.push(skin);
            }
        }
        _ => {}
    }
    if skel.skins.is_empty() || skel.skins[0].name != "default" {
        skel.skins.insert(
            0,
            Skin {
                name: "default".into(),
                bones: vec![],
                ik: vec![],
                transform: vec![],
                path: vec![],
                physics: vec![],
                attachments: vec![],
            },
        );
    }
    // events
    if let Some(evs) = root.get("events").and_then(|x| x.as_object()) {
        for (name, ej) in evs {
            skel.events.push(EventData {
                name: name.clone(),
                int: ej.get("int").and_then(|x| x.as_i64()).unwrap_or(0) as i32,
                float: f(ej, "float", 0.0),
                string: s(ej, "string").map(|x| x.to_string()),
                audio: s(ej, "audio").map(|x| x.to_string()),
                volume: f(ej, "volume", 1.0),
                balance: f(ej, "balance", 0.0),
            });
        }
    }
    // animations
    if let Some(anims) = root.get("animations").and_then(|x| x.as_object()) {
        let mut names: Vec<&String> = anims.keys().collect();
        names.sort();
        for name in names {
            let aj = &anims[name];
            let anim = read_animation_json(&skel, name, aj, v42, legacy, v43)?;
            skel.animations.push(anim);
        }
    }
    Ok(skel)
}

fn read_vertices_json(aj: &Value, vertex_count: usize) -> Vertices {
    let flat: Vec<f32> = arr(aj, "vertices")
        .map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect())
        .unwrap_or_default();
    if flat.len() as i64 == (vertex_count * 2) as i64 {
        return Vertices::Unweighted(flat);
    }
    // weighted walk
    let mut out = Vec::with_capacity(cap(vertex_count));
    let mut i = 0usize;
    while out.len() < vertex_count && i < flat.len() {
        let nb = flat[i] as usize;
        i += 1;
        let mut infl = Vec::with_capacity(cap(nb));
        for _ in 0..nb {
            if i + 3 >= flat.len() + 1 && i + 3 > flat.len() {
                break;
            }
            let bone = flat[i] as usize;
            let (x, y, w) = (flat[i + 1], flat[i + 2], flat[i + 3]);
            i += 4;
            infl.push((bone, x, y, w));
        }
        out.push(infl);
    }
    Vertices::Weighted(out)
}

fn read_skin_attachments(
    skel: &SkeletonData,
    skin: &mut Skin,
    atts: &serde_json::Map<String, Value>,
    legacy: bool,
    v43: bool,
) -> Result<(), String> {
    for (slot_name, slot_map) in atts {
        let slot = match skel.slot_index(slot_name) {
            Some(i) => i,
            None => continue,
        };
        if let Some(obj) = slot_map.as_object() {
            for (att_name, aj) in obj {
                let mut att = read_attachment_json(aj, att_name, v43)?;
                // Legacy delta (F-DEFORM-2): a 3.6/3.7 clipping attachment
                // names its end slot in `end`; the shared reader historically
                // dropped it (end_slot 0). The legacy path resolves it by
                // name and refuses by name if the slot does not exist.
                // (The same field exists in 3.8+ JSON; widening the fix is a
                // separate act — corpus JSON carries clipping, so legacy
                // scoping keeps accepted-version output byte-stable.)
                if legacy || v43 {
                    if let Attachment::Clipping { end_slot, .. } = &mut att {
                        if let Some(end_name) = s(aj, "end") {
                            *end_slot = skel.slot_index(end_name).ok_or_else(|| {
                                if v43 && !legacy {
                                    format!("SPN-JSON-CONSTRAINT: clipping end slot '{end_name}' not found")
                                } else {
                                    format!("SPN-JSON-LEGACY-DELTA: clipping end slot '{end_name}' not found")
                                }
                            })?;
                        }
                    }
                }
                let actual = s(aj, "name").unwrap_or(att_name).to_string();
                skin.attachments.push((slot, att_name.clone(), actual, att));
            }
        }
    }
    Ok(())
}

fn read_attachment_json(aj: &Value, key_name: &str, v43: bool) -> Result<Attachment, String> {
    let ty = s(aj, "type").unwrap_or("region");
    let color = s(aj, "color").map(parse_color).unwrap_or([1.0; 4]);
    // 4.3: a `sequence` object {count, start} embedded in region/mesh
    // attachments (not an attachment type of its own).
    let sequence: Option<SequenceData> = if v43 {
        aj.get("sequence").and_then(|sq| {
            let cnt = sq.get("count").and_then(|x| x.as_u64())?;
            let start = sq.get("start").and_then(|x| x.as_u64()).unwrap_or(0);
            Some(SequenceData {
                count: cnt as u32,
                start: start as u32,
                digits: None,
                setup: None,
            })
        })
    } else {
        None
    };
    match ty {
        "region" => Ok(Attachment::Region {
            path: s(aj, "path").map(|x| x.to_string()),
            x: f(aj, "x", 0.0),
            y: f(aj, "y", 0.0),
            scale_x: f(aj, "scaleX", 1.0),
            scale_y: f(aj, "scaleY", 1.0),
            rotation: f(aj, "rotation", 0.0),
            width: f(aj, "width", 0.0),
            height: f(aj, "height", 0.0),
            color,
            sequence,
            seq_name: None,
        }),
        "mesh" | "skinnedmesh" | "weightedmesh" => {
            let uvs: Vec<f32> = arr(aj, "uvs")
                .map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect())
                .unwrap_or_default();
            let triangles: Vec<u16> = arr(aj, "triangles")
                .map(|a| a.iter().map(|x| x.as_u64().unwrap_or(0) as u16).collect())
                .unwrap_or_default();
            let vertices = read_vertices_json(aj, uvs.len() / 2);
            Ok(Attachment::Mesh {
                path: s(aj, "path").map(|x| x.to_string()),
                color,
                uvs,
                triangles,
                vertices,
                hull: aj.get("hull").and_then(|x| x.as_u64()).unwrap_or(0) as usize,
                edges: arr(aj, "edges")
                    .map(|a| a.iter().map(|x| x.as_u64().unwrap_or(0) as u16).collect())
                    .unwrap_or_default(),
                width: f(aj, "width", 0.0),
                height: f(aj, "height", 0.0),
                sequence,
            })
        }
        "linkedmesh" => Ok(Attachment::LinkedMesh {
            path: s(aj, "path").map(|x| x.to_string()),
            color,
            skin: s(aj, "skin").map(|x| x.to_string()),
            // 4.3 spells the parent mesh `source`; falling back to the
            // attachment's own key name there would silently
            // self-parent every linked mesh (hazard H3).
            parent: if v43 {
                s(aj, "source")
                    .or_else(|| s(aj, "parent"))
                    .unwrap_or(key_name)
                    .to_string()
            } else {
                s(aj, "parent").unwrap_or(key_name).to_string()
            },
            deform: b(aj, "deform", true),
            width: f(aj, "width", 0.0),
            height: f(aj, "height", 0.0),
            seq_name: None,
        }),
        "boundingbox" => {
            let vc = aj.get("vertexCount").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            Ok(Attachment::BoundingBox {
                vertex_count: vc,
                vertices: read_vertices_json(aj, vc),
                color,
            })
        }
        "path" => {
            let vc = aj.get("vertexCount").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            Ok(Attachment::Path {
                closed: b(aj, "closed", false),
                constant_speed: b(aj, "constantSpeed", true),
                vertex_count: vc,
                vertices: read_vertices_json(aj, vc),
                lengths: arr(aj, "lengths")
                    .map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect())
                    .unwrap_or_default(),
                color,
            })
        }
        "point" => Ok(Attachment::Point {
            x: f(aj, "x", 0.0),
            y: f(aj, "y", 0.0),
            rotation: f(aj, "rotation", 0.0),
            color,
        }),
        "clipping" => {
            let vc = aj.get("vertexCount").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            Ok(Attachment::Clipping {
                end_slot: 0, // resolved by name below in caller if needed; JSON carries slot name
                vertex_count: vc,
                vertices: read_vertices_json(aj, vc),
                color,
            })
        }
        other => Err(format!("SPN-JSON-ATTACHMENT: unknown type {other}")),
    }
}

fn key1(keys: &Vec<Value>, val_key: &str, default: f32) -> Vec<Key1> {
    key1m(keys, val_key, default, false)
}
fn key1m(keys: &Vec<Value>, val_key: &str, default: f32, multi: bool) -> Vec<Key1> {
    keys.iter()
        .map(|k| Key {
            time: f(k, "time", 0.0),
            value: f(k, val_key, default),
            curve: curve_pick(k, multi),
        })
        .collect()
}
fn key2(keys: &Vec<Value>, default: (f32, f32)) -> Vec<Key2> {
    key2m(keys, default, false)
}
fn key2m(keys: &Vec<Value>, default: (f32, f32), multi: bool) -> Vec<Key2> {
    keys.iter()
        .map(|k| Key {
            time: f(k, "time", 0.0),
            value: (f(k, "x", default.0), f(k, "y", default.1)),
            curve: curve_pick(k, multi),
        })
        .collect()
}

fn read_animation_json(
    skel: &SkeletonData,
    name: &str,
    aj: &Value,
    v42: bool,
    legacy: bool,
    v43: bool,
) -> Result<Animation, String> {
    let mut anim = Animation::default();
    anim.name = name.to_string();
    // bones
    if let Some(bones) = aj.get("bones").and_then(|x| x.as_object()) {
        for (bone_name, tls) in bones {
            let bone = match skel.bone_index(bone_name) {
                Some(i) => i,
                None => continue,
            };
            let mut out = Vec::new();
            if let Some(obj) = tls.as_object() {
                for (tt, keys_v) in obj {
                    let keys = match keys_v.as_array() {
                        Some(k) => k,
                        None => continue,
                    };
                    match tt.as_str() {
                        "rotate" => {
                            if v42 || v43 {
                                out.push(BoneTimeline::Rotate(key1m(keys, "value", 0.0, v43)));
                            } else {
                                out.push(BoneTimeline::Rotate(key1(keys, "angle", 0.0)));
                            }
                        }
                        "translate" => {
                            out.push(BoneTimeline::Translate(key2m(keys, (0.0, 0.0), v43)))
                        }
                        "scale" => out.push(BoneTimeline::Scale(key2m(keys, (1.0, 1.0), v43))),
                        "shear" => out.push(BoneTimeline::Shear(key2m(keys, (0.0, 0.0), v43))),
                        "translatex" => {
                            out.push(BoneTimeline::TranslateX(key1m(keys, "value", 0.0, v43)))
                        }
                        "translatey" => {
                            out.push(BoneTimeline::TranslateY(key1m(keys, "value", 0.0, v43)))
                        }
                        "scalex" => out.push(BoneTimeline::ScaleX(key1m(keys, "value", 1.0, v43))),
                        "scaley" => out.push(BoneTimeline::ScaleY(key1m(keys, "value", 1.0, v43))),
                        "shearx" => out.push(BoneTimeline::ShearX(key1m(keys, "value", 0.0, v43))),
                        "sheary" => out.push(BoneTimeline::ShearY(key1m(keys, "value", 0.0, v43))),
                        "inherit" => {
                            let ks: Vec<Key<u8>> = keys
                                .iter()
                                .map(|k| Key {
                                    time: f(k, "time", 0.0),
                                    value: transform_mode(s(k, "inherit").unwrap_or("normal")),
                                    curve: Curve::Stepped,
                                })
                                .collect();
                            out.push(BoneTimeline::Inherit(ks));
                        }
                        _ => {}
                    }
                }
            }
            anim.bones.insert(bone, out);
        }
    }
    // slots
    if let Some(slots) = aj.get("slots").and_then(|x| x.as_object()) {
        for (slot_name, tls) in slots {
            let slot = match skel.slot_index(slot_name) {
                Some(i) => i,
                None => continue,
            };
            let mut out = Vec::new();
            if let Some(obj) = tls.as_object() {
                for (tt, keys_v) in obj {
                    let keys = match keys_v.as_array() {
                        Some(k) => k,
                        None => continue,
                    };
                    match tt.as_str() {
                        "attachment" => {
                            let ks: Vec<(f32, Option<String>)> = keys
                                .iter()
                                .map(|k| (f(k, "time", 0.0), s(k, "name").map(|x| x.to_string())))
                                .collect();
                            out.push(SlotTimeline::Attachment(ks));
                        }
                        "color" | "rgba" => {
                            let ks: Vec<Key4> = keys
                                .iter()
                                .map(|k| Key {
                                    time: f(k, "time", 0.0),
                                    value: s(k, "color").map(parse_color).unwrap_or([1.0; 4]),
                                    curve: curve_pick(k, v43),
                                })
                                .collect();
                            out.push(SlotTimeline::Color(ks));
                        }
                        "rgb" => {
                            let ks: Vec<Key<[f32; 3]>> = keys
                                .iter()
                                .map(|k| {
                                    let c = s(k, "color").map(parse_color).unwrap_or([1.0; 4]);
                                    Key {
                                        time: f(k, "time", 0.0),
                                        value: [c[0], c[1], c[2]],
                                        curve: curve_of(k),
                                    }
                                })
                                .collect();
                            out.push(SlotTimeline::Rgb(ks));
                        }
                        "alpha" => out.push(SlotTimeline::Alpha(key1(keys, "value", 1.0))),
                        "twoColor" | "rgba2" if tt.as_str() == "twoColor" || v43 => {
                            let ks: Vec<Key<([f32; 4], [f32; 4])>> = keys
                                .iter()
                                .map(|k| Key {
                                    time: f(k, "time", 0.0),
                                    value: (
                                        s(k, "light").map(parse_color).unwrap_or([1.0; 4]),
                                        s(k, "dark")
                                            .map(parse_color)
                                            .unwrap_or([0.0, 0.0, 0.0, 1.0]),
                                    ),
                                    curve: curve_pick(k, v43),
                                })
                                .collect();
                            out.push(SlotTimeline::TwoColor(ks));
                        }
                        _ => {}
                    }
                }
            }
            anim.slots.insert(slot, out);
        }
    }
    // ik
    if let Some(iks) = aj.get("ik").and_then(|x| x.as_object()) {
        for (cname, keys_v) in iks {
            let idx = match skel.ik.iter().position(|c| &c.name == cname) {
                Some(i) => i,
                None => continue,
            };
            if let Some(keys) = keys_v.as_array() {
                let ks: Vec<IkKey> = keys
                    .iter()
                    .map(|k| IkKey {
                        time: f(k, "time", 0.0),
                        mix: f(k, "mix", 1.0),
                        softness: f(k, "softness", 0.0),
                        bend_positive: b(k, "bendPositive", false),
                        compress: b(k, "compress", false),
                        stretch: b(k, "stretch", false),
                        curve: curve_of(k),
                    })
                    .collect();
                anim.ik.push((idx, ks));
            }
        }
    }
    // transform
    if let Some(tcs) = aj.get("transform").and_then(|x| x.as_object()) {
        for (cname, keys_v) in tcs {
            // Legacy: a multi-bone constraint was expanded into one entry
            // per bone under one name; its timeline applies to every entry.
            let idxs: Vec<usize> = if legacy {
                skel.transform
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| &c.name == cname)
                    .map(|(i, _)| i)
                    .collect()
            } else {
                match skel.transform.iter().position(|c| &c.name == cname) {
                    Some(i) => vec![i],
                    None => vec![],
                }
            };
            if let Some(keys) = keys_v.as_array() {
                let ks: Vec<TransformKey> = keys
                    .iter()
                    .map(|k| {
                        if v43 {
                            // 4.3 spellings; absent mixes default to
                            // 1.0, the shared convention of the
                            // accepted grammar's identical code path.
                            TransformKey {
                                time: f(k, "time", 0.0),
                                rotate_mix: f(k, "mixRotate", 1.0),
                                translate_mix: f(k, "mixX", 1.0),
                                scale_mix: f(k, "mixScaleX", 1.0),
                                shear_mix: f(k, "mixShearY", 1.0),
                                curve: curve_pick(k, true),
                                translate_mix_y: f(k, "mixY", 1.0),
                                scale_mix_y: f(k, "mixScaleY", 1.0),
                            }
                        } else {
                            TransformKey::new(
                                f(k, "time", 0.0),
                                f(k, "rotateMix", 1.0),
                                f(k, "translateMix", 1.0),
                                f(k, "scaleMix", 1.0),
                                f(k, "shearMix", 1.0),
                                curve_of(k),
                            )
                        }
                    })
                    .collect();
                for idx in idxs {
                    anim.transform.push((idx, ks.clone()));
                }
            }
        }
    }
    // path (legacy 3.6/3.7 spells the animation section "paths", plural —
    // F-DEFORM-2; the inner shape is the accepted grammar's, adjudicated
    // on spineboy-unity 3.6.52 "gun toss")
    let path_key = if legacy { "paths" } else { "path" };
    if let Some(pcs) = aj.get(path_key).and_then(|x| x.as_object()) {
        for (cname, tls) in pcs {
            let idx = match skel.path.iter().position(|c| &c.name == cname) {
                Some(i) => i,
                None => continue,
            };
            if let Some(obj) = tls.as_object() {
                for (kind, keys_v) in obj {
                    let (kcode, vkey) = match kind.as_str() {
                        "position" => (0u8, "position"),
                        "spacing" => (1u8, "spacing"),
                        "mix" => (2u8, "mix"),
                        _ => continue,
                    };
                    if let Some(keys) = keys_v.as_array() {
                        let ks: Vec<(f32, f32, f32, Curve)> = keys
                            .iter()
                            .map(|k| {
                                if kcode == 2 {
                                    (
                                        f(k, "time", 0.0),
                                        f(k, "rotateMix", 1.0),
                                        f(k, "translateMix", 1.0),
                                        curve_of(k),
                                    )
                                } else {
                                    (f(k, "time", 0.0), f(k, vkey, 0.0), 0.0, curve_of(k))
                                }
                            })
                            .collect();
                        anim.path.push((idx, kcode, ks));
                    }
                }
            }
        }
    }
    // physics (full key series — matrix build #7, KSP-D09;
    // previously first key per property only)
    if let Some(phs) = aj.get("physics").and_then(|x| x.as_object()) {
        for (cname, tls) in phs {
            let idx = skel
                .physics
                .iter()
                .position(|c| &c.name == cname)
                .unwrap_or(usize::MAX);
            let mut props = Vec::new();
            if let Some(obj) = tls.as_object() {
                for (prop, keys_v) in obj {
                    if let Some(keys) = keys_v.as_array() {
                        let ks: Vec<Key1> = keys
                            .iter()
                            .map(|k| Key {
                                time: f(k, "time", 0.0),
                                value: f(k, "value", 0.0),
                                curve: curve_pick(k, false),
                            })
                            .collect();
                        props.push(PhysicsTimeline {
                            property: prop.clone(),
                            keys: ks,
                        });
                    }
                }
            }
            if idx != usize::MAX {
                anim.physics.push((idx, props));
            }
        }
    }
    // deform (root form: legacy + accepted versions; 4.3 never carries
    // a root deform key — its deform lives under `attachments`, below,
    // and the two arms must not double-count under v43)
    if !v43 {
        if let Some(def) = aj.get("deform").and_then(|x| x.as_object()) {
            for (skin_name, slots) in def {
                let skin_idx = skel.skin_index(skin_name);
                if let Some(slots) = slots.as_object() {
                    for (slot_name, meshes) in slots {
                        let slot = match skel.slot_index(slot_name) {
                            Some(i) => i,
                            None => continue,
                        };
                        if let Some(meshes) = meshes.as_object() {
                            for (mesh_name, keys_v) in meshes {
                                if let Some(keys) = keys_v.as_array() {
                                    let ks: Vec<DeformKey> = keys
                                        .iter()
                                        .map(|k| DeformKey {
                                            time: f(k, "time", 0.0),
                                            offset: k
                                                .get("offset")
                                                .and_then(|x| x.as_u64())
                                                .unwrap_or(0)
                                                as usize,
                                            vertices: arr(k, "vertices")
                                                .map(|a| {
                                                    a.iter()
                                                        .map(|x| x.as_f64().unwrap_or(0.0) as f32)
                                                        .collect()
                                                })
                                                .unwrap_or_default(),
                                            curve: curve_of(k),
                                        })
                                        .collect();
                                    anim.deform.push((skin_idx, slot, mesh_name.clone(), ks));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    // slider timelines (4.3): {<name>: {mix: [<keys>]}}
    if v43 {
        if let Some(sls) = aj.get("slider").and_then(|x| x.as_object()) {
            for (cname, tls) in sls {
                let idx = match skel.slider.iter().position(|c| &c.name == cname) {
                    Some(i) => i,
                    None => continue,
                };
                if let Some(keys) = tls.get("mix").and_then(|x| x.as_array()) {
                    let ks: Vec<SliderKey> = keys
                        .iter()
                        .map(|k| SliderKey {
                            time: f(k, "time", 0.0),
                            value: f(k, "value", 1.0),
                            curve: curve_pick(k, true),
                        })
                        .collect();
                    anim.slider.push((idx, ks));
                }
            }
        }
        // attachments timelines (4.3): deform + sequence, placed
        // skin -> slot -> attachment, producing exactly the existing
        // anim.deform model shape so sample_deform / verify / the
        // emit sidecar light up unchanged.
        if let Some(atts_root) = aj.get("attachments").and_then(|x| x.as_object()) {
            for (skin_name, slots) in atts_root {
                let skin_idx = skel.skin_index(skin_name);
                if let Some(slots) = slots.as_object() {
                    for (slot_name, meshes) in slots {
                        let slot = match skel.slot_index(slot_name) {
                            Some(i) => i,
                            None => continue,
                        };
                        if let Some(meshes) = meshes.as_object() {
                            for (mesh_name, tls) in meshes {
                                if let Some(keys) = tls.get("deform").and_then(|x| x.as_array()) {
                                    let ks: Vec<DeformKey> = keys
                                        .iter()
                                        .map(|k| DeformKey {
                                            time: f(k, "time", 0.0),
                                            offset: k
                                                .get("offset")
                                                .and_then(|x| x.as_u64())
                                                .unwrap_or(0)
                                                as usize,
                                            vertices: arr(k, "vertices")
                                                .map(|a| {
                                                    a.iter()
                                                        .map(|x| x.as_f64().unwrap_or(0.0) as f32)
                                                        .collect()
                                                })
                                                .unwrap_or_default(),
                                            curve: curve_pick(k, true),
                                        })
                                        .collect();
                                    anim.deform.push((skin_idx, slot, mesh_name.clone(), ks));
                                }
                                if let Some(keys) = tls.get("sequence").and_then(|x| x.as_array()) {
                                    let ks: Vec<SequenceKey> = keys
                                        .iter()
                                        .map(|k| SequenceKey {
                                            time: f(k, "time", 0.0),
                                            mode: s(k, "mode").unwrap_or("").to_string(),
                                            index: k
                                                .get("index")
                                                .and_then(|x| x.as_i64())
                                                .unwrap_or(0)
                                                as i32,
                                            delay: f(k, "delay", 0.0),
                                        })
                                        .collect();
                                    anim.sequences.push((skin_idx, slot, mesh_name.clone(), ks));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    // draw order
    let do_key = if aj.get("drawOrder").is_some() {
        "drawOrder"
    } else {
        "draworder"
    };
    if let Some(dos) = arr(aj, do_key) {
        for k in dos {
            let time = f(k, "time", 0.0);
            let mut changes = Vec::new();
            if let Some(offs) = arr(k, "offsets") {
                for o in offs {
                    if let Some(sn) = s(o, "slot") {
                        if let Some(si) = skel.slot_index(sn) {
                            changes.push((
                                si,
                                o.get("offset").and_then(|x| x.as_i64()).unwrap_or(0) as i32,
                            ));
                        }
                    }
                }
            }
            anim.draw_order.push((time, changes));
        }
    }
    // events
    if let Some(evs) = arr(aj, "events") {
        for k in evs {
            let ename = s(k, "name").unwrap_or("");
            if let Some(idx) = skel.events.iter().position(|e| e.name == ename) {
                anim.events.push((
                    f(k, "time", 0.0),
                    idx,
                    k.get("int").and_then(|x| x.as_i64()).unwrap_or(0) as i32,
                    f(k, "float", 0.0),
                    s(k, "string").map(|x| x.to_string()),
                ));
            }
        }
    }
    Ok(anim)
}

// ---------- Legacy 3.6/3.7 schema audit (F-DEFORM-2) ----------
//
// The allowlists below are the census-adjudicated delta set: every key is
// traceable to the 9 staged legacy specimens (3.6.07-beta x5, 3.6.18-beta,
// 3.6.50, 3.6.52, 3.7.42-beta), counted key-by-key in F-DEFORM-2.md.
// A legacy file carrying anything outside this set refuses by name
// (SPN-JSON-LEGACY-DELTA) instead of being silently misread. Benign
// specimen keys the reader does not model — bone `color` (editor tint),
// skeleton `images`/`audio` (paths) — are allowlisted and named here;
// they carry no rig or motion semantics.

fn audit_keys(obj: &Value, allowed: &[&str], path: &str) -> Result<(), String> {
    if let Some(map) = obj.as_object() {
        for k in map.keys() {
            if !allowed.contains(&k.as_str()) {
                return Err(format!(
                    "SPN-JSON-LEGACY-DELTA: unadjudicated key {path}.{k}"
                ));
            }
        }
    }
    Ok(())
}

fn audit_key_array(keys: &Value, allowed: &[&str], path: &str) -> Result<(), String> {
    if let Some(a) = keys.as_array() {
        for (i, k) in a.iter().enumerate() {
            audit_keys(k, allowed, &format!("{path}[{i}]"))?;
        }
    }
    Ok(())
}

fn audit_legacy_json(root: &Value) -> Result<(), String> {
    audit_keys(
        root,
        &[
            "skeleton",
            "bones",
            "slots",
            "ik",
            "transform",
            "path",
            "skins",
            "events",
            "animations",
        ],
        "root",
    )?;
    if let Some(sk) = root.get("skeleton") {
        audit_keys(
            sk,
            &["spine", "hash", "width", "height", "fps", "images", "audio"],
            "skeleton",
        )?;
    }
    if let Some(bones) = arr(root, "bones") {
        for (i, bj) in bones.iter().enumerate() {
            audit_keys(
                bj,
                &[
                    "name",
                    "parent",
                    "length",
                    "x",
                    "y",
                    "rotation",
                    "scaleX",
                    "scaleY",
                    "transform",
                    "color",
                ],
                &format!("bones[{i}]"),
            )?;
        }
    }
    if let Some(slots) = arr(root, "slots") {
        for (i, sj) in slots.iter().enumerate() {
            audit_keys(
                sj,
                &["name", "bone", "color", "attachment", "blend"],
                &format!("slots[{i}]"),
            )?;
        }
    }
    if let Some(iks) = arr(root, "ik") {
        for (i, ij) in iks.iter().enumerate() {
            audit_keys(
                ij,
                &["name", "order", "bones", "target", "mix", "bendPositive"],
                &format!("ik[{i}]"),
            )?;
        }
    }
    if let Some(tcs) = arr(root, "transform") {
        for (i, tj) in tcs.iter().enumerate() {
            audit_keys(
                tj,
                &[
                    "name",
                    "order",
                    "bones",
                    "target",
                    "rotation",
                    "x",
                    "y",
                    "shearY",
                    "rotateMix",
                    "translateMix",
                    "scaleMix",
                    "shearMix",
                ],
                &format!("transform[{i}]"),
            )?;
        }
    }
    if let Some(pcs) = arr(root, "path") {
        for (i, pj) in pcs.iter().enumerate() {
            audit_keys(
                pj,
                &[
                    "name",
                    "order",
                    "bones",
                    "target",
                    "spacingMode",
                    "spacing",
                    "rotateMix",
                    "translateMix",
                ],
                &format!("path[{i}]"),
            )?;
        }
    }
    if let Some(evs) = root.get("events").and_then(|x| x.as_object()) {
        for (name, ej) in evs {
            audit_keys(ej, &["int", "float", "string"], &format!("events.{name}"))?;
        }
    }
    // skins: legacy writes the map form only; the array form is unadjudicated.
    match root.get("skins") {
        Some(Value::Object(map)) => {
            for (skin_name, slots) in map {
                let slots = slots.as_object().ok_or_else(|| {
                    format!("SPN-JSON-LEGACY-DELTA: unadjudicated skins.{skin_name} shape")
                })?;
                for (slot_name, atts) in slots {
                    let atts = atts.as_object().ok_or_else(|| {
                        format!("SPN-JSON-LEGACY-DELTA: unadjudicated skins.{skin_name}.{slot_name} shape")
                    })?;
                    for (att_name, aj) in atts {
                        let path = format!("skins.{skin_name}.{slot_name}.{att_name}");
                        let ty = s(aj, "type").unwrap_or("region");
                        let allowed: &[&str] = match ty {
                            "region" => &["name", "path", "x", "y", "scaleX", "scaleY", "rotation", "width", "height", "color"],
                            "mesh" => &["type", "uvs", "triangles", "vertices", "hull", "edges", "width", "height", "color"],
                            "boundingbox" => &["type", "vertexCount", "vertices"],
                            "clipping" => &["type", "end", "vertexCount", "vertices", "color"],
                            "path" => &["type", "closed", "lengths", "vertexCount", "vertices", "color"],
                            "point" => &["type", "x", "y"],
                            other => {
                                return Err(format!(
                                    "SPN-JSON-LEGACY-DELTA: unadjudicated attachment type {other} at {path}"
                                ))
                            }
                        };
                        audit_keys(aj, allowed, &path)?;
                    }
                }
            }
        }
        Some(_) => {
            return Err("SPN-JSON-LEGACY-DELTA: unadjudicated skins shape (array form)".into())
        }
        None => {}
    }
    if let Some(anims) = root.get("animations").and_then(|x| x.as_object()) {
        for (aname, aj) in anims {
            let apath = format!("animations.{aname}");
            audit_keys(
                aj,
                &[
                    "bones",
                    "slots",
                    "ik",
                    "transform",
                    "paths",
                    "deform",
                    "events",
                ],
                &apath,
            )?;
            if let Some(bones) = aj.get("bones").and_then(|x| x.as_object()) {
                for (bname, tls) in bones {
                    let tls = tls.as_object().ok_or_else(|| {
                        format!("SPN-JSON-LEGACY-DELTA: unadjudicated {apath}.bones.{bname} shape")
                    })?;
                    for (tt, keys) in tls {
                        let allowed: &[&str] = match tt.as_str() {
                            "rotate" => &["time", "angle", "curve"],
                            "translate" | "scale" | "shear" => &["time", "x", "y", "curve"],
                            other => {
                                return Err(format!(
                                    "SPN-JSON-LEGACY-DELTA: unadjudicated bone timeline {other} at {apath}.bones.{bname}"
                                ))
                            }
                        };
                        audit_key_array(keys, allowed, &format!("{apath}.bones.{bname}.{tt}"))?;
                    }
                }
            }
            if let Some(slots) = aj.get("slots").and_then(|x| x.as_object()) {
                for (sname, tls) in slots {
                    let tls = tls.as_object().ok_or_else(|| {
                        format!("SPN-JSON-LEGACY-DELTA: unadjudicated {apath}.slots.{sname} shape")
                    })?;
                    for (tt, keys) in tls {
                        let allowed: &[&str] = match tt.as_str() {
                            "attachment" => &["time", "name"],
                            "color" => &["time", "color", "curve"],
                            other => {
                                return Err(format!(
                                    "SPN-JSON-LEGACY-DELTA: unadjudicated slot timeline {other} at {apath}.slots.{sname}"
                                ))
                            }
                        };
                        audit_key_array(keys, allowed, &format!("{apath}.slots.{sname}.{tt}"))?;
                    }
                }
            }
            if let Some(iks) = aj.get("ik").and_then(|x| x.as_object()) {
                for (cname, keys) in iks {
                    audit_key_array(
                        keys,
                        &["time", "mix", "bendPositive", "curve"],
                        &format!("{apath}.ik.{cname}"),
                    )?;
                }
            }
            if let Some(tcs) = aj.get("transform").and_then(|x| x.as_object()) {
                for (cname, keys) in tcs {
                    audit_key_array(
                        keys,
                        &[
                            "time",
                            "rotateMix",
                            "translateMix",
                            "scaleMix",
                            "shearMix",
                            "curve",
                        ],
                        &format!("{apath}.transform.{cname}"),
                    )?;
                }
            }
            if let Some(pcs) = aj.get("paths").and_then(|x| x.as_object()) {
                for (cname, tls) in pcs {
                    let tls = tls.as_object().ok_or_else(|| {
                        format!("SPN-JSON-LEGACY-DELTA: unadjudicated {apath}.paths.{cname} shape")
                    })?;
                    for (tt, keys) in tls {
                        let allowed: &[&str] = match tt.as_str() {
                            "position" => &["time", "position", "curve"],
                            "spacing" => &["time", "spacing", "curve"],
                            "mix" => &["time", "rotateMix", "translateMix", "curve"],
                            other => {
                                return Err(format!(
                                    "SPN-JSON-LEGACY-DELTA: unadjudicated path timeline {other} at {apath}.paths.{cname}"
                                ))
                            }
                        };
                        audit_key_array(keys, allowed, &format!("{apath}.paths.{cname}.{tt}"))?;
                    }
                }
            }
            if let Some(def) = aj.get("deform").and_then(|x| x.as_object()) {
                for (skin_name, slots) in def {
                    let slots = slots.as_object().ok_or_else(|| {
                        format!(
                            "SPN-JSON-LEGACY-DELTA: unadjudicated {apath}.deform.{skin_name} shape"
                        )
                    })?;
                    for (slot_name, meshes) in slots {
                        let meshes = meshes.as_object().ok_or_else(|| {
                            format!("SPN-JSON-LEGACY-DELTA: unadjudicated {apath}.deform.{skin_name}.{slot_name} shape")
                        })?;
                        for (mesh_name, keys) in meshes {
                            audit_key_array(
                                keys,
                                &["time", "offset", "vertices", "curve"],
                                &format!("{apath}.deform.{skin_name}.{slot_name}.{mesh_name}"),
                            )?;
                        }
                    }
                }
            }
            if let Some(evs) = arr(aj, "events") {
                for (i, k) in evs.iter().enumerate() {
                    audit_keys(k, &["time", "name", "int"], &format!("{apath}.events[{i}]"))?;
                }
            }
        }
    }
    Ok(())
}
