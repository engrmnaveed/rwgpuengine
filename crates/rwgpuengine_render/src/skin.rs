//! Skinned models: skeletons from `[[part]]` + `parent`, automatic joint
//! weights, procedural walk and idle poses, and vertex skinning (ADR 0043).
//!
//! A model with at least one `[[part]]` that names a `parent` builds a
//! [`Skeleton`] (bone 0 is the root `"body"`, followed by every named part
//! parent-before-child). Its mesh is baked once at rest in centered coordinates
//! (one copy per palette for any number of headings or poses), and every vertex
//! within [`BLEND_METRES`] (12 cm) of a joint blends smoothly between the two
//! bones meeting there.
//!
//! Both renderers apply the exact same two-bone skinning formula
//! ([`skin_point`] / [`skin_dir`] here and `skin_vec` in `shader.wgsl`). Every
//! angle uses the engine's owned [`sin_cos_deg64`].

use std::sync::Arc;

use rwgpuengine_core::math::sin_cos_deg64;
use rwgpuengine_data::{Axis, ShapeDef};

use crate::model::Pose;

/// Maximum bones per skinned skeleton (root `"body"` plus up to 15 parts).
pub const MAX_BONES: usize = rwgpuengine_core::limits::SKELETON_BONES.value as usize;

/// How near a joint a vertex must be, in metres, to blend with the adjacent bone.
pub const BLEND_METRES: f32 = 0.12;

/// Distance walked per full two-step stride cycle, in metres.
pub const STRIDE_METRES: f64 = 1.35;

/// Pre-classified bone role for fast zero-allocation procedural posing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum BoneRole {
    Body = 0,
    Spine,
    Head,
    ThighL,
    ShinL,
    FootL,
    ThighR,
    ShinR,
    FootR,
    ArmL,
    ForeL,
    ArmR,
    ForeR,
    Other,
}

impl BoneRole {
    fn of(name: &str) -> BoneRole {
        match name {
            "body" => BoneRole::Body,
            "spine" => BoneRole::Spine,
            "head" => BoneRole::Head,
            "thigh_l" => BoneRole::ThighL,
            "shin_l" => BoneRole::ShinL,
            "foot_l" => BoneRole::FootL,
            "thigh_r" => BoneRole::ThighR,
            "shin_r" => BoneRole::ShinR,
            "foot_r" => BoneRole::FootR,
            "arm_l" => BoneRole::ArmL,
            "fore_l" => BoneRole::ForeL,
            "arm_r" => BoneRole::ArmR,
            "fore_r" => BoneRole::ForeR,
            _ => BoneRole::Other,
        }
    }
}

/// One bone of a [`Skeleton`], ordered parent-before-child.
#[derive(Clone, Debug, PartialEq)]
pub struct BoneDef {
    pub name: Arc<str>,
    /// Index of parent bone, or `u8::MAX` for the root (`"body"`).
    pub parent: u8,
    /// Joint pivot in centered model coordinates (relative to footprint middle).
    pub pivot: [f32; 3],
    pub axis: Axis,
    pub role: BoneRole,
}

/// A bone hierarchy extracted from a model's `[[part]]` definitions.
#[derive(Clone, Debug, PartialEq)]
pub struct Skeleton {
    pub bones: Vec<BoneDef>,
}

impl Skeleton {
    /// Extract a skeleton when the shape list defines a bone hierarchy (at
    /// least one `[[part]]` with a `parent`, i.e., a part chain of length >= 2).
    /// Returns `None` for plain models and flat-part models (ADR 0036).
    #[inline(never)]
    pub fn from_shapes(shapes: &[ShapeDef], footprint: [i32; 2]) -> Option<Skeleton> {
        if !shapes.iter().any(|s| s.more().parts.len() >= 2) {
            return None;
        }
        let mid = [footprint[0].max(1) as f32 * 0.5, footprint[1].max(1) as f32 * 0.5, 0.0];
        let mut bones = vec![BoneDef {
            name: Arc::from("body"),
            parent: u8::MAX,
            pivot: [0.0; 3],
            axis: Axis::Z,
            role: BoneRole::Body,
        }];
        // Each shape's `parts` runs [leaf, parent, grandparent, ...], so walking
        // in reverse guarantees every parent is inserted before its children.
        for s in shapes {
            let mut parent = 0u8;
            for link in s.more().parts.iter().rev() {
                if let Some(idx) = bones.iter().position(|b| *b.name == *link.name) {
                    parent = idx as u8;
                } else if bones.len() < MAX_BONES {
                    let idx = bones.len() as u8;
                    bones.push(BoneDef {
                        name: link.name.clone(),
                        parent,
                        pivot: [link.pivot[0] - mid[0], link.pivot[1] - mid[1], link.pivot[2]],
                        axis: link.axis,
                        role: BoneRole::of(&link.name),
                    });
                    parent = idx;
                }
            }
        }
        Some(Skeleton { bones })
    }

    /// Bone index for a shape (its immediate `part`, or 0 for `"body"`).
    pub fn shape_bone(&self, shape: &ShapeDef) -> u8 {
        let Some(first) = shape.more().parts.first() else {
            return 0;
        };
        self.bones.iter().position(|b| *b.name == *first.name).unwrap_or(0) as u8
    }

    pub fn len(&self) -> usize {
        self.bones.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bones.is_empty()
    }
}

/// One bone's 3 x 4 affine transform (`[r0, r1, r2]`, matching GPU `array<vec4<f32>>`).
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct BoneMat {
    pub rows: [[f32; 4]; 3],
}

impl BoneMat {
    pub const IDENTITY: BoneMat = BoneMat { rows: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]] };

    #[inline]
    pub fn translate(t: [f32; 3]) -> BoneMat {
        BoneMat { rows: [[1.0, 0.0, 0.0, t[0]], [0.0, 1.0, 0.0, t[1]], [0.0, 0.0, 1.0, t[2]]] }
    }

    /// Turn about Z (yaw), then Y (pitch), then X (roll), in degrees (E10 `Xf::turn`).
    #[inline(never)]
    pub fn turn(yaw: f32, pitch: f32, roll: f32) -> BoneMat {
        let (sy, cy) = sc(yaw);
        let (sp, cp) = sc(pitch);
        let (sr, cr) = sc(roll);
        // Rz * Ry * Rx expanded directly (exact same ops as two 3x3 multiplies when angles are 0).
        let r00 = cy * cp;
        let r01 = cy * sp * sr - sy * cr;
        let r02 = cy * sp * cr + sy * sr;
        let r10 = sy * cp;
        let r11 = sy * sp * sr + cy * cr;
        let r12 = sy * sp * cr - cy * sr;
        let r20 = -sp;
        let r21 = cp * sr;
        let r22 = cp * cr;
        BoneMat { rows: [[r00, r01, r02, 0.0], [r10, r11, r12, 0.0], [r20, r21, r22, 0.0]] }
    }

    #[inline(never)]
    pub fn turn_z(yaw: f64) -> BoneMat {
        let (s, c) = sin_cos_deg64(yaw);
        let (sy, cy) = (s as f32, c as f32);
        BoneMat { rows: [[cy, -sy, 0.0, 0.0], [sy, cy, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]] }
    }

    #[inline(never)]
    pub fn about(mut self, c: [f32; 3]) -> BoneMat {
        let d = self.dir(c);
        self.rows[0][3] += c[0] - d[0];
        self.rows[1][3] += c[1] - d[1];
        self.rows[2][3] += c[2] - d[2];
        self
    }

    #[inline]
    pub fn dir(&self, v: [f32; 3]) -> [f32; 3] {
        let r = &self.rows;
        [
            r[0][0] * v[0] + r[0][1] * v[1] + r[0][2] * v[2],
            r[1][0] * v[0] + r[1][1] * v[1] + r[1][2] * v[2],
            r[2][0] * v[0] + r[2][1] * v[1] + r[2][2] * v[2],
        ]
    }

    #[inline]
    pub fn point(&self, v: [f32; 3]) -> [f32; 3] {
        let r = &self.rows;
        [
            r[0][0] * v[0] + r[0][1] * v[1] + r[0][2] * v[2] + r[0][3],
            r[1][0] * v[0] + r[1][1] * v[1] + r[1][2] * v[2] + r[1][3],
            r[2][0] * v[0] + r[2][1] * v[1] + r[2][2] * v[2] + r[2][3],
        ]
    }

    /// Compose `self * inner` (apply `inner`, then `self`).
    #[inline(never)]
    pub fn after(&self, inner: &BoneMat) -> BoneMat {
        let (a, b) = (&self.rows, &inner.rows);
        let mut out = [[0.0f32; 4]; 3];
        for i in 0..3 {
            for j in 0..3 {
                out[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
            }
            out[i][3] = a[i][0] * b[0][3] + a[i][1] * b[1][3] + a[i][2] * b[2][3] + a[i][3];
        }
        BoneMat { rows: out }
    }
}

#[inline(never)]
fn sc(deg: f32) -> (f32, f32) {
    if deg == 0.0 {
        return (0.0, 1.0);
    }
    let (s, c) = sin_cos_deg64(f64::from(deg));
    (s as f32, c as f32)
}

/// Pack two bone indices (`b0`, `b1`) and the second bone's weight (`w1` in `0..=1`)
/// into one `u32` (low byte `b0`, byte 1 `b1`, high 16 bits quantized `w1`).
#[inline]
pub fn skin_code(b0: u8, b1: u8, w1: f32) -> u32 {
    let q = (w1.clamp(0.0, 1.0) * 65535.0 + 0.5).floor() as u32;
    u32::from(b0) | (u32::from(b1) << 8) | (q << 16)
}

/// Assign two-bone skin codes for every vertex of a rest-pose mesh. Each vertex
/// belongs to its shape's bone and, within `BLEND_METRES` of an incident joint,
/// blends linearly up to 0.5 with the bone on the other side of that joint.
#[inline(never)]
pub fn skin_weights(points: &[[f32; 3]], vertex_bones: &[u8], skel: &Skeleton, cell_m: f32) -> Vec<u32> {
    let blend = BLEND_METRES / cell_m.max(1e-3);
    let blend2 = blend * blend;
    let bones = &skel.bones;
    points
        .iter()
        .zip(vertex_bones.iter().copied())
        .map(|(&p, b)| {
            let bi = usize::from(b).min(bones.len().saturating_sub(1));
            let mut best_d2 = blend2;
            let mut best_other = u8::MAX;
            let mut consider = |pivot: [f32; 3], other: u8| {
                let d = [p[0] - pivot[0], p[1] - pivot[1], p[2] - pivot[2]];
                let d2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
                if d2 < best_d2 {
                    best_d2 = d2;
                    best_other = other;
                }
            };
            if bones[bi].parent != u8::MAX {
                consider(bones[bi].pivot, bones[bi].parent);
            }
            for (c, bone) in bones.iter().enumerate() {
                if bone.parent == b {
                    consider(bone.pivot, c as u8);
                }
            }
            if best_other != u8::MAX {
                let d = best_d2.sqrt();
                skin_code(b, best_other, 0.5 * (1.0 - d / blend))
            } else {
                skin_code(b, b, 0.0)
            }
        })
        .collect()
}

/// Transform a point through its two bones (matching `skin_vec` in `shader.wgsl`).
#[inline(never)]
pub fn skin_point(bones: &[BoneMat], code: u32, p: [f32; 3]) -> [f32; 3] {
    let b0 = (code & 255) as usize;
    let b1 = ((code >> 8) & 255) as usize;
    let w1 = (code >> 16) as f32 / 65535.0;
    let q0 = bones[b0].point(p);
    if w1 == 0.0 {
        return q0;
    }
    let w0 = 1.0 - w1;
    let q1 = bones[b1].point(p);
    [q0[0] * w0 + q1[0] * w1, q0[1] * w0 + q1[1] * w1, q0[2] * w0 + q1[2] * w1]
}

/// Transform and normalize a direction through its two bones (matching `shader.wgsl`).
#[inline(never)]
pub fn skin_dir(bones: &[BoneMat], code: u32, n: [f32; 3]) -> [f32; 3] {
    let b0 = (code & 255) as usize;
    let b1 = ((code >> 8) & 255) as usize;
    let w1 = (code >> 16) as f32 / 65535.0;
    let d0 = bones[b0].dir(n);
    let m = if w1 == 0.0 {
        d0
    } else {
        let w0 = 1.0 - w1;
        let d1 = bones[b1].dir(n);
        [d0[0] * w0 + d1[0] * w1, d0[1] * w0 + d1[1] * w1, d0[2] * w0 + d1[2] * w1]
    };
    let len = (m[0] * m[0] + m[1] * m[1] + m[2] * m[2]).sqrt();
    if len > 1e-12 { [m[0] / len, m[1] / len, m[2] / len] } else { [0.0, 0.0, 1.0] }
}

#[inline(never)]
fn push_posed_bones(skel: &Skeleton, root: BoneMat, angles: &[[f32; 3]], out: &mut Vec<BoneMat>) -> u32 {
    let base = out.len();
    for (i, bone) in skel.bones.iter().enumerate() {
        let [y, p, r] = angles[i];
        let local = if y == 0.0 && p == 0.0 && r == 0.0 {
            BoneMat::IDENTITY
        } else if bone.parent == u8::MAX {
            BoneMat::turn(y, p, r)
        } else {
            BoneMat::turn(y, p, r).about(bone.pivot)
        };
        let place = if bone.parent == u8::MAX {
            root.after(&local)
        } else {
            out[base + usize::from(bone.parent)].after(&local)
        };
        out.push(place);
    }
    base as u32
}

/// Append a procedural walk pose (E10 `district::walk`) at `phase_turns`
/// rotated by `heading_deg`, directly into `out`. Returns the starting bone index.
#[inline(never)]
pub fn pose_walk_into(skel: &Skeleton, phase_turns: f64, heading_deg: f64, out: &mut Vec<BoneMat>) -> u32 {
    let (s64, c64) = sin_cos_deg64(phase_turns * 360.0);
    let (_, c2_64) = sin_cos_deg64(phase_turns * 720.0);
    let (s, c, c2) = (s64 as f32, c64 as f32, c2_64 as f32);
    let root = BoneMat::turn_z(heading_deg).after(&BoneMat::translate([0.0, 0.0, 0.02 * c2]));
    let mut angles = [[0.0f32; 3]; MAX_BONES];
    for (i, bone) in skel.bones.iter().enumerate() {
        angles[i] = match bone.role {
            BoneRole::Body => [0.0, 0.0, 2.0 * s],
            BoneRole::Spine => [5.0 * s, 3.0, 0.0],
            BoneRole::Head => [-4.0 * s, -2.0, 0.0],
            BoneRole::ThighL => [0.0, -24.0 * s, 0.0],
            BoneRole::ThighR => [0.0, 24.0 * s, 0.0],
            BoneRole::ShinL => [0.0, 6.0 + 32.0 * c.max(0.0), 0.0],
            BoneRole::ShinR => [0.0, 6.0 + 32.0 * (-c).max(0.0), 0.0],
            BoneRole::FootL => [0.0, -8.0 * c.max(0.0) + 6.0 * s, 0.0],
            BoneRole::FootR => [0.0, -8.0 * (-c).max(0.0) - 6.0 * s, 0.0],
            BoneRole::ArmL => [0.0, 18.0 * s, 0.0],
            BoneRole::ArmR => [0.0, -18.0 * s, 0.0],
            BoneRole::ForeL => [0.0, -(12.0 + 10.0 * (-s).max(0.0)), 0.0],
            BoneRole::ForeR => [0.0, -(12.0 + 10.0 * s.max(0.0)), 0.0],
            BoneRole::Other => [0.0, 0.0, 0.0],
        };
    }
    push_posed_bones(skel, root, &angles, out)
}

#[inline(never)]
fn idle_angle(role: BoneRole, breathe: f32, shift: f32, look: f32) -> [f32; 3] {
    match role {
        BoneRole::Body => [0.0, 0.0, 2.0 * shift],
        BoneRole::Spine => [0.0, 1.0 + 1.2 * breathe, -1.5 * shift],
        BoneRole::Head => [10.0 * look, 0.0, 0.0],
        BoneRole::ArmL => [0.0, -2.0, 5.0],
        BoneRole::ArmR => [0.0, -2.0, -5.0],
        BoneRole::ForeL | BoneRole::ForeR => [0.0, -10.0, 0.0],
        BoneRole::ShinL | BoneRole::ShinR => [0.0, 3.0, 0.0],
        BoneRole::ThighL | BoneRole::ThighR => [0.0, -1.5, 0.0],
        BoneRole::FootL | BoneRole::FootR | BoneRole::Other => [0.0, 0.0, 0.0],
    }
}

/// Append a procedural standing idle pose (E10 `district::idle`) at `seconds`
/// rotated by `heading_deg`, directly into `out`. Returns the starting bone index.
#[inline(never)]
pub fn pose_idle_into(skel: &Skeleton, seconds: f64, heading_deg: f64, out: &mut Vec<BoneMat>) -> u32 {
    let breathe = sin_cos_deg64(seconds * 100.0).0 as f32;
    let shift = sin_cos_deg64(seconds * 51.0).0 as f32;
    let look = sin_cos_deg64(seconds * 40.0).0 as f32;
    let root = BoneMat::turn_z(heading_deg).after(&BoneMat::translate([0.0, 0.0, -0.005]));
    let mut angles = [[0.0f32; 3]; MAX_BONES];
    for (i, bone) in skel.bones.iter().enumerate() {
        angles[i] = idle_angle(bone.role, breathe, shift, look);
    }
    push_posed_bones(skel, root, &angles, out)
}

/// Append an explicit `--pose` (`part=degrees`) on a skeleton, rotated by `heading_deg`.
#[inline(never)]
pub fn pose_explicit_into(skel: &Skeleton, pose: &Pose, heading_deg: f64, out: &mut Vec<BoneMat>) -> u32 {
    let root = BoneMat::turn_z(heading_deg);
    let mut angles = [[0.0f32; 3]; MAX_BONES];
    for (i, bone) in skel.bones.iter().enumerate() {
        let deg = pose.0.iter().rev().find(|(n, _)| n == &*bone.name).map_or(0.0, |(_, d)| *d as f32);
        if deg != 0.0 {
            angles[i] = match bone.axis {
                Axis::Z => [deg, 0.0, 0.0],
                Axis::Y => [0.0, deg, 0.0],
                Axis::X => [0.0, 0.0, deg],
            };
        }
    }
    push_posed_bones(skel, root, &angles, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rwgpuengine_core::color::Rgba;
    use rwgpuengine_data::{PartLink, ShapeKind, ShapeMore};

    fn person_skeleton() -> Skeleton {
        let link = |name: &str, pivot: [f32; 3]| PartLink { name: Arc::from(name), pivot, axis: Axis::Y };
        let spine = link("spine", [0.5, 0.5, 1.05]);
        let head = link("head", [0.5, 0.5, 1.49]);
        let thigh_l = link("thigh_l", [0.5, 0.6, 0.92]);
        let shin_l = link("shin_l", [0.5, 0.6, 0.50]);
        let foot_l = link("foot_l", [0.5, 0.6, 0.09]);
        let thigh_r = link("thigh_r", [0.5, 0.4, 0.92]);
        let shin_r = link("shin_r", [0.5, 0.4, 0.50]);
        let foot_r = link("foot_r", [0.5, 0.4, 0.09]);
        let arm_l = link("arm_l", [0.5, 0.72, 1.42]);
        let fore_l = link("fore_l", [0.5, 0.735, 1.14]);
        let arm_r = link("arm_r", [0.5, 0.28, 1.42]);
        let fore_r = link("fore_r", [0.5, 0.265, 1.14]);
        let mk = |parts: Vec<PartLink>| ShapeDef {
            kind: ShapeKind::Box,
            at: [0.4, 0.4, 0.0],
            size: [0.2, 0.2, 0.2],
            color: Rgba::WHITE,
            turn: 0,
            source: 0,
            more: Some(Arc::new(ShapeMore { parts, ..ShapeMore::default() })),
        };
        let shapes = vec![
            mk(vec![]),
            mk(vec![head, spine.clone()]),
            mk(vec![foot_l, shin_l, thigh_l]),
            mk(vec![foot_r, shin_r, thigh_r]),
            mk(vec![fore_l, arm_l, spine.clone()]),
            mk(vec![fore_r, arm_r, spine]),
        ];
        Skeleton::from_shapes(&shapes, [1, 1]).expect("13-bone skeleton")
    }

    #[test]
    fn skeleton_extracts_13_bones_and_weights_joints() {
        let skel = person_skeleton();
        assert_eq!(skel.len(), 13);
        assert_eq!(&*skel.bones[0].name, "body");
        assert_eq!(skel.bones[0].parent, u8::MAX);
        // Every bone's parent precedes it.
        for (i, b) in skel.bones.iter().enumerate().skip(1) {
            assert!(usize::from(b.parent) < i, "bone {} parent out of order", b.name);
        }
        // A vertex right on the left knee joint blends 50/50 between shin_l and thigh_l.
        let thigh_l = skel.bones.iter().position(|b| &*b.name == "thigh_l").unwrap() as u8;
        let shin_l = skel.bones.iter().position(|b| &*b.name == "shin_l").unwrap() as u8;
        let knee = skel.bones[usize::from(shin_l)].pivot;
        // Mid-shin (z = 0.30) is 0.20 m from the knee (0.50) and 0.21 m from the ankle (0.09).
        let mid_shin = [knee[0], knee[1], 0.30];
        let codes = skin_weights(&[knee, mid_shin], &[shin_l, shin_l], &skel, 1.0);
        assert_eq!(codes[0] & 255, u32::from(shin_l));
        assert_eq!((codes[0] >> 8) & 255, u32::from(thigh_l));
        let w1 = (codes[0] >> 16) as f32 / 65535.0;
        assert!((w1 - 0.5).abs() < 1e-3, "knee weight should be 0.5, got {w1}");
        assert_eq!(codes[1] >> 16, 0, "far vertex should have 0 blend weight");
    }

    #[test]
    fn walk_pose_swings_limbs_deterministically() {
        let skel = person_skeleton();
        let mut a = Vec::new();
        let mut b = Vec::new();
        pose_walk_into(&skel, 0.25, 0.0, &mut a);
        pose_walk_into(&skel, 0.75, 0.0, &mut b);
        assert_eq!(a.len(), 13);
        let foot_l = skel.bones.iter().position(|x| &*x.name == "foot_l").unwrap();
        let p = [0.0, 0.1, 0.05];
        let qa = a[foot_l].point(p);
        let qb = b[foot_l].point(p);
        // Foot swings significantly forward vs back between quarter and three-quarter stride.
        assert!((qa[0] - qb[0]).abs() > 0.25, "expected foot swing, got {qa:?} vs {qb:?}");
    }

    #[test]
    fn walk_parts_schema_matches_bone_roles() {
        assert_eq!(rwgpuengine_data::schema::WALK_PARTS.len(), 12);
        for name in rwgpuengine_data::schema::WALK_PARTS {
            assert!(
                !matches!(BoneRole::of(name), BoneRole::Body | BoneRole::Other),
                "schema::WALK_PARTS entry `{name}` has no walk role"
            );
        }
        assert_eq!(BoneRole::of("body"), BoneRole::Body);
        assert_eq!(BoneRole::of("leg_l"), BoneRole::Other);
    }
}
