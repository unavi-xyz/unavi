//! Spawns quick prop cubes or corner-dragged architectural boxes with
//! automatic colliders and one-step surface presets.

use std::cell::RefCell;

use wired_guest::math::{
    Color,
    Quat,
    Ray,
    Transform,
    Vec3,
};

use crate::{
    material::Preset,
    unavi::{
        author::api::Edit,
        shapes::api::Cuboid,
    },
    wired::{
        core::ids::DocumentId,
        event::messaging::{
            self,
            Scope,
        },
        physics::simulation::{
            RayFilter,
            raycast,
        },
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
                RigidBody,
            },
        },
    },
};

const QUICK_SIZE: f32 = 0.3;
const QUICK_HALF: f32 = QUICK_SIZE * 0.5;
const GRID: f32 = 0.25;
const MIN_BOX_DIM: f32 = 0.25;
const DRAG_THRESHOLD: f32 = 0.20;

/// Furthest ahead a hit/corner lands when the ray finds nothing.
const REACH: f32 = 8.0;
const MIN_DIST: f32 = 1.0;

#[derive(Default)]
pub struct Templates(RefCell<Vec<(DocumentId, Color, Preset, DocumentId)>>);

impl Templates {
    fn get_or_build(
        &self,
        space: DocumentId,
        color: Color,
        preset: Preset,
    ) -> anyhow::Result<DocumentId> {
        let known = self
            .0
            .borrow()
            .iter()
            .find(|(s, c, p, _)| *s == space && *c == color && *p == preset)
            .map(|(_, _, _, id)| *id);
        if let Some(id) = known
            && open_document(id)?.is_some()
        {
            return Ok(id);
        }
        let id = build_box(
            Vec3::splat(QUICK_SIZE),
            color,
            preset,
            RigidBody::dynamic(),
            Transform::IDENTITY,
        )?
        .id();
        let mut templates = self.0.borrow_mut();
        templates.retain(|(s, c, p, _)| *s != space || *c != color || *p != preset);
        templates.push((space, color, preset, id));
        Ok(id)
    }
}

/// Live corner-drag box shaping state.
pub struct BoxDrag {
    pub start: Vec3,
    pub end:   Vec3,
    pub dist:  f32,
    ghost_doc: Option<(Document, (u64, u64))>,
}

impl BoxDrag {
    pub fn begin(aim: &Transform, snap: bool, color: Color) -> Self {
        let (pt, dist) = hit_or_reach(aim, REACH);
        let start = if snap { snap_vec(pt) } else { pt };
        let ghost_doc = make_ghost(color).ok();
        let mut drag = Self {
            start,
            end: start,
            dist,
            ghost_doc,
        };
        drag.sync_ghost();
        drag
    }

    pub fn update(&mut self, aim: &Transform, snap: bool) {
        let (pt, _) = hit_or_reach(aim, self.dist.clamp(MIN_DIST, REACH));
        self.end = if snap { snap_vec(pt) } else { pt };
        self.sync_ghost();
    }

    /// Returns `(center, size)` if dragged far enough to shape a box, or `None`
    /// for a quick prop click.
    #[must_use]
    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        let span = (self.end - self.start).abs();
        if span.length() < DRAG_THRESHOLD {
            return None;
        }
        let size = Vec3::new(
            span.x.max(MIN_BOX_DIM),
            span.y.max(MIN_BOX_DIM),
            span.z.max(MIN_BOX_DIM),
        );
        let min = Vec3::new(
            self.start.x.min(self.end.x),
            self.start.y.min(self.end.y),
            self.start.z.min(self.end.z),
        );
        let center = min + size * 0.5;
        Some((center, size))
    }

    fn sync_ghost(&mut self) {
        let Some((doc, prim)) = &self.ghost_doc else {
            return;
        };
        let to_world = script_document()
            .ok()
            .and_then(|d| d.world_frame())
            .unwrap_or(Transform::IDENTITY);
        let (center, size) = self
            .bounds()
            .unwrap_or((self.start, Vec3::splat(MIN_BOX_DIM)));
        let pose = to_world
            * Transform {
                translation: center,
                rotation:    Quat::IDENTITY,
                scale:       size,
            };
        let _ = doc.local().set(*prim, Property::Transform(pose)).flush();
    }

    pub fn clear_ghost(&mut self) {
        if let Some((doc, prim)) = self.ghost_doc.take() {
            let _ = doc.local().remove(prim).flush();
        }
    }
}

fn make_ghost(color: Color) -> anyhow::Result<(Document, (u64, u64))> {
    let doc = create_document()?;
    doc.place(Anchor::Space, Transform::IDENTITY)?;
    let cuboid = Cuboid::new(Vec3::ONE);
    cuboid.set_doc(reopen(doc.id())?);
    let prim = cuboid.mesh()?;
    doc.local()
        .set(
            prim,
            Property::Material(Material {
                base_color: Some(Color::rgba(color.r, color.g, color.b, 0.35)),
                emissive: Some(Color::rgb(color.r * 0.35, color.g * 0.35, color.b * 0.35)),
                alpha_mode: Some(AlphaMode::Blend),
                double_sided: Some(true),
                ..Material::default()
            }),
        )
        .flush()?;
    Ok((doc, prim))
}

/// Commits either a shaped architectural static box (with matching collider)
/// or a quick dynamic prop cube.
pub fn commit_drag(
    templates: &Templates,
    mut drag: BoxDrag,
    color: Color,
    preset: Preset,
    aim: &Transform,
) -> anyhow::Result<()> {
    let bounds = drag.bounds();
    drag.clear_ghost();

    if let Some((center, size)) = bounds {
        spawn_shaped_box(center, size, color, preset)?;
        notify(&format!(
            "Box {:.2}×{:.2}×{:.2}m · {}",
            size.x,
            size.y,
            size.z,
            preset.name()
        ));
        return Ok(());
    }

    spawn_quick_cube(templates, color, preset, aim)
}

fn spawn_shaped_box(center: Vec3, size: Vec3, color: Color, preset: Preset) -> anyhow::Result<()> {
    let pose = Transform::from_translation(center);
    if let Some(space) = writable_space()? {
        let box_doc = build_box(
            size,
            color,
            preset,
            RigidBody::static_body(),
            Transform::IDENTITY,
        )?;
        let to_space = script_document()?
            .offset_to(&space)
            .ok_or_else(|| anyhow::anyhow!("the space is not placed"))?
            .inverse();
        let site = space.create_prim(Layer::Local, None)?;
        space
            .local()
            .set(site, Property::Name("box".to_owned()))
            .set(site, Property::Reference(box_doc.id()))
            .set(site, Property::Transform(to_space * pose))
            .flush()?;

        let edit = Edit::new("Shape box")?;
        edit.track_creation(&space, site)?;
        edit.commit()?;
        return Ok(());
    }

    let doc = create_document()?;
    doc.place(Anchor::Space, Transform::IDENTITY)?;
    let to_world = script_document()?
        .world_frame()
        .unwrap_or(Transform::IDENTITY);
    fill_box(
        &doc,
        size,
        color,
        preset,
        RigidBody::static_body(),
        to_world * pose,
    )
}

fn spawn_quick_cube(
    templates: &Templates,
    color: Color,
    preset: Preset,
    aim: &Transform,
) -> anyhow::Result<()> {
    let pose = Transform {
        translation: landing(aim),
        rotation:    aim.rotation,
        scale:       Vec3::ONE,
    };
    if let Some(space) = writable_space()? {
        let cube = templates.get_or_build(space.id(), color, preset)?;
        let to_space = script_document()?
            .offset_to(&space)
            .ok_or_else(|| anyhow::anyhow!("the space is not placed"))?
            .inverse();
        let site = space.create_prim(Layer::Local, None)?;
        space
            .local()
            .set(site, Property::Name("cube".to_owned()))
            .set(site, Property::Reference(cube))
            .set(site, Property::Transform(to_space * pose))
            .flush()?;

        let edit = Edit::new("Spawn cube")?;
        edit.track_creation(&space, site)?;
        edit.commit()?;
        return Ok(());
    }

    let doc = create_document()?;
    doc.place(Anchor::Space, Transform::IDENTITY)?;
    let to_world = script_document()?
        .world_frame()
        .unwrap_or(Transform::IDENTITY);
    fill_box(
        &doc,
        Vec3::splat(QUICK_SIZE),
        color,
        preset,
        RigidBody::dynamic(),
        to_world * pose,
    )
}

fn writable_space() -> anyhow::Result<Option<Document>> {
    let Some(id) = current_space()? else {
        return Ok(None);
    };
    Ok(open_document(id)?.filter(Document::may_write))
}

fn build_box(
    size: Vec3,
    color: Color,
    preset: Preset,
    body: RigidBody,
    at: Transform,
) -> anyhow::Result<Document> {
    let doc = create_document()?;
    fill_box(&doc, size, color, preset, body, at)?;
    Ok(doc)
}

fn fill_box(
    doc: &Document,
    size: Vec3,
    color: Color,
    preset: Preset,
    body: RigidBody,
    at: Transform,
) -> anyhow::Result<()> {
    let cuboid = Cuboid::new(size);
    cuboid.set_doc(reopen(doc.id())?);
    let prim = cuboid.mesh()?;

    doc.local()
        .set(prim, Property::Collider(cuboid.collider()))
        .set(prim, Property::RigidBody(body))
        .set(prim, Property::Transform(at))
        .flush()?;
    preset.apply(doc, prim, color)?;

    let keys: Vec<_> = doc
        .prims()
        .into_iter()
        .flat_map(|p| doc.keys(p).into_iter().map(move |key| (p, key)))
        .collect();
    doc.commit(&keys)?;
    Ok(())
}

fn reopen(id: DocumentId) -> anyhow::Result<Document> {
    open_document(id)?.ok_or_else(|| anyhow::anyhow!("the minted document is no longer loaded"))
}

fn snap_vec(v: Vec3) -> Vec3 {
    Vec3::new(
        (v.x / GRID).round() * GRID,
        (v.y / GRID).round() * GRID,
        (v.z / GRID).round() * GRID,
    )
}

fn hit_or_reach(aim: &Transform, reach: f32) -> (Vec3, f32) {
    let dir = aim.forward();
    match raycast(
        Ray {
            origin:    aim.translation,
            direction: dir,
        },
        reach,
        &RayFilter {
            exclude_local_agent: true,
            exclude_documents:   Vec::new(),
        },
    ) {
        Ok(Some(hit)) => {
            let dist = (hit.point - aim.translation)
                .length()
                .clamp(MIN_DIST, reach);
            (hit.point, dist)
        }
        _ => (aim.translation + dir * reach.min(4.0), reach.min(4.0)),
    }
}

fn landing(aim: &Transform) -> Vec3 {
    let dir = aim.forward();
    let at = match raycast(
        Ray {
            origin:    aim.translation,
            direction: dir,
        },
        REACH,
        &RayFilter {
            exclude_local_agent: true,
            exclude_documents:   Vec::new(),
        },
    ) {
        Ok(Some(hit)) => hit.point + hit.normal * QUICK_HALF,
        _ => aim.translation + dir * 4.5,
    };
    if (at - aim.translation).length() < MIN_DIST {
        return aim.translation + dir * MIN_DIST;
    }
    at
}

pub fn notify(message: &str) {
    let payload = format!("Builder\n{message}");
    let _ = messaging::emit("unavi.notice", payload.as_bytes(), None, Scope::Global);
}
