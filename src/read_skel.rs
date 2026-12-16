//! Clean-room Spine binary (.skel) reader for versions 3.8, 4.1, 4.2.
//! Layout facts: Esoteric's published binary-format documentation
//! (ADAPTATION-REGISTER R1) + version deltas verified against corpus
//! payload bytes (a parse must consume the file exactly; see VERDICT.md).
//! No Esoteric runtime code was consulted.

use crate::model::*;

/// Cap preallocation hints from untrusted counts: a corrupt count must
/// produce a named refusal downstream, never an allocation panic.
fn cap(n: usize) -> usize {
    n.min(1_000_000)
}

pub struct Reader<'a> {
    data: &'a [u8],
    pub pos: usize,
    ctx: String,
    /// 4.x writers store a curve on the last key too (see curve()).
    pub curve_on_last: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ver {
    V38,
    V41,
    V42,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Reader {
            data,
            pos: 0,
            ctx: "header".into(),
            curve_on_last: false,
        }
    }
    pub fn set_ctx(&mut self, ctx: &str) {
        if std::env::var_os("SPN_DEBUG").is_some() {
            eprintln!("SPN-DEBUG: section '{}' at offset {}", ctx, self.pos);
        }
        self.ctx = ctx.to_string();
    }
    pub fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }
    fn byte(&mut self) -> Result<u8, String> {
        if self.pos >= self.data.len() {
            return Err(format!("SPN-READ-EOF: {} at offset {}", self.ctx, self.pos));
        }
        let b = self.data[self.pos];
        self.pos += 1;
        Ok(b)
    }
    pub fn boolean(&mut self) -> Result<bool, String> {
        Ok(self.byte()? != 0)
    }
    pub fn byte_i8(&mut self) -> Result<i8, String> {
        Ok(self.byte()? as i8)
    }
    pub fn short(&mut self) -> Result<u16, String> {
        let hi = self.byte()? as u16;
        let lo = self.byte()? as u16;
        Ok((hi << 8) | lo)
    }
    pub fn int(&mut self) -> Result<i32, String> {
        let mut v: i32 = 0;
        for _ in 0..4 {
            v = (v << 8) | self.byte()? as i32;
        }
        Ok(v)
    }
    pub fn float(&mut self) -> Result<f32, String> {
        Ok(f32::from_bits(self.int()? as u32))
    }
    /// varint+ (optimizePositive = true)
    pub fn varint_pos(&mut self) -> Result<u32, String> {
        let mut b = self.byte()? as u32;
        let mut value = b & 0x7F;
        if b & 0x80 != 0 {
            b = self.byte()? as u32;
            value |= (b & 0x7F) << 7;
            if b & 0x80 != 0 {
                b = self.byte()? as u32;
                value |= (b & 0x7F) << 14;
                if b & 0x80 != 0 {
                    b = self.byte()? as u32;
                    value |= (b & 0x7F) << 21;
                    if b & 0x80 != 0 {
                        value |= (self.byte()? as u32 & 0x7F) << 28;
                    }
                }
            }
        }
        Ok(value)
    }
    /// varint- (zigzag)
    pub fn varint_signed(&mut self) -> Result<i32, String> {
        let v = self.varint_pos()? as i32;
        Ok((v >> 1) ^ -(v & 1))
    }
    /// Plain varint read as a signed 32-bit value (Spine's
    /// `readInt(true)` / optimizePositive form): the unsigned varint's
    /// bit pattern IS the i32 — positive values are small varints,
    /// negative values are 5-byte two's-complement varints. Draw-order
    /// offsets are stored this way (byte-adjudicated against the
    /// SkelToJson oracle over all 356 Fuckstone draw-order keys,
    /// EMIT-CURE.md); event ints are NOT — they are zigzag
    /// (`varint_signed`, oracle-verified 219 defs + 919 keys).
    pub fn varint_plain_i32(&mut self) -> Result<i32, String> {
        Ok(self.varint_pos()? as i32)
    }
    pub fn string(&mut self) -> Result<Option<String>, String> {
        let count = self.varint_pos()? as usize;
        if count == 0 {
            return Ok(None);
        }
        let n = count - 1;
        if self.pos + n > self.data.len() {
            return Err(format!(
                "SPN-READ-EOF: string in {} at offset {}",
                self.ctx, self.pos
            ));
        }
        let s = String::from_utf8_lossy(&self.data[self.pos..self.pos + n]).into_owned();
        self.pos += n;
        Ok(Some(s))
    }
    pub fn string_req(&mut self) -> Result<String, String> {
        Ok(self.string()?.unwrap_or_default())
    }
    pub fn color(&mut self) -> Result<[f32; 4], String> {
        let rgba = self.int()? as u32;
        Ok([
            ((rgba >> 24) & 0xFF) as f32 / 255.0,
            ((rgba >> 16) & 0xFF) as f32 / 255.0,
            ((rgba >> 8) & 0xFF) as f32 / 255.0,
            (rgba & 0xFF) as f32 / 255.0,
        ])
    }
    fn count(&mut self, what: &str) -> Result<usize, String> {
        let n = self.varint_pos()? as usize;
        if n > 1_000_000 {
            return Err(format!(
                "SPN-READ-COUNT: implausible {what} count {n} in {} at offset {}",
                self.ctx, self.pos
            ));
        }
        Ok(n)
    }
    fn curve(&mut self, last: bool) -> Result<Curve, String> {
        // 4.x writers store a curve for EVERY key, including the last
        // (byte-verified on CG_01 bone timelines: the last key carries
        // a bezier whose control values are inert padding). 3.8 omits
        // the last key's curve (109 Clergy files parse EOF-exact).
        if last && !self.curve_on_last {
            return Ok(Curve::Linear);
        }
        match self.byte()? {
            0 => Ok(Curve::Stepped),
            1 => Ok(Curve::Linear),
            2 => Ok(Curve::Bezier([
                self.float()?,
                self.float()?,
                self.float()?,
                self.float()?,
            ])),
            t => Err(format!(
                "SPN-READ-CURVE: unknown curve type {t} in {} at offset {}",
                self.ctx, self.pos
            )),
        }
    }
}

struct Ctx {
    ver: Ver,
    nonessential: bool,
    strings: Vec<String>,
}

impl Ctx {
    fn ref_string(&self, r: &mut Reader) -> Result<Option<String>, String> {
        let idx = r.varint_pos()? as usize;
        if idx == 0 {
            return Ok(None);
        }
        self.strings.get(idx - 1).cloned().map(Some).ok_or_else(|| {
            format!(
                "SPN-READ-REFSTRING: index {idx} out of {} strings",
                self.strings.len()
            )
        })
    }
}

pub fn read_skel(data: &[u8]) -> Result<SkeletonData, String> {
    let mut r = Reader::new(data);
    // --- header ---
    // Version sniffing: 3.8 starts with a string hash; 4.1/4.2 with an 8-byte hash.
    // We try the 4.x layout first if the version string parses at offset 9.
    let (hash, version) = sniff_header(&mut r)?;
    let ver = match version.split('.').collect::<Vec<_>>().as_slice() {
        ["3", "8", ..] => Ver::V38,
        ["4", "1", ..] | ["4", "0", ..] => Ver::V41,
        ["4", "2", ..] => Ver::V42,
        // 4.3 binary: refused with the cause named (reader-completion
        // adjudication, 2026-12-08). The 4.3 JSON reader IS supported
        // (44/44 Esoteric specimens), and the JSON specimens pin the
        // 4.3 schema deltas — constraints relocated into a unified
        // typed root `constraints` list and deform timelines under
        // animations.<anim>.attachments — but the 4.3 BINARY section
        // layout carrying those deltas has not been byte-adjudicated
        // against the specimens in this tree, so a binary read is not
        // attempted. Narrowing path: adjudicate the binary layout
        // against the 44 specimen .skel/.json pairs (the JSON reader
        // is the independent-read oracle), then add a Ver::V43 arm.
        ["4", "3", ..] => return Err(format!(
            "SPN-READ-VERSION-43BINARY: Spine {version} binary (.skel) refused: the 4.3 binary grammar is not implemented in this reader (4.3 relocates constraints into a unified typed root list and deform under animation attachments; its binary section layout is unadjudicated); the 4.3 JSON reader is supported — use this skeleton's JSON export"
        )),
        _ => return Err(format!("SPN-READ-VERSION: unsupported Spine version {version}")),
    };
    // Curve-on-last-key is byte-proven for 4.1 only. 4.2 animations do
    // not use curve() at all: they follow the adjudicated H2 scheme in
    // read_animation_v42 (deferred curves, 4.2 type-byte mapping).
    r.curve_on_last = ver == Ver::V41;
    let x = r.float()?;
    let y = r.float()?;
    let width = r.float()?;
    let height = r.float()?;
    // 4.2 header carries referenceScale after the bounds, before the
    // nonessential flag (byte-verified on Fuckstone 4.2.32 payloads:
    // 100.0 default, followed by nonessential=1, fps=30.0, "./images/").
    let reference_scale = if ver == Ver::V42 { r.float()? } else { 1.0 };
    let nonessential = r.boolean()?;
    let mut fps = 30.0f32;
    if nonessential {
        fps = r.float()?;
        let _images = r.string()?;
        let _audio = r.string()?;
    }
    let mut ctx = Ctx {
        ver,
        nonessential,
        strings: Vec::new(),
    };
    // --- shared strings ---
    r.set_ctx("strings");
    let scount = r.count("string")?;
    for _ in 0..scount {
        ctx.strings.push(r.string_req()?);
    }
    // --- bones ---
    r.set_ctx("bones");
    let bcount = r.count("bone")?;
    let mut bones = Vec::with_capacity(cap(bcount));
    for i in 0..bcount {
        let name = r.string_req()?;
        if std::env::var_os("SPN_DEBUG").is_some() && i < 8 {
            eprintln!("SPN-DEBUG: bone {} {:?} at offset {}", i, name, r.pos);
        }
        let parent = if i == 0 {
            None
        } else {
            let p = r.varint_pos()? as usize;
            if p == 0 {
                None
            } else {
                Some(p - 1)
            }
        };
        let rotation = r.float()?;
        let bx = r.float()?;
        let by = r.float()?;
        let scale_x = r.float()?;
        let scale_y = r.float()?;
        let shear_x = r.float()?;
        let shear_y = r.float()?;
        let length = r.float()?;
        let transform_mode = r.byte()?;
        let skin_required = r.boolean()?;
        if nonessential {
            let _ = r.int()?; // bone color
        }
        if ver == Ver::V42 {
            // 4.2 bone trailer: an icon name (inline string, nullable)
            // followed by one bool (0x01 in every sample; semantics
            // unassigned). Byte-verified on Arena_manager: the first
            // icon-bearing bone (Sosok_L, icon "diamondB") is exactly
            // where a bool+varint trailer desyncs, and icon+bool keeps
            // every subsequent bone boundary exact.
            let _icon = r.string()?;
            let _ = r.boolean()?;
        }
        bones.push(BoneData {
            name,
            parent,
            length,
            x: bx,
            y: by,
            rotation,
            scale_x,
            scale_y,
            shear_x,
            shear_y,
            transform_mode,
            skin_required,
        });
    }
    // --- slots ---
    r.set_ctx("slots");
    let slcount = r.count("slot")?;
    let mut slots = Vec::with_capacity(cap(slcount));
    for _ in 0..slcount {
        let name = r.string_req()?;
        let bone = r.varint_pos()? as usize;
        let color = r.color()?;
        let dark_raw = r.int()?;
        let dark = if dark_raw == -1 {
            None
        } else {
            let u = dark_raw as u32;
            Some([
                ((u >> 16) & 0xFF) as f32 / 255.0,
                ((u >> 8) & 0xFF) as f32 / 255.0,
                (u & 0xFF) as f32 / 255.0,
                1.0,
            ])
        };
        let attachment = ctx.ref_string(&mut r)?;
        let blend = r.byte()?;
        if ver == Ver::V42 {
            // 4.2 slot trailer: one bool after the blend mode (0x01 in
            // every Fuckstone sample; byte-adjudicated 2026-12-07 in
            // FUCKSTONE-DELTA.md: with this byte consumed, all 48
            // Arena_manager slots decode sanely — valid bone indices,
            // colours ffffffff/-1, in-range attachment refs, blend
            // 0/1 — and the IK section lands exactly. Without it the
            // first slot desyncs and every Fuckstone file refuses in
            // slots. Position is blend-then-bool: the alternative
            // order would make every slot's blend 1. Semantics
            // unassigned in the model (read and dropped), consistent
            // with a visibility flag (the 4.2 bone trailer bool has
            // the same always-0x01 profile).
            let _ = r.boolean()?;
        }
        slots.push(SlotData {
            name,
            bone,
            color,
            dark,
            attachment,
            blend,
        });
    }
    // --- IK constraints ---
    r.set_ctx("ik");
    let ikcount = r.count("ik constraint")?;
    let mut iks = Vec::with_capacity(cap(ikcount));
    for _ in 0..ikcount {
        let name = r.string_req()?;
        let order = r.varint_pos()?;
        if ver == Ver::V42 {
            // 4.2 IK layout (byte-adjudicated on Fuckstone payloads,
            // FUCKSTONE-DELTA.md §3a): no skinRequired byte and no
            // mix/softness floats in the pre-4.2 positions. After the
            // target there is one flags byte — 0x01 skinRequired,
            // 0x02 bendPositive, 0x04 compress, 0x08 stretch
            // (0x10 uniform and 0x20 unassigned; 0x20 is set in every
            // corpus sample) — and a softness float iff flags & 0x80.
            // No mix field is stored in any of the 393 corpus IKs
            // (oracle cross-check); mix defaults to 1.
            let nb = r.count("ik bone")?;
            let mut bs = Vec::with_capacity(cap(nb));
            for _ in 0..nb {
                bs.push(r.varint_pos()? as usize);
            }
            let target = r.varint_pos()? as usize;
            let flags = r.byte()?;
            let softness = if flags & 0x80 != 0 { r.float()? } else { 0.0 };
            iks.push(IkData {
                name,
                order,
                skin_required: flags & 0x01 != 0,
                bones: bs,
                target,
                mix: 1.0,
                softness,
                bend_positive: flags & 0x02 != 0,
                compress: flags & 0x04 != 0,
                stretch: flags & 0x08 != 0,
                uniform: flags & 0x10 != 0,
            });
            continue;
        }
        // skinRequired + softness are present in 3.8.75 too (byte-verified on
        // Clergy payloads: full 4.x IK layout parses with all values sane).
        let skin_required = r.boolean()?;
        let nb = r.count("ik bone")?;
        let mut bs = Vec::with_capacity(cap(nb));
        for _ in 0..nb {
            bs.push(r.varint_pos()? as usize);
        }
        let target = r.varint_pos()? as usize;
        let mix = r.float()?;
        let softness = r.float()?;
        let bend = r.byte_i8()?;
        let compress = r.boolean()?;
        let stretch = r.boolean()?;
        let uniform = r.boolean()?;
        iks.push(IkData {
            name,
            order,
            skin_required,
            bones: bs,
            target,
            mix,
            softness,
            bend_positive: bend > 0,
            compress,
            stretch,
            uniform,
        });
    }
    // --- transform constraints ---
    r.set_ctx("transform constraints");
    let tccount = r.count("transform constraint")?;
    let mut tcs = Vec::with_capacity(cap(tccount));
    for _ in 0..tccount {
        let name = r.string_req()?;
        let order = r.varint_pos()?;
        if ver == Ver::V42 {
            // 4.2 transform constraints (byte-adjudicated, FUCKSTONE-
            // DELTA.md §3b): boneCount + bones + target, then maskA
            // (0x01 skinRequired with no float; float bits in field
            // order 0x08 rotation, 0x10 x, 0x20 y, 0x40 scaleX,
            // 0x80 scaleY), then maskB (float bits in field order
            // 0x01 shearY, 0x02 mixRotate, 0x04 mixX, 0x08 mixY,
            // 0x10 mixScaleX, 0x20 mixScaleY, 0x40 mixShearY).
            // Absent fields take defaults (offsets 0, scale offsets
            // 0, mixes 1 in this model's four-mix compression: the
            // 4.2 six-mix form is mapped rotate<-mixRotate,
            // translate<-mixX, scale<-mixScaleX, shear<-mixShearY;
            // mixY/mixScaleY are consumed and dropped, the same
            // compression the JSON reader applies to 4.2).
            let nb = r.count("transform bone")?;
            let mut bs = Vec::with_capacity(cap(nb));
            for _ in 0..nb {
                bs.push(r.varint_pos()? as usize);
            }
            let bone = *bs.first().unwrap_or(&0);
            let target = r.varint_pos()? as usize;
            let mask_a = r.byte()?;
            let mut get = |r: &mut Reader, bit: u8| -> Result<f32, String> {
                if mask_a & bit != 0 {
                    r.float()
                } else {
                    Ok(0.0)
                }
            };
            let offset_rotation = get(&mut r, 0x08)?;
            let offset_x = get(&mut r, 0x10)?;
            let offset_y = get(&mut r, 0x20)?;
            let offset_scale_x = get(&mut r, 0x40)?;
            let offset_scale_y = get(&mut r, 0x80)?;
            let mask_b = r.byte()?;
            let mut getb = |r: &mut Reader, bit: u8| -> Result<Option<f32>, String> {
                if mask_b & bit != 0 {
                    Ok(Some(r.float()?))
                } else {
                    Ok(None)
                }
            };
            let offset_shear_y = getb(&mut r, 0x01)?.unwrap_or(0.0);
            let rotate_mix = getb(&mut r, 0x02)?.unwrap_or(1.0);
            let translate_mix = getb(&mut r, 0x04)?.unwrap_or(1.0);
            let _mix_y = getb(&mut r, 0x08)?;
            let scale_mix = getb(&mut r, 0x10)?.unwrap_or(1.0);
            let _mix_scale_y = getb(&mut r, 0x20)?;
            let shear_mix = getb(&mut r, 0x40)?.unwrap_or(1.0);
            tcs.push(TransformData {
                name,
                order,
                skin_required: mask_a & 0x01 != 0,
                bone,
                target,
                local: false,
                relative: false,
                offset_rotation,
                offset_x,
                offset_y,
                offset_scale_x,
                offset_scale_y,
                offset_shear_y,
                rotate_mix,
                translate_mix,
                scale_mix,
                shear_mix,
                translate_mix_y: translate_mix,
                scale_mix_y: scale_mix,
                local_source: false,
                local_target: false,
                properties_json: None,
            });
            continue;
        }
        let skin_required = r.boolean()?;
        // Byte-verified on Elf_Queen (4.1.21): after skinRequired there is a
        // bone count varint (always 1), then bone, target, local, relative,
        // then TWELVE floats (the documented 6 offsets + 4 mixes, plus two
        // trailing floats whose semantics are unassigned — read and dropped;
        // see VERDICT.md caveat on transform-constraint field semantics).
        let _bone_count = r.varint_pos()?;
        let bone = r.varint_pos()? as usize;
        let target = r.varint_pos()? as usize;
        let (local, relative) = (r.boolean()?, r.boolean()?);
        let offset_rotation = r.float()?;
        let offset_x = r.float()?;
        let offset_y = r.float()?;
        let offset_scale_x = r.float()?;
        let offset_scale_y = r.float()?;
        let offset_shear_y = r.float()?;
        let rotate_mix = r.float()?;
        let translate_mix = r.float()?;
        let scale_mix = r.float()?;
        let shear_mix = r.float()?;
        let _extra_a = r.float()?;
        let _extra_b = r.float()?;
        tcs.push(TransformData {
            name,
            order,
            skin_required,
            bone,
            target,
            local,
            relative,
            offset_rotation,
            offset_x,
            offset_y,
            offset_scale_x,
            offset_scale_y,
            offset_shear_y,
            rotate_mix,
            translate_mix,
            scale_mix,
            shear_mix,
            translate_mix_y: translate_mix,
            scale_mix_y: scale_mix,
            local_source: local,
            local_target: false,
            properties_json: None,
        });
    }
    // --- path constraints ---
    r.set_ctx("path constraints");
    let pccount = r.count("path constraint")?;
    let mut pcs = Vec::with_capacity(cap(pccount));
    for _ in 0..pccount {
        let name = r.string_req()?;
        let order = r.varint_pos()?;
        if ver == Ver::V42 {
            // 4.2 path constraints (byte-adjudicated, FUCKSTONE-
            // DELTA.md §3d): skinRequired byte, boneCount + bones,
            // target slot, then one packed mode byte (0x01 =
            // positionMode percent; 0x10 = rotateMode chainScale in
            // the samples; bits 2-3 spacingMode, bits 4-6
            // rotateMode), an offsetRotation float iff the byte has
            // 0x80 set, then five unconditional floats: position,
            // spacing, mixRotate, mixX, mixY (mixY consumed and
            // dropped — the model carries one translate mix, as in
            // the JSON reader).
            let skin_required = r.boolean()?;
            let nb = r.count("path bone")?;
            let mut bs = Vec::with_capacity(cap(nb));
            for _ in 0..nb {
                bs.push(r.varint_pos()? as usize);
            }
            let target_slot = r.varint_pos()? as usize;
            let modes = r.byte()?;
            let offset_rotation = if modes & 0x80 != 0 { r.float()? } else { 0.0 };
            let position = r.float()?;
            let spacing = r.float()?;
            let rotate_mix = r.float()?;
            let translate_mix = r.float()?;
            let _mix_y = r.float()?;
            pcs.push(PathData {
                name,
                order,
                skin_required,
                bones: bs,
                target_slot,
                position_mode: modes & 0x03,
                spacing_mode: (modes >> 2) & 0x03,
                rotate_mode: (modes >> 4) & 0x07,
                offset_rotation,
                position,
                spacing,
                rotate_mix,
                translate_mix,
            });
            continue;
        }
        let skin_required = r.boolean()?;
        let nb = r.count("path bone")?;
        let mut bs = Vec::with_capacity(cap(nb));
        for _ in 0..nb {
            bs.push(r.varint_pos()? as usize);
        }
        let target_slot = r.varint_pos()? as usize;
        let position_mode = r.byte()?;
        let spacing_mode = r.byte()?;
        let rotate_mode = r.byte()?;
        let offset_rotation = r.float()?;
        let position = r.float()?;
        let spacing = r.float()?;
        let rotate_mix = r.float()?;
        let translate_mix = r.float()?;
        pcs.push(PathData {
            name,
            order,
            skin_required,
            bones: bs,
            target_slot,
            position_mode,
            spacing_mode,
            rotate_mode,
            offset_rotation,
            position,
            spacing,
            rotate_mix,
            translate_mix,
        });
    }
    // --- physics constraints (4.2) ---
    let mut physics = Vec::new();
    if ver == Ver::V42 {
        r.set_ctx("physics constraints");
        let phcount = r.count("physics constraint")?;
        for _ in 0..phcount {
            let name = r.string_req()?;
            let order = r.varint_pos()?;
            let bone = r.varint_pos()? as usize;
            // 4.2 physics body (byte-adjudicated, FUCKSTONE-DELTA.md
            // §3e): three presence masks with float groups — mask1
            // (0x01 skinRequired, no float; floats in field order
            // 0x02 x, 0x04 y, 0x08 rotate, 0x10 scaleX, 0x20 shearX,
            // 0x40 scaleY; 0x80 flags a massInverse float inside
            // group 2), mask2 (floats in field order 0x04 inertia,
            // 0x08 strength, 0x10 damping, then the massInverse
            // float if mask1 & 0x80, then wind + gravity floats if
            // 0x20), mask3 (a mix float iff 0x80). Matrix build #7
            // (KSP-D09): the body is now CARRIED into PhysicsData —
            // absent mask bit = None, never a default substitution.
            let mut pd = PhysicsData::basic(name, order, bone);
            let mask1 = r.byte()?;
            pd.skin_required = mask1 & 0x01 != 0;
            if mask1 & 0x02 != 0 {
                pd.x = Some(r.float()?);
            }
            if mask1 & 0x04 != 0 {
                pd.y = Some(r.float()?);
            }
            if mask1 & 0x08 != 0 {
                pd.rotate = Some(r.float()?);
            }
            if mask1 & 0x10 != 0 {
                pd.scale_x = Some(r.float()?);
            }
            if mask1 & 0x20 != 0 {
                pd.shear_x = Some(r.float()?);
            }
            if mask1 & 0x40 != 0 {
                pd.scale_y = Some(r.float()?);
            }
            let mask2 = r.byte()?;
            if mask2 & 0x04 != 0 {
                pd.inertia = Some(r.float()?);
            }
            if mask2 & 0x08 != 0 {
                pd.strength = Some(r.float()?);
            }
            if mask2 & 0x10 != 0 {
                pd.damping = Some(r.float()?);
            }
            if mask1 & 0x80 != 0 {
                pd.mass_inverse = Some(r.float()?);
            }
            if mask2 & 0x20 != 0 {
                pd.wind = Some(r.float()?);
                pd.gravity = Some(r.float()?);
            }
            let mask3 = r.byte()?;
            if mask3 & 0x80 != 0 {
                pd.mix = Some(r.float()?);
            }
            physics.push(pd);
        }
    }
    // --- skins / events / animations, with the deviant-4.1 skin retry ---
    // Reader-completion adjudication (2026-12-08): the deviant-4.1
    // writer family also deviates in the SKIN grammar — a sequence
    // refstring after each region color and before each linked mesh's
    // width/height (see read_attachment). The deviation can
    // mis-consume SILENTLY: a region's extra refstring shifts every
    // later section while the skin's own counts still parse (CG_10's
    // stock failure surfaces in events, not skins). The retry
    // therefore wraps the whole tail: try stock; on any failure,
    // rewind to the skins start and retry with the deviant skin
    // grammar; if both fail, the error names the skin grammar.
    let skins_start = r.pos;
    let read_tail = |r: &mut Reader,
                     deviant_skin: bool|
     -> Result<(Vec<Skin>, Vec<EventData>, Vec<Animation>), String> {
        r.set_ctx("default skin");
        let mut skins = Vec::new();
        let default_skin = if ver == Ver::V42 {
            read_skin_attachments_v42(&mut *r, &ctx, "default")?
        } else {
            read_skin_attachments(&mut *r, &ctx, "default", deviant_skin)?
        };
        skins.push(default_skin);
        r.set_ctx("skins");
        let skcount = r.count("skin")?;
        for _ in 0..skcount {
            // 4.2 named skins carry an INLINE name string followed by a
            // 4-byte color (0xfe9e4fff in every corpus sample; semantics
            // unassigned, consumed and dropped) — byte-adjudicated,
            // FUCKSTONE-DELTA.md §3f. Pre-4.2 names are refstrings.
            let name = if ver == Ver::V42 {
                let n = r.string_req()?;
                let _skin_color = r.color()?;
                n
            } else {
                ctx.ref_string(&mut *r)?.unwrap_or_default()
            };
            let mut skin = Skin {
                name,
                bones: vec![],
                ik: vec![],
                transform: vec![],
                path: vec![],
                physics: vec![],
                attachments: vec![],
            };
            if ver != Ver::V38 {
                let nb = r.count("skin bone")?;
                for _ in 0..nb {
                    skin.bones.push(r.varint_pos()? as usize);
                }
                let ni = r.count("skin ik")?;
                for _ in 0..ni {
                    skin.ik.push(r.varint_pos()? as usize);
                }
                let nt = r.count("skin transform")?;
                for _ in 0..nt {
                    skin.transform.push(r.varint_pos()? as usize);
                }
                let np = r.count("skin path")?;
                for _ in 0..np {
                    skin.path.push(r.varint_pos()? as usize);
                }
                if ver == Ver::V42 {
                    let nph = r.count("skin physics")?;
                    for _ in 0..nph {
                        skin.physics.push(r.varint_pos()? as usize);
                    }
                }
            }
            let filled = if ver == Ver::V42 {
                read_skin_attachments_v42(&mut *r, &ctx, &skin.name.clone())?
            } else {
                read_skin_attachments(&mut *r, &ctx, &skin.name.clone(), deviant_skin)?
            };
            skin.attachments = filled.attachments;
            skins.push(skin);
        }
        if ver == Ver::V42 {
            // 4.2 linked meshes reference their parent skin by INDEX
            // (stored above with a \u{1} marker); resolve to names now
            // that every skin is known.
            let names: Vec<String> = skins.iter().map(|s| s.name.clone()).collect();
            for skin in skins.iter_mut() {
                for (_, _, _, att) in skin.attachments.iter_mut() {
                    if let Attachment::LinkedMesh { skin: s, .. } = att {
                        if let Some(m) = s.as_ref().and_then(|v| v.strip_prefix('\u{1}')) {
                            if let Ok(idx) = m.parse::<usize>() {
                                *s = names.get(idx).cloned();
                            }
                        }
                    }
                }
            }
        }
        // --- events ---
        r.set_ctx("events");
        let evcount = r.count("event")?;
        let mut events = Vec::with_capacity(cap(evcount));
        for _ in 0..evcount {
            // 4.2 event names are INLINE strings, not refstrings
            // (byte-adjudicated on Kamado_6: count 6, then a length-
            // prefixed "final_moves" that is not in the string table).
            // The remaining fields match the pre-4.2 layout.
            let name = if ver == Ver::V42 {
                r.string_req()?
            } else {
                ctx.ref_string(&mut *r)?.unwrap_or_default()
            };
            let int = r.varint_signed()?;
            let float = r.float()?;
            let string = r.string()?;
            let audio = r.string()?;
            let (volume, balance) = if audio.is_some() {
                (r.float()?, r.float()?)
            } else {
                (1.0, 0.0)
            };
            events.push(EventData {
                name,
                int,
                float,
                string,
                audio,
                volume,
                balance,
            });
        }
        let mut skel = SkeletonData {
            version: version.clone(),
            hash: hash.clone(),
            x,
            y,
            width,
            height,
            fps,
            reference_scale,
            bones: bones.clone(),
            slots: slots.clone(),
            ik: iks.clone(),
            transform: tcs.clone(),
            path: pcs.clone(),
            physics: physics.clone(),
            slider: Vec::new(),
            skins,
            events,
            animations: Vec::new(),
        };
        // --- animations ---
        r.set_ctx("animations");
        let acount = r.count("animation")?;
        if ver == Ver::V41 {
            // 4.1 binary: the corpus writers are the deviant family
            // (read_animation_deviant41). Try deviant for the whole
            // animation list; on any failure rewind and try the stock
            // layout; if both fail, report the deviant error (the
            // corpus-proven family) so the refusal names the right
            // grammar.
            let save = r.pos;
            let mut anims: Vec<Animation> = Vec::new();
            let mut dev_err: Option<String> = None;
            for _ in 0..acount {
                match read_animation_deviant41(&mut *r, &ctx, &skel) {
                    Ok(a) => anims.push(a),
                    Err(e) => {
                        dev_err = Some(e);
                        break;
                    }
                }
            }
            if dev_err.is_none() && r.pos != data.len() {
                dev_err =
                    Some(format!(
                    "SPN-READ-TRAILING: deviant parse left {} unconsumed bytes at offset {} of {}",
                    data.len() - r.pos, r.pos, data.len()
                ));
            }
            if dev_err.is_none() {
                skel.animations = anims;
            } else {
                r.pos = save;
                let mut stock_err: Option<String> = None;
                let mut anims2: Vec<Animation> = Vec::new();
                for _ in 0..acount {
                    match read_animation(&mut *r, &ctx, &skel) {
                        Ok(a) => anims2.push(a),
                        Err(e) => {
                            stock_err = Some(e);
                            break;
                        }
                    }
                }
                if stock_err.is_none() && r.pos == data.len() {
                    skel.animations = anims2;
                } else {
                    return Err(dev_err.unwrap());
                }
            }
        } else {
            for _ in 0..acount {
                let anim = if ver == Ver::V42 {
                    read_animation_v42(&mut *r, &ctx, &skel)?
                } else {
                    read_animation(&mut *r, &ctx, &skel)?
                };
                skel.animations.push(anim);
            }
        }
        if r.pos != data.len() {
            return Err(format!(
                "SPN-READ-TRAILING: {} unconsumed bytes at offset {} of {}",
                data.len() - r.pos,
                r.pos,
                data.len()
            ));
        }
        Ok((skel.skins, skel.events, skel.animations))
    };
    let (skins, events, animations) = match read_tail(&mut r, false) {
        Ok(t) => t,
        Err(stock_err) => {
            if ver != Ver::V41 {
                return Err(stock_err);
            }
            r.pos = skins_start;
            match read_tail(&mut r, true) {
                Ok(t) => t,
                Err(dev_err) => {
                    return Err(format!(
                        "SPN-READ-DEVIANT41-SKIN: skins fit neither the stock nor the deviant41 (sequence-ref) skin grammar; stock: {stock_err}; deviant41: {dev_err}"
                    ));
                }
            }
        }
    };
    let skel = SkeletonData {
        version: version.clone(),
        hash,
        x,
        y,
        width,
        height,
        fps,
        reference_scale,
        bones,
        slots,
        ik: iks,
        transform: tcs,
        path: pcs,
        physics,
        slider: Vec::new(),
        skins,
        events,
        animations,
    };
    Ok(skel)
}

fn sniff_header(r: &mut Reader) -> Result<(String, String), String> {
    // 4.1/4.2: 8-byte hash, then version string at offset 8.
    if r.data.len() > 16 {
        let save = r.pos;
        r.pos = 8;
        if let Ok(Some(v)) = r.string() {
            if v.len() >= 3 && v.as_bytes()[1] == b'.' && v.starts_with('4') {
                let hash = r.data[0..8]
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>();
                return Ok((hash, v));
            }
        }
        r.pos = save;
    }
    // 3.8: string hash, then string version.
    let hash = r.string_req()?;
    let version = r.string_req()?;
    Ok((hash, version))
}

fn read_vertices(r: &mut Reader, ctx: &Ctx, vertex_count: usize) -> Result<Vertices, String> {
    let _ = ctx;
    let weighted = r.boolean()?;
    if std::env::var_os("SPN_DEBUG").is_some() {
        eprintln!(
            "SPN-DEBUG: vertices vertexCount={} weighted={} at offset {}",
            vertex_count, weighted, r.pos
        );
    }
    if !weighted {
        let mut v = Vec::with_capacity(cap(vertex_count * 2));
        for _ in 0..vertex_count * 2 {
            v.push(r.float()?);
        }
        Ok(Vertices::Unweighted(v))
    } else {
        let mut out = Vec::with_capacity(cap(vertex_count));
        for _ in 0..vertex_count {
            let nb = r.varint_pos()? as usize;
            if nb > 4096 {
                return Err(format!(
                    "SPN-READ-COUNT: implausible vertex bone count {nb}"
                ));
            }
            let mut infl = Vec::with_capacity(cap(nb));
            for _ in 0..nb {
                let bone = r.varint_pos()? as usize;
                let bx = r.float()?;
                let by = r.float()?;
                let w = r.float()?;
                infl.push((bone, bx, by, w));
            }
            out.push(infl);
        }
        Ok(Vertices::Weighted(out))
    }
}

fn read_vertices_v42(
    r: &mut Reader,
    vertex_count: usize,
    weighted: bool,
) -> Result<Vertices, String> {
    // 4.2 vertex blocks carry no leading weighted bool — the flag is a
    // bit of the attachment type byte (which bit depends on the
    // attachment type; see read_attachment_v42).
    if !weighted {
        let mut v = Vec::with_capacity(cap(vertex_count * 2));
        for _ in 0..vertex_count * 2 {
            v.push(r.float()?);
        }
        Ok(Vertices::Unweighted(v))
    } else {
        let mut out = Vec::with_capacity(cap(vertex_count));
        for _ in 0..vertex_count {
            let nb = r.varint_pos()? as usize;
            if nb > 4096 {
                return Err(format!(
                    "SPN-READ-COUNT: implausible vertex bone count {nb}"
                ));
            }
            let mut infl = Vec::with_capacity(cap(nb));
            for _ in 0..nb {
                let bone = r.varint_pos()? as usize;
                let bx = r.float()?;
                let by = r.float()?;
                let w = r.float()?;
                infl.push((bone, bx, by, w));
            }
            out.push(infl);
        }
        Ok(Vertices::Weighted(out))
    }
}

fn read_skin_attachments_v42(r: &mut Reader, ctx: &Ctx, skin_name: &str) -> Result<Skin, String> {
    let mut skin = Skin {
        name: skin_name.to_string(),
        bones: vec![],
        ik: vec![],
        transform: vec![],
        path: vec![],
        physics: vec![],
        attachments: vec![],
    };
    let slot_count = r.varint_pos()? as usize;
    if slot_count > 100_000 {
        return Err(format!(
            "SPN-READ-COUNT: implausible skin slot count {slot_count}"
        ));
    }
    for _ in 0..slot_count {
        let slot = r.varint_pos()? as usize;
        let att_count = r.varint_pos()? as usize;
        if att_count > 100_000 {
            return Err(format!(
                "SPN-READ-COUNT: implausible attachment count {att_count}"
            ));
        }
        for _ in 0..att_count {
            let placeholder = ctx.ref_string(r)?.unwrap_or_default();
            let (name, att) = read_attachment_v42(r, ctx, &placeholder)?;
            skin.attachments.push((slot, placeholder, name, att));
        }
    }
    Ok(skin)
}

fn read_attachment_v42(
    r: &mut Reader,
    ctx: &Ctx,
    placeholder: &str,
) -> Result<(String, Attachment), String> {
    // 4.2 skin attachment entries (byte-adjudicated on the Fuckstone
    // payloads, FUCKSTONE-DELTA.md §3f; validated field-for-field
    // against a data-level oracle over all 63 skeletons): after the
    // placeholder refstring there is ONE packed type byte — bits 0-2
    // the attachment type, the high bits type-specific presence
    // flags. There is no separate name refstring and no path/color in
    // the pre-4.2 positions. Flag meanings observed:
    //   region:     0x08 name refstring, 0x10 path refstring,
    //               0x40 sequence (4 varints: count, start, digits,
    //               setup — carried since matrix build #7), 0x80
    //               rotation float present
    //               (absent = 0); then x, y, scaleX, scaleY, width,
    //               height floats unconditionally. No color.
    //   mesh:       0x08 a refstring (variant/path-shaped; dropped),
    //               0x10 path refstring, 0x20 color int32,
    //               0x40 sequence (carried, as region), 0x80 weighted vertices;
    //               then hull varint, vertexCount varint, vertices,
    //               uvs, triangle indices as varints whose count is
    //               DERIVED ((2*vc - 2 - hull) * 3 — the triangulation
    //               identity, oracle-verified), edge count + varints,
    //               width, height.
    //   linkedmesh: 0x08 a refstring (dropped), 0x10 path refstring,
    //               0x80 deform/timelines; then parent-skin INDEX
    //               varint (resolved to a name after all skins are
    //               read), parent refstring, width, height.
    //   path:       0x40 weighted vertices (0x20 read as
    //               constantSpeed, 0x08 as closed — neither observed
    //               varying); then vertexCount, vertices, lengths
    //               (vc/3 floats), color int32.
    //   clipping:   0x10 weighted vertices; then end-slot varint,
    //               vertexCount, vertices, color int32.
    //   boundingbox/point: no corpus samples; consumed on the mesh
    //               flag pattern (weighted iff 0x80, color iff 0x20).
    let tb = r.byte()?;
    let typ = tb & 0x07;
    let seq = tb & 0x40 != 0;
    // Matrix build #7 (KSP-D07): the sequence block is four varints
    // in the order (count, start, digits, setup) — adjudicated
    // against the data-level oracle (135 Fuckstone attachments) —
    // and is now carried into the model, not dropped.
    let read_seq = |r: &mut Reader| -> Result<Option<SequenceData>, String> {
        if seq {
            let count = r.varint_pos()?;
            let start = r.varint_pos()?;
            let digits = r.varint_pos()?;
            let setup = r.varint_pos()?;
            Ok(Some(SequenceData {
                count,
                start,
                digits: Some(digits),
                setup: Some(setup),
            }))
        } else {
            Ok(None)
        }
    };
    match typ {
        0 => {
            let name_ref = if tb & 0x08 != 0 {
                ctx.ref_string(r)?
            } else {
                None
            };
            let path = if tb & 0x10 != 0 {
                ctx.ref_string(r)?
            } else {
                None
            };
            let sequence = read_seq(r)?;
            let rotation = if tb & 0x80 != 0 { r.float()? } else { 0.0 };
            let x = r.float()?;
            let y = r.float()?;
            let scale_x = r.float()?;
            let scale_y = r.float()?;
            let width = r.float()?;
            let height = r.float()?;
            let name = name_ref.unwrap_or_else(|| placeholder.to_string());
            Ok((
                name,
                Attachment::Region {
                    path,
                    x,
                    y,
                    scale_x,
                    scale_y,
                    rotation,
                    width,
                    height,
                    color: [1.0, 1.0, 1.0, 1.0],
                    sequence,
                    seq_name: None,
                },
            ))
        }
        2 => {
            if tb & 0x08 != 0 {
                let _variant_ref = ctx.ref_string(r)?;
            }
            let path = if tb & 0x10 != 0 {
                ctx.ref_string(r)?
            } else {
                None
            };
            let color = if tb & 0x20 != 0 {
                r.color()?
            } else {
                [1.0, 1.0, 1.0, 1.0]
            };
            let sequence = read_seq(r)?;
            let hull = r.varint_pos()? as usize;
            let vertex_count = r.varint_pos()? as usize;
            let vertices = read_vertices_v42(r, vertex_count, tb & 0x80 != 0)?;
            let mut uvs = Vec::with_capacity(cap(vertex_count * 2));
            for _ in 0..vertex_count * 2 {
                uvs.push(r.float()?);
            }
            let ntri = (2 * vertex_count as i64 - 2 - hull as i64) * 3;
            if ntri < 0 {
                return Err(format!(
                    "SPN-READ-COUNT: mesh hull {hull} exceeds vertex count {vertex_count}"
                ));
            }
            let mut triangles = Vec::with_capacity(cap(ntri as usize));
            for _ in 0..ntri {
                triangles.push(r.varint_pos()? as u16);
            }
            let ec = r.varint_pos()? as usize;
            let mut edges = Vec::with_capacity(cap(ec));
            for _ in 0..ec {
                edges.push(r.varint_pos()? as u16);
            }
            let width = r.float()?;
            let height = r.float()?;
            Ok((
                placeholder.to_string(),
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
                },
            ))
        }
        3 => {
            if tb & 0x08 != 0 {
                let _variant_ref = ctx.ref_string(r)?;
            }
            let path = if tb & 0x10 != 0 {
                ctx.ref_string(r)?
            } else {
                None
            };
            let skin_idx = r.varint_pos()?;
            let parent = ctx.ref_string(r)?.unwrap_or_default();
            let width = r.float()?;
            let height = r.float()?;
            Ok((
                placeholder.to_string(),
                Attachment::LinkedMesh {
                    path,
                    color: [1.0, 1.0, 1.0, 1.0],
                    skin: Some(format!("\u{1}{skin_idx}")),
                    parent,
                    deform: tb & 0x80 != 0,
                    width,
                    height,
                    seq_name: None,
                },
            ))
        }
        4 => {
            let vertex_count = r.varint_pos()? as usize;
            let vertices = read_vertices_v42(r, vertex_count, tb & 0x40 != 0)?;
            let mut lengths = Vec::with_capacity(cap(vertex_count / 3));
            for _ in 0..vertex_count / 3 {
                lengths.push(r.float()?);
            }
            let color = r.color()?;
            Ok((
                placeholder.to_string(),
                Attachment::Path {
                    closed: tb & 0x08 != 0,
                    constant_speed: tb & 0x20 != 0,
                    vertex_count,
                    vertices,
                    lengths,
                    color,
                },
            ))
        }
        6 => {
            let end_slot = r.varint_pos()? as usize;
            let vertex_count = r.varint_pos()? as usize;
            let vertices = read_vertices_v42(r, vertex_count, tb & 0x10 != 0)?;
            let color = r.color()?;
            Ok((
                placeholder.to_string(),
                Attachment::Clipping {
                    end_slot,
                    vertex_count,
                    vertices,
                    color,
                },
            ))
        }
        1 => {
            let vertex_count = r.varint_pos()? as usize;
            let vertices = read_vertices_v42(r, vertex_count, tb & 0x80 != 0)?;
            let color = if tb & 0x20 != 0 {
                r.color()?
            } else {
                [0.376, 0.941, 0.0, 1.0]
            };
            Ok((
                placeholder.to_string(),
                Attachment::BoundingBox {
                    vertex_count,
                    vertices,
                    color,
                },
            ))
        }
        5 => {
            let rotation = if tb & 0x80 != 0 { r.float()? } else { 0.0 };
            let x = r.float()?;
            let y = r.float()?;
            let color = if tb & 0x20 != 0 {
                r.color()?
            } else {
                [0.945, 0.941, 0.0, 1.0]
            };
            Ok((
                placeholder.to_string(),
                Attachment::Point {
                    x,
                    y,
                    rotation,
                    color,
                },
            ))
        }
        t => Err(format!(
            "SPN-READ-ATTACHMENT: unknown attachment type {t} at offset {}",
            r.pos
        )),
    }
}

fn read_skin_attachments(
    r: &mut Reader,
    ctx: &Ctx,
    skin_name: &str,
    deviant_skin: bool,
) -> Result<Skin, String> {
    let mut skin = Skin {
        name: skin_name.to_string(),
        bones: vec![],
        ik: vec![],
        transform: vec![],
        path: vec![],
        physics: vec![],
        attachments: vec![],
    };
    let slot_count = r.varint_pos()? as usize;
    if slot_count > 100_000 {
        return Err(format!(
            "SPN-READ-COUNT: implausible skin slot count {slot_count}"
        ));
    }
    for _ in 0..slot_count {
        let slot = r.varint_pos()? as usize;
        let att_count = r.varint_pos()? as usize;
        if att_count > 100_000 {
            return Err(format!(
                "SPN-READ-COUNT: implausible attachment count {att_count}"
            ));
        }
        for _ in 0..att_count {
            let placeholder = ctx.ref_string(r)?.unwrap_or_default();
            let actual = ctx.ref_string(r)?;
            let name = actual.clone().unwrap_or_else(|| placeholder.clone());
            let atype = r.byte()?;
            if std::env::var_os("SPN_DEBUG").is_some() {
                eprintln!(
                    "SPN-DEBUG: attachment slot={} placeholder={:?} name={:?} type={} at offset {}",
                    slot, placeholder, name, atype, r.pos
                );
            }
            let att = read_attachment(r, ctx, atype, deviant_skin)?;
            skin.attachments.push((slot, placeholder, name, att));
        }
    }
    Ok(skin)
}

fn read_attachment(
    r: &mut Reader,
    ctx: &Ctx,
    atype: u8,
    deviant_skin: bool,
) -> Result<Attachment, String> {
    match atype {
        0 => {
            // region
            let path = ctx.ref_string(r)?;
            let rotation = r.float()?;
            let x = r.float()?;
            let y = r.float()?;
            let scale_x = r.float()?;
            let scale_y = r.float()?;
            let width = r.float()?;
            let height = r.float()?;
            let color = r.color()?;
            // Deviant-4.1 skin grammar (byte-adjudicated 2026-12-08 on
            // the Elven Watcher family): a sequence refstring follows
            // the region color. Null in every corpus specimen.
            let seq_name = if deviant_skin {
                ctx.ref_string(r)?
            } else {
                None
            };
            Ok(Attachment::Region {
                path,
                x,
                y,
                scale_x,
                scale_y,
                rotation,
                width,
                height,
                color,
                sequence: None,
                seq_name,
            })
        }
        1 => {
            // bounding box
            let vertex_count = r.varint_pos()? as usize;
            let vertices = read_vertices(r, ctx, vertex_count)?;
            let color = if ctx.nonessential {
                r.color()?
            } else {
                [0.376, 0.941, 0.0, 1.0]
            };
            Ok(Attachment::BoundingBox {
                vertex_count,
                vertices,
                color,
            })
        }
        2 => {
            // mesh
            let path = ctx.ref_string(r)?;
            let color = r.color()?;
            // The count field is the VERTEX count; uvs are 2 floats per
            // vertex (byte-verified on Elf_Queen: count 43, then 86 UV
            // floats, then a triangle count of 153 with all indices < 43).
            let vertex_count = r.varint_pos()? as usize;
            let mut uvs = Vec::with_capacity(cap(vertex_count * 2));
            for _ in 0..vertex_count * 2 {
                uvs.push(r.float()?);
            }
            let tri_count = r.varint_pos()? as usize;
            let mut triangles = Vec::with_capacity(cap(tri_count));
            for _ in 0..tri_count {
                triangles.push(r.short()?);
            }
            let vertices = read_vertices(r, ctx, vertex_count)?;
            if std::env::var_os("SPN_DEBUG").is_some() {
                eprintln!("SPN-DEBUG: mesh verts end at {}", r.pos);
            }
            let hull = r.varint_pos()? as usize;
            // 4.x mesh tail (byte-verified on Elf_Queen + CG_01): after
            // the hull varint there is one extra byte (0x00 in every
            // sample; semantics unassigned), then the edge count varint
            // and that many shorts — stored even when nonessential=0.
            // 3.8 has no extra byte and gates edges on nonessential
            // (Clergy parses EOF-exact that way). Width/height are
            // nonessential-gated in all versions.
            let mut edges = Vec::new();
            let mut width = 0.0;
            let mut height = 0.0;
            if ctx.ver == Ver::V38 {
                if ctx.nonessential {
                    let ec = r.varint_pos()? as usize;
                    for _ in 0..ec {
                        edges.push(r.short()?);
                    }
                }
            } else {
                let _ = r.byte()?;
                let ec = r.varint_pos()? as usize;
                for _ in 0..ec {
                    edges.push(r.short()?);
                }
            }
            if ctx.nonessential {
                width = r.float()?;
                height = r.float()?;
            }
            Ok(Attachment::Mesh {
                path,
                color,
                uvs,
                triangles,
                vertices,
                hull,
                edges,
                width,
                height,
                sequence: None,
            })
        }
        3 => {
            // linked mesh
            let path = ctx.ref_string(r)?;
            let color = r.color()?;
            let skin = ctx.ref_string(r)?;
            let parent = ctx.ref_string(r)?.unwrap_or_default();
            let deform = r.boolean()?;
            // Deviant-4.1 skin grammar: a sequence refstring sits
            // between the deform flag and the width/height pair
            // (byte-adjudicated on CG02's five linked meshes; null in
            // every corpus specimen). Gated on nonessential like the
            // width/height pair it precedes.
            let seq_name = if deviant_skin && ctx.nonessential {
                ctx.ref_string(r)?
            } else {
                None
            };
            let (width, height) = if ctx.nonessential {
                (r.float()?, r.float()?)
            } else {
                (0.0, 0.0)
            };
            Ok(Attachment::LinkedMesh {
                path,
                color,
                skin,
                parent,
                deform,
                width,
                height,
                seq_name,
            })
        }
        4 => {
            // path
            let closed = r.boolean()?;
            let constant_speed = r.boolean()?;
            let vertex_count = r.varint_pos()? as usize;
            let vertices = read_vertices(r, ctx, vertex_count)?;
            let mut lengths = Vec::with_capacity(cap(vertex_count / 3));
            for _ in 0..vertex_count / 3 {
                lengths.push(r.float()?);
            }
            let color = if ctx.nonessential {
                r.color()?
            } else {
                [1.0, 0.498, 0.0, 1.0]
            };
            Ok(Attachment::Path {
                closed,
                constant_speed,
                vertex_count,
                vertices,
                lengths,
                color,
            })
        }
        5 => {
            // point
            let rotation = r.float()?;
            let x = r.float()?;
            let y = r.float()?;
            let color = if ctx.nonessential {
                r.color()?
            } else {
                [0.945, 0.941, 0.0, 1.0]
            };
            Ok(Attachment::Point {
                x,
                y,
                rotation,
                color,
            })
        }
        6 => {
            // clipping. The end slot is a varint in 4.1 (byte-verified
            // on Elf_Queen "face03_eyes_Cut": varint 66, then vc 26,
            // weighted vertices, color, and an exact next-attachment
            // boundary); the published doc's 4-byte int is kept for
            // 3.8/4.2, where no corpus clipping has yet adjudicated it.
            let end_slot = if ctx.ver == Ver::V41 {
                r.varint_pos()? as usize
            } else {
                r.int()? as usize
            };
            let vertex_count = r.varint_pos()? as usize;
            let vertices = read_vertices(r, ctx, vertex_count)?;
            let color = if ctx.nonessential {
                r.color()?
            } else {
                [0.808, 0.227, 0.227, 1.0]
            };
            Ok(Attachment::Clipping {
                end_slot,
                vertex_count,
                vertices,
                color,
            })
        }
        t => Err(format!(
            "SPN-READ-ATTACHMENT: unknown attachment type {t} at offset {}",
            r.pos
        )),
    }
}

fn read_animation(r: &mut Reader, ctx: &Ctx, skel: &SkeletonData) -> Result<Animation, String> {
    let ver = ctx.ver;
    let mut anim = Animation::default();
    anim.name = r.string_req()?;
    r.set_ctx(&format!("animation {}", anim.name));
    if std::env::var_os("SPN_DEBUG").is_some() {
        eprintln!("SPN-DBG anim {:?} starts off={}", anim.name, r.pos);
    }
    if ver == Ver::V41 || ver == Ver::V42 {
        // 4.1 animations carry a leading varint (total timeline count)
        // before the slot timelines — byte-verified on CG_01 "A1_None":
        // 0x20 = 32 timelines, then slot count 3, then entries
        // (slot, tlCount, type, frames, keys) that decode exactly,
        // including null-attachment keys for the "None" pose. 3.8 has
        // no such prefix (109 Clergy files parse EOF-exact without it).
        // 4.2 carries the same prefix — byte-adjudicated on God_Light
        // "Strike" (FUCKSTONE-DELTA.md §3g): total 2, slot count 1,
        // slot 19, one attachment timeline whose keys decode to the
        // oracle's values.
        let _total_timelines = r.varint_pos()?;
    }
    // slot timelines
    let slot_count = r.count("anim slot")?;
    for _ in 0..slot_count {
        let slot = r.varint_pos()? as usize;
        let tl_count = r.count("slot timeline")?;
        if std::env::var_os("SPN_DEBUG").is_some() {
            eprintln!("SPN-DBG slot {} tls={} off={}", slot, tl_count, r.pos);
        }
        let mut tls = Vec::with_capacity(cap(tl_count));
        for _ in 0..tl_count {
            let ttype = r.byte()?;
            let frames = r.count("slot keyframe")?;
            if std::env::var_os("SPN_DEBUG").is_some() {
                eprintln!(
                    "SPN-DBG slot-tl type={} frames={} off={}",
                    ttype, frames, r.pos
                );
            }
            match ttype {
                0 => {
                    let mut keys = Vec::with_capacity(cap(frames));
                    for _ in 0..frames {
                        let time = r.float()?;
                        let name = ctx.ref_string(r)?;
                        keys.push((time, name));
                    }
                    tls.push(SlotTimeline::Attachment(keys));
                }
                1 => {
                    let mut keys = Vec::with_capacity(cap(frames));
                    for i in 0..frames {
                        let time = r.float()?;
                        let value = r.color()?;
                        let curve = r.curve(i + 1 == frames)?;
                        keys.push(Key { time, value, curve });
                    }
                    tls.push(SlotTimeline::Color(keys));
                }
                2 => {
                    let mut keys = Vec::with_capacity(cap(frames));
                    for i in 0..frames {
                        let time = r.float()?;
                        let light = r.color()?;
                        let dark = r.color()?;
                        let curve = r.curve(i + 1 == frames)?;
                        keys.push(Key {
                            time,
                            value: (light, dark),
                            curve,
                        });
                    }
                    tls.push(SlotTimeline::TwoColor(keys));
                }
                3 if ver == Ver::V42 => {
                    // RGB (4.2 split color)
                    let mut keys = Vec::with_capacity(cap(frames));
                    for i in 0..frames {
                        let time = r.float()?;
                        let c = r.color()?;
                        let curve = r.curve(i + 1 == frames)?;
                        keys.push(Key {
                            time,
                            value: [c[0], c[1], c[2]],
                            curve,
                        });
                    }
                    tls.push(SlotTimeline::Rgb(keys));
                }
                4 if ver == Ver::V42 => {
                    // Alpha (4.2 split color)
                    let mut keys = Vec::with_capacity(cap(frames));
                    for i in 0..frames {
                        let time = r.float()?;
                        let value = r.float()?;
                        let curve = r.curve(i + 1 == frames)?;
                        keys.push(Key { time, value, curve });
                    }
                    tls.push(SlotTimeline::Alpha(keys));
                }
                t => {
                    return Err(format!(
                        "SPN-READ-SLOT-TIMELINE: unknown type {t} in {}",
                        anim.name
                    ))
                }
            }
        }
        anim.slots.insert(slot, tls);
    }
    // bone timelines
    let bone_count = r.count("anim bone")?;
    for _ in 0..bone_count {
        let bone = r.varint_pos()? as usize;
        let tl_count = r.count("bone timeline")?;
        if std::env::var_os("SPN_DEBUG").is_some() {
            eprintln!("SPN-DBG bone {} tls={} off={}", bone, tl_count, r.pos);
        }
        let mut tls = Vec::with_capacity(cap(tl_count));
        for _ in 0..tl_count {
            let ttype = r.byte()?;
            let frames = r.count("bone keyframe")?;
            if std::env::var_os("SPN_DEBUG").is_some() {
                eprintln!(
                    "SPN-DBG bone-tl type={} frames={} off={}",
                    ttype, frames, r.pos
                );
            }
            let read2 = |r: &mut Reader, frames: usize| -> Result<Vec<Key2>, String> {
                let mut keys = Vec::with_capacity(cap(frames));
                for i in 0..frames {
                    let time = r.float()?;
                    let x = r.float()?;
                    let y = r.float()?;
                    let curve = r.curve(i + 1 == frames)?;
                    keys.push(Key {
                        time,
                        value: (x, y),
                        curve,
                    });
                }
                Ok(keys)
            };
            let read1 = |r: &mut Reader, frames: usize| -> Result<Vec<Key1>, String> {
                let mut keys = Vec::with_capacity(cap(frames));
                for i in 0..frames {
                    let time = r.float()?;
                    let v = r.float()?;
                    let curve = r.curve(i + 1 == frames)?;
                    keys.push(Key {
                        time,
                        value: v,
                        curve,
                    });
                }
                Ok(keys)
            };
            match ttype {
                0 => tls.push(BoneTimeline::Rotate(read1(r, frames)?)),
                1 => tls.push(BoneTimeline::Translate(read2(r, frames)?)),
                2 => tls.push(BoneTimeline::Scale(read2(r, frames)?)),
                3 => tls.push(BoneTimeline::Shear(read2(r, frames)?)),
                4 if ver == Ver::V42 => tls.push(BoneTimeline::TranslateX(read1(r, frames)?)),
                5 if ver == Ver::V42 => tls.push(BoneTimeline::TranslateY(read1(r, frames)?)),
                6 if ver == Ver::V42 => tls.push(BoneTimeline::ScaleX(read1(r, frames)?)),
                7 if ver == Ver::V42 => tls.push(BoneTimeline::ScaleY(read1(r, frames)?)),
                8 if ver == Ver::V42 => tls.push(BoneTimeline::ShearX(read1(r, frames)?)),
                9 if ver == Ver::V42 => tls.push(BoneTimeline::ShearY(read1(r, frames)?)),
                t => {
                    return Err(format!(
                        "SPN-READ-BONE-TIMELINE: unknown type {t} in {}",
                        anim.name
                    ))
                }
            }
        }
        anim.bones.insert(bone, tls);
    }
    // ik timelines
    let ik_count = r.count("ik timeline")?;
    for _ in 0..ik_count {
        let idx = r.varint_pos()? as usize;
        let frames = r.count("ik keyframe")?;
        let mut keys: Vec<IkKey> = Vec::with_capacity(cap(frames));
        for i in 0..frames {
            let time = r.float()?;
            let mix = r.float()?;
            let (softness, compress, stretch) = if ver == Ver::V42 {
                (r.float()?, false, false)
            } else {
                (0.0, false, false)
            };
            let bend = r.byte_i8()?;
            let (compress, stretch) = if ver == Ver::V42 {
                (r.boolean()?, r.boolean()?)
            } else {
                (compress, stretch)
            };
            let curve = r.curve(i + 1 == frames)?;
            keys.push(IkKey {
                time,
                mix,
                softness,
                bend_positive: bend > 0,
                compress,
                stretch,
                curve,
            });
        }
        anim.ik.push((idx, keys));
    }
    // transform timelines
    let tc_count = r.count("transform timeline")?;
    for _ in 0..tc_count {
        let idx = r.varint_pos()? as usize;
        let frames = r.count("transform keyframe")?;
        let mut keys: Vec<TransformKey> = Vec::with_capacity(cap(frames));
        for i in 0..frames {
            let time = r.float()?;
            let rotate_mix = r.float()?;
            let translate_mix = r.float()?;
            let scale_mix = r.float()?;
            let shear_mix = r.float()?;
            let curve = r.curve(i + 1 == frames)?;
            keys.push(TransformKey::new(
                time,
                rotate_mix,
                translate_mix,
                scale_mix,
                shear_mix,
                curve,
            ));
        }
        anim.transform.push((idx, keys));
    }
    // path timelines
    let pc_count = r.count("path timeline entry")?;
    for _ in 0..pc_count {
        let idx = r.varint_pos()? as usize;
        let tl_count = r.count("path timeline")?;
        for _ in 0..tl_count {
            let ttype = r.byte()?;
            let frames = r.count("path keyframe")?;
            let mut keys = Vec::with_capacity(cap(frames));
            for i in 0..frames {
                let time = r.float()?;
                let (a, b) = match ttype {
                    0 | 1 => (r.float()?, 0.0),
                    2 => (r.float()?, r.float()?),
                    t => return Err(format!("SPN-READ-PATH-TIMELINE: unknown type {t}")),
                };
                let curve = r.curve(i + 1 == frames)?;
                keys.push((time, a, b, curve));
            }
            anim.path.push((idx, ttype, keys));
        }
    }
    // physics timelines (pre-4.2 arm): full key series carried
    // (matrix build #7, KSP-D09 — previously first key only)
    if ver == Ver::V42 {
        let ph_count = r.count("physics timeline entry")?;
        for _ in 0..ph_count {
            let idx = r.varint_pos()? as usize;
            let tl_count = r.count("physics timeline")?;
            let mut props = Vec::new();
            for _ in 0..tl_count {
                let ttype = r.byte()?;
                let frames = r.count("physics keyframe")?;
                let mut keys = Vec::with_capacity(cap(frames));
                for i in 0..frames {
                    let time = r.float()?;
                    // all but "reset" (type 6) carry one float value
                    let v = if ttype != 6 { r.float()? } else { 0.0 };
                    let curve = r.curve(i + 1 == frames)?;
                    keys.push(Key {
                        time,
                        value: v,
                        curve,
                    });
                }
                props.push(PhysicsTimeline {
                    property: format!("type{ttype}"),
                    keys,
                });
            }
            anim.physics.push((idx, props));
        }
    }
    // deform timelines (per skin)
    let skin_count = r.count("deform skin")?;
    for _ in 0..skin_count {
        let skin_idx = r.varint_pos()? as usize;
        let slot_count = r.count("deform slot")?;
        for _ in 0..slot_count {
            let slot = r.varint_pos()? as usize;
            let tl_count = r.count("deform timeline")?;
            for _ in 0..tl_count {
                let name = ctx.ref_string(r)?.unwrap_or_default();
                let frames = r.count("deform keyframe")?;
                let mut keys = Vec::with_capacity(cap(frames));
                for i in 0..frames {
                    let time = r.float()?;
                    let (offset, vertices) = if ver == Ver::V38 {
                        // 3.8.75 deform frame (byte-adjudicated
                        // 2026-12-08 on the Clergy 3.8.75 corpus: 176
                        // frames across the 11 previously-refused
                        // skeletons, all EOF-exact under this grammar):
                        // the first varint is the stored float COUNT,
                        // the second (present only when count > 0) is
                        // the span offset into the attachment's
                        // influence-space deform array (2 floats per
                        // influence for weighted meshes, per-vertex
                        // for unweighted — see Vertices::deform_floats).
                        // The 4.1 (end, start) framing below misreads
                        // the count as an end index and under-reads by
                        // `offset` floats per non-empty frame, which
                        // desynced every downstream section.
                        let count = r.varint_pos()? as usize;
                        if count == 0 {
                            (0, Vec::new())
                        } else {
                            let offset = r.varint_pos()? as usize;
                            let mut vs = Vec::with_capacity(cap(count));
                            for _ in 0..count {
                                vs.push(r.float()?);
                            }
                            (offset, vs)
                        }
                    } else {
                        let end_vertex = r.varint_pos()? as usize;
                        if end_vertex == 0 {
                            (0, Vec::new())
                        } else {
                            let start = r.varint_pos()? as usize;
                            let mut vs = Vec::with_capacity(cap(end_vertex - start));
                            for _ in start..end_vertex {
                                vs.push(r.float()?);
                            }
                            (start, vs)
                        }
                    };
                    let curve = r.curve(i + 1 == frames)?;
                    keys.push(DeformKey {
                        time,
                        offset,
                        vertices,
                        curve,
                    });
                }
                anim.deform.push((skin_idx, slot, name, keys));
            }
        }
    }
    // draw order
    let do_count = r.count("draw order keyframe")?;
    for _ in 0..do_count {
        let time = r.float()?;
        let changes = r.count("draw order change")?;
        let mut ch = Vec::with_capacity(cap(changes));
        for _ in 0..changes {
            let slot = r.varint_pos()? as usize;
            // Draw-order offsets are plain i32 varints, NOT zigzag
            // (see varint_plain_i32; EMIT-CURE.md).
            let amount = r.varint_plain_i32()?;
            ch.push((slot, amount));
        }
        anim.draw_order.push((time, ch));
    }
    // events
    let ev_count = r.count("anim event")?;
    for _ in 0..ev_count {
        let time = r.float()?;
        let idx = r.varint_pos()? as usize;
        let int = r.varint_signed()?;
        let float = r.float()?;
        let has_string = r.boolean()?;
        let string = if has_string { r.string()? } else { None };
        // volume/balance are stored when the event definition has audio
        let has_audio = skel
            .events
            .get(idx)
            .map(|e| e.audio.is_some())
            .unwrap_or(false);
        if has_audio {
            let _ = r.float()?;
            let _ = r.float()?;
        }
        anim.events.push((time, idx, int, float, string));
    }
    Ok(anim)
}

impl<'a> Reader<'a> {
    /// Deviant-4.1 deferred curve (byte-adjudicated on the Elven
    /// Watcher 4.1.21 payloads, 2026-12-08 follow-on lane): the curve
    /// for key i-1 is stored AFTER key i's values; the last key
    /// carries no curve. Type byte mapping is the 4.1 one
    /// (0 stepped, 1 linear, 2 bezier); a bezier carries 4 floats
    /// PER CHANNEL (BezierMulti; a single channel collapses to
    /// Bezier). Proof sample (GG_Top bone 1 rotate, 3 keys): times
    /// 0/1.0/2.0, values 0/8.5074/0, deferred beziers
    /// (0.333,0,0.667,8.507) and (1.333,8.507,1.667,0) — control
    /// points inside their keys' time/value spans, EOF-exact.
    fn curve_dev(&mut self, t0: f32, t1: f32, spans: &[(f32, f32)]) -> Result<Curve, String> {
        match self.byte()? {
            0 => Ok(Curve::Stepped),
            1 => Ok(Curve::Linear),
            2 => {
                // Binary beziers are stored in ABSOLUTE units (cx in
                // seconds, cy in value units); pose.rs consumes
                // percent space, so convert per channel against the
                // owning key segment (t0,v0) -> (t1,v1).
                let mut segs = Vec::with_capacity(spans.len().max(1));
                for &(v0, v1) in spans {
                    let a = self.float()?;
                    let b = self.float()?;
                    let c = self.float()?;
                    let d = self.float()?;
                    let cx1 = if t1 != t0 { (a - t0) / (t1 - t0) } else { 0.0 };
                    let cy1 = if v1 != v0 { (b - v0) / (v1 - v0) } else { 0.0 };
                    let cx2 = if t1 != t0 { (c - t0) / (t1 - t0) } else { 0.0 };
                    let cy2 = if v1 != v0 { (d - v0) / (v1 - v0) } else { 0.0 };
                    segs.push([cx1, cy1, cx2, cy2]);
                }
                if segs.len() == 1 {
                    Ok(Curve::Bezier(segs[0]))
                } else {
                    Ok(Curve::BezierMulti(segs))
                }
            }
            t => Err(format!(
                "SPN-READ-CURVE: unknown deviant curve type {t} in {}",
                self.ctx
            )),
        }
    }
}

fn dev_keys1(r: &mut Reader, frames: usize) -> Result<Vec<Key1>, String> {
    let mut keys: Vec<Key1> = Vec::with_capacity(cap(frames));
    for i in 0..frames {
        let time = r.float()?;
        let v = r.float()?;
        if i > 0 {
            let p = &keys[i - 1];
            let c = r.curve_dev(p.time, time, &[(p.value, v)])?;
            keys[i - 1].curve = c;
        }
        keys.push(Key {
            time,
            value: v,
            curve: Curve::Linear,
        });
    }
    Ok(keys)
}

fn dev_keys2(r: &mut Reader, frames: usize) -> Result<Vec<Key2>, String> {
    let mut keys: Vec<Key2> = Vec::with_capacity(cap(frames));
    for i in 0..frames {
        let time = r.float()?;
        let x = r.float()?;
        let y = r.float()?;
        if i > 0 {
            let p = &keys[i - 1];
            let c = r.curve_dev(p.time, time, &[(p.value.0, x), (p.value.1, y)])?;
            keys[i - 1].curve = c;
        }
        keys.push(Key {
            time,
            value: (x, y),
            curve: Curve::Linear,
        });
    }
    Ok(keys)
}

/// Deviant-4.1 animation reader. The writer of the Elven Watcher
/// 4.1.21 binaries (and AURA's binary skeleton, same family) does
/// NOT use the stock 4.1 animation layout: every value timeline
/// carries a header varint (total bezier count x channels,
/// informational) after its frame count, keys carry NO inline
/// curve, and curves are deferred by one key (see curve_dev). The
/// bone timeline type map is the extended one (0 rotate, 1
/// translate, 2 translateX, 3 translateY, 4 scale, 5 scaleX,
/// 6 scaleY, 7 shear, 8 shearX, 9 shearY) — the stock map's
/// type-2/3 two-value reading and missing type 4+ are the
/// misreads DESIGN.md fact 11 recorded from the stock reader's
/// desync. Slot attachment timelines, draw order and events keep
/// the stock layout (EOF-exact on the corpus). Deform timelines
/// use a further unadjudicated layout and refuse by name.
fn read_animation_deviant41(
    r: &mut Reader,
    ctx: &Ctx,
    skel: &SkeletonData,
) -> Result<Animation, String> {
    let mut anim = Animation::default();
    anim.name = r.string_req()?;
    r.set_ctx(&format!("animation {}", anim.name));
    let _total_timelines = r.varint_pos()?;
    // slot timelines
    let slot_count = r.count("anim slot")?;
    for _ in 0..slot_count {
        let slot = r.varint_pos()? as usize;
        let tl_count = r.count("slot timeline")?;
        let mut tls = Vec::with_capacity(cap(tl_count));
        for _ in 0..tl_count {
            let ttype = r.byte()?;
            match ttype {
                0 => {
                    let frames = r.count("slot keyframe")?;
                    let mut keys = Vec::with_capacity(cap(frames));
                    for _ in 0..frames {
                        let time = r.float()?;
                        let name = ctx.ref_string(r)?;
                        keys.push((time, name));
                    }
                    tls.push(SlotTimeline::Attachment(keys));
                }
                1 => {
                    let frames = r.count("slot keyframe")?;
                    let _header = r.varint_pos()?;
                    let mut keys: Vec<Key4> = Vec::with_capacity(cap(frames));
                    for i in 0..frames {
                        let time = r.float()?;
                        let value = r.color()?;
                        if i > 0 {
                            let p = &keys[i - 1];
                            let spans = [
                                (p.value[0], value[0]),
                                (p.value[1], value[1]),
                                (p.value[2], value[2]),
                                (p.value[3], value[3]),
                            ];
                            let c = r.curve_dev(p.time, time, &spans)?;
                            keys[i - 1].curve = c;
                        }
                        keys.push(Key {
                            time,
                            value,
                            curve: Curve::Linear,
                        });
                    }
                    tls.push(SlotTimeline::Color(keys));
                }
                2 => {
                    let frames = r.count("slot keyframe")?;
                    let _header = r.varint_pos()?;
                    let mut keys: Vec<Key<([f32; 4], [f32; 4])>> = Vec::with_capacity(cap(frames));
                    for i in 0..frames {
                        let time = r.float()?;
                        let light = r.color()?;
                        let dark = r.color()?;
                        if i > 0 {
                            let p = &keys[i - 1];
                            let spans = [
                                (p.value.0[0], light[0]),
                                (p.value.0[1], light[1]),
                                (p.value.0[2], light[2]),
                                (p.value.0[3], light[3]),
                            ];
                            let c = r.curve_dev(p.time, time, &spans)?;
                            keys[i - 1].curve = c;
                        }
                        keys.push(Key {
                            time,
                            value: (light, dark),
                            curve: Curve::Linear,
                        });
                    }
                    tls.push(SlotTimeline::TwoColor(keys));
                }
                t => {
                    return Err(format!(
                        "SPN-READ-SLOT-TIMELINE: unknown deviant type {t} in {}",
                        anim.name
                    ))
                }
            }
        }
        anim.slots.insert(slot, tls);
    }
    // bone timelines (extended type map)
    let bone_count = r.count("anim bone")?;
    for _ in 0..bone_count {
        let bone = r.varint_pos()? as usize;
        let tl_count = r.count("bone timeline")?;
        let mut tls = Vec::with_capacity(cap(tl_count));
        for _ in 0..tl_count {
            let ttype = r.byte()?;
            let frames = r.count("bone keyframe")?;
            let _header = r.varint_pos()?;
            match ttype {
                0 => tls.push(BoneTimeline::Rotate(dev_keys1(r, frames)?)),
                1 => tls.push(BoneTimeline::Translate(dev_keys2(r, frames)?)),
                2 => tls.push(BoneTimeline::TranslateX(dev_keys1(r, frames)?)),
                3 => tls.push(BoneTimeline::TranslateY(dev_keys1(r, frames)?)),
                4 => tls.push(BoneTimeline::Scale(dev_keys2(r, frames)?)),
                5 => tls.push(BoneTimeline::ScaleX(dev_keys1(r, frames)?)),
                6 => tls.push(BoneTimeline::ScaleY(dev_keys1(r, frames)?)),
                7 => tls.push(BoneTimeline::Shear(dev_keys2(r, frames)?)),
                8 => tls.push(BoneTimeline::ShearX(dev_keys1(r, frames)?)),
                9 => tls.push(BoneTimeline::ShearY(dev_keys1(r, frames)?)),
                t => {
                    return Err(format!(
                        "SPN-READ-BONE-TIMELINE: unknown deviant type {t} in {}",
                        anim.name
                    ))
                }
            }
        }
        anim.bones.insert(bone, tls);
    }
    // ik timelines
    let ik_count = r.count("ik timeline")?;
    for _ in 0..ik_count {
        let idx = r.varint_pos()? as usize;
        let frames = r.count("ik keyframe")?;
        let _header = r.varint_pos()?;
        let mut keys: Vec<IkKey> = Vec::with_capacity(cap(frames));
        for i in 0..frames {
            let time = r.float()?;
            let mix = r.float()?;
            let bend = r.byte_i8()?;
            if i > 0 {
                let p = &keys[i - 1];
                let c = r.curve_dev(p.time, time, &[(p.mix, mix)])?;
                keys[i - 1].curve = c;
            }
            keys.push(IkKey {
                time,
                mix,
                softness: 0.0,
                bend_positive: bend > 0,
                compress: false,
                stretch: false,
                curve: Curve::Linear,
            });
        }
        anim.ik.push((idx, keys));
    }
    // transform timelines
    let tc_count = r.count("transform timeline")?;
    for _ in 0..tc_count {
        let idx = r.varint_pos()? as usize;
        let frames = r.count("transform keyframe")?;
        let _header = r.varint_pos()?;
        let mut keys: Vec<TransformKey> = Vec::with_capacity(cap(frames));
        for i in 0..frames {
            let time = r.float()?;
            let rotate_mix = r.float()?;
            let translate_mix = r.float()?;
            let scale_mix = r.float()?;
            let shear_mix = r.float()?;
            if i > 0 {
                let p = &keys[i - 1];
                let spans = [
                    (p.rotate_mix, rotate_mix),
                    (p.translate_mix, translate_mix),
                    (p.scale_mix, scale_mix),
                    (p.shear_mix, shear_mix),
                ];
                let c = r.curve_dev(p.time, time, &spans)?;
                keys[i - 1].curve = c;
            }
            keys.push(TransformKey::new(
                time,
                rotate_mix,
                translate_mix,
                scale_mix,
                shear_mix,
                Curve::Linear,
            ));
        }
        anim.transform.push((idx, keys));
    }
    // path timelines
    let pc_count = r.count("path timeline entry")?;
    for _ in 0..pc_count {
        let idx = r.varint_pos()? as usize;
        let tl_count = r.count("path timeline")?;
        for _ in 0..tl_count {
            let ttype = r.byte()?;
            let frames = r.count("path keyframe")?;
            let _header = r.varint_pos()?;
            let ch = match ttype {
                0 | 1 => 1usize,
                2 => 2usize,
                t => return Err(format!("SPN-READ-PATH-TIMELINE: unknown deviant type {t}")),
            };
            let mut keys: Vec<(f32, f32, f32, Curve)> = Vec::with_capacity(cap(frames));
            for i in 0..frames {
                let time = r.float()?;
                let a = r.float()?;
                let b = if ch == 2 { r.float()? } else { 0.0 };
                if i > 0 {
                    let (pt, pa, pb) = (keys[i - 1].0, keys[i - 1].1, keys[i - 1].2);
                    let spans: [(f32, f32); 2] = [(pa, a), (pb, b)];
                    let n = if ch == 2 { 2 } else { 1 };
                    let c = r.curve_dev(pt, time, &spans[..n])?;
                    keys[i - 1].3 = c;
                }
                keys.push((time, a, b, Curve::Linear));
            }
            anim.path.push((idx, ttype, keys));
        }
    }
    // deform timelines (reader-completion adjudication, 2026-12-08):
    // the deviant writer emits the 4.2 binary deform layout under its
    // 4.1 header — per timeline: a type byte (0 deform, 1 sequence),
    // a header varint (bezier count x channels, informational), then
    // keys of [time, previous key's deferred curve (from key 1 on,
    // read BEFORE the vertex block), (count, start, floats) vertex
    // block; count 0 is a whole empty key with no start varint].
    // Vertex windows index the attachment's INFLUENCE-space deform
    // array (the F-DEFORM-2 legacy space), not vertex space.
    // Byte proof: CG_06 'Pussy_F' (39 verts / 90 influences): frames
    // (8 @ 36), (8 @ 36), (112 @ 6), (112 @ 6), (8 @ 36) — the 112-
    // float windows fit influence space (180) and exceed vertex
    // space (78); H001 'Ear' (22 verts / 28 influences): key 0 empty
    // (count 0), key 1 carries a deferred bezier in absolute units
    // (2.0899, 0.0, 2.3125, 0.2530 — control points inside the
    // 2.0333→2.3667 time span) and a full 56-float window at start 0.
    // The block below mirrors read_animation_v42's deform arm,
    // including its curve reader (curve_v42) and the consume-and-drop
    // sequence arm.
    let skin_count = r.count("deform skin")?;
    for _ in 0..skin_count {
        let skin_idx = r.varint_pos()? as usize;
        let slot_count = r.count("deform slot")?;
        for _ in 0..slot_count {
            let slot = r.varint_pos()? as usize;
            let tl_count = r.count("deform timeline")?;
            for _ in 0..tl_count {
                let name = ctx.ref_string(r)?.unwrap_or_default();
                let ttype = r.byte()?;
                let frames = r.count("deform keyframe")?;
                match ttype {
                    0 => {
                        let _hdr = r.varint_pos()?;
                        let mut keys: Vec<DeformKey> = Vec::with_capacity(cap(frames));
                        for i in 0..frames {
                            let time = r.float()?;
                            if i >= 1 {
                                let c = r.curve_v42(1)?;
                                keys[i - 1].curve = c;
                            }
                            let count = r.varint_pos()? as usize;
                            let (offset, vertices) = if count == 0 {
                                (0, Vec::new())
                            } else {
                                let start = r.varint_pos()? as usize;
                                let mut vs = Vec::with_capacity(cap(count));
                                for _ in 0..count {
                                    vs.push(r.float()?);
                                }
                                (start, vs)
                            };
                            keys.push(DeformKey {
                                time,
                                offset,
                                vertices,
                                curve: Curve::Linear,
                            });
                        }
                        anim.deform.push((skin_idx, slot, name, keys));
                    }
                    1 => {
                        // sequence timeline: consume and drop (the
                        // model has no sequence timeline type), as in
                        // the v42 reader.
                        for _ in 0..frames {
                            let _time = r.float()?;
                            let _packed = r.int()?;
                            let _delay = r.float()?;
                        }
                    }
                    t => {
                        return Err(format!(
                            "SPN-READ-DEFORM-TIMELINE: unknown type {t} in {}",
                            anim.name
                        ))
                    }
                }
            }
        }
    }
    // draw order (stock layout)
    let do_count = r.count("draw order keyframe")?;
    for _ in 0..do_count {
        let time = r.float()?;
        let changes = r.count("draw order change")?;
        let mut ch = Vec::with_capacity(cap(changes));
        for _ in 0..changes {
            let slot = r.varint_pos()? as usize;
            let amount = r.varint_plain_i32()?;
            ch.push((slot, amount));
        }
        anim.draw_order.push((time, ch));
    }
    // events (stock layout)
    let ev_count = r.count("anim event")?;
    for _ in 0..ev_count {
        let time = r.float()?;
        let idx = r.varint_pos()? as usize;
        let int = r.varint_signed()?;
        let float = r.float()?;
        let has_string = r.boolean()?;
        let string = if has_string { r.string()? } else { None };
        let has_audio = skel
            .events
            .get(idx)
            .map(|e| e.audio.is_some())
            .unwrap_or(false);
        if has_audio {
            let _ = r.float()?;
            let _ = r.float()?;
        }
        anim.events.push((time, idx, int, float, string));
    }
    Ok(anim)
}

impl<'a> Reader<'a> {
    /// 4.2 curve: the type-byte mapping differs from 3.8/4.1 —
    /// 0 = linear, 1 = stepped, 2 = bezier (byte-adjudicated against
    /// oracle output, FUCKSTONE-DELTA.md §3g). A bezier carries 4
    /// floats PER CHANNEL; the model stores one curve per key, so
    /// channel 0 is kept and the remaining channels' floats are
    /// consumed and dropped (the JSON reader degrades multi-channel
    /// beziers further, to Linear).
    fn curve_v42(&mut self, channels: usize) -> Result<Curve, String> {
        match self.byte()? {
            0 => Ok(Curve::Linear),
            1 => Ok(Curve::Stepped),
            2 => {
                let first = [self.float()?, self.float()?, self.float()?, self.float()?];
                for _ in 1..channels.max(1) {
                    for _ in 0..4 {
                        let _ = self.float()?;
                    }
                }
                Ok(Curve::Bezier(first))
            }
            t => Err(format!(
                "SPN-READ-CURVE: unknown curve type {t} in {} at offset {}",
                self.ctx, self.pos
            )),
        }
    }
}

/// 4.2 value-timeline key loop ("H2" scheme, byte-adjudicated on the
/// Fuckstone payloads, FUCKSTONE-DELTA.md §3g): a leading varint
/// (bezier count x channels, informational only), then per key:
/// time, values, and — from the second key on — the PREVIOUS key's
/// curve (curves are deferred by one key; the last key carries no
/// curve of its own).
fn keys_v42<'x, T, F>(
    r: &mut Reader<'x>,
    frames: usize,
    channels: usize,
    mut read_value: F,
) -> Result<Vec<Key<T>>, String>
where
    F: FnMut(&mut Reader<'x>) -> Result<T, String>,
{
    let _hdr = r.varint_pos()?;
    let mut keys: Vec<Key<T>> = Vec::with_capacity(cap(frames));
    for i in 0..frames {
        let time = r.float()?;
        let value = read_value(r)?;
        keys.push(Key {
            time,
            value,
            curve: Curve::Linear,
        });
        if i >= 1 {
            let c = r.curve_v42(channels)?;
            keys[i - 1].curve = c;
        }
    }
    Ok(keys)
}

/// 4.2 animation reader. The whole section grammar was byte-adjudicated
/// on the 63 Fuckstone 4.2.32 payloads against a data-level oracle and
/// validated EOF-exact over all 63 in a Python walker before this port
/// (FUCKSTONE-DELTA.md §3g). It differs from the pre-4.2 grammar in
/// the curve scheme (H2 deferred curves, per-channel beziers, 4.2
/// type-byte mapping), the bone/slot timeline type maps, the packed
/// IK key byte, six-value transform keys, and the deform vertex-block
/// shape. Pre-4.2 animations keep read_animation.
fn read_animation_v42(r: &mut Reader, ctx: &Ctx, skel: &SkeletonData) -> Result<Animation, String> {
    let mut anim = Animation::default();
    anim.name = r.string_req()?;
    r.set_ctx(&format!("animation {}", anim.name));
    if std::env::var_os("SPN_DEBUG").is_some() {
        eprintln!("SPN-DBG anim {:?} starts off={}", anim.name, r.pos);
    }
    // Leading total-timeline varint (byte-adjudicated on God_Light).
    let _total_timelines = r.varint_pos()?;
    // slot timelines
    let slot_count = r.count("anim slot")?;
    for _ in 0..slot_count {
        let slot = r.varint_pos()? as usize;
        let tl_count = r.count("slot timeline")?;
        if std::env::var_os("SPN_DEBUG").is_some() {
            eprintln!("SPN-DBG slot {} tls={} off={}", slot, tl_count, r.pos);
        }
        let mut tls = Vec::with_capacity(cap(tl_count));
        for _ in 0..tl_count {
            let ttype = r.byte()?;
            let frames = r.count("slot keyframe")?;
            if std::env::var_os("SPN_DEBUG").is_some() {
                eprintln!(
                    "SPN-DBG slot-tl type={} frames={} off={}",
                    ttype, frames, r.pos
                );
            }
            match ttype {
                0 => {
                    // attachment: no header varint, no curves
                    let mut keys = Vec::with_capacity(cap(frames));
                    for _ in 0..frames {
                        let time = r.float()?;
                        let name = ctx.ref_string(r)?;
                        keys.push((time, name));
                    }
                    tls.push(SlotTimeline::Attachment(keys));
                }
                1 => {
                    let keys = keys_v42(r, frames, 4, |r| r.color())?;
                    tls.push(SlotTimeline::Color(keys));
                }
                2 => {
                    // two-color: never occurs in the corpus; carried
                    // on the walker's hypothesis (two int32 colors).
                    let keys = keys_v42(r, frames, 4, |r| {
                        let light = r.color()?;
                        let dark = r.color()?;
                        Ok((light, dark))
                    })?;
                    tls.push(SlotTimeline::TwoColor(keys));
                }
                3 => {
                    // rgb: never occurs in the corpus; carried on the
                    // walker's hypothesis (one int32 color, 3 channels).
                    let keys = keys_v42(r, frames, 3, |r| {
                        let c = r.color()?;
                        Ok([c[0], c[1], c[2]])
                    })?;
                    tls.push(SlotTimeline::Rgb(keys));
                }
                5 => {
                    // alpha is ONE BYTE per key (value = byte / 255),
                    // byte-adjudicated on Main_menu + Cat_sex. (The
                    // pre-adjudication guess "type 4 = alpha float" is
                    // disproven; type 4 is refused by name below.)
                    let keys = keys_v42(r, frames, 1, |r| Ok(r.byte()? as f32 / 255.0))?;
                    tls.push(SlotTimeline::Alpha(keys));
                }
                t => {
                    return Err(format!(
                        "SPN-READ-SLOT-TIMELINE: unknown type {t} in {}",
                        anim.name
                    ))
                }
            }
        }
        anim.slots.insert(slot, tls);
    }
    // bone timelines: 4.2 type map (byte-adjudicated; types 2/3/5/6/8/9
    // are the single-axis variants, 4 = scale, 7 = shear)
    let bone_count = r.count("anim bone")?;
    for _ in 0..bone_count {
        let bone = r.varint_pos()? as usize;
        let tl_count = r.count("bone timeline")?;
        if std::env::var_os("SPN_DEBUG").is_some() {
            eprintln!("SPN-DBG bone {} tls={} off={}", bone, tl_count, r.pos);
        }
        let mut tls = Vec::with_capacity(cap(tl_count));
        for _ in 0..tl_count {
            let ttype = r.byte()?;
            let frames = r.count("bone keyframe")?;
            if std::env::var_os("SPN_DEBUG").is_some() {
                eprintln!(
                    "SPN-DBG bone-tl type={} frames={} off={}",
                    ttype, frames, r.pos
                );
            }
            match ttype {
                0 => tls.push(BoneTimeline::Rotate(keys_v42(r, frames, 1, |r| r.float())?)),
                1 => tls.push(BoneTimeline::Translate(keys_v42(r, frames, 2, |r| {
                    Ok((r.float()?, r.float()?))
                })?)),
                2 => tls.push(BoneTimeline::TranslateX(keys_v42(r, frames, 1, |r| {
                    r.float()
                })?)),
                3 => tls.push(BoneTimeline::TranslateY(keys_v42(r, frames, 1, |r| {
                    r.float()
                })?)),
                4 => tls.push(BoneTimeline::Scale(keys_v42(r, frames, 2, |r| {
                    Ok((r.float()?, r.float()?))
                })?)),
                5 => tls.push(BoneTimeline::ScaleX(keys_v42(r, frames, 1, |r| r.float())?)),
                6 => tls.push(BoneTimeline::ScaleY(keys_v42(r, frames, 1, |r| r.float())?)),
                7 => tls.push(BoneTimeline::Shear(keys_v42(r, frames, 2, |r| {
                    Ok((r.float()?, r.float()?))
                })?)),
                8 => tls.push(BoneTimeline::ShearX(keys_v42(r, frames, 1, |r| r.float())?)),
                9 => tls.push(BoneTimeline::ShearY(keys_v42(r, frames, 1, |r| r.float())?)),
                t => {
                    return Err(format!(
                        "SPN-READ-BONE-TIMELINE: unknown type {t} in {}",
                        anim.name
                    ))
                }
            }
        }
        anim.bones.insert(bone, tls);
    }
    // ik timelines: packed per-key byte (byte-adjudicated, §3g)
    let ik_count = r.count("ik timeline")?;
    for _ in 0..ik_count {
        let idx = r.varint_pos()? as usize;
        let frames = r.count("ik keyframe")?;
        let _hdr = r.varint_pos()?;
        let mut keys: Vec<IkKey> = Vec::with_capacity(cap(frames));
        for i in 0..frames {
            // bits 0-1: mix class (01 = 1.0, 10 = 0.0, 11 = float
            // follows; 00 unobserved, read as the 1.0 default).
            // bit 2: softness float follows. bit 3: bendPositive
            // value. bit 4: compress value (assigned by elimination;
            // no corpus sample sets it). bit 5: stretch value.
            // bit 6: the PREVIOUS key's curve is stepped. bit 7: the
            // PREVIOUS key's curve is a 2-channel bezier (8 floats
            // follow this key's values; channel 0 is kept).
            let xb = r.byte()?;
            let time = r.float()?;
            let mix = match xb & 0x03 {
                3 => r.float()?,
                2 => 0.0,
                _ => 1.0,
            };
            let softness = if xb & 0x04 != 0 { r.float()? } else { 0.0 };
            if i >= 1 {
                keys[i - 1].curve = if xb & 0x80 != 0 {
                    let first = [r.float()?, r.float()?, r.float()?, r.float()?];
                    for _ in 0..4 {
                        let _ = r.float()?;
                    }
                    Curve::Bezier(first)
                } else if xb & 0x40 != 0 {
                    Curve::Stepped
                } else {
                    Curve::Linear
                };
            }
            keys.push(IkKey {
                time,
                mix,
                softness,
                bend_positive: xb & 0x08 != 0,
                compress: xb & 0x10 != 0,
                stretch: xb & 0x20 != 0,
                curve: Curve::Linear,
            });
        }
        anim.ik.push((idx, keys));
    }
    // transform timelines: SIX mix values per key, 6 curve channels
    let tc_count = r.count("transform timeline")?;
    for _ in 0..tc_count {
        let idx = r.varint_pos()? as usize;
        let frames = r.count("transform keyframe")?;
        let raw = keys_v42(r, frames, 6, |r| -> Result<[f32; 6], String> {
            Ok([
                r.float()?,
                r.float()?,
                r.float()?,
                r.float()?,
                r.float()?,
                r.float()?,
            ])
        })?;
        // Stored order [rotate, x, y, scaleX, scaleY, shearY]; the
        // model's four-mix compression keeps rotate/x/scaleX/shearY
        // (mixY and mixScaleY dropped, as in setup and the JSON reader).
        let keys = raw
            .into_iter()
            .map(|k| TransformKey {
                translate_mix_y: k.value[2],
                scale_mix_y: k.value[4],
                ..TransformKey::new(
                    k.time, k.value[0], k.value[1], k.value[3], k.value[5], k.curve,
                )
            })
            .collect();
        anim.transform.push((idx, keys));
    }
    // path timelines: position/spacing carry 1 value, mix carries 3
    let pc_count = r.count("path timeline entry")?;
    for _ in 0..pc_count {
        let idx = r.varint_pos()? as usize;
        let tl_count = r.count("path timeline")?;
        for _ in 0..tl_count {
            let ttype = r.byte()?;
            let frames = r.count("path keyframe")?;
            let keys: Vec<(f32, f32, f32, Curve)> = match ttype {
                0 | 1 => keys_v42(r, frames, 1, |r| r.float())?
                    .into_iter()
                    .map(|k| (k.time, k.value, 0.0, k.curve))
                    .collect(),
                2 => keys_v42(r, frames, 3, |r| -> Result<[f32; 3], String> {
                    Ok([r.float()?, r.float()?, r.float()?])
                })?
                .into_iter()
                // mixY (third value) dropped: the model carries one
                // translate mix, as in setup and the JSON reader.
                .map(|k| (k.time, k.value[0], k.value[1], k.curve))
                .collect(),
                t => return Err(format!("SPN-READ-PATH-TIMELINE: unknown type {t}")),
            };
            anim.path.push((idx, ttype, keys));
        }
    }
    // physics timelines: sub-type ids byte-adjudicated against oracle
    // property names (Genie, Dominika, Cat_sex). Every observed
    // sub-type carries one float per key. Ids 3, 4 and 8+ never occur
    // in the corpus; refuse them by name rather than guess a value
    // count.
    let ph_count = r.count("physics timeline entry")?;
    for _ in 0..ph_count {
        let idx = r.varint_pos()? as usize;
        let tl_count = r.count("physics timeline")?;
        let mut props = Vec::new();
        for _ in 0..tl_count {
            let ttype = r.byte()?;
            let label = match ttype {
                0 => "inertia",
                1 => "strength",
                2 => "damping",
                5 => "wind",
                6 => "gravity",
                7 => "mix",
                t => {
                    return Err(format!(
                        "SPN-READ-PHYSICS-TIMELINE: unknown type {t} in {}",
                        anim.name
                    ))
                }
            };
            let frames = r.count("physics keyframe")?;
            let keys = keys_v42(r, frames, 1, |r| r.float())?;
            // Matrix build #7 (KSP-D09): full key series carried —
            // previously only each sub-timeline's first key was kept.
            props.push(PhysicsTimeline {
                property: label.to_string(),
                keys,
            });
        }
        anim.physics.push((idx, props));
    }
    // attachment timelines (per skin): deform + sequence
    let skin_count = r.count("deform skin")?;
    for _ in 0..skin_count {
        let skin_idx = r.varint_pos()? as usize;
        let slot_count = r.count("deform slot")?;
        for _ in 0..slot_count {
            let slot = r.varint_pos()? as usize;
            let tl_count = r.count("deform timeline")?;
            for _ in 0..tl_count {
                let name = ctx.ref_string(r)?.unwrap_or_default();
                let ttype = r.byte()?;
                let frames = r.count("deform keyframe")?;
                match ttype {
                    0 => {
                        let _hdr = r.varint_pos()?;
                        let mut keys: Vec<DeformKey> = Vec::with_capacity(cap(frames));
                        for i in 0..frames {
                            let time = r.float()?;
                            if i >= 1 {
                                // deform curves are deferred like the
                                // other timelines but sit BEFORE this
                                // key's vertex block
                                let c = r.curve_v42(1)?;
                                keys[i - 1].curve = c;
                            }
                            // 4.2 vertex blocks are (count, start,
                            // floats) — a sparse span, not the
                            // pre-4.2 (end, start) range; count 0 is
                            // a whole empty key with no start varint.
                            let count = r.varint_pos()? as usize;
                            let (offset, vertices) = if count == 0 {
                                (0, Vec::new())
                            } else {
                                let start = r.varint_pos()? as usize;
                                let mut vs = Vec::with_capacity(cap(count));
                                for _ in 0..count {
                                    vs.push(r.float()?);
                                }
                                (start, vs)
                            };
                            keys.push(DeformKey {
                                time,
                                offset,
                                vertices,
                                curve: Curve::Linear,
                            });
                        }
                        anim.deform.push((skin_idx, slot, name, keys));
                    }
                    1 => {
                        // sequence: time, one packed BE int32
                        // ((index << 4) | mode; 1 = once, 2 = loop,
                        // byte-adjudicated), delay. Matrix build #7
                        // (KSP-D07): carried into anim.sequences —
                        // the same model shape the 4.3 JSON reader
                        // fills — instead of dropped.
                        let mut keys: Vec<SequenceKey> = Vec::with_capacity(cap(frames));
                        for _ in 0..frames {
                            let time = r.float()?;
                            let packed = r.int()?;
                            let delay = r.float()?;
                            let mode = match packed & 0xF {
                                1 => "once".to_string(),
                                2 => "loop".to_string(),
                                m => format!("mode{m}"),
                            };
                            keys.push(SequenceKey {
                                time,
                                mode,
                                index: packed >> 4,
                                delay,
                            });
                        }
                        anim.sequences.push((skin_idx, slot, name.clone(), keys));
                    }
                    t => {
                        return Err(format!(
                            "SPN-READ-DEFORM-TIMELINE: unknown type {t} in {}",
                            anim.name
                        ))
                    }
                }
            }
        }
    }
    // draw order
    let do_count = r.count("draw order keyframe")?;
    for _ in 0..do_count {
        let time = r.float()?;
        let changes = r.count("draw order change")?;
        let mut ch = Vec::with_capacity(cap(changes));
        for _ in 0..changes {
            let slot = r.varint_pos()? as usize;
            // Draw-order offsets are plain i32 varints, NOT zigzag
            // (see varint_plain_i32; EMIT-CURE.md).
            let amount = r.varint_plain_i32()?;
            ch.push((slot, amount));
        }
        anim.draw_order.push((time, ch));
    }
    // events
    let ev_count = r.count("anim event")?;
    for _ in 0..ev_count {
        let time = r.float()?;
        let idx = r.varint_pos()? as usize;
        let int = r.varint_signed()?;
        let float = r.float()?;
        let has_string = r.boolean()?;
        let string = if has_string { r.string()? } else { None };
        // volume/balance are stored when the event definition has audio
        let has_audio = skel
            .events
            .get(idx)
            .map(|e| e.audio.is_some())
            .unwrap_or(false);
        if has_audio {
            let _ = r.float()?;
            let _ = r.float()?;
        }
        anim.events.push((time, idx, int, float, string));
    }
    Ok(anim)
}
