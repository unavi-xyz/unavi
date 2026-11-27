//! The root form: a radial ring of four sector motes around the central glass
//! orb: Home up, Places right, Hand down, and Visor left.
//!
//! Home keeps up, which is its fixed sense. A slot is never reordered and
//! never repurposed after this. That is the basis of eyes-free use, and it
//! is why the order below is written once and left alone.

use wired_guest::math::Vec2;

use crate::{
    glyph,
    palette,
    unavi::vui::api::{
        Arrange,
        Bearing,
        Kind,
        Mote,
        Mount,
        Orbit,
    },
};

/// Metres along the line of sight the halo appears.
const FORWARD: f32 = 0.7;

/// Summoned where the eye already is rather than level ahead: the halo is
/// called up to be used now, so it should not have to be found. It
/// world-locks there, so looking away afterwards leaves it where it was put.
const MOUNT: Mount = Mount {
    distance: FORWARD,
    height:   0.0,
    offset:   Vec2::ZERO,
    bearing:  Bearing::Sight,
};

/// The most motes a level draws on one page: the way back at the centre and
/// eight radial slots around the ring.
const CAPACITY: u32 = 9;

pub struct Root {
    /// Return, the fixed point.
    pub home:  Mote,
    /// Outward: where you can go.
    pub nav:   Mote,
    /// What can be at hand.
    pub tools: Mote,
    /// Under Hand, before the tools: take back and put back the last edit.
    pub undo:  Mote,
    pub redo:  Mote,
    /// The lenses worn over the world, one toggle each.
    pub visor: Mote,
    pub orbit: Orbit,
}

/// Puts a glyph on a root slot. A refused glyph leaves the slot bare rather
/// than stopping the halo from existing.
fn wear(mote: &Mote, name: &str, rows: &glyph::Rows) {
    if let Err(err) = mote.set_glyph(Some(&glyph::from_rows(rows))) {
        eprintln!("halo: {name} glyph: {err:?}");
    }
}

impl Root {
    pub fn new() -> anyhow::Result<Self> {
        let level = Mote::new(Kind::Group, "Halo")?;
        level.set_arrange(Arrange::Orbit);

        let home = Mote::new(Kind::Cast, "Home")?;
        home.set_description("Go to your home space.")?;
        home.set_tint(Some(palette::HOME));
        wear(&home, "Home", &glyph::HOME);

        let nav = Mote::new(Kind::Group, "Places")?;
        nav.set_description("Discover spaces to visit.")?;
        nav.set_arrange(Arrange::Orbit);
        nav.set_tint(Some(palette::NAV));
        wear(&nav, "Places", &glyph::NAV);

        let tools = Mote::new(Kind::Group, "Hand")?;
        tools.set_description("Tools you can pick up.")?;
        tools.set_arrange(Arrange::Orbit);
        tools.set_tint(Some(palette::TOOLS));
        wear(&tools, "Hand", &glyph::TOOLS);

        let undo = Mote::new(Kind::Action, "Undo")?;
        undo.set_description("Takes back the last change you made.")?;
        wear(&undo, "Undo", &glyph::UNDO);
        let redo = Mote::new(Kind::Action, "Redo")?;
        redo.set_description("Puts back the last change you took back.")?;
        wear(&redo, "Redo", &glyph::REDO);
        // First under Hand, so they keep their place as tools arrive after.
        tools.add_child(&undo);
        tools.add_child(&redo);

        let visor = Mote::new(Kind::Group, "Visor")?;
        visor.set_description("Lenses to augment your vision.")?;
        visor.set_arrange(Arrange::Orbit);
        visor.set_tint(Some(palette::SELF));
        wear(&visor, "Visor", &glyph::VISOR);

        // Clockwise from the top around the central glass orb: Home up, Places
        // right, Hand down, Visor left.
        for slot in [&home, &nav, &tools, &visor] {
            level.add_child(slot);
        }

        let orbit = Orbit::new(&level, MOUNT, CAPACITY)?;
        orbit.dismiss()?;

        // `level` is not kept: the orbit holds the tree from here, and every
        // slot beneath it is reached through the handles above.
        Ok(Self {
            home,
            nav,
            tools,
            undo,
            redo,
            visor,
            orbit,
        })
    }
}
