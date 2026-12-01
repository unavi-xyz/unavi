//! 9×9 circuit-node glyph for the Wire tool in Halo's toolbelt.

use wired_guest::glyph::pack;

use crate::unavi::tool::api::Glyph;

const MARK: [&str; 9] = [
    ".........",
    ".##......",
    ".##.##...",
    "....##...",
    "....#####",
    "....##...",
    ".##.##...",
    ".##......",
    ".........",
];

pub fn mark() -> Glyph {
    let (size, bits) = pack(&MARK);
    Glyph { size, bits }
}
