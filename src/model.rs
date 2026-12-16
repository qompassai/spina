//! Unified skeleton model: the union of Spine JSON (3.8/4.1/4.2) and binary
//! (3.8/4.1/4.2) data, normalised by the readers. All format facts here come
//! from Esoteric's published format documentation (see ADAPTATION-REGISTER
//! R1) verified against corpus payload bytes. No runtime code was consulted.

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Curve {
    Linear,
    Stepped,
    Bezier([f32; 4]), // cx1, cy1, cx2, cy2 in unit (percent) space
    /// Per-property Bézier carriage (F-DEFORM-1, Spine 4.3 JSON): one
    /// [cx1, cy1, cx2, cy2] segment per animated property, in the
    /// timeline's property order (rotate 1; translate/scale/shear 2;
    /// slot rgba 4). A multi-property curve must never be collapsed to
    /// its first segment or to Linear — that is the H5 silent-misread
    /// class the 4.3 tranche exists to eliminate.
    BezierMulti(Vec<[f32; 4]>),
}

impl Curve {
    /// The Bézier segment governing property `prop` (0-based). Single
    /// curves govern every property; multi curves fall back to the
    /// last segment if `prop` is out of range (defensive only — the
    /// readers size the vector to the timeline's property count).
    pub fn segment(&self, prop: usize) -> Option<[f32; 4]> {
        match self {
            Curve::Bezier(c) => Some(*c),
            Curve::BezierMulti(v) => v.get(prop).copied().or_else(|| v.last().copied()),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Key<T> {
    pub time: f32,
    pub value: T,
    pub curve: Curve,
}

pub type Key1 = Key<f32>;
pub type Key2 = Key<(f32, f32)>;
pub type Key4 = Key<[f32; 4]>;

#[derive(Debug, Clone)]
pub struct BoneData {
    pub name: String,
    pub parent: Option<usize>,
    pub length: f32,
    pub x: f32,
    pub y: f32,
    pub rotation: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub shear_x: f32,
    pub shear_y: f32,
    /// 0 normal, 1 onlyTranslation, 2 noRotationOrReflection, 3 noScale, 4 noScaleOrReflection
    pub transform_mode: u8,
    pub skin_required: bool,
}

#[derive(Debug, Clone)]
pub struct SlotData {
    pub name: String,
    pub bone: usize,
    pub color: [f32; 4],
    pub dark: Option<[f32; 4]>,
    pub attachment: Option<String>,
    pub blend: u8, // 0 normal, 1 additive, 2 multiply, 3 screen
}

#[derive(Debug, Clone)]
pub struct IkData {
    pub name: String,
    pub order: u32,
    pub skin_required: bool,
    pub bones: Vec<usize>,
    pub target: usize,
    pub mix: f32,
    pub softness: f32,
    pub bend_positive: bool,
    pub compress: bool,
    pub stretch: bool,
    pub uniform: bool,
}

#[derive(Debug, Clone)]
pub struct TransformData {
    pub name: String,
    pub order: u32,
    pub skin_required: bool,
    pub bone: usize,
    pub target: usize,
    pub local: bool,
    pub relative: bool,
    pub offset_rotation: f32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub offset_scale_x: f32,
    pub offset_scale_y: f32,
    pub offset_shear_y: f32,
    pub rotate_mix: f32,
    pub translate_mix: f32,
    pub scale_mix: f32,
    pub shear_mix: f32,
    /// 4.3 per-axis mixes (F-DEFORM-1): `translate_mix` is the X axis,
    /// `scale_mix` is the X axis; these carry Y. Non-4.3 readers set
    /// them equal to the scalar mixes, preserving prior behaviour.
    pub translate_mix_y: f32,
    pub scale_mix_y: f32,
    /// 4.3 split local flags (carried, semantics under U1 in the
    /// design record); `local` remains `local_source || local_target`
    /// for the bake's local-form check.
    pub local_source: bool,
    pub local_target: bool,
    /// 4.3 transform `properties` object, carried verbatim as JSON
    /// text and emitted in the rig; never evaluated (named loss
    /// TRANSFORM_PROPERTIES_UNMODELLED at bake).
    pub properties_json: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PathData {
    pub name: String,
    pub order: u32,
    pub skin_required: bool,
    pub bones: Vec<usize>,
    pub target_slot: usize,
    pub position_mode: u8,
    pub spacing_mode: u8,
    pub rotate_mode: u8,
    pub offset_rotation: f32,
    pub position: f32,
    pub spacing: f32,
    pub rotate_mix: f32,
    pub translate_mix: f32,
}

#[derive(Debug, Clone)]
pub struct PhysicsData {
    pub name: String,
    pub order: u32,
    pub bone: usize,
    /// Full 4.3 field set (F-DEFORM-1): carried losslessly into the
    /// rig emit; physics remains refused at bake by name. `None`
    /// means the source did not carry the field.
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub rotate: Option<f32>,
    pub scale_x: Option<f32>,
    pub shear_x: Option<f32>,
    pub limit: Option<f32>,
    pub inertia: Option<f32>,
    pub strength: Option<f32>,
    pub damping: Option<f32>,
    pub mass: Option<f32>,
    pub gravity: Option<f32>,
    pub wind_global: Option<f32>,
    pub fps: Option<f32>,
    /// 4.2-only fields (matrix build #7, KSP-D09): the 4.2 presence-mask
    /// body carries scaleY in mask group 1, a massInverse float inside
    /// group 2 (flagged by mask1 0x80 — distinct from the 4.3 `mass`
    /// field), wind beside gravity (distinct from the 4.3 `windGlobal`),
    /// and a trailing mix float (mask3 0x80). `None` = not stored.
    pub scale_y: Option<f32>,
    pub mass_inverse: Option<f32>,
    pub wind: Option<f32>,
    pub mix: Option<f32>,
    /// 4.2 mask1 bit 0x01 (no float follows). The pre-extension reader
    /// consumed the bit unnamed; the oracle emits it as `skin`
    /// (92 Fuckstone constraints carry it).
    pub skin_required: bool,
}

impl PhysicsData {
    pub fn basic(name: String, order: u32, bone: usize) -> Self {
        PhysicsData {
            name,
            order,
            bone,
            x: None,
            y: None,
            rotate: None,
            scale_x: None,
            shear_x: None,
            limit: None,
            inertia: None,
            strength: None,
            damping: None,
            mass: None,
            gravity: None,
            wind_global: None,
            fps: None,
            scale_y: None,
            mass_inverse: None,
            wind: None,
            mix: None,
            skin_required: false,
        }
    }
}

/// 4.3 slider constraint (F-DEFORM-1): parse-and-carry only. A slider
/// drives a bone property from another animation's time — a bake input
/// the evaluator does not model (named loss SLIDER_NOT_BAKED).
#[derive(Debug, Clone)]
pub struct SliderData {
    pub name: String,
    pub order: u32,
    pub bone: usize,
    pub property: String,
    pub animation: String,
    pub time: f32,
    pub scale: f32,
    pub local: bool,
    pub loop_: bool,
}

#[derive(Debug, Clone)]
pub struct SliderKey {
    pub time: f32,
    pub value: f32,
    pub curve: Curve,
}

/// Attachment sequence block (matrix build #7, KSP-D07). The 4.2
/// binary block is four varints in the order (count, start, digits,
/// setup) — byte-adjudicated against the data-level oracle over the
/// Fuckstone corpus (135 attachments). The 4.3 JSON block carries
/// only {count, start}; digits/setup stay `None` there.
#[derive(Debug, Clone, PartialEq)]
pub struct SequenceData {
    pub count: u32,
    pub start: u32,
    pub digits: Option<u32>,
    pub setup: Option<u32>,
}

/// One physics sub-timeline (matrix build #7, KSP-D09): a named
/// property with its FULL key series. The pre-extension model kept
/// only each sub-timeline's first key.
#[derive(Debug, Clone)]
pub struct PhysicsTimeline {
    pub property: String,
    pub keys: Vec<Key1>,
}

#[derive(Debug, Clone)]
pub struct SequenceKey {
    pub time: f32,
    pub mode: String,
    pub index: i32,
    pub delay: f32,
}

#[derive(Debug, Clone)]
pub enum Vertices {
    Unweighted(Vec<f32>), // x,y per vertex
    /// per vertex: list of (bone index, bind x, bind y, weight)
    Weighted(Vec<Vec<(usize, f32, f32, f32)>>),
}

impl Vertices {
    pub fn count(&self) -> usize {
        match self {
            Vertices::Unweighted(v) => v.len() / 2,
            Vertices::Weighted(v) => v.len(),
        }
    }
    /// Float length of the deform-offset space. Per-vertex (count * 2)
    /// in 4.x. Legacy 3.6–3.8: a weighted mesh's deform keys are
    /// indexed in *influence* space — total influences * 2 (F-DEFORM-2,
    /// census-adjudicated on the staged specimens for 3.6/3.7: every
    /// legacy key window fits influence space exactly, while vertex
    /// space truncates 1,526 of 6,087 key floats across the 3 deform
    /// specimens; extended to 3.8.75 by the 2026-12-08 Clergy
    /// adjudication: every non-empty frame's offset + count lands
    /// exactly on the influence-space end across 176 frames).
    /// Unweighted meshes coincide in both spaces (one influence each).
    pub fn deform_floats(&self, legacy: bool) -> usize {
        match self {
            Vertices::Unweighted(v) => v.len(),
            Vertices::Weighted(v) => {
                if legacy {
                    v.iter().map(|i| i.len()).sum::<usize>() * 2
                } else {
                    v.len() * 2
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub enum Attachment {
    Region {
        path: Option<String>,
        x: f32,
        y: f32,
        scale_x: f32,
        scale_y: f32,
        rotation: f32,
        width: f32,
        height: f32,
        color: [f32; 4],
        /// Embedded sequence block: 4.3 JSON {count, start}
        /// (F-DEFORM-1); 4.2 binary (count, start, digits, setup)
        /// (matrix build #7, KSP-D07).
        sequence: Option<SequenceData>,
        /// Deviant-4.1 sequence NAME reference (reader-completion
        /// adjudication, 2026-12-08): the Elven-Watcher-family writer
        /// emits a sequence refstring after the region color (and,
        /// for linked meshes, before the width/height pair). Null in
        /// every corpus specimen; carried so no source data is
        /// dropped. None on every non-deviant path.
        seq_name: Option<String>,
    },
    Mesh {
        path: Option<String>,
        color: [f32; 4],
        uvs: Vec<f32>,
        triangles: Vec<u16>,
        vertices: Vertices,
        hull: usize,
        edges: Vec<u16>,
        width: f32,
        height: f32,
        /// Embedded sequence block: 4.3 JSON {count, start}
        /// (F-DEFORM-1); 4.2 binary (count, start, digits, setup)
        /// (matrix build #7, KSP-D07).
        sequence: Option<SequenceData>,
    },
    LinkedMesh {
        path: Option<String>,
        color: [f32; 4],
        skin: Option<String>,
        parent: String,
        deform: bool,
        width: f32,
        height: f32,
        /// Deviant-4.1 sequence NAME reference; see Region::seq_name.
        seq_name: Option<String>,
    },
    BoundingBox {
        vertex_count: usize,
        vertices: Vertices,
        color: [f32; 4],
    },
    Path {
        closed: bool,
        constant_speed: bool,
        vertex_count: usize,
        vertices: Vertices,
        lengths: Vec<f32>,
        color: [f32; 4],
    },
    Point {
        x: f32,
        y: f32,
        rotation: f32,
        color: [f32; 4],
    },
    Clipping {
        end_slot: usize,
        vertex_count: usize,
        vertices: Vertices,
        color: [f32; 4],
    },
}

impl Attachment {
    /// Float length of this attachment's deform-offset space (0 for
    /// attachments that carry no vertices). See Vertices::deform_floats.
    pub fn deform_floats(&self, legacy: bool) -> usize {
        match self {
            Attachment::Mesh { vertices, .. }
            | Attachment::BoundingBox { vertices, .. }
            | Attachment::Path { vertices, .. }
            | Attachment::Clipping { vertices, .. } => vertices.deform_floats(legacy),
            _ => 0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Skin {
    pub name: String,
    pub bones: Vec<usize>,
    pub ik: Vec<usize>,
    pub transform: Vec<usize>,
    pub path: Vec<usize>,
    pub physics: Vec<usize>,
    /// (slot index, placeholder name, actual name, attachment)
    pub attachments: Vec<(usize, String, String, Attachment)>,
}

impl Skin {
    pub fn find<'a>(&'a self, slot: usize, placeholder: &str) -> Option<&'a Attachment> {
        self.attachments
            .iter()
            .find(|(s, p, _, _)| *s == slot && p == placeholder)
            .map(|(_, _, _, a)| a)
    }
}

#[derive(Debug, Clone)]
pub struct EventData {
    pub name: String,
    pub int: i32,
    pub float: f32,
    pub string: Option<String>,
    pub audio: Option<String>,
    pub volume: f32,
    pub balance: f32,
}

#[derive(Debug, Clone)]
pub enum BoneTimeline {
    Rotate(Vec<Key1>),
    Translate(Vec<Key2>),
    Scale(Vec<Key2>),
    Shear(Vec<Key2>),
    TranslateX(Vec<Key1>),
    TranslateY(Vec<Key1>),
    ScaleX(Vec<Key1>),
    ScaleY(Vec<Key1>),
    ShearX(Vec<Key1>),
    ShearY(Vec<Key1>),
    Inherit(Vec<Key<u8>>),
}

#[derive(Debug, Clone)]
pub enum SlotTimeline {
    Attachment(Vec<(f32, Option<String>)>),
    Color(Vec<Key4>),
    TwoColor(Vec<Key<([f32; 4], [f32; 4])>>),
    Rgb(Vec<Key<[f32; 3]>>),
    Alpha(Vec<Key1>),
}

#[derive(Debug, Clone)]
pub struct IkKey {
    pub time: f32,
    pub mix: f32,
    pub softness: f32,
    pub bend_positive: bool,
    pub compress: bool,
    pub stretch: bool,
    pub curve: Curve,
}

#[derive(Debug, Clone)]
pub struct TransformKey {
    pub time: f32,
    pub rotate_mix: f32,
    pub translate_mix: f32,
    pub scale_mix: f32,
    pub shear_mix: f32,
    pub curve: Curve,
    /// 4.3 per-axis mixes (translate Y / scale Y); equal to the scalar
    /// mixes on non-4.3 paths.
    pub translate_mix_y: f32,
    pub scale_mix_y: f32,
}

impl TransformKey {
    pub fn new(
        time: f32,
        rotate_mix: f32,
        translate_mix: f32,
        scale_mix: f32,
        shear_mix: f32,
        curve: Curve,
    ) -> Self {
        TransformKey {
            time,
            rotate_mix,
            translate_mix,
            scale_mix,
            shear_mix,
            curve,
            translate_mix_y: translate_mix,
            scale_mix_y: scale_mix,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DeformKey {
    pub time: f32,
    pub offset: usize,
    pub vertices: Vec<f32>,
    pub curve: Curve,
}

#[derive(Debug, Clone, Default)]
pub struct Animation {
    pub name: String,
    pub bones: BTreeMap<usize, Vec<BoneTimeline>>,
    pub slots: BTreeMap<usize, Vec<SlotTimeline>>,
    pub ik: Vec<(usize, Vec<IkKey>)>,
    pub transform: Vec<(usize, Vec<TransformKey>)>,
    /// (constraint index, kind 0=position 1=spacing 2=mix, keys as (time, a, b, curve))
    pub path: Vec<(usize, u8, Vec<(f32, f32, f32, Curve)>)>,
    /// physics constraint timelines: (constraint index, sub-timelines
    /// with full key series) — matrix build #7, KSP-D09
    pub physics: Vec<(usize, Vec<PhysicsTimeline>)>,
    /// 4.3 slider timelines: (constraint index, keys)
    pub slider: Vec<(usize, Vec<SliderKey>)>,
    /// 4.3 sequence timelines: (skin index, slot index, placeholder, keys)
    pub sequences: Vec<(usize, usize, String, Vec<SequenceKey>)>,
    /// (skin index, slot index, attachment placeholder, keys)
    pub deform: Vec<(usize, usize, String, Vec<DeformKey>)>,
    /// (time, changes as (slot index, offset))
    pub draw_order: Vec<(f32, Vec<(usize, i32)>)>,
    /// (time, event index, int, float, string)
    pub events: Vec<(f32, usize, i32, f32, Option<String>)>,
}

impl Animation {
    pub fn duration(&self) -> f32 {
        let mut d: f32 = 0.0;
        fn upd<T>(d: &mut f32, keys: &[Key<T>]) {
            if let Some(k) = keys.last() {
                if k.time > *d {
                    *d = k.time;
                }
            }
        }
        for tls in self.bones.values() {
            for tl in tls {
                match tl {
                    BoneTimeline::Rotate(k) => upd(&mut d, k),
                    BoneTimeline::Translate(k) => upd(&mut d, k),
                    BoneTimeline::Scale(k) => upd(&mut d, k),
                    BoneTimeline::Shear(k) => upd(&mut d, k),
                    BoneTimeline::TranslateX(k) => upd(&mut d, k),
                    BoneTimeline::TranslateY(k) => upd(&mut d, k),
                    BoneTimeline::ScaleX(k) => upd(&mut d, k),
                    BoneTimeline::ScaleY(k) => upd(&mut d, k),
                    BoneTimeline::ShearX(k) => upd(&mut d, k),
                    BoneTimeline::ShearY(k) => upd(&mut d, k),
                    BoneTimeline::Inherit(k) => upd(&mut d, k),
                }
            }
        }
        for tls in self.slots.values() {
            for tl in tls {
                match tl {
                    SlotTimeline::Attachment(k) => {
                        if let Some((t, _)) = k.last() {
                            d = d.max(*t);
                        }
                    }
                    SlotTimeline::Color(k) => upd(&mut d, k),
                    SlotTimeline::TwoColor(k) => upd(&mut d, k),
                    SlotTimeline::Rgb(k) => upd(&mut d, k),
                    SlotTimeline::Alpha(k) => upd(&mut d, k),
                }
            }
        }
        for (_, k) in &self.ik {
            if let Some(x) = k.last() {
                d = d.max(x.time);
            }
        }
        for (_, k) in &self.transform {
            if let Some(x) = k.last() {
                d = d.max(x.time);
            }
        }
        for (_, _, k) in &self.path {
            if let Some((t, _, _, _)) = k.last() {
                d = d.max(*t);
            }
        }
        for (_, tls) in &self.physics {
            for tl in tls {
                if let Some(x) = tl.keys.last() {
                    d = d.max(x.time);
                }
            }
        }
        for (_, _, _, k) in &self.deform {
            if let Some(x) = k.last() {
                d = d.max(x.time);
            }
        }
        for (_, k) in &self.slider {
            if let Some(x) = k.last() {
                d = d.max(x.time);
            }
        }
        for (_, _, _, k) in &self.sequences {
            if let Some(x) = k.last() {
                d = d.max(x.time);
            }
        }
        for (t, _) in &self.draw_order {
            d = d.max(*t);
        }
        for (t, ..) in &self.events {
            d = d.max(*t);
        }
        d
    }
}

#[derive(Debug, Clone)]
pub struct SkeletonData {
    pub version: String,
    pub hash: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub fps: f32,
    pub reference_scale: f32,
    pub bones: Vec<BoneData>,
    pub slots: Vec<SlotData>,
    pub ik: Vec<IkData>,
    pub transform: Vec<TransformData>,
    pub path: Vec<PathData>,
    pub physics: Vec<PhysicsData>,
    pub slider: Vec<SliderData>,
    /// skins[0] is always the default skin
    pub skins: Vec<Skin>,
    pub events: Vec<EventData>,
    pub animations: Vec<Animation>,
}

impl SkeletonData {
    pub fn bone_index(&self, name: &str) -> Option<usize> {
        self.bones.iter().position(|b| b.name == name)
    }
    pub fn slot_index(&self, name: &str) -> Option<usize> {
        self.slots.iter().position(|s| s.name == name)
    }
    pub fn skin_index(&self, name: &str) -> usize {
        self.skins.iter().position(|s| s.name == name).unwrap_or(0)
    }
    pub fn major_minor(&self) -> (u32, u32) {
        let mut it = self.version.split('.');
        let maj = it.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let min = it.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        (maj, min)
    }
}
