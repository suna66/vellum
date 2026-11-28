use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

static NEXT_TEXTURE_ID: AtomicU64 = AtomicU64::new(1);

/// Sampling filter mode for a `Texture`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum FilterMode {
    #[default]
    Linear,
    Nearest,
}

impl From<FilterMode> for wgpu::FilterMode {
    fn from(mode: FilterMode) -> Self {
        match mode {
            FilterMode::Linear => wgpu::FilterMode::Linear,
            FilterMode::Nearest => wgpu::FilterMode::Nearest,
        }
    }
}

/// UV address wrap mode for a `Texture`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum WrapMode {
    ClampToEdge,
    Repeat,
    MirrorRepeat,
}

impl From<WrapMode> for wgpu::AddressMode {
    fn from(mode: WrapMode) -> Self {
        match mode {
            WrapMode::ClampToEdge => wgpu::AddressMode::ClampToEdge,
            WrapMode::Repeat => wgpu::AddressMode::Repeat,
            WrapMode::MirrorRepeat => wgpu::AddressMode::MirrorRepeat,
        }
    }
}

/// Errors that can occur when creating, updating, or reading a `Texture` or `RenderTarget`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextureError {
    InvalidDimensions {
        width: u32,
        height: u32,
    },
    InvalidDataLength {
        expected: usize,
        actual: usize,
    },
    InvalidRegion {
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        texture_width: u32,
        texture_height: u32,
    },
    UninitializedGpuResource,
    MapFailed(String),
    DecodeError(String),
}

impl fmt::Display for TextureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDimensions { width, height } => {
                write!(f, "invalid texture dimensions: {width}x{height}")
            }
            Self::InvalidDataLength { expected, actual } => {
                write!(
                    f,
                    "invalid RGBA data length: expected {expected} bytes, got {actual}"
                )
            }
            Self::InvalidRegion {
                x,
                y,
                width,
                height,
                texture_width,
                texture_height,
            } => {
                write!(
                    f,
                    "region ({x}, {y}, {width}x{height}) exceeds texture bounds {texture_width}x{texture_height}"
                )
            }
            Self::UninitializedGpuResource => {
                write!(f, "GPU texture has not been initialized by a Renderer yet")
            }
            Self::MapFailed(msg) => write!(f, "failed to map GPU staging buffer: {msg}"),
            Self::DecodeError(msg) => write!(f, "failed to decode image bytes: {msg}"),
        }
    }
}

impl std::error::Error for TextureError {}

#[derive(Debug)]
struct PendingRegionWrite {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    data: Vec<u8>,
}

#[derive(Debug)]
struct GpuTexture {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    clamp_sampler: Option<wgpu::Sampler>,
    repeat_sampler: Option<wgpu::Sampler>,
    mirrored_sampler: Option<wgpu::Sampler>,
}

impl GpuTexture {
    fn get_or_create_sampler(
        &mut self,
        device: &wgpu::Device,
        filter: FilterMode,
        address_mode: wgpu::AddressMode,
    ) -> wgpu::Sampler {
        let slot = match address_mode {
            wgpu::AddressMode::Repeat => &mut self.repeat_sampler,
            wgpu::AddressMode::MirrorRepeat => &mut self.mirrored_sampler,
            _ => &mut self.clamp_sampler,
        };
        slot.get_or_insert_with(|| {
            let wgpu_filter: wgpu::FilterMode = filter.into();
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("Plane Texture Sampler"),
                address_mode_u: address_mode,
                address_mode_v: address_mode,
                address_mode_w: address_mode,
                mag_filter: wgpu_filter,
                min_filter: wgpu_filter,
                mipmap_filter: wgpu::MipmapFilterMode::Nearest,
                ..Default::default()
            })
        })
        .clone()
    }
}

#[derive(Debug)]
struct TextureInner {
    id: u64,
    data: Vec<u8>,
    is_render_target: bool,
    width: u32,
    height: u32,
    filter: FilterMode,
    pending_writes: Mutex<Vec<PendingRegionWrite>>,
    gpu: Mutex<Option<GpuTexture>>,
}

/// A 2D RGBA texture that can be constructed from raw RGBA8 bytes, encoded PNG/JPEG bytes,
/// or backed by a `RenderTarget`.
///
/// Cloning a `Texture` is cheap and shares the underlying pixel data and GPU resources.
#[derive(Clone, Debug)]
pub struct Texture {
    inner: Arc<TextureInner>,
    wrap: Option<WrapMode>,
}

impl Texture {
    /// Creates a texture from raw tightly-packed RGBA8 pixel data (`width * height * 4` bytes).
    pub fn from_rgba(
        rgba: &[u8],
        width: u32,
        height: u32,
        filter: FilterMode,
    ) -> Result<Self, TextureError> {
        if width == 0 || height == 0 {
            return Err(TextureError::InvalidDimensions { width, height });
        }
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|px| px.checked_mul(4))
            .ok_or(TextureError::InvalidDimensions { width, height })?;
        if rgba.len() != expected {
            return Err(TextureError::InvalidDataLength {
                expected,
                actual: rgba.len(),
            });
        }

        Ok(Self {
            inner: Arc::new(TextureInner {
                id: NEXT_TEXTURE_ID.fetch_add(1, Ordering::Relaxed),
                data: rgba.to_vec(),
                is_render_target: false,
                width,
                height,
                filter,
                pending_writes: Mutex::new(Vec::new()),
                gpu: Mutex::new(None),
            }),
            wrap: None,
        })
    }

    pub(crate) fn new_render_target(width: u32, height: u32, filter: FilterMode) -> Self {
        Self {
            inner: Arc::new(TextureInner {
                id: NEXT_TEXTURE_ID.fetch_add(1, Ordering::Relaxed),
                data: Vec::new(),
                is_render_target: true,
                width: width.max(1),
                height: height.max(1),
                filter,
                pending_writes: Mutex::new(Vec::new()),
                gpu: Mutex::new(None),
            }),
            wrap: None,
        }
    }

    /// Decodes encoded image bytes (PNG or JPEG) into an RGBA8 texture.
    pub fn from_bytes(bytes: &[u8], filter: FilterMode) -> Result<Self, TextureError> {
        let decoded = image::load_from_memory(bytes)
            .map_err(|err| TextureError::DecodeError(err.to_string()))?;
        let rgba = decoded.to_rgba8();
        Self::from_rgba(rgba.as_raw(), rgba.width(), rgba.height(), filter)
    }

    /// Updates a rectangular RGBA8 sub-region `(x, y, width, height)` of the texture.
    ///
    /// If the GPU texture already exists, uploads immediately via `queue.write_texture`.
    /// Otherwise queues the write so it is applied as soon as the texture is uploaded to the GPU.
    pub fn write_region(
        &self,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        rgba_bytes: &[u8],
    ) -> Result<(), TextureError> {
        self.validate_region(x, y, width, height)?;
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|px| px.checked_mul(4))
            .ok_or(TextureError::InvalidDimensions { width, height })?;
        if rgba_bytes.len() != expected {
            return Err(TextureError::InvalidDataLength {
                expected,
                actual: rgba_bytes.len(),
            });
        }
        if width == 0 || height == 0 {
            return Ok(());
        }

        let guard = self
            .inner
            .gpu
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(gpu) = guard.as_ref() {
            write_texture_region(&gpu.queue, &gpu.texture, x, y, width, height, rgba_bytes);
        } else {
            let mut pending = self
                .inner
                .pending_writes
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            pending.push(PendingRegionWrite {
                x,
                y,
                width,
                height,
                data: rgba_bytes.to_vec(),
            });
        }
        Ok(())
    }

    fn validate_region(&self, x: u32, y: u32, width: u32, height: u32) -> Result<(), TextureError> {
        let end_x = x.checked_add(width);
        let end_y = y.checked_add(height);
        let in_bounds = matches!(
            (end_x, end_y),
            (Some(ex), Some(ey)) if ex <= self.inner.width && ey <= self.inner.height
        );
        if !in_bounds {
            return Err(TextureError::InvalidRegion {
                x,
                y,
                width,
                height,
                texture_width: self.inner.width,
                texture_height: self.inner.height,
            });
        }
        Ok(())
    }

    /// Overrides automatic wrap-mode selection with an explicit `WrapMode`.
    pub fn with_wrap(mut self, wrap: WrapMode) -> Self {
        self.wrap = Some(wrap);
        self
    }

    pub fn wrap_mode(&self) -> Option<WrapMode> {
        self.wrap
    }

    pub fn width(&self) -> u32 {
        self.inner.width
    }

    pub fn height(&self) -> u32 {
        self.inner.height
    }

    pub fn filter(&self) -> FilterMode {
        self.inner.filter
    }

    pub fn is_render_target(&self) -> bool {
        self.inner.is_render_target
    }

    pub fn as_rgba(&self) -> &[u8] {
        &self.inner.data
    }

    pub(crate) fn id(&self) -> u64 {
        self.inner.id
    }

    pub(crate) async fn read_pixels(
        &self,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, TextureError> {
        self.validate_region(x, y, width, height)?;
        if width == 0 || height == 0 {
            return Ok(Vec::new());
        }

        let (texture, device, queue) = {
            let guard = self
                .inner
                .gpu
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let Some(gpu) = guard.as_ref() else {
                return Err(TextureError::UninitializedGpuResource);
            };
            (gpu.texture.clone(), gpu.device.clone(), gpu.queue.clone())
        };

        let unpadded_bytes_per_row = width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
        let buffer_size = (padded_bytes_per_row as u64) * (height as u64);

        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("RenderTarget ReadPixels Staging Buffer"),
            size: buffer_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("RenderTarget ReadPixels Encoder"),
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bytes_per_row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(std::iter::once(encoder.finish()));

        let slice = staging.slice(..);
        let map_state = Arc::new(Mutex::new(MapState {
            result: None,
            waker: None,
        }));
        let map_state_cb = Arc::clone(&map_state);
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let mut guard = map_state_cb
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.result = Some(res);
            if let Some(waker) = guard.waker.take() {
                waker.wake();
            }
        });

        #[cfg(not(target_arch = "wasm32"))]
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        #[cfg(target_arch = "wasm32")]
        let _ = device.poll(wgpu::PollType::Poll);

        MapFuture {
            state: map_state,
            device: &device,
        }
        .await
        .map_err(|err| TextureError::MapFailed(err.to_string()))?;

        let mapped = slice
            .get_mapped_range()
            .map_err(|err| TextureError::MapFailed(err.to_string()))?;
        let mut pixels = Vec::with_capacity((unpadded_bytes_per_row as usize) * (height as usize));
        for row in 0..height as usize {
            let start = row * (padded_bytes_per_row as usize);
            let end = start + (unpadded_bytes_per_row as usize);
            pixels.extend_from_slice(&mapped[start..end]);
        }
        drop(mapped);
        staging.unmap();

        Ok(pixels)
    }

    pub(crate) fn ensure_gpu(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        address_mode: wgpu::AddressMode,
    ) -> (wgpu::TextureView, wgpu::Sampler) {
        let mut guard = self
            .inner
            .gpu
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let needs_create = match guard.as_ref() {
            Some(existing) => existing.format != format,
            None => true,
        };

        if needs_create {
            let size = wgpu::Extent3d {
                width: self.inner.width,
                height: self.inner.height,
                depth_or_array_layers: 1,
            };
            let usage = if self.inner.is_render_target {
                wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::COPY_DST
            } else {
                wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST
            };
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(if self.inner.is_render_target {
                    "Vellum RenderTarget Texture"
                } else {
                    "Vellum Texture"
                }),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            });
            if !self.inner.is_render_target {
                write_texture_region(
                    queue,
                    &texture,
                    0,
                    0,
                    self.inner.width,
                    self.inner.height,
                    &self.inner.data,
                );
            }
            let pending: Vec<PendingRegionWrite> = {
                let mut pending_guard = self
                    .inner
                    .pending_writes
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                std::mem::take(&mut *pending_guard)
            };
            for patch in pending {
                write_texture_region(
                    queue,
                    &texture,
                    patch.x,
                    patch.y,
                    patch.width,
                    patch.height,
                    &patch.data,
                );
            }

            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            *guard = Some(GpuTexture {
                texture,
                view,
                device: device.clone(),
                queue: queue.clone(),
                format,
                clamp_sampler: None,
                repeat_sampler: None,
                mirrored_sampler: None,
            });
        }

        let gpu = guard.as_mut().expect("GpuTexture was just initialized");
        let sampler = gpu.get_or_create_sampler(device, self.inner.filter, address_mode);
        (gpu.view.clone(), sampler)
    }
}

fn write_texture_region(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    rgba_bytes: &[u8],
) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d { x, y, z: 0 },
            aspect: wgpu::TextureAspect::All,
        },
        rgba_bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * width),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}

struct MapState {
    result: Option<Result<(), wgpu::BufferAsyncError>>,
    waker: Option<std::task::Waker>,
}

struct MapFuture<'a> {
    state: Arc<Mutex<MapState>>,
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    device: &'a wgpu::Device,
}

impl std::future::Future for MapFuture<'_> {
    type Output = Result<(), wgpu::BufferAsyncError>;

    fn poll(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        {
            let mut guard = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(res) = guard.result.take() {
                return std::task::Poll::Ready(res);
            }
            guard.waker = Some(cx.waker().clone());
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
            let mut guard = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(res) = guard.result.take() {
                return std::task::Poll::Ready(res);
            }
        }

        std::task::Poll::Pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgba};
    use std::io::Cursor;

    #[test]
    fn from_rgba_validates_dimensions_and_length() {
        assert!(matches!(
            Texture::from_rgba(&[], 0, 1, FilterMode::Linear),
            Err(TextureError::InvalidDimensions { .. })
        ));
        assert!(matches!(
            Texture::from_rgba(&[255, 0, 0], 1, 1, FilterMode::Nearest),
            Err(TextureError::InvalidDataLength {
                expected: 4,
                actual: 3
            })
        ));
        let tex = Texture::from_rgba(&[255, 128, 64, 255], 1, 1, FilterMode::Nearest).unwrap();
        assert_eq!(tex.width(), 1);
        assert_eq!(tex.height(), 1);
        assert_eq!(tex.filter(), FilterMode::Nearest);
        assert_eq!(tex.as_rgba(), &[255, 128, 64, 255]);
        assert_eq!(tex.wrap_mode(), None);

        let wrapped = tex.with_wrap(WrapMode::MirrorRepeat);
        assert_eq!(wrapped.wrap_mode(), Some(WrapMode::MirrorRepeat));
    }

    #[test]
    fn from_bytes_decodes_png() {
        let img: ImageBuffer<Rgba<u8>, Vec<u8>> =
            ImageBuffer::from_pixel(2, 2, Rgba([10, 20, 30, 255]));
        let mut png_bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut png_bytes), image::ImageFormat::Png)
            .unwrap();

        let tex = Texture::from_bytes(&png_bytes, FilterMode::Linear).unwrap();
        assert_eq!(tex.width(), 2);
        assert_eq!(tex.height(), 2);
        assert_eq!(tex.as_rgba().len(), 16);
        assert_eq!(&tex.as_rgba()[0..4], &[10, 20, 30, 255]);
    }

    #[test]
    fn write_region_validates_bounds_and_length() {
        let tex = Texture::from_rgba(&[0u8; 4 * 4 * 4], 4, 4, FilterMode::Nearest).unwrap();

        assert!(matches!(
            tex.write_region(3, 0, 2, 1, &[255u8; 8]),
            Err(TextureError::InvalidRegion { .. })
        ));
        assert!(matches!(
            tex.write_region(0, 0, 2, 2, &[255u8; 12]),
            Err(TextureError::InvalidDataLength {
                expected: 16,
                actual: 12
            })
        ));
        tex.write_region(1, 1, 2, 2, &[255u8; 16]).unwrap();
        // Zero-area write inside bounds is a valid no-op.
        tex.write_region(4, 4, 0, 0, &[]).unwrap();
    }
}
