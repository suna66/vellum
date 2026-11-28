pub mod basic;
pub mod line;
pub mod shader;

pub use basic::MeshBasicMaterial;
pub use line::LineBasicMaterial;
pub use shader::ShaderMaterial;

use bytemuck::{Pod, Zeroable};
use glam::Vec2;

use crate::texture::Texture;

/// Blending mode used when compositing a material onto the render target.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum BlendMode {
    /// Standard alpha blending (`SrcAlpha`, `OneMinusSrcAlpha`).
    #[default]
    Normal,
    /// Additive blending (`SrcAlpha`, `One`) for glows, effects, and particles.
    Additive,
    /// Multiply blending (`Dst`, `Zero` with alpha-interpolated RGB in shader) for shadows and tinting.
    Multiply,
    /// Eraser / destination-out blending (`Zero`, `OneMinusSrcAlpha`) that reduces destination alpha/color by source alpha.
    Erase,
    /// Maximum-alpha / lighten-preserve blending (`One`, `One`, `Max`) preventing repeated stamps within a stroke from darkening past the cap.
    Max,
}

/// Primitive topology used by `LineBasicMaterial`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum LineTopology {
    /// Pairs of vertices form independent line segments.
    #[default]
    LineList,
    /// Consecutive vertices form a connected polyline strip.
    LineStrip,
}

impl From<LineTopology> for wgpu::PrimitiveTopology {
    fn from(topology: LineTopology) -> Self {
        match topology {
            LineTopology::LineList => wgpu::PrimitiveTopology::LineList,
            LineTopology::LineStrip => wgpu::PrimitiveTopology::LineStrip,
        }
    }
}

/// Supported material types that can be attached to `Mesh` or `InstancedMesh`.
#[derive(Clone, Debug)]
pub enum Material {
    Basic(MeshBasicMaterial),
    Shader(ShaderMaterial),
    Line(LineBasicMaterial),
}

impl From<MeshBasicMaterial> for Material {
    fn from(material: MeshBasicMaterial) -> Self {
        Self::Basic(material)
    }
}

impl From<ShaderMaterial> for Material {
    fn from(material: ShaderMaterial) -> Self {
        Self::Shader(material)
    }
}

impl From<LineBasicMaterial> for Material {
    fn from(material: LineBasicMaterial) -> Self {
        Self::Line(material)
    }
}

impl Material {
    pub fn as_basic(&self) -> Option<&MeshBasicMaterial> {
        match self {
            Self::Basic(mat) => Some(mat),
            _ => None,
        }
    }

    pub fn as_basic_mut(&mut self) -> Option<&mut MeshBasicMaterial> {
        match self {
            Self::Basic(mat) => Some(mat),
            _ => None,
        }
    }

    pub fn as_shader(&self) -> Option<&ShaderMaterial> {
        match self {
            Self::Shader(mat) => Some(mat),
            _ => None,
        }
    }

    pub fn as_shader_mut(&mut self) -> Option<&mut ShaderMaterial> {
        match self {
            Self::Shader(mat) => Some(mat),
            _ => None,
        }
    }

    pub fn as_line(&self) -> Option<&LineBasicMaterial> {
        match self {
            Self::Line(mat) => Some(mat),
            _ => None,
        }
    }

    pub fn as_line_mut(&mut self) -> Option<&mut LineBasicMaterial> {
        match self {
            Self::Line(mat) => Some(mat),
            _ => None,
        }
    }

    pub fn blending(&self) -> BlendMode {
        match self {
            Self::Basic(mat) => mat.blending,
            Self::Shader(mat) => mat.blending,
            Self::Line(mat) => mat.blending,
        }
    }

    pub(crate) fn texture(&self) -> Option<&Texture> {
        match self {
            Self::Basic(mat) => mat.texture.as_ref(),
            Self::Shader(mat) => mat.texture.as_ref(),
            Self::Line(_) => None,
        }
    }

    pub(crate) fn desired_address_mode(&self) -> wgpu::AddressMode {
        match self {
            Self::Basic(mat) => mat.desired_address_mode(),
            Self::Shader(mat) => mat.desired_address_mode(),
            Self::Line(_) => wgpu::AddressMode::ClampToEdge,
        }
    }
}

pub(crate) fn desired_address_mode_for_texture(
    texture: Option<&Texture>,
    uv_offset: Vec2,
    uv_repeat: Vec2,
) -> wgpu::AddressMode {
    if let Some(tex) = texture {
        if let Some(wrap) = tex.wrap_mode() {
            return wrap.into();
        }
    }
    let u_min = uv_offset.x.min(uv_offset.x + uv_repeat.x);
    let u_max = uv_offset.x.max(uv_offset.x + uv_repeat.x);
    let v_min = uv_offset.y.min(uv_offset.y + uv_repeat.y);
    let v_max = uv_offset.y.max(uv_offset.y + uv_repeat.y);
    if u_min < 0.0 || u_max > 1.0 || v_min < 0.0 || v_max > 1.0 {
        wgpu::AddressMode::Repeat
    } else {
        wgpu::AddressMode::ClampToEdge
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub(crate) struct MaterialUniform {
    pub color: [f32; 4],
    pub opacity_and_pad: [f32; 4],
    pub uv_transform: [f32; 4],
}
