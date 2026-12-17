//! One-step surface and procedural material presets for shaped boxes and props.

use wired_guest::math::Color;

use crate::wired::{
    scene::{
        document::{
            Document,
            Layer,
        },
        properties::{
            AlphaMode,
            Material,
            Property,
        },
    },
    shading::graph::{
        BinaryOp,
        BlendMode,
        CullMode,
        ExtractOp,
        GraphValue,
        LerpOp,
        LitOutput,
        Node,
        Port,
        ShaderGraph,
        SurfaceGraph,
        SurfaceOutput,
        set_graph,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Stone,
    Glass,
    Metal,
    Ceramic,
    Accent,
    Checker,
}

impl Preset {
    pub const ALL: [Self; 6] = [
        Self::Stone,
        Self::Glass,
        Self::Metal,
        Self::Ceramic,
        Self::Accent,
        Self::Checker,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Stone => "Matte Stone",
            Self::Glass => "Frosted Glass",
            Self::Metal => "Brushed Metal",
            Self::Ceramic => "Ceramic",
            Self::Accent => "Emissive Accent",
            Self::Checker => "Checker Grid",
        }
    }

    #[must_use]
    pub const fn step(self, delta: isize) -> Self {
        let idx = match self {
            Self::Stone => 0,
            Self::Glass => 1,
            Self::Metal => 2,
            Self::Ceramic => 3,
            Self::Accent => 4,
            Self::Checker => 5,
        };
        #[expect(clippy::cast_possible_wrap, reason = "ALL holds six presets")]
        let n = Self::ALL.len() as isize;
        let next = ((idx as isize + delta).rem_euclid(n)) as usize;
        Self::ALL[next]
    }

    #[must_use]
    pub fn material(self, color: Color) -> Material {
        match self {
            Self::Stone => Material {
                base_color: Some(color),
                metallic: Some(0.05),
                roughness: Some(0.88),
                ..Material::default()
            },
            Self::Glass => Material {
                base_color: Some(Color::rgba(color.r, color.g, color.b, 0.42)),
                metallic: Some(0.0),
                roughness: Some(0.12),
                alpha_mode: Some(AlphaMode::Blend),
                double_sided: Some(true),
                ..Material::default()
            },
            Self::Metal => Material {
                base_color: Some(color),
                metallic: Some(0.88),
                roughness: Some(0.28),
                ..Material::default()
            },
            Self::Ceramic => Material {
                base_color: Some(color),
                metallic: Some(0.0),
                roughness: Some(0.20),
                ..Material::default()
            },
            Self::Accent => Material {
                base_color: Some(color),
                emissive: Some(Color::rgb(color.r * 1.4, color.g * 1.4, color.b * 1.4)),
                metallic: Some(0.05),
                roughness: Some(0.35),
                ..Material::default()
            },
            Self::Checker => Material {
                base_color: Some(color),
                metallic: Some(0.05),
                roughness: Some(0.72),
                ..Material::default()
            },
        }
    }

    /// Applies this preset (and its procedural `ShaderGraph`, if any) to
    /// `prim`.
    pub fn apply(self, doc: &Document, prim: (u64, u64), color: Color) -> anyhow::Result<()> {
        doc.local()
            .set(prim, Property::Material(self.material(color)))
            .flush()?;
        if self == Self::Checker {
            let graph = checker_graph(color);
            set_graph(doc, prim, Layer::Local, Some(&graph))?;
        }
        Ok(())
    }
}

/// World-space 0.5m architectural checker pattern blending `color` with a
/// slightly darker shade of itself.
pub fn checker_graph(color: Color) -> ShaderGraph {
    let dark = Color::rgb(color.r * 0.78, color.g * 0.78, color.b * 0.78);
    let nodes = vec![
        Node::WorldPosition,
        // Scale world coordinates to 0.5m cells.
        Node::Mul(BinaryOp {
            a: Port::Node(0),
            b: Port::Const(GraphValue::Float(2.0)),
        }),
        Node::Floor(Port::Node(1)),
        Node::Extract(ExtractOp {
            v:       Port::Node(2),
            channel: 0,
        }),
        Node::Extract(ExtractOp {
            v:       Port::Node(2),
            channel: 1,
        }),
        Node::Extract(ExtractOp {
            v:       Port::Node(2),
            channel: 2,
        }),
        Node::Add(BinaryOp {
            a: Port::Node(3),
            b: Port::Node(4),
        }),
        Node::Add(BinaryOp {
            a: Port::Node(6),
            b: Port::Node(5),
        }),
        Node::Abs(Port::Node(7)),
        Node::Modulo(BinaryOp {
            a: Port::Node(8),
            b: Port::Const(GraphValue::Float(2.0)),
        }),
        Node::Lerp(LerpOp {
            a: Port::Input(0),
            b: Port::Input(1),
            t: Port::Node(9),
        }),
    ];

    ShaderGraph {
        public_inputs: vec![GraphValue::Color(color), GraphValue::Color(dark)],
        surface:       SurfaceGraph {
            nodes,
            output: SurfaceOutput::Lit(LitOutput {
                base_color:            Some(Port::Node(10)),
                emissive:              None,
                metallic:              Some(Port::Const(GraphValue::Float(0.05))),
                roughness:             Some(Port::Const(GraphValue::Float(0.72))),
                normal:                None,
                alpha:                 None,
                alpha_clip_threshold:  None,
                specular_transmission: None,
                diffuse_transmission:  None,
                thickness:             None,
                ior:                   None,
            }),
            blend: BlendMode::Opaque,
            cull: CullMode::Back,
            cast_shadows: true,
        },
        displacement:  None,
    }
}
