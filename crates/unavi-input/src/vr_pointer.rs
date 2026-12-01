//! 3D hand pointer beams and contact reticles for VR pointers.

use std::f32::consts::FRAC_PI_2;

use bevy::{
    light::NotShadowCaster,
    picking::pointer::PointerInteraction,
    prelude::*,
};

use crate::{
    crosshair::{
        Grabbable,
        Interactive,
    },
    pointer::{
        PointerAnchor,
        PointerKind,
        PointerReach,
        nearest_hit,
    },
};

const BEAM_RADIUS: f32 = 0.0022;
const RETICLE_RADIUS: f32 = 0.007;
const RETICLE_OUTLINE_RADIUS: f32 = 0.0105;
const ACTIVE_RETICLE_SCALE: f32 = 1.35;
const MIN_BEAM_LEN: f32 = 0.02;

const BEAM_RESTING: Color = Color::srgba(0.92, 0.95, 1.0, 0.28);
const BEAM_ACTIVE: Color = Color::srgba(0.32, 0.56, 1.0, 0.72);
const RETICLE_FILL: Color = Color::srgba(1.0, 1.0, 1.0, 0.95);
const RETICLE_OUTLINE: Color = Color::srgba(0.06, 0.06, 0.08, 0.65);

#[derive(Component)]
pub(crate) struct VrPointerBeam {
    owner: Entity,
}

#[derive(Component)]
pub(crate) struct VrPointerReticle {
    owner: Entity,
}

#[derive(Resource)]
pub(crate) struct VrPointerAssets {
    beam_mesh:       Handle<Mesh>,
    reticle_mesh:    Handle<Mesh>,
    outline_mesh:    Handle<Mesh>,
    beam_resting:    Handle<StandardMaterial>,
    beam_active:     Handle<StandardMaterial>,
    reticle_fill:    Handle<StandardMaterial>,
    reticle_outline: Handle<StandardMaterial>,
}

pub(crate) fn init_vr_pointer_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let beam_mesh = meshes.add(Cylinder::new(BEAM_RADIUS, 1.0));
    let reticle_mesh = meshes.add(Sphere::new(RETICLE_RADIUS));
    let outline_mesh = meshes.add(Sphere::new(RETICLE_OUTLINE_RADIUS));

    let unlit = |color: Color| StandardMaterial {
        base_color: color,
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        ..default()
    };

    commands.insert_resource(VrPointerAssets {
        beam_mesh,
        reticle_mesh,
        outline_mesh,
        beam_resting: materials.add(unlit(BEAM_RESTING)),
        beam_active: materials.add(unlit(BEAM_ACTIVE)),
        reticle_fill: materials.add(unlit(RETICLE_FILL)),
        reticle_outline: materials.add(unlit(RETICLE_OUTLINE)),
    });
}

pub(crate) fn attach_vr_pointer_visuals(
    trigger: On<Add<PointerAnchor>>,
    anchors: Query<&PointerAnchor>,
    assets: Option<Res<VrPointerAssets>>,
    mut commands: Commands,
) {
    let Ok(anchor) = anchors.get(trigger.entity) else {
        return;
    };
    if !matches!(anchor.0, PointerKind::LeftHand | PointerKind::RightHand) {
        return;
    }
    let Some(assets) = assets else {
        return;
    };

    let owner = trigger.entity;
    let beam = commands
        .spawn((
            VrPointerBeam { owner },
            Mesh3d(assets.beam_mesh.clone()),
            MeshMaterial3d(assets.beam_resting.clone()),
            Transform::from_rotation(Quat::from_rotation_x(FRAC_PI_2)),
            NotShadowCaster,
            Pickable::IGNORE,
        ))
        .id();

    let reticle = commands
        .spawn((
            VrPointerReticle { owner },
            Mesh3d(assets.reticle_mesh.clone()),
            MeshMaterial3d(assets.reticle_fill.clone()),
            Transform::default(),
            Visibility::Hidden,
            NotShadowCaster,
            Pickable::IGNORE,
        ))
        .with_children(|parent| {
            parent.spawn((
                Mesh3d(assets.outline_mesh.clone()),
                MeshMaterial3d(assets.reticle_outline.clone()),
                Transform::from_xyz(0.0, 0.0, 0.001),
                NotShadowCaster,
                Pickable::IGNORE,
            ));
        })
        .id();

    commands.entity(owner).add_children(&[beam, reticle]);
}

pub(crate) fn update_vr_pointer_visuals(
    assets: Option<Res<VrPointerAssets>>,
    pointers: Query<(&PointerAnchor, &PointerReach, &PointerInteraction)>,
    interactive: Query<(), Or<(With<Grabbable>, With<Interactive>)>>,
    mut beams: Query<(
        &VrPointerBeam,
        &mut Transform,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
    mut reticles: Query<
        (&VrPointerReticle, &mut Transform, &mut Visibility),
        Without<VrPointerBeam>,
    >,
) {
    let Some(assets) = assets else {
        return;
    };

    for (beam, mut transform, mut mat) in &mut beams {
        let Ok((anchor, reach, interaction)) = pointers.get(beam.owner) else {
            continue;
        };
        if !matches!(anchor.0, PointerKind::LeftHand | PointerKind::RightHand) {
            continue;
        }

        let hit = nearest_hit(interaction);
        let len = hit
            .map_or(reach.0, |h| h.distance)
            .clamp(MIN_BEAM_LEN, reach.0.max(MIN_BEAM_LEN));
        let active = hit.is_some_and(|h| interactive.contains(h.entity));

        transform.translation = Vec3::new(0.0, 0.0, -len * 0.5);
        transform.scale = Vec3::new(1.0, len, 1.0);

        let wanted_mat = if active {
            &assets.beam_active
        } else {
            &assets.beam_resting
        };
        if mat.0 != *wanted_mat {
            mat.0 = wanted_mat.clone();
        }
    }

    for (reticle, mut transform, mut visibility) in &mut reticles {
        let Ok((anchor, _reach, interaction)) = pointers.get(reticle.owner) else {
            continue;
        };
        if !matches!(anchor.0, PointerKind::LeftHand | PointerKind::RightHand) {
            continue;
        }

        if let Some(hit) = nearest_hit(interaction) {
            let active = interactive.contains(hit.entity);
            transform.translation = Vec3::new(0.0, 0.0, -hit.distance);
            transform.scale = Vec3::splat(if active { ACTIVE_RETICLE_SCALE } else { 1.0 });
            if *visibility != Visibility::Inherited {
                *visibility = Visibility::Inherited;
            }
        } else if *visibility != Visibility::Hidden {
            *visibility = Visibility::Hidden;
        }
    }
}
