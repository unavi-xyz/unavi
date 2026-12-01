//! Rendering settings applied to every camera that spawns, plus the sky
//! material.

use bevy::{
    camera::{
        Exposure,
        Hdr,
    },
    light::ShadowFilteringMethod,
    pbr::{
        ScreenSpaceTransmission,
        ScreenSpaceTransmissionQuality,
    },
    prelude::*,
};
use unavi_agent::config::InputMode;
use unavi_portal::view::camera::PortalCamera;

mod sky;
pub mod veil;

const FOG_END: f32 = 1000.0;
const FOG_START: f32 = FOG_END * 0.8;

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<sky::SkyMaterial>::default())
            .init_resource::<sky::blend::SkyTarget>()
            .init_resource::<sky::blend::SkyBlend>()
            .init_resource::<veil::Veil>()
            .insert_resource(ClearColor(
                sky::blend::SkyBlend::default().palette().fog().into(),
            ))
            .add_systems(Startup, sky::spawn_sky)
            .add_systems(
                Update,
                (
                    sky::blend::target_sky,
                    sky::blend::blend_sky,
                    sky::shade::tint_ambient,
                    veil::apply_veil,
                )
                    .chain(),
            )
            .add_observer(apply_camera_effects);
    }
}

pub fn apply_camera_effects(
    trigger: On<Add<Camera3d>>,
    portal_cameras: Query<(), With<PortalCamera>>,
    mut commands: Commands,
    sky: Res<sky::blend::SkyBlend>,
    veil: Res<veil::Veil>,
    input_mode: Res<InputMode>,
) {
    let entity = trigger.entity;
    if portal_cameras.contains(entity) {
        return;
    }

    let is_xr = input_mode.is_xr();
    let transmission = if is_xr {
        ScreenSpaceTransmission {
            steps:   1,
            quality: ScreenSpaceTransmissionQuality::Low,
        }
    } else {
        ScreenSpaceTransmission::default()
    };

    commands.entity(entity).insert((
        Hdr,
        Exposure::SUNLIGHT,
        // Without it every graph that reads the scene behind it, frost
        // panes and mote glass, reads black.
        transmission,
        ShadowFilteringMethod::Gaussian,
        DistanceFog {
            color: sky.palette().fog().into(),
            falloff: veil.falloff(),
            ..default()
        },
    ));

    if is_xr {
        // Stereo eye cameras double fragment and resolve cost; cap MSAA at 4x.
        commands.entity(entity).insert(Msaa::Sample4);
    } else {
        cfg_select! {
            all(target_family = "wasm", not(feature = "webgpu")) => {
                commands.entity(entity).insert(Msaa::Sample4);
            }
            _ => {
                commands.entity(entity).insert(Msaa::Sample8);
            }
        }
    }
}
