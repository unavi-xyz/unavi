use bevy::{
    picking::pointer::PointerInteraction,
    prelude::*,
    ui::Val,
};

use crate::{
    capture::Captured,
    cursor_lock::CursorGrabState,
    pointer::{
        PointerAnchor,
        PointerKind,
        nearest_hit,
    },
};

/// The hover ring's footprint. Even, so it centres on the pixel grid.
const RING_SIZE: f32 = 10.0;
/// The resting dot, a touch smaller than the ring so the idle mark sits
/// lighter. Even too, so it shares the ring's centre exactly.
const DOT_SIZE: f32 = 6.0;
/// The hollow ring's stroke. Whole pixels, so the circle stays even.
const RING_WIDTH: f32 = 2.0;
const OUTLINE_WIDTH: f32 = 1.0;

const RESTING: Color = Color::srgba(1.0, 1.0, 1.0, 0.9);
const OVER_INTERACTIVE: Color = Color::srgba(1.0, 1.0, 1.0, 0.95);
const OUTLINE: Color = Color::srgba(0.06, 0.06, 0.06, 0.65);

#[derive(Component)]
#[require(CrosshairMode)]
pub struct Crosshair;

#[derive(Component)]
pub(crate) struct CrosshairRing;

#[derive(Component)]
pub(crate) struct CrosshairDot;

#[derive(Component, Default, PartialEq, Eq, Clone, Copy)]
pub enum CrosshairMode {
    Active,
    #[default]
    Inactive,
}

/// Marks an entity as worth taking hold of, so the screen pointer's hit
/// ring shows over it.
///
/// Attached by whatever decides what counts as grabbable — `unavi-grab`,
/// for a dynamic rigid body — so this crate can show the ring without
/// knowing what a grab is.
#[derive(Component)]
pub struct Grabbable;

/// Marks an entity that responds to pointer input, so the screen pointer's
/// hit ring shows over it even when it is not physically grabbable.
#[derive(Component)]
pub struct Interactive;

/// Fixed at the centre of the screen: the screen pointer always aims there,
/// so the mark needs no world position to be read correctly.
pub(crate) fn spawn_crosshair(mut commands: Commands) {
    commands
        .spawn((
            Crosshair,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            // A full-screen node over everything would otherwise swallow
            // whatever is behind it.
            Pickable::IGNORE,
            GlobalZIndex(i32::MAX - 1),
            Visibility::Hidden,
        ))
        .with_children(|screen| {
            // The hover ring: hollowed out with a dark outer outline so it
            // stays legible over sunlit skies and frosted glass.
            screen.spawn((
                CrosshairRing,
                Node {
                    position_type: PositionType::Absolute,
                    width: Val::Px(RING_SIZE),
                    height: Val::Px(RING_SIZE),
                    border: UiRect::all(Val::Px(RING_WIDTH)),
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                BorderColor::all(OVER_INTERACTIVE),
                Outline::new(Val::Px(OUTLINE_WIDTH), Val::ZERO, OUTLINE),
                Pickable::IGNORE,
                Visibility::Hidden,
            ));
            // The resting dot: dark-outlined and hidden while the ring shows,
            // so the mark reads as one hollow circle rather than a dot inside
            // a ring.
            screen.spawn((
                CrosshairDot,
                Node {
                    position_type: PositionType::Absolute,
                    width: Val::Px(DOT_SIZE),
                    height: Val::Px(DOT_SIZE),
                    border: UiRect::all(Val::Px(OUTLINE_WIDTH)),
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                BackgroundColor(RESTING),
                BorderColor::all(OUTLINE),
                Pickable::IGNORE,
            ));
        });
}

/// Shows the mark while the desktop cursor is locked and no overlay holds
/// input; hidden while unlocked or in VR.
pub(crate) fn show_crosshair(
    pointers: Query<&PointerAnchor>,
    captured: Res<Captured>,
    grab: Res<State<CursorGrabState>>,
    mut crosshair: Query<&mut Visibility, With<Crosshair>>,
) {
    let Ok(mut visibility) = crosshair.single_mut() else {
        return;
    };
    let on_screen = !captured.0
        && *grab.get() == CursorGrabState::Locked
        && pointers
            .iter()
            .any(|anchor| anchor.0 == PointerKind::Screen);

    let wanted = if on_screen {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    if *visibility != wanted {
        *visibility = wanted;
    }
}

/// Active state swaps the fill for a hollow ring of the same size, so the mark
/// stays put and only its shape changes.
pub(crate) fn apply_crosshair_mode(
    crosshair: Query<&CrosshairMode, With<Crosshair>>,
    mut ring: Query<&mut Visibility, (With<CrosshairRing>, Without<CrosshairDot>)>,
    mut dot: Query<&mut Visibility, (With<CrosshairDot>, Without<CrosshairRing>)>,
) {
    let (Ok(mode), Ok(mut ring), Ok(mut dot)) =
        (crosshair.single(), ring.single_mut(), dot.single_mut())
    else {
        return;
    };

    let active = *mode == CrosshairMode::Active;
    let ring_wanted = if active {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    let dot_wanted = if active {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    if *ring != ring_wanted {
        *ring = ring_wanted;
    }
    if *dot != dot_wanted {
        *dot = dot_wanted;
    }
}

/// Reads the screen pointer's hit against [`Grabbable`] and [`Interactive`],
/// so a dropped frame at most delays the ring by one tick rather than
/// skipping or doubling it the way running this in `FixedUpdate` would.
pub(crate) fn set_crosshair_mode(
    mut crosshair: Query<&mut CrosshairMode>,
    pointers: Query<(&PointerAnchor, &PointerInteraction)>,
    interactive: Query<(), Or<(With<Grabbable>, With<Interactive>)>>,
) {
    let Ok(mut mode) = crosshair.single_mut() else {
        return;
    };

    let over_interactive = pointers
        .iter()
        .find(|(anchor, _)| anchor.0 == PointerKind::Screen)
        .and_then(|(_, interaction)| nearest_hit(interaction))
        .is_some_and(|hit| interactive.contains(hit.entity));

    *mode = if over_interactive {
        CrosshairMode::Active
    } else {
        CrosshairMode::Inactive
    };
}
