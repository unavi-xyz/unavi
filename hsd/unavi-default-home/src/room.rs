//! The loft: a white room around spawn, a window onto the outdoors at its
//! near end, and the gate standing against the far wall.
//!
//! The shell is boxes. Its one hue is the space's own, leaned almost to white,
//! carried by a runner from the gate to the window and by the window's
//! reveal. A skylight opening in the ceiling lets the one sun fall in.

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
    unavi::shapes::api::Cuboid,
    wired::scene::{
        document::{
            Document,
            Layer,
        },
        properties::{
            Material,
            Property,
            RigidBody,
        },
    },
};

/// Interior bounds: half the clear width, and the clear Z of each end wall.
pub const HALF_WIDTH: f32 = 5.5;
pub const GATE_WALL_Z: f32 = -11.0;
pub const WINDOW_WALL_Z: f32 = 4.0;
/// Interior height.
pub const HEIGHT: f32 = 3.4;

/// The window's half width and its clear heights.
const WINDOW_HALF: f32 = 3.6;
const WINDOW_SILL: f32 = 0.85;
const WINDOW_HEAD: f32 = 2.85;

/// The skylight's half width and its clear Z.
const SKY_HALF: f32 = 2.2;
const SKY_Z: (f32, f32) = (-6.4, 0.4);

const THICKNESS: f32 = 0.22;
/// How far the space's hue is mixed into white.
const LEAN: f32 = 0.35;
const SHELL_ROUGHNESS: f32 = 0.9;

/// One box of the shell, in the room's own frame.
struct Slab {
    size:      Vec3,
    centre:    Vec3,
    colour:    Color,
    roughness: f32,
    solid:     bool,
}

impl Slab {
    fn material(&self) -> Material {
        Material {
            base_color: Some(self.colour),
            metallic: Some(0.0),
            roughness: Some(self.roughness),
            ..Material::default()
        }
    }
}

/// The space's own hue, leaned into white.
fn lean(hue: Color) -> Color {
    Color::rgb(
        (hue.r - PANEL.r).mul_add(LEAN, PANEL.r),
        (hue.g - PANEL.g).mul_add(LEAN, PANEL.g),
        (hue.b - PANEL.b).mul_add(LEAN, PANEL.b),
    )
}

const fn slab(size: Vec3, centre: Vec3) -> Slab {
    Slab {
        size,
        centre,
        colour: PANEL,
        roughness: SHELL_ROUGHNESS,
        solid: true,
    }
}

/// Every box the shell is made of.
fn shell(hue: Color) -> Vec<Slab> {
    let outer_half = HALF_WIDTH + THICKNESS;
    let depth = WINDOW_WALL_Z - GATE_WALL_Z;
    let mid_z = WINDOW_WALL_Z.mul_add(0.5, GATE_WALL_Z * 0.5);
    let outer_depth = 2.0_f32.mul_add(THICKNESS, depth);
    let mid_y = HEIGHT * 0.5;
    let gate_z = THICKNESS.mul_add(-0.5, GATE_WALL_Z);
    let window_z = THICKNESS.mul_add(0.5, WINDOW_WALL_Z);
    let side_x = THICKNESS.mul_add(0.5, HALF_WIDTH);

    let pier_width = outer_half - WINDOW_HALF;
    let pier_x = outer_half.midpoint(WINDOW_HALF);
    let window_width = WINDOW_HALF * 2.0;
    let sill_height = WINDOW_SILL;
    let head_height = HEIGHT - WINDOW_HEAD;

    let sky_z = SKY_Z.0.midpoint(SKY_Z.1);
    let sky_depth = SKY_Z.1 - SKY_Z.0;
    let north_depth = SKY_Z.0 - (GATE_WALL_Z - THICKNESS);
    let north_z = SKY_Z.0.midpoint(GATE_WALL_Z - THICKNESS);
    let south_depth = (WINDOW_WALL_Z + THICKNESS) - SKY_Z.1;
    let south_z = (WINDOW_WALL_Z + THICKNESS).midpoint(SKY_Z.1);
    let sky_side_width = outer_half - SKY_HALF;
    let sky_side_x = outer_half.midpoint(SKY_HALF);
    let ceiling_y = THICKNESS.mul_add(0.5, HEIGHT);

    vec![
        // Floor, its top a hair above the outdoor ground's.
        slab(
            Vec3::new(outer_half * 2.0, 0.2, outer_depth),
            Vec3::new(0.0, -0.08, mid_z),
        ),
        // Walls: the gate's wall solid, the window's split by its opening.
        slab(
            Vec3::new(outer_half * 2.0, HEIGHT, THICKNESS),
            Vec3::new(0.0, mid_y, gate_z),
        ),
        slab(
            Vec3::new(THICKNESS, HEIGHT, outer_depth),
            Vec3::new(-side_x, mid_y, mid_z),
        ),
        slab(
            Vec3::new(THICKNESS, HEIGHT, outer_depth),
            Vec3::new(side_x, mid_y, mid_z),
        ),
        slab(
            Vec3::new(pier_width, HEIGHT, THICKNESS),
            Vec3::new(-pier_x, mid_y, window_z),
        ),
        slab(
            Vec3::new(pier_width, HEIGHT, THICKNESS),
            Vec3::new(pier_x, mid_y, window_z),
        ),
        slab(
            Vec3::new(window_width, sill_height, THICKNESS),
            Vec3::new(0.0, sill_height * 0.5, window_z),
        ),
        slab(
            Vec3::new(window_width, head_height, THICKNESS),
            Vec3::new(0.0, head_height.mul_add(0.5, WINDOW_HEAD), window_z),
        ),
        // Ceiling, open to the sun over the middle of the room.
        slab(
            Vec3::new(outer_half * 2.0, THICKNESS, north_depth),
            Vec3::new(0.0, ceiling_y, north_z),
        ),
        slab(
            Vec3::new(outer_half * 2.0, THICKNESS, south_depth),
            Vec3::new(0.0, ceiling_y, south_z),
        ),
        slab(
            Vec3::new(sky_side_width, THICKNESS, sky_depth),
            Vec3::new(-sky_side_x, ceiling_y, sky_z),
        ),
        slab(
            Vec3::new(sky_side_width, THICKNESS, sky_depth),
            Vec3::new(sky_side_x, ceiling_y, sky_z),
        ),
        // The runner from gate to window, in the room's hue.
        Slab {
            size:      Vec3::new(1.1, 0.01, depth - 1.6),
            centre:    Vec3::new(0.0, 0.025, mid_z + 0.4),
            colour:    lean(hue),
            roughness: 0.8,
            solid:     false,
        },
    ]
}

/// Loose furniture: solid, but not part of the shell.
fn furniture() -> Vec<Slab> {
    vec![
        // A bench against the west wall, to give the room a scale.
        slab(
            Vec3::new(0.55, 0.45, 3.2),
            Vec3::new(-(HALF_WIDTH - 0.55), 0.225, WINDOW_WALL_Z - 2.0),
        ),
    ]
}
pub fn build(doc: &Document, id: (u64, u64, u64, u64)) -> anyhow::Result<()> {
    let hue = lean(document_color(id));
    let root = doc.create_prim(Layer::Local, None)?;

    let mut batch = doc
        .local()
        .set(root, Property::Name("loft".to_owned()))
        .set(root, Property::Transform(Transform::IDENTITY))
        .set(root, Property::Custom((LOCKED.to_owned(), vec![1])));

    for slab in shell(hue).into_iter().chain(furniture()) {
        let shape = Cuboid::new(slab.size);
        let prim = shape.mesh()?;
        batch = batch
            .set(prim, Property::Parent(Some(root)))
            .set(prim, Property::Material(slab.material()))
            .set(
                prim,
                Property::Transform(Transform::from_translation(slab.centre)),
            );
        if slab.solid {
            batch = batch
                .set(prim, Property::Collider(shape.collider()))
                .set(prim, Property::RigidBody(RigidBody::static_body()));
        }
    }

    batch.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The gate's prim in the space asset.
    const GATE_AT: Vec3 = Vec3::new(0.0, 0.0, -10.0);
    /// Where peers arrive.
    const SPAWN: Vec3 = Vec3::new(0.0, 0.5, 0.0);

    fn inside(at: Vec3) -> bool {
        at.x.abs() < HALF_WIDTH && at.z > GATE_WALL_Z && at.z < WINDOW_WALL_Z && at.y < HEIGHT
    }

    #[test]
    fn the_room_holds_spawn_and_the_gate() {
        assert!(inside(SPAWN));
        assert!(inside(GATE_AT));
    }

    #[test]
    fn the_window_opening_fits_its_wall() {
        assert!(WINDOW_HALF < HALF_WIDTH);
        assert!(WINDOW_SILL < WINDOW_HEAD);
        assert!(WINDOW_HEAD < HEIGHT);
    }

    #[test]
    fn the_skylight_opens_over_the_room() {
        assert!(SKY_HALF < HALF_WIDTH);
        assert!(SKY_Z.0 > GATE_WALL_Z);
        assert!(SKY_Z.1 < WINDOW_WALL_Z);
        assert!(SKY_Z.0 < SKY_Z.1);
    }

    #[test]
    fn the_shell_leaves_the_interior_clear() {
        let hue = lean(Color::rgb(0.5, 0.4, 0.9));
        for slab in shell(hue) {
            let half = slab.size * 0.5;
            let over_x = (slab.centre.x - half.x, slab.centre.x + half.x);
            let over_z = (slab.centre.z - half.z, slab.centre.z + half.z);
            let over_y = (slab.centre.y - half.y, slab.centre.y + half.y);
            assert!(
                over_y.1 <= 0.03
                    || over_y.0 >= HEIGHT - 0.01
                    || over_x.1 <= -HALF_WIDTH + 0.01
                    || over_x.0 >= HALF_WIDTH - 0.01
                    || over_z.1 <= GATE_WALL_Z + 0.01
                    || over_z.0 >= WINDOW_WALL_Z - 0.01
                    || !slab.solid,
                "a solid slab reaches into the room at {:?}",
                slab.centre
            );
        }
    }
}
