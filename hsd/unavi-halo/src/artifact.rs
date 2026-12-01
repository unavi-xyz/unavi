//! The body of whatever is in hand: a frosted-glass and white-stone monolith
//! stylus with a tinted crystal emitter wearing the held tool's colour, shown
//! only while a tool is held.
//!
//! It rides at [`wired_guest::xform::tool_pose`], ahead of the tool hand in VR
//! and in front of the viewer on desktop. A tool fires from the same pose — the
//! physgun's muzzle *is* this body — so without it a beam starts in empty air
//! and nothing says a tool is running at all.

use wired_guest::{
    math::{
        Color,
        Quat,
        Transform,
        Vec3,
    },
    style,
    xform::hidden,
};

use crate::{
    unavi::shapes::api::{
        Cone,
        Cuboid,
        Sphere,
    },
    wired::scene::{
        document::{
            Document,
            Layer,
            script_document,
        },
        properties::{
            AlphaMode,
            Material,
            Property,
        },
    },
};

/// Monolith shaft dimensions (metres), pointing along `-Z`.
const SHAFT_SIZE: Vec3 = Vec3::new(0.022, 0.026, 0.092);
const SHAFT_OFFSET: Vec3 = Vec3::new(0.0, 0.0, 0.048);
/// Dark-ink architectural collar separating the grip from the emitter.
const COLLAR_SIZE: Vec3 = Vec3::new(0.028, 0.032, 0.012);
const COLLAR_OFFSET: Vec3 = Vec3::new(0.0, 0.0, 0.002);
/// Tapered frosted-glass emitter shroud ahead of the collar.
const SHROUD_RADIUS: f32 = 0.016;
const SHROUD_HEIGHT: f32 = 0.038;
const SHROUD_OFFSET: Vec3 = Vec3::new(0.0, 0.0, -0.022);
/// Tinted crystal core at the muzzle.
const EMITTER_RADIUS: f32 = 0.011;
const EMITTER_OFFSET: Vec3 = Vec3::new(0.0, 0.0, -0.018);
/// Gentle breathing float amplitude and rate.
const BREATH_AMP: f32 = 0.0025;
const BREATH_RATE: f32 = 2.2;
/// How fast it grows in and out of the hand.
const SPEED: f32 = 5.5;

pub struct Artifact {
    doc:     Document,
    root:    (u64, u64),
    body:    (u64, u64),
    shroud:  (u64, u64),
    emitter: (u64, u64),
    phase:   f32,
    /// How far out it is, 0 to 1, so appearing and going away are the same
    /// motion run in opposite directions.
    out:     f32,
}

impl Artifact {
    pub fn new() -> anyhow::Result<Self> {
        let doc = script_document()?;
        let root = doc.create_prim(Layer::Local, None)?;
        let body = doc.create_prim(Layer::Local, Some(root))?;

        let shaft = Cuboid::new(SHAFT_SIZE).mesh()?;
        let collar = Cuboid::new(COLLAR_SIZE).mesh()?;
        let shroud_shape = Cone::new(SHROUD_RADIUS, SHROUD_HEIGHT);
        let _ = shroud_shape.set_resolution(6);
        let shroud = shroud_shape.mesh()?;
        let emitter_shape = Sphere::new(EMITTER_RADIUS);
        let _ = emitter_shape.set_subdivisions(2);
        let emitter = emitter_shape.mesh()?;

        let half_turn = 0.5_f32.sqrt();
        let point_forward = Quat::new(-half_turn, 0.0, 0.0, half_turn);

        doc.local()
            .set(root, Property::Transform(hidden()))
            .set(body, Property::Transform(Transform::IDENTITY))
            .set(shaft, Property::Parent(Some(body)))
            .set(
                shaft,
                Property::Transform(Transform::from_translation(SHAFT_OFFSET)),
            )
            .set(shaft, Property::Material(stone()))
            .set(collar, Property::Parent(Some(body)))
            .set(
                collar,
                Property::Transform(Transform::from_translation(COLLAR_OFFSET)),
            )
            .set(collar, Property::Material(ink_collar()))
            .set(shroud, Property::Parent(Some(body)))
            .set(
                shroud,
                Property::Transform(Transform::new(SHROUD_OFFSET, point_forward, Vec3::ONE)),
            )
            .set(
                shroud,
                Property::Material(frosted_glass(style::FROST_GROUND)),
            )
            .set(emitter, Property::Parent(Some(body)))
            .set(
                emitter,
                Property::Transform(Transform::from_translation(EMITTER_OFFSET)),
            )
            .set(emitter, Property::Material(emitter_mat(style::BLUE)))
            .flush()?;

        Ok(Self {
            doc,
            root,
            body,
            shroud,
            emitter,
            phase: 0.0,
            out: 0.0,
        })
    }

    /// Dresses the crystal emitter and frosted shroud in the held tool's
    /// colour. Materials are written only when the tool changes, never per
    /// frame.
    pub fn wear(&self, color: Color) {
        let tint = Color {
            r: color.r.mul_add(0.28, style::FROST_GROUND.r * 0.72),
            g: color.g.mul_add(0.28, style::FROST_GROUND.g * 0.72),
            b: color.b.mul_add(0.28, style::FROST_GROUND.b * 0.72),
            a: 0.52,
        };
        let result = self
            .doc
            .local()
            .set(self.shroud, Property::Material(frosted_glass(tint)))
            .set(self.emitter, Property::Material(emitter_mat(color)))
            .flush();
        if let Err(err) = result {
            eprintln!("halo: wear artifact: {err:?}");
        }
    }

    /// Rides `pose` with a calm breathing settle while held.
    pub fn update(&mut self, pose: &Transform, held: bool, delta: f32) -> anyhow::Result<()> {
        let step = delta * SPEED;
        self.out = if held {
            (self.out + step).min(1.0)
        } else {
            (self.out - step).max(0.0)
        };

        // Cubic ease-out for crisp arrival without bounce.
        let left = 1.0 - self.out;
        let eased = (left * left).mul_add(-left, 1.0);

        self.doc
            .local()
            .set(
                self.root,
                Property::Transform(Transform {
                    translation: pose.translation,
                    rotation:    pose.rotation,
                    scale:       Vec3::splat(eased),
                }),
            )
            .flush()?;
        if self.out <= 0.0 {
            return Ok(());
        }

        self.phase = delta.mul_add(BREATH_RATE, self.phase);
        let bob = BREATH_AMP * self.phase.sin();
        self.doc
            .local()
            .set(
                self.body,
                Property::Transform(Transform::from_translation(Vec3::new(0.0, bob, 0.0))),
            )
            .flush()?;
        Ok(())
    }
}

const fn stone() -> Material {
    Material {
        base_color:   Some(style::BG),
        emissive:     None,
        metallic:     Some(0.05),
        roughness:    Some(0.72),
        alpha_mode:   None,
        alpha_cutoff: None,
        double_sided: None,
    }
}

const fn ink_collar() -> Material {
    Material {
        base_color:   Some(style::FG_2),
        emissive:     None,
        metallic:     Some(0.35),
        roughness:    Some(0.38),
        alpha_mode:   None,
        alpha_cutoff: None,
        double_sided: None,
    }
}

const fn frosted_glass(color: Color) -> Material {
    Material {
        base_color:   Some(Color {
            r: color.r,
            g: color.g,
            b: color.b,
            a: 0.52,
        }),
        emissive:     None,
        metallic:     Some(0.0),
        roughness:    Some(0.18),
        alpha_mode:   Some(AlphaMode::Blend),
        alpha_cutoff: None,
        double_sided: Some(true),
    }
}

const fn emitter_mat(color: Color) -> Material {
    Material {
        base_color:   Some(color),
        emissive:     Some(Color {
            r: color.r * 0.55,
            g: color.g * 0.55,
            b: color.b * 0.55,
            a: 1.0,
        }),
        metallic:     Some(0.1),
        roughness:    Some(0.25),
        alpha_mode:   None,
        alpha_cutoff: None,
        double_sided: None,
    }
}
