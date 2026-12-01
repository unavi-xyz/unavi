//! A short line in front of the viewer saying what the shell or a held tool
//! just did, where nothing else in view changed to say it: an undo, a redo, a
//! page turn, or a tool refusal.

use wired_guest::math::{
    Transform,
    Vec3,
};

use crate::{
    unavi::{
        author::api::{
            Step,
            Way,
        },
        vui::api::{
            Block,
            BlockHeight,
            BlockKind,
            Pane,
            Span,
            Tone,
        },
    },
    wired::{
        event::messaging::{
            self,
            MessageSubscription,
            Scope,
        },
        peer::authority,
        scene::document::open_document,
    },
};

/// Global messaging channel local tools emit brief notices on.
const CHANNEL: &str = "unavi.notice";
/// Seconds a notice stays up.
const SHOWN: f32 = 1.6;
/// Metres from the eye to the middle of a notice.
const DISTANCE: f32 = 1.4;
/// Degrees below level that a notice's middle sits from the eye.
const DIP_DEGREES: f32 = 17.0;
/// Columns a notice is laid out in.
const COLUMNS: u32 = 24;
/// The notice's one block.
const TEXT: u32 = 0;

pub struct Notice {
    pane:  Pane,
    /// Seconds until it goes, zero while it is down.
    left:  f32,
    inbox: Option<MessageSubscription>,
}

impl Notice {
    pub fn new() -> anyhow::Result<Self> {
        let pane = Pane::new(COLUMNS, None)?;
        pane.set_standing(Vec3::ZERO);
        let inbox = match messaging::listen(&[CHANNEL.to_owned()], None, Scope::Global) {
            Ok(sub) => Some(sub),
            Err(err) => {
                eprintln!("halo: notice listen: {err:?}");
                None
            }
        };
        Ok(Self {
            pane,
            left: 0.0,
            inbox,
        })
    }

    /// Reads notices emitted by local tools.
    pub fn poll(&mut self) {
        let Some(inbox) = &self.inbox else {
            return;
        };
        let messages = inbox.drain(8);
        for message in messages {
            let local = message
                .sender
                .and_then(|sender| open_document(sender).ok().flatten())
                .and_then(|doc| authority::is_author(&doc).ok())
                .unwrap_or(false);
            if !local {
                continue;
            }
            let Ok(text) = std::str::from_utf8(&message.payload) else {
                continue;
            };
            let trimmed = text.trim();
            if trimmed.is_empty() {
                continue;
            }
            match trimmed.split_once('\n') {
                Some((title, body)) => self.show(title.trim(), Some(body.trim())),
                None => self.show(trimmed, None),
            }
        }
    }

    /// Puts up what `step` did.
    pub fn step(&mut self, step: &Step) {
        let (done, none) = match step.way {
            Way::Undo => ("Undone", "Nothing to undo"),
            Way::Redo => ("Redone", "Nothing to redo"),
        };
        match &step.label {
            Some(label) => self.show(done, Some(label)),
            None => self.show(none, None),
        }
    }

    /// Surfaces the current Halo page count.
    pub fn page(&mut self, current: u32, total: u32) {
        self.show("Halo", Some(&format!("Page {current} of {total}")));
    }

    /// Shows a calm one-shot onboarding cue.
    pub fn hint(&mut self, title: &str, line: &str) {
        self.show(title, Some(line));
    }

    /// Says `title`, over `line` when there is one.
    fn show(&mut self, title: &str, line: Option<&str>) {
        let span = |text: &str| Span {
            text: text.to_owned(),
            tone: Tone::Body,
            link: None,
        };
        let (title, spans) =
            line.map_or_else(|| ("", vec![span(title)]), |line| (title, vec![span(line)]));
        let said = self.pane.set_title(title).and_then(|()| {
            self.pane.set_blocks(&[Block {
                id:     TEXT,
                height: BlockHeight::Share,
                kind:   BlockKind::Text(spans),
            }])
        });
        if let Err(err) = said {
            eprintln!("halo: notice: {err:?}");
            return;
        }
        self.pane.set_shown(true);
        self.left = SHOWN;
    }

    /// Keeps it in front of `eye` while it is up, and takes it down when its
    /// time runs out.
    pub fn update(&mut self, eye: &Transform, dt: f32) {
        if self.left <= 0.0 {
            return;
        }
        self.left -= dt;
        if self.left <= 0.0 {
            self.pane.set_shown(false);
            return;
        }
        self.pane.set_standing(stand_at(eye, self.pane.size().y));
    }
}

/// Where the bottom centre of a notice `height` tall stands: its middle is
/// `DISTANCE` from the eye along the heading, dipped `DIP_DEGREES` below
/// level.
fn stand_at(eye: &Transform, height: f32) -> Vec3 {
    let forward = eye.forward();
    let level = Vec3::new(forward.x, 0.0, forward.z).normalize_or_zero();
    let dip = DIP_DEGREES.to_radians();
    let middle =
        eye.translation + level * (DISTANCE * dip.cos()) - Vec3::Y * (DISTANCE * dip.sin());
    middle - Vec3::Y * (height * 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notice_stands_at_its_distance_and_dip_from_the_eye() {
        let eye = Transform::from_translation(Vec3::new(1.0, 1.6, -2.0));
        let height = 0.2;
        let middle = stand_at(&eye, height) + Vec3::Y * (height * 0.5);
        let offset = middle - eye.translation;
        assert!((offset.length() - DISTANCE).abs() < 1.0e-4);
        let dip = (-offset.y).atan2(Vec3::new(offset.x, 0.0, offset.z).length());
        assert!((dip.to_degrees() - DIP_DEGREES).abs() < 1.0e-3);
    }
}
