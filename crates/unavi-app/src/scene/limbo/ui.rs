//! Calm light-register status and recovery affordances while waiting in limbo.

use bevy::{
    picking::hover::Hovered,
    prelude::*,
    ui_widgets::{
        Activate,
        Button,
    },
};
use unavi_input::capture::Captured;
use unavi_space::{
    membership::Space,
    scene::{
        PendingScene,
        SceneStarted,
        SyncFailed,
    },
    travel::PendingTravel,
};

use crate::scene::{
    home::{
        HomeSpace,
        join_home,
    },
    limbo::arrival::LimboArrival,
    startup::StartupHold,
};

#[derive(Component)]
pub struct LimboOverlay;

#[derive(Component)]
pub struct LimboStatusText;

#[derive(Component)]
pub struct LimboHintText;

#[derive(Component)]
pub struct LimboActionsRow;

#[derive(Component)]
pub struct LimboRetryButton;

#[derive(Component)]
pub struct LimboHomeButton;

#[derive(Event)]
pub struct LimboRetryRequested;

#[derive(Event)]
pub struct LimboHomeRequested;

const SURFACE: Color = Color::srgba(0.97, 0.97, 0.99, 0.92);
const BORDER: Color = Color::srgba(0.14, 0.14, 0.20, 0.16);
const INK: Color = Color::srgb(0.12, 0.12, 0.16);
const INK_DIM: Color = Color::srgb(0.36, 0.36, 0.44);
const BTN_BG: Color = Color::srgba(0.92, 0.93, 0.97, 0.96);
const BTN_HOVER: Color = Color::srgba(0.84, 0.86, 0.96, 0.98);

pub fn spawn_limbo_ui(mut commands: Commands) {
    commands
        .spawn((
            LimboOverlay,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                bottom: Val::Px(42.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            Pickable::IGNORE,
            GlobalZIndex(100),
            Visibility::Hidden,
        ))
        .with_children(spawn_status_card);
}

fn spawn_status_card(root: &mut ChildSpawnerCommands) {
    root.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: Val::Px(8.0),
            padding: UiRect::axes(Val::Px(22.0), Val::Px(14.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(10.0)),
            ..default()
        },
        BackgroundColor(SURFACE),
        BorderColor::all(BORDER),
    ))
    .with_children(|card| {
        card.spawn((
            LimboStatusText,
            Text::new("Entering space…"),
            TextFont {
                font_size: FontSize::Px(16.0),
                ..default()
            },
            TextColor(INK),
        ));

        card.spawn((
            LimboHintText,
            Text::new("Tab / Menu for Halo"),
            TextFont {
                font_size: FontSize::Px(12.0),
                ..default()
            },
            TextColor(INK_DIM),
        ));

        card.spawn((
            LimboActionsRow,
            Node {
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(10.0),
                margin: UiRect::top(Val::Px(4.0)),
                ..default()
            },
            Visibility::Hidden,
        ))
        .with_children(spawn_actions_row);
    });
}

fn spawn_actions_row(row: &mut ChildSpawnerCommands) {
    row.spawn((
        LimboRetryButton,
        Button,
        Hovered::default(),
        Node {
            padding: UiRect::axes(Val::Px(14.0), Val::Px(7.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(6.0)),
            ..default()
        },
        BackgroundColor(BTN_BG),
        BorderColor::all(BORDER),
    ))
    .observe(|_: On<Activate>, mut commands: Commands| {
        commands.trigger(LimboRetryRequested);
    })
    .with_children(spawn_button_label("Retry (R)"));

    row.spawn((
        LimboHomeButton,
        Button,
        Hovered::default(),
        Node {
            padding: UiRect::axes(Val::Px(14.0), Val::Px(7.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(6.0)),
            ..default()
        },
        BackgroundColor(BTN_BG),
        BorderColor::all(BORDER),
    ))
    .observe(|_: On<Activate>, mut commands: Commands| {
        commands.trigger(LimboHomeRequested);
    })
    .with_children(spawn_button_label("Return Home (H)"));
}

fn spawn_button_label(label: &'static str) -> impl FnOnce(&mut ChildSpawnerCommands) {
    move |btn| {
        btn.spawn((
            Text::new(label),
            TextFont {
                font_size: FontSize::Px(13.0),
                ..default()
            },
            TextColor(INK),
            Pickable::IGNORE,
        ));
    }
}

pub fn despawn_limbo_ui(overlays: Query<Entity, With<LimboOverlay>>, mut commands: Commands) {
    for entity in &overlays {
        commands.entity(entity).despawn();
    }
}

#[allow(clippy::too_many_arguments)]
pub fn update_limbo_ui(
    startup: Option<Res<StartupHold>>,
    arrival: Res<LimboArrival>,
    failed_spaces: Query<(&Space, &SyncFailed)>,
    mut overlay: Query<&mut Visibility, With<LimboOverlay>>,
    mut status_text: Query<&mut Text, (With<LimboStatusText>, Without<LimboHintText>)>,
    mut hint_text: Query<&mut Text, (With<LimboHintText>, Without<LimboStatusText>)>,
    mut actions_row: Query<&mut Visibility, (With<LimboActionsRow>, Without<LimboOverlay>)>,
    mut buttons: Query<
        (&Hovered, &mut BackgroundColor),
        Or<(With<LimboRetryButton>, With<LimboHomeButton>)>,
    >,
) {
    let Ok(mut vis) = overlay.single_mut() else {
        return;
    };
    if startup.is_some() {
        *vis = Visibility::Hidden;
        return;
    }
    *vis = Visibility::Inherited;

    for (hovered, mut bg) in &mut buttons {
        bg.0 = if hovered.get() { BTN_HOVER } else { BTN_BG };
    }

    let failure = failed_spaces
        .iter()
        .find(|(space, _)| arrival.target.is_none_or(|t| t == space.0))
        .map(|(_, failed)| failed.0.as_str());

    let retry_hint = "Press R to retry · H to return home · Tab for Halo";
    let (status, hint, show_actions) = failure.map_or_else(
        || {
            if arrival.is_timed_out() {
                (
                    "Taking longer than expected…".to_owned(),
                    retry_hint.to_owned(),
                    true,
                )
            } else if let Some(target) = arrival.target {
                let short: String = target.to_string().chars().take(10).collect();
                (
                    format!("Entering space {short}…"),
                    "Tab / Menu for Halo · H to return home".to_owned(),
                    false,
                )
            } else {
                (
                    "Entering space…".to_owned(),
                    "Tab / Menu for Halo".to_owned(),
                    false,
                )
            }
        },
        |err| {
            (
                format!("Could not reach space: {err}"),
                retry_hint.to_owned(),
                true,
            )
        },
    );

    if let Ok(mut text) = status_text.single_mut()
        && text.0 != status
    {
        text.0 = status;
    }
    if let Ok(mut text) = hint_text.single_mut()
        && text.0 != hint
    {
        text.0 = hint;
    }
    if let Ok(mut row_vis) = actions_row.single_mut() {
        let wanted = if show_actions {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *row_vis != wanted {
            *row_vis = wanted;
        }
    }
}

pub fn handle_limbo_actions(
    keys: Res<ButtonInput<KeyCode>>,
    captured: Res<Captured>,
    startup: Option<Res<StartupHold>>,
    mut commands: Commands,
) {
    if startup.is_some() || captured.0 {
        return;
    }
    if keys.just_pressed(KeyCode::KeyR) {
        commands.trigger(LimboRetryRequested);
    } else if keys.just_pressed(KeyCode::KeyH) {
        commands.trigger(LimboHomeRequested);
    }
}

pub fn on_limbo_retry(
    _: On<LimboRetryRequested>,
    time: Res<Time>,
    mut arrival: ResMut<LimboArrival>,
    spaces: Query<(Entity, &Space)>,
    mut commands: Commands,
) {
    arrival.reset_timeout(time.elapsed());
    let target = arrival.target;
    let mut retried = false;
    for (entity, space) in &spaces {
        if target.is_none_or(|t| t == space.0) {
            commands
                .entity(entity)
                .remove::<(SyncFailed, PendingScene, SceneStarted)>();
            retried = true;
        }
    }
    if !retried && let Some(target) = target {
        commands.spawn(Space(target));
    }
    info!("Retrying space load from limbo");
}

pub fn on_limbo_home(
    _: On<LimboHomeRequested>,
    time: Res<Time>,
    asset_server: Res<AssetServer>,
    home: Option<Res<HomeSpace>>,
    mut arrival: ResMut<LimboArrival>,
    mut pending_travel: ResMut<PendingTravel>,
    mut commands: Commands,
) {
    if let Some(home) = home {
        pending_travel.0 = Some(home.0);
    } else {
        arrival.target = None;
        arrival.reset_timeout(time.elapsed());
        join_home(&asset_server, &mut commands);
    }
    info!("Returning home from limbo");
}
