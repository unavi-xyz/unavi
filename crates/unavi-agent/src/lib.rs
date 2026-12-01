//! The local player: a VRM rig driven by desktop or VR input.
//!
//! Split three ways: the rig (body collider, Tnua controller, camera —
//! [`AgentRig`], [`spawn_local_agent`](local_agent::spawn_local_agent)), the
//! avatar it wears (VRM mesh and animation, owned by `unavi-avatar`), and the
//! input that drives both ([`movement`]). `unavi-agent` reads input and
//! physics state; it never reads a script or the network directly.

use bevy::prelude::*;
use bevy_tnua::prelude::*;
use bevy_tnua_avian3d::TnuaAvian3dPlugin;
use unavi_avatar::Grounded;
use unavi_input::{
    claim::Claims,
    cursor_lock::CursorGrabState,
};

use crate::config::{
    AgentConfig,
    InputMode,
};

mod bones;
pub mod config;
#[cfg(not(target_family = "wasm"))] mod eye_layers;
mod fit;
mod local_agent;
mod movement;

/// Systems that update the local agent's head and body transforms each
/// frame. Consumers that read the resulting camera pose should run after
/// this set.
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct AgentMovementSet;

/// Adds the local agent: its rig, movement, and (on native) VR tracking.
/// Requires [`unavi_avatar::AvatarPlugin`] to be added too, since a local
/// agent spawns an [`unavi_avatar::Avatar`].
pub struct AgentPlugin;

impl Plugin for AgentPlugin {
    fn build(&self, app: &mut App) {
        let xr_active = |mode: Res<InputMode>| mode.is_xr();
        let desktop_walk =
            |xr: Res<InputMode>, mode: Res<movement::author_cam::DesktopMovementMode>| {
                !xr.is_xr() && *mode == movement::author_cam::DesktopMovementMode::Walk
            };
        let desktop_not_orbit =
            |xr: Res<InputMode>, mode: Res<movement::author_cam::DesktopMovementMode>| {
                !xr.is_xr() && *mode != movement::author_cam::DesktopMovementMode::Orbit
            };

        app.add_plugins((
            #[cfg(not(target_family = "wasm"))]
            bevy::post_process::auto_exposure::AutoExposurePlugin,
            TnuaControllerPlugin::<ControlScheme>::new(FixedUpdate),
            TnuaAvian3dPlugin::new(FixedUpdate),
        ))
        .init_resource::<InputMode>()
        .init_resource::<Claims>()
        .init_resource::<movement::author_cam::DesktopMovementMode>()
        .init_resource::<movement::author_cam::OrbitState>()
        .add_observer(movement::teleport::handle_agent_teleport)
        .add_observer(local_agent::spawn_local_agent)
        .add_systems(Startup, movement::author_cam::spawn_mode_badge)
        .add_systems(
            Update,
            (
                movement::author_cam::toggle_desktop_mode,
                movement::author_cam::update_mode_badge,
                fit::fit_rig_to_avatar,
                movement::apply_head_input
                    .run_if(in_state(CursorGrabState::Locked).and_then(desktop_not_orbit)),
                movement::follow_animated_head.run_if(desktop_walk),
                movement::author_cam::apply_fly_noclip_movement.run_if(not(xr_active)),
                movement::author_cam::apply_orbit_camera.run_if(not(xr_active)),
                bones::apply_head_tracking,
            )
                .chain()
                .in_set(AgentMovementSet),
        )
        .add_systems(
            FixedUpdate,
            (
                movement::apply_body_input.in_set(TnuaUserControlsSystems),
                // Before Tnua's sensors read the world, so a collider that
                // exists this tick is already marked out of their reach.
                movement::grounded::exclude_query_only_colliders
                    .before(TnuaPipelineSystems::Sensors),
                config::apply_config_to_controller,
                movement::grounded::sync_grounded_state,
            ),
        );

        #[cfg(not(target_family = "wasm"))]
        {
            app.init_resource::<movement::xr::HmdWorldPose>()
                .init_resource::<movement::xr::SnapTurnReady>()
                .init_resource::<movement::xr::ComfortVignette>()
                .init_resource::<movement::xr::XrTeleportState>()
                .add_systems(
                    Startup,
                    (
                        movement::xr::spawn_hmd_tracker,
                        movement::xr::init_vignette_assets,
                        movement::xr::spawn_teleport_visuals,
                    )
                        .run_if(xr_active),
                )
                .add_systems(
                    Update,
                    (
                        movement::xr::attach_xr_vignette,
                        movement::xr::update_hmd_world_pose,
                        movement::xr::sync_stage_to_body,
                        movement::xr::apply_xr_turn,
                        movement::xr::update_xr_teleport,
                        movement::xr::update_comfort_vignette,
                        movement::xr::update_movement_yaw,
                        movement::xr::update_xr_head_tracking,
                    )
                        .chain()
                        .before(AgentMovementSet)
                        .run_if(xr_active),
                )
                .add_systems(Update, eye_layers::sync_eye_layers.run_if(xr_active));
        }
    }
}

#[derive(Component)]
pub struct AgentAvatar(pub Entity);

#[derive(Component)]
pub struct AgentCamera(pub Entity);

#[derive(Component, Default)]
#[require(
    Transform,
    Visibility,
    movement::MovementYaw,
    movement::TargetBodyInput,
    movement::TargetHeadInput
)]
pub struct AgentRig;

#[derive(TnuaScheme)]
#[scheme(basis = TnuaBuiltinWalk)]
pub enum ControlScheme {
    Jump(TnuaBuiltinJump),
}

#[derive(Component)]
pub struct LocalAgentEntities {
    pub body:         Entity,
    pub tracked_head: Entity,
}

#[derive(Component, Default)]
#[require(AgentConfig, Transform, Visibility)]
pub struct LocalAgent;

/// The rig's head anchor: the camera's parent, and the bone the user's
/// look/HMD rotation is applied to.
#[derive(Component, Default)]
#[require(Transform)]
pub struct TrackedHead;
