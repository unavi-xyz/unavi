//! Holds the veil over the first frames, lifting it once the first view is
//! worth seeing.

use bevy::prelude::*;
use unavi_portal::view::camera::PortalCamera;
use unavi_space::membership::Space;

use crate::{
    camera::veil::Veil,
    scene::{
        home::ResolveHome,
        limbo::Limbo,
    },
};

/// The shortest the first frames stay hidden, so pipelines compiling on
/// launch do not flash through.
const MIN_HOLD_SECS: f32 = 1.5;
/// The longest the first frames stay hidden, so a camera or space that never
/// arrives cannot hold the app blind.
const MAX_HOLD_SECS: f32 = 3.0;

/// Present from launch until the startup veil lifts.
#[derive(Resource)]
pub struct StartupHold;

/// Holds the startup veil while the initial space loads so a cached home
/// enters directly behind the veil without flashing the limbo floor. Falls
/// back to revealing limbo once [`MAX_HOLD_SECS`] elapses or when no startup
/// space is pending.
pub fn release_startup(
    time: Res<Time>,
    asset_server: Res<AssetServer>,
    materials: Res<Assets<StandardMaterial>>,
    cameras: Query<(), (With<Camera3d>, Without<PortalCamera>)>,
    floors: Query<&MeshMaterial3d<StandardMaterial>, With<Limbo>>,
    resolving: Query<(), With<ResolveHome>>,
    spaces: Query<(), With<Space>>,
    mut veil: ResMut<Veil>,
    mut commands: Commands,
) {
    let elapsed = time.elapsed_secs();
    // Wait up to `MAX_HOLD_SECS` while the startup space is loading so a
    // cached local home enters directly without revealing limbo first.
    if (!resolving.is_empty() || !spaces.is_empty()) && elapsed < MAX_HOLD_SECS {
        return;
    }
    let floor_ready = floors.iter().any(|floor| {
        materials
            .get(&floor.0)
            .and_then(|material| material.base_color_texture.as_ref())
            .is_some_and(|texture| asset_server.is_loaded_with_dependencies(texture.id()))
    });
    let ready = !cameras.is_empty() && floor_ready && elapsed >= MIN_HOLD_SECS;
    if !ready && elapsed < MAX_HOLD_SECS {
        return;
    }
    veil.reveal();
    commands.remove_resource::<StartupHold>();
}
