//! The ground's shading: opaque matte colour that dissolves into the sky
//! along its outer edge using a 4x4 Bayer dither so screen-space transmission
//! still captures the floor beneath frosted panes.

use wired_guest::math::Color;

use crate::wired::shading::graph::{
    BinaryOp,
    BlendMode,
    CullMode,
    DitherOp,
    GraphValue,
    LitOutput,
    Node,
    Port,
    ShaderGraph,
    SmoothstepOp,
    SurfaceGraph,
    SurfaceOutput,
};

/// Metres from the slab's centre where the dithered edge begins and ends.
const FADE_START: f32 = 20.0;
pub const FADE_END: f32 = 30.0;

/// Public input 0 of [`graph`].
const COLOR: u16 = 0;

/// `color` lit as an opaque matte surface inside [`FADE_START`] of the prim's
/// origin, dissolving via ordered Bayer dither out to [`FADE_END`].
pub fn graph(color: Color, metallic: f32, roughness: f32) -> ShaderGraph {
    let nodes = vec![
        Node::WorldPosition,
        Node::ObjectPosition,
        Node::Distance(BinaryOp {
            a: Port::Node(0),
            b: Port::Node(1),
        }),
        Node::Smoothstep(SmoothstepOp {
            low:  Port::Const(GraphValue::Float(FADE_START)),
            high: Port::Const(GraphValue::Float(FADE_END)),
            x:    Port::Node(2),
        }),
        Node::OneMinus(Port::Node(3)),
        Node::ScreenDots,
        Node::Dither(DitherOp {
            coord: Port::Node(5),
            level: Port::Node(4),
        }),
    ];

    ShaderGraph {
        public_inputs: vec![GraphValue::Color(color)],
        surface:       SurfaceGraph {
            nodes,
            output: SurfaceOutput::Lit(LitOutput {
                base_color:            Some(Port::Input(COLOR)),
                emissive:              None,
                metallic:              Some(Port::Const(GraphValue::Float(metallic))),
                roughness:             Some(Port::Const(GraphValue::Float(roughness))),
                normal:                None,
                alpha:                 Some(Port::Node(6)),
                alpha_clip_threshold:  Some(Port::Const(GraphValue::Float(0.5))),
                specular_transmission: None,
                diffuse_transmission:  None,
                thickness:             None,
                ior:                   None,
            }),
            blend: BlendMode::Opaque,
            cull: CullMode::Back,
            cast_shadows: false,
        },
        displacement:  None,
    }
}
