//! The white outdoors past the loft's window: bare trunks carrying the
//! space's hue in their leaves, standing out where the ground dissolves into
//! the sky.

use std::f32::consts::TAU;

use wired_guest::{
    LOCKED,
    color::document_color,
    math::{
        Color,
        Transform,
        Vec3,
    },
    style::PANEL,
};

use crate::{
    unavi::shapes::api::{
        Cuboid,
        Cylinder,
    },
    wired::scene::{
        document::{
            Document,
            Layer,
        },
        properties::{
            Material,
            Property,
        },
    },
};

/// Trunks planted, and the ring they stand in.
const TREES: u64 = 12;
const NEAREST: f32 = 17.0;
const SPREAD: f32 = 9.0;
/// Trunk and canopy proportions.
const TRUNK_HEIGHT: (f32, f32) = (2.8, 5.0);
const TRUNK_RADIUS: (f32, f32) = (0.09, 0.16);
const CANOPY: (f32, f32) = (1.3, 2.4);
/// How far the space's hue is mixed into white for the leaves.
const LEAF_LEAN: f32 = 0.6;
const TRUNK_ROUGHNESS: f32 = 0.85;

/// A word of `id` and a salt as a fraction in `[0, 1)`.
fn unit(word: u64, salt: u64) -> f32 {
    let mixed = word.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ salt.wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    (mixed >> 40) as f32 / (1_u64 << 24) as f32
}

fn leaf(hue: Color) -> Color {
    Color::rgb(
        (hue.r - PANEL.r).mul_add(LEAF_LEAN, PANEL.r),
        (hue.g - PANEL.g).mul_add(LEAF_LEAN, PANEL.g),
        (hue.b - PANEL.b).mul_add(LEAF_LEAN, PANEL.b),
    )
}

fn paint(colour: Color, roughness: f32) -> Material {
    Material {
        base_color: Some(colour),
        metallic: Some(0.0),
        roughness: Some(roughness),
        ..Material::default()
    }
}

pub fn build(doc: &Document, id: (u64, u64, u64, u64)) -> anyhow::Result<()> {
    let leaves = leaf(document_color(id));
    let root = doc.create_prim(Layer::Local, None)?;

    let mut batch = doc
        .local()
        .set(root, Property::Name("outdoors".to_owned()))
        .set(root, Property::Transform(Transform::IDENTITY))
        .set(root, Property::Custom((LOCKED.to_owned(), vec![1])));

    for i in 0..TREES {
        let angle = TAU * unit(id.1, i);
        let radius = SPREAD.mul_add(unit(id.2, i), NEAREST);
        let height = lerp(TRUNK_HEIGHT, unit(id.3, i));
        let gauge = lerp(TRUNK_RADIUS, unit(id.0, i));
        let crown = lerp(CANOPY, unit(id.2, i ^ 0x5D));
        let at = Vec3::new(radius * angle.sin(), 0.0, radius * angle.cos());

        let trunk = Cylinder::new(gauge, height);
        trunk.set_resolution(12)?;
        let prim = trunk.mesh()?;
        batch = batch
            .set(prim, Property::Parent(Some(root)))
            .set(
                prim,
                Property::Transform(Transform::from_translation(at + Vec3::Y * (height * 0.5))),
            )
            .set(prim, Property::Material(paint(PANEL, TRUNK_ROUGHNESS)));

        // Two boxes of leaves, the upper one smaller, give a canopy without a
        // third shape to keep in step with them.
        for (index, scale) in [(0_u64, 1.0_f32), (1, 0.62)] {
            let size = Vec3::new(crown * scale, crown * scale * 0.72, crown * scale);
            let lift = height * if index == 0 { 0.86 } else { 1.06 };
            let drift = crown * 0.18;
            let swing = unit(id.0, i.wrapping_add(index)).mul_add(2.0, -1.0);

            let shape = Cuboid::new(size);
            let box_prim = shape.mesh()?;
            batch = batch
                .set(box_prim, Property::Parent(Some(root)))
                .set(
                    box_prim,
                    Property::Transform(Transform::from_translation(
                        at + Vec3::new(drift * swing, lift, drift * -swing),
                    )),
                )
                .set(box_prim, Property::Material(paint(leaves, 0.9)));
        }
    }

    batch.flush()?;
    Ok(())
}

fn lerp((low, high): (f32, f32), t: f32) -> f32 {
    (high - low).mul_add(t, low)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ground::GROUND_RADIUS,
        room::WINDOW_WALL_Z,
    };

    #[test]
    fn every_tree_stands_past_the_window_and_on_the_ground() {
        for i in 0..TREES {
            let angle = TAU * unit(1234, i);
            let radius = NEAREST + SPREAD * unit(5678, i);
            let at = Vec3::new(radius * angle.sin(), 0.0, radius * angle.cos());
            assert!(
                at.z > WINDOW_WALL_Z || at.length() > WINDOW_WALL_Z,
                "a tree at {at} crowds the window"
            );
            assert!(
                at.length() + 3.0 < GROUND_RADIUS,
                "a tree at {at} is off the ground"
            );
        }
    }

    #[test]
    fn trees_are_spread_around_the_ring() {
        let mut near = 0;
        let mut far = 0;
        for i in 0..TREES {
            if unit(1, i) < 0.5 {
                near += 1;
            } else {
                far += 1;
            }
        }
        assert!(near > 0 && far > 0, "the ring is one-sided");
    }
}
