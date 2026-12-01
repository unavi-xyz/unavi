//! Desktop authoring camera and movement modes: Fly, Noclip, and Orbit.

use std::f32::consts::FRAC_PI_2;

use avian3d::prelude::*;
use bevy::prelude::*;
use unavi_input::{
    action::{
        Action,
        ActionState,
    },
    capture::Captured,
    claim::{
        Claims,
        Control,
    },
    config::InputConfig,
    cursor_lock::CursorGrabState,
    pointer::{
        PointerAnchor,
        PointerKind,
        ray_of,
    },
    source::mouse::Notches,
};

use crate::{
    AgentRig,
    LocalAgentEntities,
    TrackedHead,
    config::{
        AgentConfig,
        InputMode,
    },
    movement::TargetHeadInput,
};

/// Active desktop locomotion/camera mode. XR always remains in [`Self::Walk`].
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopMovementMode {
    #[default]
    Walk,
    /// 3D free flight with gravity disabled and solid collisions preserved.
    Fly,
    /// 3D free flight bypassing solid collisions.
    Noclip,
    /// Camera orbits around a focus pivot while panning with WASD and zooming
    /// with scroll.
    Orbit,
}

impl DesktopMovementMode {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Walk => "Walk",
            Self::Fly => "Fly (F)",
            Self::Noclip => "Noclip (V)",
            Self::Orbit => "Orbit (O)",
        }
    }
}

#[derive(Resource, Default)]
pub struct OrbitState {
    pub pivot:    Vec3,
    pub yaw:      f32,
    pub pitch:    f32,
    pub distance: f32,
}

#[derive(Component)]
pub struct ModeBadge;

#[derive(Component)]
pub struct ModeBadgeText;

const FLY_BASE_SPEED: f32 = 6.5;
const ORBIT_DEFAULT_DIST: f32 = 4.5;
const ORBIT_MIN_DIST: f32 = 0.8;
const ORBIT_MAX_DIST: f32 = 48.0;
const ORBIT_ZOOM_FACTOR: f32 = 0.14;
const ORBIT_PITCH_BOUND: f32 = FRAC_PI_2 - 0.05;

pub fn spawn_mode_badge(mut commands: Commands) {
    commands
        .spawn((
            ModeBadge,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(14.0),
                right: Val::Px(16.0),
                padding: UiRect::axes(Val::Px(12.0), Val::Px(6.0)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(8.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.97, 0.97, 0.99, 0.9)),
            BorderColor::all(Color::srgba(0.16, 0.16, 0.24, 0.18)),
            Pickable::IGNORE,
            GlobalZIndex(90),
            Visibility::Hidden,
        ))
        .with_children(|parent| {
            parent.spawn((
                ModeBadgeText,
                Text::new(""),
                TextFont {
                    font_size: FontSize::Px(13.0),
                    ..default()
                },
                TextColor(Color::srgb(0.14, 0.14, 0.2)),
            ));
        });
}

#[allow(clippy::too_many_arguments)]
pub fn toggle_desktop_mode(
    keys: Res<ButtonInput<KeyCode>>,
    captured: Res<Captured>,
    xr: Res<InputMode>,
    grab: Res<State<CursorGrabState>>,
    spatial: SpatialQuery,
    mut mode: ResMut<DesktopMovementMode>,
    mut orbit: ResMut<OrbitState>,
    agents: Query<(&LocalAgentEntities, &AgentConfig)>,
    pointers: Query<(&PointerAnchor, &GlobalTransform)>,
    mut heads: Query<&mut Transform, (With<TrackedHead>, Without<AgentRig>)>,
    mut rigs: Query<(&mut Transform, &mut LinearVelocity), With<AgentRig>>,
    mut commands: Commands,
) {
    if xr.is_xr() || captured.0 || *grab.get() != CursorGrabState::Locked {
        return;
    }

    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    let alt = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight);
    if ctrl || alt {
        return;
    }

    let requested = if keys.just_pressed(KeyCode::KeyF) {
        Some(if *mode == DesktopMovementMode::Fly {
            DesktopMovementMode::Walk
        } else {
            DesktopMovementMode::Fly
        })
    } else if keys.just_pressed(KeyCode::KeyV) {
        Some(if *mode == DesktopMovementMode::Noclip {
            DesktopMovementMode::Walk
        } else {
            DesktopMovementMode::Noclip
        })
    } else if keys.just_pressed(KeyCode::KeyO) {
        Some(if *mode == DesktopMovementMode::Orbit {
            DesktopMovementMode::Walk
        } else {
            DesktopMovementMode::Orbit
        })
    } else {
        None
    };

    let Some(next) = requested else {
        return;
    };

    let prev = *mode;
    *mode = next;

    for (entities, config) in &agents {
        let mut entity_cmd = commands.entity(entities.body);
        match next {
            DesktopMovementMode::Walk => {
                entity_cmd.insert(GravityScale(1.0));
                entity_cmd.remove::<Sensor>();
            }
            DesktopMovementMode::Fly | DesktopMovementMode::Orbit => {
                entity_cmd.insert(GravityScale(0.0));
                entity_cmd.remove::<Sensor>();
            }
            DesktopMovementMode::Noclip => {
                entity_cmd.insert((GravityScale(0.0), Sensor));
            }
        }

        if let Ok((_tf, mut vel)) = rigs.get_mut(entities.body) {
            vel.0 = Vec3::ZERO;
        }

        // Entering Orbit: pick pivot from screen raycast hit or default
        // distance ahead.
        if next == DesktopMovementMode::Orbit
            && let Some((_, screen_gt)) = pointers
                .iter()
                .find(|(anchor, _)| anchor.0 == PointerKind::Screen)
        {
            let ray = ray_of(screen_gt);
            let filter = SpatialQueryFilter::default().with_excluded_entities([entities.body]);
            let dist = spatial
                .cast_ray(ray.origin, ray.direction, 32.0, true, &filter)
                .map_or(ORBIT_DEFAULT_DIST, |hit| {
                    hit.distance.clamp(ORBIT_MIN_DIST, ORBIT_MAX_DIST)
                });
            orbit.pivot = ray.origin + ray.direction.as_vec3() * dist;
            orbit.distance = dist;
            let back = (ray.origin - orbit.pivot).normalize_or(Vec3::Z);
            orbit.yaw = back.x.atan2(back.z);
            orbit.pitch = back.y.clamp(-0.99, 0.99).asin();
        }

        // Leaving Orbit: restore tracked head to standard eye offset on rig.
        if prev == DesktopMovementMode::Orbit
            && next != DesktopMovementMode::Orbit
            && let Ok(mut head_tf) = heads.get_mut(entities.tracked_head)
        {
            head_tf.translation = Vec3::new(0.0, config.rig_height().mul_add(0.5, -0.1), 0.0);
        }
    }
}

pub fn update_mode_badge(
    mode: Res<DesktopMovementMode>,
    xr: Res<InputMode>,
    mut badge: Query<&mut Visibility, With<ModeBadge>>,
    mut text: Query<&mut Text, With<ModeBadgeText>>,
) {
    let Ok(mut vis) = badge.single_mut() else {
        return;
    };
    let show = !xr.is_xr() && *mode != DesktopMovementMode::Walk;
    let wanted = if show {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    if *vis != wanted {
        *vis = wanted;
    }
    if show && let Ok(mut label) = text.single_mut() {
        let next = format!("{} · F fly · V noclip · O orbit", mode.label());
        if label.0 != next {
            label.0 = next;
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn apply_fly_noclip_movement(
    mode: Res<DesktopMovementMode>,
    input: Res<ActionState>,
    keys: Res<ButtonInput<KeyCode>>,
    claims: Res<Claims>,
    time: Res<Time>,
    agents: Query<(&LocalAgentEntities, &AgentConfig)>,
    heads: Query<&GlobalTransform, With<TrackedHead>>,
    mut rigs: Query<(&mut Transform, &mut LinearVelocity), With<AgentRig>>,
) {
    if !matches!(
        *mode,
        DesktopMovementMode::Fly | DesktopMovementMode::Noclip
    ) {
        return;
    }

    let move_axis = if claims.is_claimed(PointerKind::LeftHand, Control::Stick) {
        Vec2::ZERO
    } else {
        input.axis(Action::Move)
    };
    let up = f32::from(input.pressed(Action::Jump))
        - f32::from(keys.pressed(KeyCode::KeyC) || keys.pressed(KeyCode::ControlLeft));

    for (entities, config) in &agents {
        let (Ok(head_gt), Ok((mut rig_tf, mut vel))) = (
            heads.get(entities.tracked_head),
            rigs.get_mut(entities.body),
        ) else {
            continue;
        };

        let (_, head_rot, _) = head_gt.to_scale_rotation_translation();
        let forward = head_rot * Vec3::NEG_Z;
        let right = head_rot * Vec3::X;
        let mut dir = forward * move_axis.y + right * move_axis.x + Vec3::Y * up;
        if dir.length_squared() > 1.0 {
            dir = dir.normalize();
        }
        let speed = FLY_BASE_SPEED
            * if input.pressed(Action::Sprint) {
                config.sprint_multi * 1.5
            } else {
                1.0
            };

        if *mode == DesktopMovementMode::Noclip {
            vel.0 = Vec3::ZERO;
            rig_tf.translation += dir * speed * time.delta_secs();
        } else {
            vel.0 = dir * speed;
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn apply_orbit_camera(
    mode: Res<DesktopMovementMode>,
    input: Res<ActionState>,
    keys: Res<ButtonInput<KeyCode>>,
    notches: Res<Notches>,
    config: Res<InputConfig>,
    grab: Res<State<CursorGrabState>>,
    time: Res<Time>,
    mut orbit: ResMut<OrbitState>,
    agents: Query<(&LocalAgentEntities, &AgentConfig)>,
    mut rigs: Query<(&GlobalTransform, &mut TargetHeadInput), With<AgentRig>>,
    mut heads: Query<&mut Transform, With<TrackedHead>>,
) {
    if *mode != DesktopMovementMode::Orbit {
        return;
    }

    if *grab.get() == CursorGrabState::Locked {
        let delta = input.delta(Action::Look) * config.tuning.look_sensitivity;
        orbit.yaw -= delta.x;
        orbit.pitch = (orbit.pitch - delta.y).clamp(-ORBIT_PITCH_BOUND, ORBIT_PITCH_BOUND);

        if notches.0.y.abs() > f32::EPSILON {
            let factor = (-notches.0.y * ORBIT_ZOOM_FACTOR).exp();
            orbit.distance = (orbit.distance * factor).clamp(ORBIT_MIN_DIST, ORBIT_MAX_DIST);
        }
    }

    let offset = Quat::from_euler(EulerRot::YXZ, orbit.yaw, orbit.pitch, 0.0)
        * Vec3::new(0.0, 0.0, orbit.distance);
    let cam_world = orbit.pivot + offset;
    let cam_rot = Transform::from_translation(cam_world)
        .looking_at(orbit.pivot, Vec3::Y)
        .rotation;

    // Pan pivot with WASD + Space/C.
    let move_axis = input.axis(Action::Move);
    let up = f32::from(input.pressed(Action::Jump))
        - f32::from(keys.pressed(KeyCode::KeyC) || keys.pressed(KeyCode::ControlLeft));
    let forward = cam_rot * Vec3::NEG_Z;
    let right = cam_rot * Vec3::X;
    let pan = forward * move_axis.y + right * move_axis.x + Vec3::Y * up;
    if pan.length_squared() > 0.0 {
        let speed = FLY_BASE_SPEED
            * if input.pressed(Action::Sprint) {
                2.0
            } else {
                1.0
            };
        orbit.pivot += pan.normalize_or_zero() * speed * time.delta_secs();
    }

    let final_world = orbit.pivot + offset;
    for (entities, _agent_cfg) in &agents {
        let (Ok((rig_gt, mut target_head)), Ok(mut head_tf)) = (
            rigs.get_mut(entities.body),
            heads.get_mut(entities.tracked_head),
        ) else {
            continue;
        };
        let inv_rig = rig_gt.affine().inverse();
        head_tf.translation = inv_rig.transform_point3(final_world);
        let (_, rig_rot, _) = rig_gt.to_scale_rotation_translation();
        head_tf.rotation = rig_rot.inverse() * cam_rot;
        target_head.0 = Vec2::new(-orbit.yaw, -orbit.pitch);
    }
}
