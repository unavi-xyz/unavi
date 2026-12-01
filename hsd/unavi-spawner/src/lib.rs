//! A box-shaping and prop-spawning tool with automatic colliders and one-step
//! surface presets.

use std::cell::Cell;

use wired_guest::{
    math::Color,
    xform::ARTIFACT_OFFSET,
};

use crate::{
    material::Preset,
    preview::Preview,
    spawn::BoxDrag,
    unavi::tool::api::{
        Tool,
        ToolButton,
        ToolEvent,
    },
    wired::input::types::PointerKind,
};

mod glyph;
mod material;
mod palette;
mod preview;
mod spawn;

wired_guest::generate_script!(Script);

const ART_SPEED: f32 = 5.0;

struct Script {
    tool:      Tool,
    preview:   Preview,
    active:    Cell<bool>,
    hand:      Cell<PointerKind>,
    color:     Cell<Color>,
    preset:    Cell<Preset>,
    modifier:  Cell<bool>,
    drag:      Option<BoxDrag>,
    art_t:     Cell<f32>,
    templates: spawn::Templates,
}

impl Script {
    fn aim(&self) -> Option<wired_guest::math::Transform> {
        pointer_pose(self.hand.get()).or_else(camera_pose)
    }

    fn cycle_preset(&self, delta: isize) {
        let next = self.preset.get().step(delta);
        self.preset.set(next);
        spawn::notify(&format!("Surface: {}", next.name()));
    }
}

impl ScriptBehavior for Script {
    fn init() -> anyhow::Result<Self> {
        Ok(Self {
            tool:      Tool::new(
                "Builder",
                "Click to drop a cube, drag corners to shape a static box, scroll or RMB for surface.",
                Some(&glyph::mark()),
            )?,
            preview:   Preview::new(ARTIFACT_OFFSET)?,
            active:    Cell::new(false),
            hand:      Cell::new(PointerKind::Screen),
            color:     Cell::new(palette::DEFAULT),
            preset:    Cell::new(Preset::Stone),
            modifier:  Cell::new(false),
            drag:      None,
            art_t:     Cell::new(0.0),
            templates: spawn::Templates::default(),
        })
    }

    fn fixed_update(&mut self, _tick: Tick) -> anyhow::Result<()> {
        while let Some(event) = self.tool.poll() {
            match event {
                ToolEvent::Activate(hand) => {
                    self.active.set(true);
                    self.hand.set(hand);
                }
                ToolEvent::Deactivate => {
                    self.active.set(false);
                    if let Some(mut drag) = self.drag.take() {
                        drag.clear_ghost();
                    }
                }
                ToolEvent::SetState(state) => self.color.set(state.color),
                ToolEvent::Pressed(ToolButton::Modifier) => self.modifier.set(true),
                ToolEvent::Released(ToolButton::Modifier) => self.modifier.set(false),
                ToolEvent::Pressed(ToolButton::Primary) => {
                    if self.active.get()
                        && let Some(aim) = self.aim()
                    {
                        self.drag =
                            Some(BoxDrag::begin(&aim, !self.modifier.get(), self.color.get()));
                    }
                }
                ToolEvent::Released(ToolButton::Primary) => {
                    if let Some(drag) = self.drag.take()
                        && let Some(aim) = self.aim()
                        && let Err(err) = spawn::commit_drag(
                            &self.templates,
                            drag,
                            self.color.get(),
                            self.preset.get(),
                            &aim,
                        )
                    {
                        eprintln!("builder: commit failed: {err:?}");
                    }
                }
                ToolEvent::Pressed(ToolButton::Secondary) if self.active.get() => {
                    self.cycle_preset(1);
                }
                ToolEvent::Scroll(delta) if self.active.get() && delta.abs() > 0.01 => {
                    self.cycle_preset(if delta > 0.0 { 1 } else { -1 });
                }
                ToolEvent::Pressed(_) | ToolEvent::Released(_) | ToolEvent::Scroll(_) => {}
            }
        }

        let aim = self.aim();
        let snap = !self.modifier.get();
        if let (Some(drag), Some(aim)) = (&mut self.drag, aim) {
            drag.update(&aim, snap);
        }
        Ok(())
    }

    fn update(&mut self, tick: Tick) -> anyhow::Result<()> {
        let art_t = approach(self.art_t.get(), self.active.get(), tick.dt * ART_SPEED);
        self.art_t.set(art_t);
        self.preview
            .update(ARTIFACT_OFFSET, art_t, self.color.get(), tick.dt);
        Ok(())
    }
}

fn approach(current: f32, toward_one: bool, step: f32) -> f32 {
    if toward_one {
        (current + step).min(1.0)
    } else {
        (current - step).max(0.0)
    }
}
