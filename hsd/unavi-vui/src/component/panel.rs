//! A self-contained panel: owns its content, its machinery, its prims, its
//! input and its cast site. An orbit and a grid are the same panel with a
//! different [`Content`].

use std::rc::Rc;

use wired_guest::math::{
    Transform,
    Vec2,
    Vec3,
};

use crate::{
    component::{
        bodies::{
            Bodies,
            Drawing,
            Hit,
            Signal,
        },
        drive::{
            drive_cast,
            open_cast,
        },
        event::{
            Casting,
            Event,
            FixedUpdate,
            Landing,
            Released,
        },
        placard,
        site::Site,
        surface::Surface,
        tree::{
            Kind,
            Mote,
            navigation::{
                Navigation,
                Tree,
            },
            {
                self,
            },
        },
    },
    face::font,
    machinery::{
        grasp::Outcome,
        layout::{
            Centre,
            Layout,
        },
        mount::Mount,
        pointer::{
            Gaze,
            {
                self,
            },
        },
    },
    material::glyph::Glyph,
    part::{
        spec::{
            Arrange,
            MoteSpec,
        },
        view::Frame,
    },
    tokens::{
        palette::Palette,
        tuning::Tuning,
    },
    wired::scene::document::Document,
};

/// The columns and rows a nested grid level takes: the tuned size, made odd
/// so the way back has a cell on the anchor. A level never has more cells
/// than this, nested or not, so it is also the grid's slot budget.
const fn held_dimensions(tuning: &Tuning) -> (usize, usize) {
    (
        Layout::odd(tuning.grid_columns),
        Layout::odd(tuning.grid_rows),
    )
}

/// Whether a level's centre is open to a readout: the root level of an
/// orbit, where nothing sits in the middle. A nested level holds the centre
/// with the way back, and a grid has no centre at all.
const fn centre_is_open(nested: bool, arrange: Arrange) -> bool {
    !nested && matches!(arrange, Arrange::Orbit)
}

/// What a panel draws. An orbit navigates a level of a tree; a grid is a
/// fixed destination over one mote's children.
enum Content {
    /// A level open into a tree; layout follows the open mote's own
    /// arrangement.
    Level(Tree),
    /// A destination with a size of its own: a mote filed here is taken out
    /// of the level it came from and hung under `root`.
    Shelf { root: Mote, layout: Layout },
}

impl Content {
    /// The motes drawn, and what they draw as, in one pass.
    fn motes_and_specs(&mut self) -> (Vec<Mote>, Vec<MoteSpec>) {
        match self {
            Self::Level(tree) => tree.level_with_motes(),
            Self::Shelf { root, .. } => {
                let motes = root.children();
                let specs = motes.iter().map(Mote::spec).collect();
                (motes, specs)
            }
        }
    }

    /// The mote drawn at `index` of [`Content::motes_and_specs`].
    fn at(&mut self, index: usize) -> Option<Mote> {
        match self {
            Self::Level(tree) => tree.at_level(index),
            Self::Shelf { root, .. } => root.children().get(index).cloned(),
        }
    }

    /// The layout this content takes, and how many leading slots are pinned.
    ///
    /// `capacity` limits how many motes an orbit draws on a page. A grid
    /// always draws every cell it has.
    fn layout(&mut self, capacity: usize, tuning: &Tuning) -> (Layout, usize) {
        match self {
            Self::Level(tree) => match tree.arrange() {
                Arrange::Orbit => {
                    let centre = if tree.is_nested() {
                        Centre::Held
                    } else {
                        Centre::Open
                    };
                    Layout::orbit(
                        tree.level_motes().len(),
                        centre,
                        capacity,
                        tuning.orbit_radius,
                    )
                }
                Arrange::Bed => {
                    let pitch = Vec2::splat(tuning.grid_pitch);
                    if tree.is_nested() {
                        (Layout::bed(pitch, false), 1)
                    } else {
                        (Layout::bed(pitch, true), 0)
                    }
                }
                Arrange::Grid => {
                    let pitch = Vec2::splat(tuning.grid_pitch);
                    if tree.is_nested() {
                        // The way back keeps the anchor, as it does in an
                        // orbit, which takes a cell exactly in the middle.
                        let (columns, rows) = held_dimensions(tuning);
                        (Layout::held_grid(columns, rows, pitch), 1)
                    } else {
                        (
                            Layout::grid(tuning.grid_columns, tuning.grid_rows, pitch),
                            0,
                        )
                    }
                }
            },
            Self::Shelf { layout, .. } => (*layout, 0),
        }
    }

    /// Whether the centre is open to a readout. Only a level has one.
    fn centre_open(&mut self) -> bool {
        match self {
            Self::Level(tree) => centre_is_open(tree.is_nested(), tree.arrange()),
            Self::Shelf { .. } => false,
        }
    }

    /// Navigates to `index`, only a level's business.
    fn select(&mut self, index: usize) -> Option<Event> {
        let Self::Level(tree) = self else {
            return None;
        };
        match tree.select(index) {
            Navigation::Bloomed(mote) => Some(Event::Opened(mote)),
            Navigation::Collapsed(mote) => Some(Event::Closed(mote)),
            Navigation::Activated(mote) => Some(Event::Activated(mote)),
            Navigation::Cast | Navigation::None => None,
        }
    }

    /// Opens `mote` as this content's level, only a level's business.
    fn open(&mut self, mote: &Mote) -> Option<Event> {
        let Self::Level(tree) = self else {
            return None;
        };
        let index = tree.level_motes().iter().position(|drawn| drawn.is(mote))?;
        self.select(index)
    }

    /// Whether a release at `local` lands inside this content, only a
    /// shelf's business.
    fn accepts(&self, local: Vec2, tuning: &Tuning) -> bool {
        match self {
            Self::Level(_) => false,
            Self::Shelf { layout, .. } => layout.accepts(local, tuning),
        }
    }

    /// Takes a released mote in, only a shelf's business.
    fn stow(&mut self, mote: &Mote) -> bool {
        match self {
            Self::Level(_) => false,
            Self::Shelf { root, .. } => root.add_child(mote),
        }
    }
}

/// A panel drawing one surface's worth of motes: an orbit navigable into a
/// tree, or a grid that files what is dropped on it.
pub struct Panel {
    content:       Content,
    surface:       Surface,
    bodies:        Bodies,
    site:          Site,
    casting:       Option<Casting>,
    mount:         Mount,
    /// Most motes an orbit level draws on one page. Not the slot budget of
    /// the surface, which a grid level needs more of.
    capacity:      usize,
    /// The pressed mote's depth along the view ray, standing in for a tracked
    /// hand on desktop.
    depth:         Option<f32>,
    /// The slot the engine's grab is carrying. Its transform belongs to the
    /// solver until it comes back.
    held:          Option<usize>,
    /// The mote the grasp took hold of. Slots are positions, and the content
    /// under one can change mid-grasp.
    grasped:       Option<Mote>,
    /// Last page reported, so a turn is announced once rather than every
    /// frame.
    paged:         Option<usize>,
    /// The text an orbit was asked to show at its centre, set in dots. Kept
    /// while a nested level hides it, so it is there again on the way back.
    readout:       Option<Rc<Glyph>>,
    /// Depth along the gaze ray while the central hub orb is gripped to
    /// reposition the panel.
    repositioning: Option<f32>,
}

impl Panel {
    /// A level of motes arranged around an anchor, selected by direction.
    pub fn orbit(
        doc: &Document,
        root: Mote,
        mount: Mount,
        capacity: usize,
        tuning: &Tuning,
        palette: Palette,
    ) -> anyhow::Result<Self> {
        let (columns, rows) = held_dimensions(tuning);
        let budget = capacity.max(columns * rows);
        let surface = Surface::new(budget, *tuning, palette);
        // Round, so it needs the farthest anything it draws can stand: the
        // tabs of the orbit, and of a grid level opened inside it.
        let pitch = Vec2::splat(tuning.grid_pitch);
        let reach = Layout::centred(0, tuning.orbit_radius)
            .hit_radius(tuning)
            .max(Layout::held_grid(columns, rows, pitch).hit_radius(tuning));
        let bodies = Bodies::new(doc, surface.slots(), tuning, Hit::Disc { radius: reach })?;
        let site = Site::new(doc, bodies.root(), tuning, palette)?;

        Ok(Self {
            content: Content::Level(Tree::new(root)),
            surface,
            bodies,
            site,
            casting: None,
            mount,
            capacity,
            depth: None,
            held: None,
            grasped: None,
            paged: None,
            readout: None,
            repositioning: None,
        })
    }

    /// A bounded grid of `root`'s motes, and a destination a release over it
    /// lands in.
    pub fn grid(
        doc: &Document,
        root: Mote,
        layout: Layout,
        mount: Mount,
        tuning: &Tuning,
        palette: Palette,
    ) -> anyhow::Result<Self> {
        let capacity = layout.len();
        let surface = Surface::new(capacity, *tuning, palette);
        let extents = layout.hit_extents(tuning);
        let bodies = Bodies::new(doc, surface.slots(), tuning, Hit::Slab { extents })?;
        let site = Site::new(doc, bodies.root(), tuning, palette)?;

        Ok(Self {
            content: Content::Shelf { root, layout },
            surface,
            bodies,
            site,
            casting: None,
            mount,
            capacity,
            depth: None,
            held: None,
            grasped: None,
            paged: None,
            readout: None,
            repositioning: None,
        })
    }

    /// Sets what the centre reads, or takes it down on none. Setting the text
    /// it already shows changes nothing: a flip only runs for a new face.
    pub fn set_readout(&mut self, text: Option<&str>) {
        self.readout = text.map(|text| Rc::new(font::readout(text)));
    }

    /// Sets what the page over a bed says at the root while nothing is
    /// attended or kept, or takes it down.
    pub fn set_resting(&mut self, content: Option<placard::Content>) {
        self.surface.set_resting(content);
    }

    pub const fn mount(&self) -> Mount {
        self.mount
    }

    pub fn place(&self, doc: &Document, anchor: &Transform) -> anyhow::Result<()> {
        self.bodies.place(doc, anchor)
    }

    /// Moves the panel where `by` takes its anchor, keeping everything it is
    /// showing. Only the root transform is written, so the reveal, the level
    /// and the page carry on as they were.
    pub fn carry(
        &mut self,
        doc: &Document,
        by: &Transform,
        anchor: &Transform,
    ) -> anyhow::Result<Transform> {
        let carried = *by * *anchor;
        self.bodies.place(doc, &carried)?;
        self.surface.carry(by);
        Ok(carried)
    }

    pub const fn field_lift(&self) -> f32 {
        self.surface.tuning().field_lift
    }

    /// The prim everything this panel drew hangs from. Removing it takes the
    /// whole panel — bodies, placard and cast site alike — out of the scene
    /// in one edit.
    pub const fn root(&self) -> (u64, u64) {
        self.bodies.root()
    }

    /// Puts the panel up where it is next anchored, keeping the prims it
    /// already drew. A grasp under way belonged to where it stood, and input
    /// heard while it was down belongs to nothing on it.
    pub fn summon(&mut self, doc: &Document) -> anyhow::Result<Option<Event>> {
        let aborted = self.abandon(doc);
        self.bodies.discard_input();
        self.surface.set_open(true);
        let shown = self.bodies.show(doc, true);
        let aborted = aborted?;
        shown?;
        Ok(aborted)
    }

    /// Takes the panel down, keeping its prims. A panel sent away stops being
    /// stepped once it has left, so whatever a grasp had under way ends here,
    /// or a cast left filling and a mote left in hand would outlast it.
    pub fn dismiss(&mut self, doc: &Document) -> anyhow::Result<Option<Event>> {
        self.surface.set_open(false);
        let aborted = self.abandon(doc);
        let hidden = self.bodies.show(doc, false);
        let aborted = aborted?;
        hidden?;
        Ok(aborted)
    }

    /// Ends a grasp without it meaning anything, reporting an abandoned cast
    /// like any other. Its state is dropped before anything is written, and
    /// every write is tried, so one failing never leaves a cast or a held
    /// mote live.
    fn abandon(&mut self, doc: &Document) -> anyhow::Result<Option<Event>> {
        self.depth = None;
        self.repositioning = None;
        self.grasped = None;
        self.surface.cancel();
        let held = self.held.take();
        let aborted = self
            .casting
            .take()
            .map(|casting| Event::Aborted(casting.mote));

        let hidden = self.site.hide(doc);
        // Back to its slot unplaced: letting go by abandonment is not a
        // decision about where the mote should go.
        let returned = held.map_or(Ok(()), |slot| self.bodies.clear_dynamic(doc, slot));
        hidden.and(returned)?;
        Ok(aborted)
    }

    /// Whether the slot in hand now draws a different mote than the one taken
    /// hold of, as when the content was rebuilt mid-grasp.
    fn drifted(&mut self) -> bool {
        let Some(slot) = self.surface.seized_slot() else {
            return false;
        };
        let Some(grasped) = self.grasped.clone() else {
            return false;
        };
        self.mote_in(slot).is_none_or(|now| !now.is(&grasped))
    }

    fn mote_in(&mut self, slot: usize) -> Option<Mote> {
        let index = self.surface.spec_index(slot)?;
        self.content.at(index)
    }

    /// Whether a mote is in hand, the hub is being dragged, or a cast is
    /// filling.
    pub const fn is_held(&self) -> bool {
        self.surface.is_seized() || self.casting.is_some() || self.repositioning.is_some()
    }

    /// Returns the new anchor while the central glass orb is gripped to
    /// reposition the panel.
    #[must_use]
    pub fn reposition(&self, gaze: &Gaze, anchor: Transform) -> Option<Transform> {
        let depth = self.repositioning?;
        let translation = pointer::hand(&gaze.ray, depth);
        Some(Transform {
            translation,
            rotation: anchor.rotation,
            scale: anchor.scale,
        })
    }

    /// Whether anything of it is still drawn. A panel sent away keeps being
    /// stepped until it has finished leaving.
    pub fn is_visible(&self) -> bool {
        self.surface.is_visible()
    }

    /// Whether a release at `local` — in this panel's own plane — files into
    /// it. Only a shelf is a destination; an orbit has no extents to land in.
    pub fn accepts(&self, local: Vec2) -> bool {
        self.content.accepts(local, self.surface.tuning())
    }

    /// Takes a released mote in, reporting whether it did.
    pub fn stow(&mut self, mote: &Mote) -> bool {
        self.content.stow(mote)
    }

    /// Opens `mote` as this panel's level, reporting what that did. Only a
    /// panel holding a tree can navigate one.
    ///
    /// A level let go in the room opens the same way a tapped one does, so
    /// the way back and everything else about it reads identically.
    pub fn open(&mut self, mote: &Mote) -> Option<Event> {
        let event = self.content.open(mote);
        self.releveled(event)
    }

    /// Steps and draws. Call from the script's `update`, where animation
    /// belongs — pinning it to the fixed rate makes motion step.
    pub fn update(
        &mut self,
        doc: &Document,
        gaze: &Gaze,
        anchor: Transform,
        delta: f32,
        now: f64,
    ) -> anyhow::Result<Vec<Event>> {
        let hand = self.depth.map(|depth| pointer::hand(&gaze.ray, depth));
        // The surface's own space, which its slot positions are in.
        let eye =
            anchor.rotation.inverse() * (gaze.eye.translation - anchor.translation) / anchor.scale;
        let frame = Frame {
            anchor,
            aim: pointer::aim(&gaze.ray, &anchor, self.surface.tuning().field_lift),
            hand,
            delta,
        };

        let (motes, mut specs) = self.content.motes_and_specs();
        tree::noticed(
            &motes,
            &mut specs,
            now,
            self.surface.tuning().notice_duration,
        );
        let centre_open = self.content.centre_open();
        let readout = if centre_open {
            self.readout.as_ref()
        } else {
            None
        };
        let (layout, pinned) = self.content.layout(self.capacity, self.surface.tuning());
        self.surface.update(&specs, layout, pinned, &frame);

        self.bodies.icons(
            doc,
            &motes,
            &specs,
            self.surface.views(),
            self.surface.drawn(),
            delta,
        )?;
        self.bodies.apply(
            doc,
            &Drawing {
                motes: &motes,
                readout,
                readout_bloom: self.surface.centre_bloom(),
                hub: centre_open,
                delta,
                bed: self.surface.bed(),
                views: self.surface.views(),
                specs: &specs,
                drawn: self.surface.drawn(),
                placard: self.surface.placard(),
                palette: self.surface.palette(),
                held: self.held,
                eye,
            },
        )?;
        let mut events = Vec::new();
        self.report_page(&mut events);
        if self.drifted() {
            events.extend(self.abandon(doc)?);
        }
        drive_cast(
            doc,
            &mut self.casting,
            &self.surface,
            &self.site,
            delta,
            &mut events,
        )?;
        self.hand_over(doc)?;
        Ok(events)
    }

    /// Reads input and resolves what it did. Call from the script's
    /// `fixed_update`, where state belongs.
    pub fn fixed_update(
        &mut self,
        doc: &Document,
        gaze: &Gaze,
        anchor: Transform,
    ) -> anyhow::Result<FixedUpdate> {
        let mut done = FixedUpdate {
            events:   Vec::new(),
            released: None,
            opens_at: None,
        };
        // A panel on its way out still hears releases, which end grasps, but
        // nothing new starts on it.
        let open = self.surface.is_open();
        for signal in self.bodies.poll() {
            match (signal, self.surface.is_seized()) {
                (Signal::Act(true) | Signal::Take(true) | Signal::Turn(_), _) if !open => {}
                (Signal::Act(true), false) => self.press(gaze, anchor, false, &mut done.events),
                (Signal::Take(true), false) => {
                    if self.surface.attended().is_none()
                        && self.content.centre_open()
                        && let Some(aim) =
                            pointer::aim(&gaze.ray, &anchor, self.surface.tuning().field_lift)
                        && aim.local.length()
                            <= self.surface.tuning().orbit_radius
                                * self.surface.tuning().centre_frac
                    {
                        self.repositioning = Some((anchor.translation - gaze.ray.origin).length());
                    } else {
                        self.press(gaze, anchor, true, &mut done.events);
                    }
                }
                (Signal::Take(false), _) if self.repositioning.is_some() => {
                    self.repositioning = None;
                }
                (Signal::Act(false) | Signal::Take(false), _) => self.release(doc, &mut done)?,
                (Signal::Turn(delta), false) => self.surface.turn_by(delta),
                (Signal::Act(true) | Signal::Take(true) | Signal::Turn(_), true) => {}
            }
        }
        Ok(done)
    }

    /// Grabs the lit mote at its drawn depth, so it arrives under the pointer.
    ///
    /// A consequential mote opens its cast site here rather than on release:
    /// the hold *is* the confirmation, so the ring starts filling the moment
    /// the mote is taken hold of and letting go early abandons it.
    fn press(&mut self, gaze: &Gaze, anchor: Transform, carrying: bool, events: &mut Vec<Event>) {
        let Some(slot) = self.surface.attended() else {
            return;
        };
        let Some(view) = self.surface.views().get(slot) else {
            return;
        };
        let world = anchor.translation + anchor.rotation * view.position;
        let depth = (world - gaze.ray.origin).length();
        self.depth = Some(depth);
        self.surface
            .press(pointer::hand(&gaze.ray, depth), carrying);
        self.grasped = self.mote_in(slot);

        if let Some(mote) = self.consequential(slot) {
            open_cast(&mut self.casting, slot, mote.clone(), &self.surface);
            events.push(Event::Casting(mote));
        }
    }

    /// The mote drawn in `slot`, if holding it is what fires it.
    fn consequential(&mut self, slot: usize) -> Option<Mote> {
        self.mote_in(slot).filter(|mote| mote.kind() == Kind::Cast)
    }

    /// Returns the carried mote to its panel, reporting what a tap did and
    /// handing the host anything that was placed.
    ///
    /// What a landing means belongs to the mote that landed: a level opens
    /// where it was let go, and anything else is the consumer's to place.
    ///
    /// An item fired where it sits lands too, at the slot it was drawn in.
    /// Both buttons deliver the item; the grip only chooses where.
    fn release(&mut self, doc: &Document, done: &mut FixedUpdate) -> anyhow::Result<()> {
        // A grasp whose mote moved out from under it lands nothing: the slot
        // now holds something nobody took.
        if self.drifted() {
            done.events.extend(self.abandon(doc)?);
            return Ok(());
        }
        self.grasped = None;
        self.depth = None;
        let outcome = self.surface.release();

        let carried = self.held.take();
        let landed = carried.and_then(|slot| {
            let bodies = &self.bodies;
            Some((
                bodies.pose(doc, slot)?.translation,
                bodies.velocity(doc, slot),
            ))
        });
        if let Some(slot) = carried {
            self.bodies.clear_dynamic(doc, slot)?;
        }

        match outcome {
            Some(Outcome::Tap(slot)) => {
                // A page tab turns the page, which reports itself once the
                // next frame draws it; it is no mote to activate or open.
                if self.surface.turn_tab(slot) {
                    return Ok(());
                }
                // A key that holds one thing keeps its page up once the
                // pointer leaves it. A level opening clears it again.
                if let Some(mote) = self
                    .mote_in(slot)
                    .filter(|mote| !mote.kind().holds_children())
                {
                    self.surface.keep(&mote.spec());
                }
                // Delivery is the mote's kind, not whether a pose could be
                // read: an item that cannot be placed is not selected instead.
                if let Some(mote) = self.deliverable(slot) {
                    done.released = self.bodies.pose(doc, slot).map(|pose| Released {
                        mote,
                        landing: Landing {
                            at:       pose.translation,
                            velocity: Vec3::ZERO,
                        },
                    });
                } else if let Some(event) = self.select(slot) {
                    done.events.push(event);
                }
            }
            Some(Outcome::Place(slot)) => {
                // A flick that displaced the mote before the engine could
                // promote it never got a physics pose; it still lands where it
                // was drawn, like a tap, rather than vanishing.
                let placed = landed.or_else(|| {
                    self.bodies
                        .pose(doc, slot)
                        .map(|pose| (pose.translation, Vec3::ZERO))
                });
                if let Some((at, velocity)) = placed {
                    done.released = self.build_released(slot, at, velocity);
                    done.opens_at = self.opens(slot).then_some(at);
                }
            }
            None => {}
        }
        Ok(())
    }

    /// The item drawn in `slot`, if tapping it delivers it.
    fn deliverable(&mut self, slot: usize) -> Option<Mote> {
        self.mote_in(slot).filter(|mote| mote.kind().delivers())
    }

    /// Whether the mote drawn in `slot` is a level rather than a thing.
    fn opens(&mut self, slot: usize) -> bool {
        self.mote_in(slot)
            .is_some_and(|mote| mote.kind().holds_children())
    }

    /// Selects whatever holds attention in `slot`, navigating the content.
    ///
    /// A consequential mote is not selected on release: its site opened when
    /// it was pressed, and by the time the grasp lets go the cast has either
    /// fired or been abandoned.
    fn select(&mut self, slot: usize) -> Option<Event> {
        let index = self.surface.spec_index(slot)?;
        let event = self.content.select(index);
        self.releveled(event)
    }

    /// Starts the surface over when `event` changed which level it draws, so
    /// nothing of the old level's attention or page is left standing under
    /// the new one's motes.
    fn releveled(&mut self, event: Option<Event>) -> Option<Event> {
        if matches!(event, Some(Event::Opened(_) | Event::Closed(_))) {
            self.surface.relevel();
            self.paged = None;
        }
        event
    }

    /// Says how much is off the page, because a panel that quietly holds
    /// three of eighteen apples is a panel that is lying.
    fn report_page(&mut self, events: &mut Vec<Event>) {
        let page = self.surface.page();
        if !page.is_paged() {
            self.paged = None;
            return;
        }
        if self.paged == Some(page.index) {
            return;
        }
        self.paged = Some(page.index);
        events.push(Event::Paged {
            index: page.index,
            count: page.count,
            total: page.total,
        });
    }

    /// Hands a mote that has left its slot to the engine's grab, which owns
    /// carrying from there.
    fn hand_over(&mut self, doc: &Document) -> anyhow::Result<()> {
        if self.held.is_some() {
            return Ok(());
        }
        let Some(slot) = self.surface.displaced() else {
            return Ok(());
        };
        let Some(radius) = self.surface.views().get(slot).map(|view| view.radius) else {
            return Ok(());
        };
        // Tracked before the promotion, so a mote that only half made it is
        // still stripped back on release.
        self.held = Some(slot);
        self.bodies.make_dynamic(doc, slot, radius)
    }

    fn build_released(&mut self, slot: usize, at: Vec3, velocity: Vec3) -> Option<Released> {
        Some(Released {
            mote:    self.mote_in(slot)?,
            landing: Landing { at, velocity },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_root_of_an_orbit_leaves_its_centre_open() {
        assert!(centre_is_open(false, Arrange::Orbit));
        assert!(
            !centre_is_open(true, Arrange::Orbit),
            "a nested level holds the centre with the way back"
        );
        assert!(
            !centre_is_open(false, Arrange::Grid),
            "a grid has no centre"
        );
        assert!(!centre_is_open(true, Arrange::Grid));
    }
}
