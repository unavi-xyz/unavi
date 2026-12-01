use std::f32::consts::FRAC_PI_2;

use avian3d::prelude::*;
use bevy::{
    camera::visibility::NoFrustumCulling,
    ecs::message::MessageWriter,
    light::NotShadowCaster,
    prelude::*,
};
use bevy_mod_xr::{
    camera::XrCamera,
    session::XrTrackingRoot,
};
use bevy_xr_utils::{
    tracking_utils::XrTrackedView,
    transform_utils::{
        SnapToPosition,
        SnapToRotation,
    },
};
use unavi_input::{
    action::{
        Action,
        ActionState,
    },
    claim::{
        Claims,
        Control,
    },
    config::InputConfig,
    pointer::{
        PointerAnchor,
        PointerKind,
        ray_of,
    },
};

use crate::{
    AgentRig,
    LocalAgentEntities,
    TrackedHead,
    config::AgentConfig,
    movement::{
        MovementYaw,
        grounded::QueryOnlyCollider,
    },
};

#[derive(Resource, Default)]
pub struct HmdWorldPose {
    pub translation: Vec3,
    pub rotation:    Quat,
    pub yaw:         f32,
}

/// Latch: stick must return to center before next snap.
#[derive(Resource, Default)]
pub struct SnapTurnReady(pub bool);

/// Peripheral comfort vignette driven by VR snap-turn, smooth-turn, and
/// teleport.
#[derive(Resource, Default)]
pub struct ComfortVignette {
    pub intensity: f32,
}

impl ComfortVignette {
    pub const fn pulse(&mut self, amount: f32) {
        self.intensity = self.intensity.max(amount.clamp(0.0, 1.0));
    }
}

#[derive(Component)]
pub struct HmdTracker;

#[derive(Component)]
pub struct VignetteMesh;

#[derive(Resource)]
pub struct VignetteAssets {
    mesh:     Handle<Mesh>,
    material: Handle<StandardMaterial>,
}

const VIGNETTE_DECAY_PER_SEC: f32 = 4.5;
const VIGNETTE_SNAP_PULSE: f32 = 0.78;
const VIGNETTE_TELEPORT_PULSE: f32 = 0.85;
const VIGNETTE_MAX_ALPHA: f32 = 0.72;
const VIGNETTE_INNER_RADIUS: f32 = 0.085;
const VIGNETTE_OUTER_RADIUS: f32 = 0.24;
const VIGNETTE_Z: f32 = -0.14;

pub fn init_vignette_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mesh = meshes.add(Annulus::new(VIGNETTE_INNER_RADIUS, VIGNETTE_OUTER_RADIUS));
    let material = materials.add(StandardMaterial {
        base_color: Color::srgba(0.0, 0.0, 0.0, 0.0),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    commands.insert_resource(VignetteAssets { mesh, material });
}

/// Attaches a stereo-safe peripheral vignette annulus to each XR eye camera.
pub fn attach_xr_vignette(
    cameras: Query<Entity, Added<XrCamera>>,
    assets: Option<Res<VignetteAssets>>,
    mut commands: Commands,
) {
    let Some(assets) = assets else {
        return;
    };
    for camera in &cameras {
        let child = commands
            .spawn((
                VignetteMesh,
                Mesh3d(assets.mesh.clone()),
                MeshMaterial3d(assets.material.clone()),
                Transform::from_xyz(0.0, 0.0, VIGNETTE_Z),
                Visibility::Hidden,
                NotShadowCaster,
                NoFrustumCulling,
                Pickable::IGNORE,
            ))
            .id();
        commands.entity(camera).add_child(child);
    }
}

pub fn update_comfort_vignette(
    time: Res<Time>,
    config: Res<InputConfig>,
    mut vignette: ResMut<ComfortVignette>,
    assets: Option<Res<VignetteAssets>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut meshes: Query<&mut Visibility, With<VignetteMesh>>,
) {
    if !config.tuning.comfort_vignette {
        vignette.intensity = 0.0;
    } else if vignette.intensity > 0.0 {
        vignette.intensity = VIGNETTE_DECAY_PER_SEC
            .mul_add(-time.delta_secs(), vignette.intensity)
            .max(0.0);
    }

    let Some(assets) = assets else {
        return;
    };
    let visible = vignette.intensity > 0.005;
    if let Some(mut mat) = materials.get_mut(&assets.material) {
        mat.base_color = Color::srgba(0.0, 0.0, 0.0, vignette.intensity * VIGNETTE_MAX_ALPHA);
    }
    let wanted = if visible {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut vis in &mut meshes {
        if *vis != wanted {
            *vis = wanted;
        }
    }
}

pub fn spawn_hmd_tracker(mut commands: Commands) {
    commands.spawn((HmdTracker, XrTrackedView, Transform::default()));
}

pub fn update_hmd_world_pose(
    hmd: Query<&Transform, With<HmdTracker>>,
    root: Query<&GlobalTransform, With<XrTrackingRoot>>,
    mut pose: ResMut<HmdWorldPose>,
) {
    let (Ok(hmd_local), Ok(root_gt)) = (hmd.single(), root.single()) else {
        return;
    };

    let world = root_gt.mul_transform(*hmd_local);
    pose.translation = world.translation();
    pose.rotation = world.rotation();

    let (yaw, ..) = world.rotation().to_euler(EulerRot::YXZ);
    pose.yaw = yaw;
}

pub fn sync_stage_to_body(
    agents: Query<(&LocalAgentEntities, &AgentConfig)>,
    rigs: Query<&Transform, With<AgentRig>>,
    mut pos_writer: MessageWriter<SnapToPosition>,
) {
    for (entities, config) in agents.iter() {
        let Ok(body) = rigs.get(entities.body) else {
            continue;
        };

        let floor_y = config.rig_height().mul_add(-0.5, body.translation.y);
        pos_writer.write(SnapToPosition(Vec3::new(
            body.translation.x,
            floor_y,
            body.translation.z,
        )));
    }
}

/// Stick travel below this re-arms the snap latch.
const SNAP_RECENTRE: f32 = 0.2;

pub fn apply_xr_turn(
    input: Res<ActionState>,
    claims: Res<Claims>,
    config: Res<InputConfig>,
    mut snap_ready: ResMut<SnapTurnReady>,
    mut vignette: ResMut<ComfortVignette>,
    pose: Res<HmdWorldPose>,
    time: Res<Time>,
    mut rot_writer: MessageWriter<SnapToRotation>,
) {
    if claims.is_claimed(PointerKind::RightHand, Control::Stick) {
        return;
    }
    let tuning = &config.tuning;
    let x = input.axis(Action::Look).x;

    if tuning.smooth_turn {
        if x.abs() > tuning.turn_threshold {
            let speed = tuning.smooth_turn_degrees_per_second.to_radians();
            let target_yaw = (-x * speed).mul_add(time.delta_secs(), pose.yaw);
            rot_writer.write(SnapToRotation(Quat::from_rotation_y(target_yaw)));
            if tuning.comfort_vignette {
                vignette.pulse(0.45 * x.abs());
            }
        }
        return;
    }

    if x.abs() < SNAP_RECENTRE {
        snap_ready.0 = true;
    }

    if snap_ready.0 && x.abs() > tuning.turn_threshold {
        let sign = -x.signum();
        let target_yaw = sign.mul_add(tuning.snap_turn_degrees.to_radians(), pose.yaw);
        rot_writer.write(SnapToRotation(Quat::from_rotation_y(target_yaw)));
        if tuning.comfort_vignette {
            vignette.pulse(VIGNETTE_SNAP_PULSE);
        }
        snap_ready.0 = false;
    }
}

/// HMD yaw, the reference direction for thumbstick-relative movement.
pub fn update_movement_yaw(
    agents: Query<&LocalAgentEntities>,
    pose: Res<HmdWorldPose>,
    mut yaws: Query<&mut MovementYaw, With<AgentRig>>,
) {
    for entities in agents.iter() {
        if let Ok(mut yaw) = yaws.get_mut(entities.body) {
            yaw.0 = pose.yaw;
        }
    }
}

pub fn update_xr_head_tracking(
    agents: Query<&LocalAgentEntities>,
    mut tracked_heads: Query<&mut Transform, With<TrackedHead>>,
    pose: Res<HmdWorldPose>,
) {
    for entities in agents.iter() {
        if let Ok(mut head_transform) = tracked_heads.get_mut(entities.tracked_head) {
            head_transform.rotation = pose.rotation;
        }
    }
}

// ---------------------------------------------------------------------------
// Optional VR parabolic teleport (right thumbstick forward)
// ---------------------------------------------------------------------------

const TELEPORT_ENGAGE_Y: f32 = 0.7;
const TELEPORT_RELEASE_Y: f32 = 0.35;
const TELEPORT_MAX_X: f32 = 0.5;
const TELEPORT_SPEED: f32 = 7.5;
const TELEPORT_GRAVITY: f32 = 9.81;
const TELEPORT_STEP_DT: f32 = 0.08;
const TELEPORT_STEPS: usize = 14;
const TELEPORT_MIN_NORMAL_Y: f32 = 0.7;

#[derive(Resource, Default)]
pub struct XrTeleportState {
    aiming: bool,
    target: Option<Vec3>,
}

#[derive(Component)]
pub struct TeleportArcSegment(usize);

#[derive(Component)]
pub struct TeleportLandingRing;

#[derive(Resource)]
pub struct TeleportVisualAssets {
    valid_mat:   Handle<StandardMaterial>,
    invalid_mat: Handle<StandardMaterial>,
}

pub fn spawn_teleport_visuals(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let seg_mesh = meshes.add(Cylinder::new(0.008, 1.0));
    let ring_mesh = meshes.add(Annulus::new(0.24, 0.30));

    let valid_mat = materials.add(StandardMaterial {
        base_color: Color::srgba(0.24, 0.62, 1.0, 0.78),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    let invalid_mat = materials.add(StandardMaterial {
        base_color: Color::srgba(0.75, 0.32, 0.32, 0.55),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        double_sided: true,
        cull_mode: None,
        ..default()
    });

    for idx in 0..TELEPORT_STEPS {
        commands.spawn((
            TeleportArcSegment(idx),
            Mesh3d(seg_mesh.clone()),
            MeshMaterial3d(valid_mat.clone()),
            Transform::default(),
            Visibility::Hidden,
            NotShadowCaster,
            Pickable::IGNORE,
        ));
    }

    commands.spawn((
        TeleportLandingRing,
        Mesh3d(ring_mesh),
        MeshMaterial3d(valid_mat.clone()),
        Transform::from_rotation(Quat::from_rotation_x(-FRAC_PI_2)),
        Visibility::Hidden,
        NotShadowCaster,
        Pickable::IGNORE,
    ));

    commands.insert_resource(TeleportVisualAssets {
        valid_mat,
        invalid_mat,
    });
}

#[allow(clippy::too_many_arguments)]
pub fn update_xr_teleport(
    input: Res<ActionState>,
    claims: Res<Claims>,
    config: Res<InputConfig>,
    spatial: SpatialQuery,
    query_only: Query<(), With<QueryOnlyCollider>>,
    pointers: Query<(&PointerAnchor, &GlobalTransform)>,
    agents: Query<(&LocalAgentEntities, &AgentConfig)>,
    mut rigs: Query<(&mut Transform, &mut LinearVelocity), With<AgentRig>>,
    mut state: ResMut<XrTeleportState>,
    mut vignette: ResMut<ComfortVignette>,
    mut pos_writer: MessageWriter<SnapToPosition>,
    assets: Option<Res<TeleportVisualAssets>>,
    mut segments: Query<
        (
            &TeleportArcSegment,
            &mut Transform,
            &mut Visibility,
            &mut MeshMaterial3d<StandardMaterial>,
        ),
        (Without<AgentRig>, Without<TeleportLandingRing>),
    >,
    mut ring: Query<
        (&mut Transform, &mut Visibility),
        (
            With<TeleportLandingRing>,
            Without<AgentRig>,
            Without<TeleportArcSegment>,
        ),
    >,
) {
    if !config.tuning.teleport_enabled || claims.is_claimed(PointerKind::RightHand, Control::Stick)
    {
        state.aiming = false;
        state.target = None;
        hide_teleport_preview(&mut segments, &mut ring);
        return;
    }

    let stick = input.axis(Action::Look);
    if !state.aiming {
        if stick.y > TELEPORT_ENGAGE_Y && stick.x.abs() < TELEPORT_MAX_X {
            state.aiming = true;
        } else {
            return;
        }
    }

    if stick.y < TELEPORT_RELEASE_Y {
        if let Some(dest) = state.target.take() {
            for (entities, agent_config) in &agents {
                if let Ok((mut rig_tf, mut vel)) = rigs.get_mut(entities.body) {
                    rig_tf.translation = dest + Vec3::Y * agent_config.float_height();
                    vel.0 = Vec3::ZERO;
                    pos_writer.write(SnapToPosition(dest));
                    if config.tuning.comfort_vignette {
                        vignette.pulse(VIGNETTE_TELEPORT_PULSE);
                    }
                }
            }
        }
        state.aiming = false;
        hide_teleport_preview(&mut segments, &mut ring);
        return;
    }

    let Some((_, hand_gt)) = pointers
        .iter()
        .find(|(anchor, _)| anchor.0 == PointerKind::RightHand)
    else {
        hide_teleport_preview(&mut segments, &mut ring);
        return;
    };

    let ray = ray_of(hand_gt);
    let excluded: Vec<Entity> = agents.iter().map(|(e, _)| e.body).collect();
    let filter = SpatialQueryFilter::default().with_excluded_entities(excluded);

    let (points, landing) = teleport_arc(ray, &spatial, &filter, &query_only);

    state.target = landing;

    let Some(assets) = assets else {
        return;
    };
    let mat_handle = if landing.is_some() {
        &assets.valid_mat
    } else {
        &assets.invalid_mat
    };

    for (seg, mut tf, mut vis, mut mat) in &mut segments {
        if seg.0 + 1 < points.len() {
            let a = points[seg.0];
            let b = points[seg.0 + 1];
            let delta = b - a;
            let len = delta.length().max(0.001);
            tf.translation = (a + b) * 0.5;
            tf.rotation = Quat::from_rotation_arc(Vec3::Y, delta / len);
            tf.scale = Vec3::new(1.0, len, 1.0);
            *vis = Visibility::Inherited;
            if mat.0 != *mat_handle {
                mat.0 = mat_handle.clone();
            }
        } else {
            *vis = Visibility::Hidden;
        }
    }

    if let Ok((mut ring_tf, mut ring_vis)) = ring.single_mut() {
        if let Some(dest) = landing {
            ring_tf.translation = dest + Vec3::Y * 0.02;
            *ring_vis = Visibility::Inherited;
        } else {
            *ring_vis = Visibility::Hidden;
        }
    }
}

/// Integrates the teleport arc from the hand ray until it meets the first
/// collider, returning the polyline and the landing point when the surface is
/// flat enough to stand on.
fn teleport_arc(
    ray: Ray3d,
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    query_only: &Query<(), With<QueryOnlyCollider>>,
) -> (Vec<Vec3>, Option<Vec3>) {
    let mut pos = ray.origin;
    let mut vel = ray.direction.as_vec3() * TELEPORT_SPEED;
    let mut points = Vec::with_capacity(TELEPORT_STEPS + 1);
    points.push(pos);
    let mut landing = None;

    for _ in 0..TELEPORT_STEPS {
        let next = pos
            + vel * TELEPORT_STEP_DT
            + Vec3::NEG_Y * (0.5 * TELEPORT_GRAVITY * TELEPORT_STEP_DT * TELEPORT_STEP_DT);
        let delta = next - pos;
        let len = delta.length();
        if let Ok(dir) = Dir3::new(delta)
            && let Some(hit) = spatial.cast_ray_predicate(pos, dir, len, true, filter, &|entity| {
                !query_only.contains(entity)
            })
        {
            let hit_point = pos + dir.as_vec3() * hit.distance;
            points.push(hit_point);
            if hit.normal.y >= TELEPORT_MIN_NORMAL_Y {
                landing = Some(hit_point);
            }
            break;
        }
        points.push(next);
        pos = next;
        vel.y = TELEPORT_GRAVITY.mul_add(-TELEPORT_STEP_DT, vel.y);
    }

    (points, landing)
}

fn hide_teleport_preview(
    segments: &mut Query<
        (
            &TeleportArcSegment,
            &mut Transform,
            &mut Visibility,
            &mut MeshMaterial3d<StandardMaterial>,
        ),
        (Without<AgentRig>, Without<TeleportLandingRing>),
    >,
    ring: &mut Query<
        (&mut Transform, &mut Visibility),
        (
            With<TeleportLandingRing>,
            Without<AgentRig>,
            Without<TeleportArcSegment>,
        ),
    >,
) {
    for (_, _, mut vis, _) in segments.iter_mut() {
        *vis = Visibility::Hidden;
    }
    if let Ok((_, mut vis)) = ring.single_mut() {
        *vis = Visibility::Hidden;
    }
}
