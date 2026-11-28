use crate::texture::{FilterMode, Texture, TextureError, WrapMode};

/// An offscreen RGBA8 render target that can both be rendered into via `Renderer::set_render_target`
/// and sampled as a `Texture` in `MeshBasicMaterial` or `ShaderMaterial`.
#[derive(Clone, Debug)]
pub struct RenderTarget {
    texture: Texture,
}

impl RenderTarget {
    /// Creates a new offscreen `RenderTarget` of size `width x height` (clamped to at least `1x1`).
    ///
    /// GPU allocation happens lazily when attached to a `Renderer`; newly allocated targets
    /// start initialized to transparent `[0.0, 0.0, 0.0, 0.0]`.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            texture: Texture::new_render_target(width.max(1), height.max(1), FilterMode::Linear),
        }
    }

    /// Sets the sampling filter mode when this render target is used as a `Texture`.
    pub fn with_filter(self, filter: FilterMode) -> Self {
        let wrap = self.texture.wrap_mode();
        let mut tex = Texture::new_render_target(self.width(), self.height(), filter);
        if let Some(w) = wrap {
            tex = tex.with_wrap(w);
        }
        Self { texture: tex }
    }

    /// Sets an explicit UV wrap mode when this render target is used as a `Texture`.
    pub fn with_wrap(mut self, wrap: WrapMode) -> Self {
        self.texture = self.texture.with_wrap(wrap);
        self
    }

    pub fn width(&self) -> u32 {
        self.texture.width()
    }

    pub fn height(&self) -> u32 {
        self.texture.height()
    }

    pub fn filter(&self) -> FilterMode {
        self.texture.filter()
    }

    pub fn wrap_mode(&self) -> Option<WrapMode> {
        self.texture.wrap_mode()
    }

    /// Returns a `Texture` handle backed by the same underlying GPU texture.
    pub fn texture(&self) -> Texture {
        self.texture.clone()
    }

    /// Writes tightly-packed RGBA8 bytes into a sub-rectangle of this render target.
    pub fn write_region(
        &self,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        rgba_bytes: &[u8],
    ) -> Result<(), TextureError> {
        self.texture.write_region(x, y, width, height, rgba_bytes)
    }

    /// Asynchronously reads back an RGBA8 sub-rectangle from the GPU via a staging buffer.
    ///
    /// Returns tightly-packed `width * height * 4` RGBA bytes in row-major top-to-bottom order.
    pub async fn read_pixels(
        &self,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, TextureError> {
        self.texture.read_pixels(x, y, width, height).await
    }

    pub(crate) fn ensure_gpu(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> wgpu::TextureView {
        let address_mode = self
            .texture
            .wrap_mode()
            .map(Into::into)
            .unwrap_or(wgpu::AddressMode::ClampToEdge);
        self.texture
            .ensure_gpu(device, queue, format, address_mode)
            .0
    }
}

impl From<RenderTarget> for Texture {
    fn from(target: RenderTarget) -> Self {
        target.texture
    }
}

impl From<&RenderTarget> for Texture {
    fn from(target: &RenderTarget) -> Self {
        target.texture.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_target_creation_and_texture_sharing() {
        let rt = RenderTarget::new(256, 128)
            .with_filter(FilterMode::Nearest)
            .with_wrap(WrapMode::Repeat);

        assert_eq!(rt.width(), 256);
        assert_eq!(rt.height(), 128);
        assert_eq!(rt.filter(), FilterMode::Nearest);
        assert_eq!(rt.wrap_mode(), Some(WrapMode::Repeat));

        let tex: Texture = (&rt).into();
        assert_eq!(tex.width(), 256);
        assert_eq!(tex.height(), 128);
        assert_eq!(tex.filter(), FilterMode::Nearest);
        assert_eq!(tex.wrap_mode(), Some(WrapMode::Repeat));
        assert!(tex.is_render_target());
    }
}
