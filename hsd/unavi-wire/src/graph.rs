//! Durable WireMod-style spatial node graph data, evaluation, and 3D conduit
//! rendering stored on space prims via `Property::Custom`.

use std::collections::HashMap;

use serde::{
    Deserialize,
    Serialize,
};
use wired_guest::math::{
    Color,
    Quat,
    Transform,
    Vec3,
};

use crate::{
    unavi::{
        author::api::Edit,
        shapes::api::{
            Cuboid,
            Cylinder,
        },
    },
    wired::{
        core::ids::PrimId,
        portal::portals::current_space,
        scene::{
            document::{
                Anchor,
                Document,
                Layer,
                create_document,
                open_document,
                script_document,
            },
            properties::{
                AlphaMode,
                Material,
                Property,
                PropertyKey,
                RigidBody,
                Text,
            },
        },
    },
};

pub const NODE_KEY: &str = "wire/node";
pub const LINKS_KEY: &str = "wire/links";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NodeKind {
    Button,
    Timer,
    Toggle,
    Not,
    And,
    Lamp,
    Mover,
}

impl NodeKind {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Button => "BTN",
            Self::Timer => "CLK",
            Self::Toggle => "TGL",
            Self::Not => "NOT",
            Self::And => "AND",
            Self::Lamp => "LMP",
            Self::Mover => "MOV",
        }
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Button => "Button",
            Self::Timer => "Timer (1 Hz)",
            Self::Toggle => "Toggle Latch",
            Self::Not => "NOT Gate",
            Self::And => "AND Gate",
            Self::Lamp => "Lamp",
            Self::Mover => "Mover",
        }
    }

    #[must_use]
    pub const fn color(self) -> Color {
        match self {
            Self::Button => Color::rgb(0.95, 0.38, 0.28),
            Self::Timer => Color::rgb(0.95, 0.72, 0.18),
            Self::Toggle => Color::rgb(0.28, 0.66, 0.96),
            Self::Not => Color::rgb(0.66, 0.42, 0.95),
            Self::And => Color::rgb(0.24, 0.78, 0.68),
            Self::Lamp => Color::rgb(0.98, 0.88, 0.32),
            Self::Mover => Color::rgb(0.36, 0.82, 0.42),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WireNode {
    pub kind:   NodeKind,
    pub active: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WireLinks {
    /// Target prim IDs in the same space document that receive this node's
    /// output.
    pub targets: Vec<PrimId>,
}

pub fn read_node(doc: &Document, prim: PrimId) -> Option<WireNode> {
    let Property::Custom((_, bytes)) = doc.get(prim, &PropertyKey::Custom(NODE_KEY.to_owned()))?
    else {
        return None;
    };
    postcard::from_bytes(&bytes).ok()
}

pub fn read_links(doc: &Document, prim: PrimId) -> WireLinks {
    let Some(Property::Custom((_, bytes))) =
        doc.get(prim, &PropertyKey::Custom(LINKS_KEY.to_owned()))
    else {
        return WireLinks::default();
    };
    postcard::from_bytes(&bytes).unwrap_or_default()
}

/// Spawns a physical, labeled logic/IO node block in the active writable space.
pub fn spawn_node(kind: NodeKind, at: Vec3, normal: Vec3) -> anyhow::Result<PrimId> {
    let Some(space_id) = current_space()? else {
        anyhow::bail!("no active space");
    };
    let Some(space) = open_document(space_id)?.filter(Document::may_write) else {
        anyhow::bail!("space is not writable");
    };

    let size = Vec3::new(0.24, 0.24, 0.14);
    let cuboid = Cuboid::new(size);
    cuboid.set_doc(open_document(space.id())?.ok_or_else(|| anyhow::anyhow!("space unloaded"))?);
    let prim = cuboid.mesh()?;

    let to_space = script_document()?
        .offset_to(&space)
        .ok_or_else(|| anyhow::anyhow!("space not placed"))?
        .inverse();

    let n = normal.normalize_or(glam::Vec3::Y);
    let rot = glam::Quat::from_rotation_arc(glam::Vec3::Z, n);
    let world_pose = Transform {
        translation: at + normal * (size.z * 0.5),
        rotation:    Quat::from(rot),
        scale:       Vec3::ONE,
    };

    let node_data = postcard::to_stdvec(&WireNode {
        kind,
        active: false,
    })?;

    space
        .local()
        .set(
            prim,
            Property::Name(format!("wire_{}", kind.label().to_lowercase())),
        )
        .set(prim, Property::Collider(cuboid.collider()))
        .set(prim, Property::RigidBody(RigidBody::static_body()))
        .set(prim, Property::Transform(to_space * world_pose))
        .set(
            prim,
            Property::Material(Material {
                base_color: Some(kind.color()),
                metallic: Some(0.15),
                roughness: Some(0.42),
                ..Material::default()
            }),
        )
        .set(prim, Property::Custom((NODE_KEY.to_owned(), node_data)))
        .flush()?;

    let label = space.create_prim(Layer::Local, Some(prim))?;
    space
        .local()
        .set(label, Property::Name("label".to_owned()))
        .set(
            label,
            Property::Transform(Transform::from_translation(Vec3::new(
                0.0,
                0.0,
                size.z.mul_add(0.5, 0.008),
            ))),
        )
        .set(
            label,
            Property::Text(Text {
                value:         kind.label().to_owned(),
                size:          Some(0.06),
                align:         None,
                anchor:        None,
                wrap:          Some(0.22),
                line_height:   Some(1.0),
                color:         Some(Color::rgb(0.12, 0.12, 0.16)),
                outline:       None,
                outline_width: None,
                emissive:      None,
                billboard:     None,
            }),
        )
        .flush()?;

    let edit = Edit::new(&format!("Spawn {} node", kind.name()))?;
    edit.track_creation(&space, prim)?;
    edit.commit()?;
    Ok(prim)
}

/// Connects `source` -> `target` (or disconnects if already wired), undoably.
pub fn toggle_wire(source: PrimId, target: PrimId) -> anyhow::Result<bool> {
    if source == target {
        anyhow::bail!("cannot wire a node to itself");
    }
    let Some(space_id) = current_space()? else {
        anyhow::bail!("no active space");
    };
    let Some(space) = open_document(space_id)?.filter(Document::may_write) else {
        anyhow::bail!("space is not writable");
    };

    let mut links = read_links(&space, source);
    let connected = if let Some(pos) = links.targets.iter().position(|t| *t == target) {
        links.targets.remove(pos);
        false
    } else {
        links.targets.push(target);
        true
    };

    let key = PropertyKey::Custom(LINKS_KEY.to_owned());
    let edit = Edit::new(if connected {
        "Connect wire"
    } else {
        "Disconnect wire"
    })?;
    edit.track(&space, &[(source, key)]);
    let bytes = postcard::to_stdvec(&links)?;
    space
        .shared()
        .set(source, Property::Custom((LINKS_KEY.to_owned(), bytes)))
        .flush()?;
    edit.commit()?;
    Ok(connected)
}

/// Flips a `Button` node's active output state.
pub fn press_button(prim: PrimId) -> anyhow::Result<bool> {
    let Some(space_id) = current_space()? else {
        anyhow::bail!("no active space");
    };
    let Some(space) = open_document(space_id)?.filter(Document::may_write) else {
        anyhow::bail!("space is not writable");
    };
    let Some(mut node) = read_node(&space, prim) else {
        anyhow::bail!("not a wire node");
    };
    if node.kind != NodeKind::Button {
        anyhow::bail!("not a button");
    }
    node.active = !node.active;
    let bytes = postcard::to_stdvec(&node)?;
    space
        .shared()
        .set(prim, Property::Custom((NODE_KEY.to_owned(), bytes)))
        .flush()?;
    Ok(node.active)
}

/// Evaluates all wire graphs in the active space and renders 3D glowing wire
/// conduits in a local overlay document.
pub struct Runtime {
    conduits_doc: Option<Document>,
    conduits:     HashMap<(PrimId, PrimId), PrimId>,
    drag_beam:    Option<PrimId>,
    prev_inputs:  HashMap<PrimId, bool>,
    mover_base:   HashMap<PrimId, Transform>,
    clock_ticks:  u32,
}

impl Runtime {
    pub fn new() -> Self {
        let conduits_doc = create_document().ok().and_then(|doc| {
            doc.place(Anchor::Space, Transform::IDENTITY).ok()?;
            Some(doc)
        });
        Self {
            conduits_doc,
            conduits: HashMap::new(),
            drag_beam: None,
            prev_inputs: HashMap::new(),
            mover_base: HashMap::new(),
            clock_ticks: 0,
        }
    }

    /// Renders a live 3D wire beam from `from` to `to` while pulling a wire.
    pub fn set_drag_beam(&mut self, from: Vec3, to: Vec3) {
        let Some(doc) = &self.conduits_doc else {
            return;
        };
        let beam = if let Some(id) = self.drag_beam {
            id
        } else {
            let Ok(reopened) = open_document(doc.id())
                .and_then(|d| d.ok_or(crate::wired::core::error::Error::NotFound))
            else {
                return;
            };
            let cyl = Cylinder::new(0.008, 1.0);
            cyl.set_doc(reopened);
            let Ok(id) = cyl.mesh() else {
                return;
            };
            let _ = doc
                .local()
                .set(
                    id,
                    Property::Material(Material {
                        base_color: Some(Color::rgba(0.28, 0.72, 1.0, 0.85)),
                        emissive: Some(Color::rgb(0.45, 0.85, 1.5)),
                        alpha_mode: Some(AlphaMode::Blend),
                        ..Material::default()
                    }),
                )
                .flush();
            self.drag_beam = Some(id);
            id
        };
        place_segment(doc, beam, from, to, true);
    }

    pub fn clear_drag_beam(&mut self) {
        if let (Some(doc), Some(beam)) = (&self.conduits_doc, self.drag_beam.take()) {
            let _ = doc.local().remove(beam).flush();
        }
    }

    pub fn tick(&mut self) {
        self.clock_ticks = self.clock_ticks.wrapping_add(1);
        let timer_high = (self.clock_ticks / 32).is_multiple_of(2);

        let Ok(Some(space_id)) = current_space() else {
            return;
        };
        let Ok(Some(space)) = open_document(space_id) else {
            return;
        };
        if !space.may_write() {
            return;
        }

        // 1. Collect all wire nodes and edges in the space.
        let mut nodes: HashMap<PrimId, WireNode> = HashMap::new();
        let mut edges: Vec<(PrimId, PrimId)> = Vec::new();
        let mut incoming: HashMap<PrimId, Vec<bool>> = HashMap::new();

        for prim in space.prims() {
            if let Some(node) = read_node(&space, prim) {
                nodes.insert(prim, node);
            }
            let links = read_links(&space, prim);
            for target in links.targets {
                edges.push((prim, target));
            }
        }

        // 2. Gather incoming signal levels from current node outputs.
        for &(src, dst) in &edges {
            let sig = nodes.get(&src).is_some_and(|n| n.active);
            incoming.entry(dst).or_default().push(sig);
        }

        // 3. Evaluate node outputs and actuators.
        let mut next_active: HashMap<PrimId, bool> = HashMap::new();
        for (&prim, node) in &nodes {
            let ins = incoming.get(&prim).map_or(&[][..], Vec::as_slice);
            let any_in = ins.iter().any(|&v| v);
            let prev_in = self.prev_inputs.insert(prim, any_in).unwrap_or(false);

            let out = match node.kind {
                NodeKind::Button => node.active,
                NodeKind::Timer => timer_high,
                NodeKind::Toggle => {
                    if any_in && !prev_in {
                        !node.active
                    } else {
                        node.active
                    }
                }
                NodeKind::Not => !any_in,
                NodeKind::And => !ins.is_empty() && ins.iter().all(|&v| v),
                NodeKind::Lamp | NodeKind::Mover => any_in,
            };
            next_active.insert(prim, out);

            if out != node.active {
                let updated = WireNode {
                    kind:   node.kind,
                    active: out,
                };
                if let Ok(bytes) = postcard::to_stdvec(&updated) {
                    let _ = space
                        .shared()
                        .set(prim, Property::Custom((NODE_KEY.to_owned(), bytes)))
                        .flush();
                }
                // Visual feedback on the node itself: emissive glow when high.
                let base = node.kind.color();
                let emissive = if out {
                    Some(Color::rgb(base.r * 1.6, base.g * 1.6, base.b * 1.6))
                } else {
                    None
                };
                let _ = space
                    .shared()
                    .set(
                        prim,
                        Property::Material(Material {
                            base_color: Some(base),
                            emissive,
                            metallic: Some(0.15),
                            roughness: Some(0.42),
                            ..Material::default()
                        }),
                    )
                    .flush();
            }

            // Apply actuator effects to wired non-node target prims.
            if node.kind == NodeKind::Lamp {
                for &(src, dst) in &edges {
                    if src == prim && !nodes.contains_key(&dst) {
                        apply_lamp(&space, dst, out);
                    }
                }
            } else if node.kind == NodeKind::Mover {
                for &(src, dst) in &edges {
                    if src == prim && !nodes.contains_key(&dst) {
                        self.apply_mover(&space, dst, out);
                    }
                }
            }
        }

        // 4. Sync 3D wire conduits between connected prims.
        self.sync_conduits(&space, &edges, &next_active);
    }

    fn apply_mover(&mut self, space: &Document, target: PrimId, energized: bool) {
        let base = *self.mover_base.entry(target).or_insert_with(|| {
            match space.get(target, &PropertyKey::Transform) {
                Some(Property::Transform(t)) => t,
                _ => Transform::IDENTITY,
            }
        });
        let wanted = Transform {
            translation: if energized {
                base.translation + Vec3::new(0.0, 1.0, 0.0)
            } else {
                base.translation
            },
            ..base
        };
        if let Some(Property::Transform(cur)) = space.get(target, &PropertyKey::Transform)
            && (cur.translation - wanted.translation).length() > 0.01
        {
            let _ = space
                .shared()
                .set(target, Property::Transform(wanted))
                .flush();
        }
    }

    fn sync_conduits(
        &mut self,
        space: &Document,
        edges: &[(PrimId, PrimId)],
        active: &HashMap<PrimId, bool>,
    ) {
        let Some(doc) = &self.conduits_doc else {
            return;
        };
        let mut live_keys = std::collections::HashSet::new();
        for &(src, dst) in edges {
            live_keys.insert((src, dst));
            let (Ok(src_tf), Ok(dst_tf)) = (space.world_transform(src), space.world_transform(dst))
            else {
                continue;
            };
            let energized = active.get(&src).copied().unwrap_or(false);
            let seg = if let Some(id) = self.conduits.get(&(src, dst)).copied() {
                id
            } else {
                let Ok(reopened) = open_document(doc.id())
                    .and_then(|d| d.ok_or(crate::wired::core::error::Error::NotFound))
                else {
                    continue;
                };
                let cyl = Cylinder::new(0.009, 1.0);
                cyl.set_doc(reopened);
                let Ok(id) = cyl.mesh() else {
                    continue;
                };
                self.conduits.insert((src, dst), id);
                id
            };
            place_segment(doc, seg, src_tf.translation, dst_tf.translation, energized);
        }

        self.conduits.retain(|k, &mut prim| {
            if live_keys.contains(k) {
                true
            } else {
                let _ = doc.local().remove(prim).flush();
                false
            }
        });
    }
}

fn apply_lamp(space: &Document, target: PrimId, energized: bool) {
    let cur = match space.get(target, &PropertyKey::Material) {
        Some(Property::Material(m)) => m,
        _ => Material::default(),
    };
    let is_lit = cur.emissive.is_some();
    if is_lit == energized {
        return;
    }
    let base = cur.base_color.unwrap_or(Color::rgb(0.95, 0.90, 0.65));
    let next = Material {
        base_color: Some(base),
        emissive: if energized {
            Some(Color::rgb(base.r * 1.8, base.g * 1.8, base.b * 1.8))
        } else {
            None
        },
        ..cur
    };
    let _ = space.shared().set(target, Property::Material(next)).flush();
}

fn place_segment(doc: &Document, prim: PrimId, a: Vec3, b: Vec3, energized: bool) {
    let delta = b - a;
    let len = delta.length().max(0.01);
    let mid = (a + b) * 0.5;
    let rot = glam::Quat::from_rotation_arc(glam::Vec3::Y, delta / len);
    let to_world = script_document()
        .ok()
        .and_then(|d| d.world_frame())
        .unwrap_or(Transform::IDENTITY);
    let pose = to_world
        * Transform {
            translation: mid,
            rotation:    Quat::from(rot),
            scale:       Vec3::new(1.0, len, 1.0),
        };
    let mat = if energized {
        Material {
            base_color: Some(Color::rgb(0.28, 0.85, 1.0)),
            emissive: Some(Color::rgb(0.4, 1.4, 1.8)),
            ..Material::default()
        }
    } else {
        Material {
            base_color: Some(Color::rgba(0.22, 0.24, 0.30, 0.82)),
            alpha_mode: Some(AlphaMode::Blend),
            ..Material::default()
        }
    };
    let _ = doc
        .local()
        .set(prim, Property::Transform(pose))
        .set(prim, Property::Material(mat))
        .flush();
}
