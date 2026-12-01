//! The Inspector: points at anything and opens a multi-pane station on it:
//! hierarchy tree on the left, properties and component cards on the right,
//! and the layer stack across the bottom.
//!
//! In VR the station stands on a comfortable reading arc around the user, and
//! any pane can be pulled out by its grip to float in the room. On desktop it
//! docks cleanly along the monitor edges, leaving the viewport center open to
//! the world.

use wired_guest::math::{
    Ray,
    Vec3,
};

use crate::{
    inspect::{
        Asked,
        Inspection,
    },
    unavi::{
        tool::api::{
            Tool,
            ToolButton,
            ToolEvent,
        },
        vui::api::{
            self,
            Axis,
            Pane,
            Part,
            Split,
            Station,
            Tile,
        },
    },
    wired::{
        core::ids::PrimRef,
        event::messaging::{
            self,
            Scope,
        },
        input::types::PointerKind,
        physics::simulation::{
            RayFilter,
            raycast,
        },
        scene::document::{
            Document,
            script_document,
        },
    },
};

mod glyph;
mod inspect;

wired_guest::generate_script!(Script);

/// Furthest anything can be inspected from, in metres.
const REACH: f32 = 50.0;
/// Fixed ticks between redraws of the blocks, so values others change, or
/// physics moves, show without a press.
const REFRESH_TICKS: u32 = 15;

/// The three panes of the Inspector station: hierarchy tree, properties, and
/// layer stack.
struct Workbench {
    hierarchy:  Pane,
    properties: Pane,
    layers:     Pane,
    station:    Station,
    docked:     bool,
}

impl Workbench {
    fn new() -> anyhow::Result<Self> {
        let hierarchy = Pane::new(24, Some(12))?;
        let properties = Pane::new(40, Some(12))?;
        let layers = Pane::new(40, Some(4))?;
        // Root split: [top (hierarchy | properties)] over [bottom (layers)].
        let tiles = [
            Tile::Split(Split {
                axis:  Axis::Down,
                parts: vec![
                    Part {
                        tile:   1,
                        weight: 3,
                    },
                    Part {
                        tile:   4,
                        weight: 1,
                    },
                ],
            }),
            Tile::Split(Split {
                axis:  Axis::Across,
                parts: vec![
                    Part {
                        tile:   2,
                        weight: 2,
                    },
                    Part {
                        tile:   3,
                        weight: 3,
                    },
                ],
            }),
            Tile::Tabs(vec![0]),
            Tile::Tabs(vec![1]),
            Tile::Tabs(vec![2]),
        ];
        let station = Station::new(&[&hierarchy, &properties, &layers], &tiles)?;
        Ok(Self {
            hierarchy,
            properties,
            layers,
            station,
            docked: false,
        })
    }

    fn fill(&self, inspection: &mut Inspection) {
        if let Err(err) = inspection.fill_hierarchy(&self.hierarchy) {
            eprintln!("inspector: hierarchy: {err:?}");
        }
        if let Err(err) = inspection.fill_properties(&self.properties, self.docked) {
            eprintln!("inspector: properties: {err:?}");
        }
        if let Err(err) = inspection.fill_layers(&self.layers) {
            eprintln!("inspector: layers: {err:?}");
        }
    }

    fn set_docked(&mut self, docked: bool) {
        self.docked = docked;
        let result = if docked {
            self.station.dock()
        } else {
            self.station.stand()
        };
        if let Err(err) = result {
            eprintln!("inspector: layout mode: {err:?}");
        }
    }

    fn show(&self) {
        if !self.station.shown()
            && let Err(err) = self.station.summon()
        {
            eprintln!("inspector: summon station: {err:?}");
        }
    }

    fn dismiss(&self) {
        self.properties.set_tether(None);
        if self.station.shown()
            && let Err(err) = self.station.dismiss()
        {
            eprintln!("inspector: dismiss station: {err:?}");
        }
    }

    fn events(&self) -> Vec<api::PaneEvent> {
        let mut all = self.hierarchy.events();
        all.extend(self.properties.events());
        all.extend(self.layers.events());
        all
    }
}

struct Script {
    tool:       Tool,
    own:        Document,
    /// The pointer the tool aims with, while it is in hand.
    hand:       Option<PointerKind>,
    workbench:  Workbench,
    inspection: Option<Inspection>,
    ticks:      u32,
}

impl Script {
    fn aim(&self) -> Option<Ray> {
        let aim = self.hand.and_then(pointer_pose).or_else(camera_pose)?;
        Some(Ray {
            origin:    aim.translation,
            direction: aim.forward(),
        })
    }

    /// Inspects what the aim points at. A hit on one of the tool's own panes
    /// is the pane's to answer.
    fn press(&mut self) {
        let Some(ray) = self.aim() else {
            return;
        };
        let hit = match raycast(
            ray,
            REACH,
            &RayFilter {
                exclude_local_agent: true,
                exclude_documents:   Vec::new(),
            },
        ) {
            Ok(Some(hit)) => hit,
            Ok(None) => return,
            Err(err) => {
                eprintln!("inspector: raycast: {err:?}");
                return;
            }
        };
        if self.own.id() != hit.target.document {
            self.inspect(hit.target, hit.point);
        }
    }

    /// Opens or retargets the Inspector station on `target`.
    fn inspect(&mut self, target: PrimRef, point: Vec3) {
        let Some(mut inspection) = Inspection::of(target, Some(point)) else {
            return;
        };
        if let Some(mut previous) = self.inspection.take() {
            inspection.set_folds(previous.folds());
            previous.finish();
        }
        self.workbench.show();
        self.workbench.fill(&mut inspection);
        self.inspection = Some(inspection);
    }

    fn close(&mut self) {
        if let Some(mut inspection) = self.inspection.take() {
            inspection.finish();
        }
        self.workbench.dismiss();
    }

    /// Answers all three station panes, and redraws after any change and every
    /// few ticks.
    fn step_panes(&mut self) {
        self.ticks = (self.ticks + 1) % REFRESH_TICKS;
        let refresh = self.ticks == 0;
        let events = self.workbench.events();
        let Some(inspection) = &mut self.inspection else {
            return;
        };
        let mut close = false;
        let mut toggle_dock = false;
        let mut next = None;
        for event in &events {
            match inspection.apply(event) {
                Asked::Nothing => {}
                Asked::Close => close = true,
                Asked::ToggleDock => toggle_dock = true,
                Asked::Inspect(target) => next = Some(target),
            }
        }
        if close {
            self.close();
            return;
        }
        if toggle_dock {
            let docked = !self.workbench.docked;
            self.workbench.set_docked(docked);
        }
        if let Some(target) = next
            && let Some(mut switched) = Inspection::of(target, None)
        {
            switched.set_folds(inspection.folds());
            inspection.finish();
            *inspection = switched;
        }
        if refresh || !events.is_empty() || toggle_dock {
            self.workbench.fill(inspection);
        }
    }
}

/// Shows the visor's Documents lens while the Inspector is in hand,
/// leaving the user's own setting for it as it was.
fn hold_documents_lens(held: bool) {
    let request = unavi_lens::Hold {
        lens: unavi_lens::DOCUMENTS.to_owned(),
        held,
    };
    let sent = unavi_lens::encode_hold(&request)
        .map_err(|err| format!("{err}"))
        .and_then(|bytes| {
            messaging::emit(unavi_lens::HOLD, &bytes, None, Scope::Global)
                .map_err(|err| format!("{err:?}"))
        });
    if let Err(err) = sent {
        eprintln!("inspector: hold the documents lens: {err}");
    }
}

impl ScriptBehavior for Script {
    fn init() -> anyhow::Result<Self> {
        Ok(Self {
            tool:       Tool::new(
                "Inspector",
                "Shows what anything is, and nudges where it stands.",
                Some(&glyph::mark()),
            )?,
            own:        script_document()?,
            hand:       None,
            workbench:  Workbench::new()?,
            inspection: None,
            ticks:      0,
        })
    }

    fn fixed_update(&mut self, _tick: Tick) -> anyhow::Result<()> {
        api::fixed_update()?;
        while let Some(event) = self.tool.poll() {
            match event {
                ToolEvent::Activate(hand) => {
                    self.hand = Some(hand);
                    if hand == PointerKind::Screen && !self.workbench.docked {
                        self.workbench.set_docked(true);
                    }
                    hold_documents_lens(true);
                }
                ToolEvent::Deactivate => {
                    self.hand = None;
                    hold_documents_lens(false);
                    self.close();
                }
                ToolEvent::Pressed(ToolButton::Primary) if self.hand.is_some() => self.press(),
                ToolEvent::Pressed(ToolButton::Secondary) if self.hand.is_some() => self.close(),
                ToolEvent::SetState(_)
                | ToolEvent::Pressed(_)
                | ToolEvent::Released(_)
                | ToolEvent::Scroll(_) => {}
            }
        }
        self.step_panes();
        Ok(())
    }

    fn update(&mut self, tick: Tick) -> anyhow::Result<()> {
        // Tether the properties pane to the inspected prim while standing on
        // the arc; clear it when docked to the desktop edges.
        let tether = (!self.workbench.docked)
            .then(|| self.inspection.as_ref().and_then(Inspection::anchor))
            .flatten();
        self.workbench.properties.set_tether(tether);
        api::update(tick.dt)?;
        Ok(())
    }
}
