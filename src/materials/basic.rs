use glam::Vec2;

use crate::texture::Texture;

use super::{desired_address_mode_for_texture, BlendMode, MaterialUniform};

/// A basic unlit material with tint `color`, `opacity`, `blending`, `uv_offset`, `uv_repeat`, and an optional `texture`.
///
/// When `texture` is `None`, the renderer falls back to an internal 1x1 white texture.
#[derive(Clone, Debug)]
pub struct MeshBasicMaterial {
    pub color: [f32; 4],
    pub opacity: f32,
    pub blending: BlendMode,
    pub uv_offset: Vec2,
    pub uv_repeat: Vec2,
    pub texture: Option<Texture>,
}

impl Default for MeshBasicMaterial {
    fn default() -> Self {
        Self {
            color: [1.0, 1.0, 1.0, 1.0],
            opacity: 1.0,
            blending: BlendMode::Normal,
            uv_offset: Vec2::ZERO,
            uv_repeat: Vec2::ONE,
            texture: None,
        }
    }
}

impl MeshBasicMaterial {
    /// Creates a new `MeshBasicMaterial` with white color, full opacity, `BlendMode::Normal`,
    /// `uv_offset = Vec2::ZERO`, `uv_repeat = Vec2::ONE`, and no texture.
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_color(mut self, color: [f32; 4]) -> Self {
        self.color = color;
        self
    }

    pub fn with_opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }

    pub fn with_blending(mut self, blending: BlendMode) -> Self {
        self.blending = blending;
        self
    }

    pub fn with_uv_offset(mut self, uv_offset: Vec2) -> Self {
        self.uv_offset = uv_offset;
        self
    }

    pub fn with_uv_repeat(mut self, uv_repeat: Vec2) -> Self {
        self.uv_repeat = uv_repeat;
        self
    }

    pub fn with_texture(mut self, texture: impl Into<Texture>) -> Self {
        self.texture = Some(texture.into());
        self
    }

    pub(crate) fn to_uniform(&self) -> MaterialUniform {
        let is_rt = self.texture.as_ref().is_some_and(Texture::is_render_target);
        MaterialUniform {
            color: self.color,
            opacity_and_pad: [self.opacity, if is_rt { 1.0 } else { 0.0 }, 0.0, 0.0],
            uv_transform: [
                self.uv_offset.x,
                self.uv_offset.y,
                self.uv_repeat.x,
                self.uv_repeat.y,
            ],
        }
    }

    /// Determines whether the transformed UVs stay inside `[0.0, 1.0]` or require wrapping.
    pub(crate) fn desired_address_mode(&self) -> wgpu::AddressMode {
        desired_address_mode_for_texture(self.texture.as_ref(), self.uv_offset, self.uv_repeat)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_defaults_and_builders() {
        let mat = MeshBasicMaterial::new()
            .with_blending(BlendMode::Additive)
            .with_uv_offset(Vec2::new(0.25, 0.5))
            .with_uv_repeat(Vec2::new(0.25, 0.25));

        assert_eq!(mat.blending, BlendMode::Additive);
        assert_eq!(mat.uv_offset, Vec2::new(0.25, 0.5));
        assert_eq!(mat.uv_repeat, Vec2::new(0.25, 0.25));
        assert_eq!(mat.desired_address_mode(), wgpu::AddressMode::ClampToEdge);

        let uniform = mat.to_uniform();
        assert_eq!(uniform.uv_transform, [0.25, 0.5, 0.25, 0.25]);
    }

    #[test]
    fn tiled_or_scrolled_uv_auto_selects_repeat() {
        let tiled = MeshBasicMaterial::new().with_uv_repeat(Vec2::new(3.0, 2.0));
        assert_eq!(tiled.desired_address_mode(), wgpu::AddressMode::Repeat);

        let scrolled = MeshBasicMaterial::new().with_uv_offset(Vec2::new(0.4, 0.0));
        assert_eq!(scrolled.desired_address_mode(), wgpu::AddressMode::Repeat);

        let flipped_uv = MeshBasicMaterial::new()
            .with_uv_offset(Vec2::new(1.0, 0.0))
            .with_uv_repeat(Vec2::new(-1.0, 1.0));
        assert_eq!(
            flipped_uv.desired_address_mode(),
            wgpu::AddressMode::ClampToEdge
        );
    }
}
