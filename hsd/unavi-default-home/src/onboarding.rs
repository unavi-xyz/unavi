//! Calm first-run environmental cue beside the default home gate: a low stone
//! plinth explaining how to summon Halo and drop a beacon in the gate socket.

use wired_guest::{
    LOCKED,
    math::{
        Color,
        Quat,
        Transform,
        Vec3,
    },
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
            Text,
        },
    },
};

const PLINTH_SIZE: Vec3 = Vec3::new(0.86, 0.92, 0.22);
const PLINTH_POS: Vec3 = Vec3::new(-2.4, 0.46, -7.8);
const PLINTH_YAW: f32 = 0.28;

pub fn build(doc: &Document) -> anyhow::Result<()> {
    let shape = Cuboid::new(PLINTH_SIZE);
    let plinth = shape.mesh()?;

    let plinth_pose = Transform {
        translation: PLINTH_POS,
        rotation:    Quat::from_rotation_y(PLINTH_YAW),
        scale:       Vec3::ONE,
    };

    doc.local()
        .set(plinth, Property::Name("gate_guide".to_owned()))
        .set(plinth, Property::Collider(shape.collider()))
        .set(plinth, Property::RigidBody(RigidBody::static_body()))
        .set(plinth, Property::Custom((LOCKED.to_owned(), vec![1])))
        .set(plinth, Property::Transform(plinth_pose))
        .set(
            plinth,
            Property::Material(Material {
                base_color: Some(Color::rgb(0.92, 0.92, 0.94)),
                metallic: Some(0.05),
                roughness: Some(0.85),
                ..Material::default()
            }),
        )
        .flush()?;

    let label = doc.create_prim(Layer::Local, Some(plinth))?;
    doc.local()
        .set(label, Property::Name("gate_guide_text".to_owned()))
        .set(label, Property::Custom((LOCKED.to_owned(), vec![1])))
        .set(
            label,
            Property::Transform(Transform::from_translation(Vec3::new(
                0.0,
                0.12,
                PLINTH_SIZE.z.mul_add(0.5, 0.008),
            ))),
        )
        .set(
            label,
            Property::Text(Text {
                value:         "Gate\nOpen Halo (Tab / Menu)\nDrop a beacon in the socket"
                    .to_owned(),
                size:          Some(0.055),
                align:         None,
                anchor:        None,
                wrap:          Some(0.76),
                line_height:   Some(1.35),
                color:         Some(Color::rgb(0.12, 0.12, 0.16)),
                outline:       None,
                outline_width: None,
                emissive:      None,
                billboard:     None,
            }),
        )
        .flush()?;

    Ok(())
}
