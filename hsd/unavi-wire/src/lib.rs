//! Wire: WireMod-style spatial wiring and logic node graphs for VR and desktop.
//!
//! - In **Wire** mode: press Primary on a node to pull a live 3D glowing wire
//!   beam, release on another node or target prim to connect/disconnect.
//!   Quick-clicking a `Button` node toggles its signal.
//! - In **Node** modes (`Button`, `Timer`, `Toggle`, `Not`, `And`, `Lamp`,
//!   `Mover`): press Primary to place a physical labeled node block on any
//!   surface.
//! - Press Secondary or Scroll to cycle modes.

use std::cell::Cell;

use wired_guest::math::{
    Ray,
    Transform,
    Vec3,
};

use crate::{
    graph::{
        NodeKind,
        Runtime,
        press_button,
        read_node,
        spawn_node,
        toggle_wire,
    },
    unavi::tool::api::{
        Tool,
        ToolButton,
        ToolEvent,
    },
    wired::{
        core::ids::PrimId,
        event::messaging::{
            self,
            Scope,
        },
        input::types::PointerKind,
        physics::simulation::{
            RayFilter,
            raycast,
        },
        portal::portals::current_space,
        scene::document::open_document,
    },
};

mod glyph;
mod graph;

wired_guest::generate_script!(Script);

const REACH: f32 = 16.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Wire,
    Spawn(NodeKind),
}

impl Mode {
    const ALL: [Self; 8] = [
        Self::Wire,
        Self::Spawn(NodeKind::Button),
        Self::Spawn(NodeKind::Timer),
        Self::Spawn(NodeKind::Toggle),
        Self::Spawn(NodeKind::Not),
        Self::Spawn(NodeKind::And),
        Self::Spawn(NodeKind::Lamp),
        Self::Spawn(NodeKind::Mover),
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::Wire => "Wire (pull to connect)",
            Self::Spawn(kind) => kind.name(),
        }
    }

    const fn step(self, delta: isize) -> Self {
        let idx = match self {
            Self::Wire => 0,
            Self::Spawn(NodeKind::Button) => 1,
            Self::Spawn(NodeKind::Timer) => 2,
            Self::Spawn(NodeKind::Toggle) => 3,
            Self::Spawn(NodeKind::Not) => 4,
            Self::Spawn(NodeKind::And) => 5,
            Self::Spawn(NodeKind::Lamp) => 6,
            Self::Spawn(NodeKind::Mover) => 7,
        };
        let n = Self::ALL.len().cast_signed();
        let next = (idx + delta).rem_euclid(n) as usize;
        Self::ALL[next]
    }
}

struct Pulling {
    source: PrimId,
    origin: Vec3,
}

struct Script {
    tool:    Tool,
    active:  Cell<bool>,
    hand:    Cell<PointerKind>,
    mode:    Cell<Mode>,
    pulling: Option<Pulling>,
    runtime: Runtime,
}

impl Script {
    fn aim(&self) -> Option<Transform> {
        pointer_pose(self.hand.get()).or_else(camera_pose)
    }

    fn cycle_mode(&self, delta: isize) {
        let next = self.mode.get().step(delta);
        self.mode.set(next);
        notify(&format!("Mode: {}", next.label()));
    }

    fn hit(aim: &Transform) -> Option<(PrimId, Vec3, Vec3)> {
        let space_id = current_space().ok()??;
        let hit = raycast(
            Ray {
                origin:    aim.translation,
                direction: aim.forward(),
            },
            REACH,
            &RayFilter {
                exclude_local_agent: true,
                exclude_documents:   Vec::new(),
            },
        )
        .ok()??;
        if hit.target.document != space_id {
            return None;
        }
        Some((hit.target.prim, hit.point, hit.normal))
    }

    fn on_primary_press(&mut self) {
        let Some(aim) = self.aim() else {
            return;
        };
        match self.mode.get() {
            Mode::Wire => {
                if let Some((prim, point, _)) = Self::hit(&aim) {
                    self.pulling = Some(Pulling {
                        source: prim,
                        origin: point,
                    });
                }
            }
            Mode::Spawn(kind) => {
                let (at, normal) = Self::hit(&aim).map_or_else(
                    || (aim.translation + aim.forward() * 2.5, Vec3::Y),
                    |(_, p, n)| (p, n),
                );
                match spawn_node(kind, at, normal) {
                    Ok(_) => notify(&format!("Placed {}", kind.name())),
                    Err(err) => notify(&format!("Could not place node: {err}")),
                }
            }
        }
    }

    fn on_primary_release(&mut self) {
        let Some(pull) = self.pulling.take() else {
            return;
        };
        self.runtime.clear_drag_beam();
        let Some(aim) = self.aim() else {
            return;
        };
        let Some((target, ..)) = Self::hit(&aim) else {
            return;
        };

        if target == pull.source {
            // Clicking a Button node toggles its output directly!
            if let Ok(Some(space_id)) = current_space()
                && let Ok(Some(space)) = open_document(space_id)
                && let Some(node) = read_node(&space, target)
                && node.kind == NodeKind::Button
                && let Ok(state) = press_button(target)
            {
                notify(if state { "Button: ON" } else { "Button: OFF" });
            }
            return;
        }

        match toggle_wire(pull.source, target) {
            Ok(true) => notify("Wire connected"),
            Ok(false) => notify("Wire disconnected"),
            Err(err) => notify(&format!("Wire failed: {err}")),
        }
    }
}

impl ScriptBehavior for Script {
    fn init() -> anyhow::Result<Self> {
        Ok(Self {
            tool:    Tool::new(
                "Wire",
                "Place logic/IO nodes and pull 3D wires between them. Scroll/RMB cycles mode.",
                Some(&glyph::mark()),
            )?,
            active:  Cell::new(false),
            hand:    Cell::new(PointerKind::Screen),
            mode:    Cell::new(Mode::Wire),
            pulling: None,
            runtime: Runtime::new(),
        })
    }

    fn fixed_update(&mut self, _tick: Tick) -> anyhow::Result<()> {
        while let Some(event) = self.tool.poll() {
            match event {
                ToolEvent::Activate(hand) => {
                    self.active.set(true);
                    self.hand.set(hand);
                    notify(&format!("Mode: {}", self.mode.get().label()));
                }
                ToolEvent::Deactivate => {
                    self.active.set(false);
                    self.pulling = None;
                    self.runtime.clear_drag_beam();
                }
                ToolEvent::Pressed(ToolButton::Primary) if self.active.get() => {
                    self.on_primary_press();
                }
                ToolEvent::Released(ToolButton::Primary) => {
                    self.on_primary_release();
                }
                ToolEvent::Pressed(ToolButton::Secondary) if self.active.get() => {
                    self.cycle_mode(1);
                }
                ToolEvent::Scroll(delta) if self.active.get() && delta.abs() > 0.01 => {
                    self.cycle_mode(if delta > 0.0 { 1 } else { -1 });
                }
                ToolEvent::SetState(_)
                | ToolEvent::Pressed(_)
                | ToolEvent::Released(_)
                | ToolEvent::Scroll(_) => {}
            }
        }

        if let Some(pull) = &self.pulling
            && let Some(aim) = self.aim()
        {
            let tip = Self::hit(&aim)
                .map_or_else(|| aim.translation + aim.forward() * 3.0, |(_, p, _)| p);
            self.runtime.set_drag_beam(pull.origin, tip);
        }

        self.runtime.tick();
        Ok(())
    }
}

fn notify(message: &str) {
    let payload = format!("Wire\n{message}");
    let _ = messaging::emit("unavi.notice", payload.as_bytes(), None, Scope::Global);
}
