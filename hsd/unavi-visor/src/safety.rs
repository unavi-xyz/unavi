//! In-world Peer Safety Station: mute, trust, or block nearby and known peers
//! directly in spatial VUI so VR users never depend on 2D desktop `DevTools`.

use std::collections::BTreeMap;

use crate::{
    rung,
    unavi::vui::api::{
        ActionControl,
        Axis,
        BarItem,
        Block,
        BlockHeight,
        BlockKind,
        Control,
        FormRow,
        Pane,
        PaneEvent,
        Part,
        Span,
        Split,
        Station,
        Tile,
        Tone,
        TreeNode,
    },
    wired::{
        event::messaging::{
            self,
            Scope,
        },
        perception::perception::{
            self,
            TrustRung,
        },
    },
};

const RADIUS: f32 = 32.0;
const REFRESH_TICKS: u32 = 30;

mod id {
    pub const PEER_BASE: u32 = 100;
    pub const TOGGLE_MUTE: u32 = 10;
    pub const SET_TRUSTED: u32 = 11;
    pub const SET_GUEST: u32 = 12;
    pub const SET_BLOCKED: u32 = 13;
}

mod block {
    pub const PEOPLE_TREE: u32 = 1;
    pub const DETAIL_FORM: u32 = 2;
    pub const DETAIL_ACTIONS: u32 = 3;
}

#[derive(Clone, Debug)]
struct PeerEntry {
    did:    String,
    name:   String,
    rung:   TrustRung,
    muted:  bool,
    nearby: bool,
}

pub struct Safety {
    people_pane: Pane,
    detail_pane: Pane,
    station:     Station,
    shown:       bool,
    peers:       Vec<PeerEntry>,
    selected:    Option<String>,
    ticks:       u32,
}

impl Safety {
    pub fn new() -> anyhow::Result<Self> {
        let people_pane = Pane::new(26, Some(10))?;
        let detail_pane = Pane::new(34, Some(10))?;
        let tiles = [
            Tile::Split(Split {
                axis:  Axis::Across,
                parts: vec![
                    Part {
                        tile:   1,
                        weight: 2,
                    },
                    Part {
                        tile:   2,
                        weight: 3,
                    },
                ],
            }),
            Tile::Tabs(vec![0]),
            Tile::Tabs(vec![1]),
        ];
        let station = Station::new(&[&people_pane, &detail_pane], &tiles)?;
        Ok(Self {
            people_pane,
            detail_pane,
            station,
            shown: false,
            peers: Vec::new(),
            selected: None,
            ticks: 0,
        })
    }

    pub fn fixed_update(&mut self, worn: bool) {
        if !worn {
            if self.shown {
                let _ = self.station.dismiss();
                self.shown = false;
            }
            return;
        }

        if !self.shown {
            if let Err(err) = self.station.summon() {
                eprintln!("visor: safety summon: {err:?}");
            }
            self.shown = true;
            self.refresh();
            self.fill();
            return;
        }

        let mut dirty = false;
        for event in self.people_pane.events() {
            if let PaneEvent::Selected(ctrl) | PaneEvent::Pressed(ctrl) = event
                && ctrl >= id::PEER_BASE
                && let Some(peer) = self.peers.get((ctrl - id::PEER_BASE) as usize)
            {
                self.selected = Some(peer.did.clone());
                dirty = true;
            }
        }

        for event in self.detail_pane.events() {
            if let PaneEvent::Pressed(ctrl) = event
                && let Some(did) = self.selected.clone()
                && let Some(entry) = self.peers.iter().find(|p| p.did == did).cloned()
            {
                match ctrl {
                    id::TOGGLE_MUTE => {
                        let next = !entry.muted;
                        if perception::set_muted(&did, next).is_ok() {
                            let msg = if next {
                                format!("Muted {}", entry.name)
                            } else {
                                format!("Unmuted {}", entry.name)
                            };
                            notify(&msg);
                            dirty = true;
                        }
                    }
                    id::SET_TRUSTED => {
                        if perception::set_trust(&did, TrustRung::Trusted).is_ok() {
                            notify(&format!("Trusted {}", entry.name));
                            dirty = true;
                        }
                    }
                    id::SET_GUEST => {
                        if perception::set_trust(&did, TrustRung::Guest).is_ok() {
                            notify(&format!("Set {} to Guest", entry.name));
                            dirty = true;
                        }
                    }
                    id::SET_BLOCKED => {
                        let next = if entry.rung == TrustRung::Blocked {
                            TrustRung::Guest
                        } else {
                            TrustRung::Blocked
                        };
                        if perception::set_trust(&did, next).is_ok() {
                            let msg = if next == TrustRung::Blocked {
                                format!("Blocked {}", entry.name)
                            } else {
                                format!("Unblocked {}", entry.name)
                            };
                            notify(&msg);
                            dirty = true;
                        }
                    }
                    _ => {}
                }
            }
        }

        self.ticks = (self.ticks + 1) % REFRESH_TICKS;
        if dirty || self.ticks == 0 {
            self.refresh();
            self.fill();
        }
    }

    fn refresh(&mut self) {
        let mut by_did: BTreeMap<String, PeerEntry> = BTreeMap::new();

        if let Ok(known) = perception::known_peers() {
            for rec in known {
                let name = display_name(&rec.user);
                by_did.insert(
                    rec.user.clone(),
                    PeerEntry {
                        did: rec.user,
                        name,
                        rung: rec.rung,
                        muted: rec.muted,
                        nearby: false,
                    },
                );
            }
        }

        if let Ok(agents) = perception::agents(RADIUS) {
            for agent in agents {
                let rung_val = perception::rung(&agent.user).unwrap_or(TrustRung::Guest);
                let muted = perception::is_muted(&agent.user).unwrap_or(false);
                let name = display_name(&agent.user);
                by_did.insert(
                    agent.user.clone(),
                    PeerEntry {
                        did: agent.user,
                        name,
                        rung: rung_val,
                        muted,
                        nearby: true,
                    },
                );
            }
        }

        self.peers = by_did.into_values().collect();
        self.peers
            .sort_by(|a, b| b.nearby.cmp(&a.nearby).then_with(|| a.name.cmp(&b.name)));

        if self
            .selected
            .as_ref()
            .is_none_or(|sel| !self.peers.iter().any(|p| p.did == *sel))
        {
            self.selected = self.peers.first().map(|p| p.did.clone());
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one flat pass that lays out the whole pane"
    )]
    fn fill(&self) {
        let _ = self.people_pane.set_title("People & Safety");
        let _ = self
            .people_pane
            .set_status(Some(&format!("{} peers", self.peers.len())));

        if self.peers.is_empty() {
            let _ = self.people_pane.set_blocks(&[Block {
                id:     block::PEOPLE_TREE,
                height: BlockHeight::Share,
                kind:   BlockKind::Text(vec![Span {
                    text: "No nearby or managed peers.".to_owned(),
                    tone: Tone::Muted,
                    link: None,
                }]),
            }]);
        } else {
            let nodes: Vec<TreeNode> = self
                .peers
                .iter()
                .enumerate()
                .map(|(idx, p)| {
                    let badge = match (p.rung, p.muted) {
                        (TrustRung::Blocked, _) => "blocked",
                        (_, true) => "muted",
                        (TrustRung::Trusted, false) => "trusted",
                        _ if p.nearby => "nearby",
                        _ => rung::word(p.rung).unwrap_or("guest"),
                    };
                    TreeNode {
                        id:       id::PEER_BASE + idx as u32,
                        depth:    0,
                        label:    format!("{}  ·  {badge}", p.name),
                        open:     None,
                        selected: self.selected.as_deref() == Some(p.did.as_str()),
                    }
                })
                .collect();
            let _ = self.people_pane.set_blocks(&[Block {
                id:     block::PEOPLE_TREE,
                height: BlockHeight::Share,
                kind:   BlockKind::Tree(nodes),
            }]);
        }

        let selected = self
            .selected
            .as_deref()
            .and_then(|did| self.peers.iter().find(|p| p.did == did));

        let Some(peer) = selected else {
            let _ = self.detail_pane.set_title("Peer Safety");
            let _ = self.detail_pane.set_status(None);
            let _ = self.detail_pane.set_blocks(&[Block {
                id:     block::DETAIL_FORM,
                height: BlockHeight::Share,
                kind:   BlockKind::Text(vec![Span {
                    text: "Select a peer to mute, trust, or block.".to_owned(),
                    tone: Tone::Muted,
                    link: None,
                }]),
            }]);
            return;
        };

        let _ = self.detail_pane.set_title(&peer.name);
        let _ = self.detail_pane.set_status(Some(if peer.nearby {
            "Nearby in space"
        } else {
            "Saved peer record"
        }));

        let short_did: String = if peer.did.len() > 26 {
            format!("{}…{}", &peer.did[..12], &peer.did[peer.did.len() - 10..])
        } else {
            peer.did.clone()
        };

        let form = vec![
            FormRow {
                id:      1,
                label:   "DID".to_owned(),
                control: Control::Value(short_did),
            },
            FormRow {
                id:      2,
                label:   "Trust".to_owned(),
                control: Control::Value(rung::word(peer.rung).unwrap_or("guest").to_owned()),
            },
            FormRow {
                id:      3,
                label:   "Audio/Chat".to_owned(),
                control: Control::Value(if peer.muted { "Muted" } else { "Active" }.to_owned()),
            },
        ];

        let action = |ctrl_id, label: &str, primary: bool| BarItem {
            id:      ctrl_id,
            control: Control::Action(ActionControl {
                label: label.to_owned(),
                primary,
            }),
        };
        let actions = vec![
            action(
                id::TOGGLE_MUTE,
                if peer.muted { "Unmute" } else { "Mute" },
                peer.muted,
            ),
            action(id::SET_TRUSTED, "Trust", peer.rung == TrustRung::Trusted),
            action(id::SET_GUEST, "Guest", peer.rung == TrustRung::Guest),
            action(
                id::SET_BLOCKED,
                if peer.rung == TrustRung::Blocked {
                    "Unblock"
                } else {
                    "Block"
                },
                peer.rung == TrustRung::Blocked,
            ),
        ];

        let _ = self.detail_pane.set_blocks(&[
            Block {
                id:     block::DETAIL_FORM,
                height: BlockHeight::Lines(form.len() as u32),
                kind:   BlockKind::Form(form),
            },
            Block {
                id:     block::DETAIL_ACTIONS,
                height: BlockHeight::Lines(1),
                kind:   BlockKind::Bar(actions),
            },
        ]);
    }
}

fn display_name(did: &str) -> String {
    if let Ok(Some(profile)) = perception::profile(did)
        && let Some(name) = profile.name
        && !name.trim().is_empty()
    {
        return name;
    }
    did.rsplit(':')
        .next()
        .unwrap_or(did)
        .chars()
        .take(16)
        .collect()
}

fn notify(message: &str) {
    let payload = format!("Safety\n{message}");
    let _ = messaging::emit("unavi.notice", payload.as_bytes(), None, Scope::Global);
}
