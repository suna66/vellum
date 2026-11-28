# Geometries, Textures, RenderTargets & Materials

## `PlaneGeometry` (`vellum::geometries::plane`)

A 4-vertex, 6-index rectangular quad centered at `(0.0, 0.0, 0.0)`. Backed by `Arc`, so `clone()` is inexpensive and shares GPU vertex and index buffers across meshes.

```rust
pub fn new(width: f32, height: f32) -> Self
pub fn width(&self) -> f32
pub fn height(&self) -> f32
pub fn vertices(&self) -> &[Vertex; 4]
pub fn indices(&self) -> &[u16; 6]
```

| Index | Position `(x, y, z)` | UV `(u, v)` | Corner |
| --- | --- | --- | --- |
| `0` | `[-width/2, +height/2, 0.0]` | `[0.0, 0.0]` | Top-left |
| `1` | `[-width/2, -height/2, 0.0]` | `[0.0, 1.0]` | Bottom-left |
| `2` | `[+width/2, -height/2, 0.0]` | `[1.0, 1.0]` | Bottom-right |
| `3` | `[+width/2, +height/2, 0.0]` | `[1.0, 0.0]` | Top-right |

Indices are `[0, 1, 2, 0, 2, 3]` (counter-clockwise).

---

## `LineGeometry` (`vellum::geometries::line`)

Geometry for line primitives (`LineList` or `LineStrip`) paired with `LineBasicMaterial`. Uses `u32` indices and shares the same `Vertex` layout as `PlaneGeometry`.

```rust
pub fn from_indexed(vertices: Vec<Vertex>, indices: Vec<u32>) -> Self
pub fn from_points(points: &[Vec3]) -> Self
pub fn from_points_2d(points: &[Vec2]) -> Self
pub fn from_segments_2d(segments: &[(Vec2, Vec2)]) -> Self
pub fn rect(width: f32, height: f32) -> Self       // LineList indices [0,1, 1,2, 2,3, 3,0]
pub fn rect_strip(width: f32, height: f32) -> Self // 5 closed points for LineStrip
pub fn circle(radius: f32, segments: u32) -> Self  // LineList indices
pub fn vertices(&self) -> &[Vertex]
pub fn indices(&self) -> &[u32]
```

---

## `Geometry` (`vellum::geometries`)

```rust
#[derive(Clone, Debug)]
pub enum Geometry {
    Plane(PlaneGeometry),
    Line(LineGeometry),
}
```

Both `PlaneGeometry` and `LineGeometry` implement `Into<Geometry>`.

---

## `Vertex` (`vellum::geometries`)

```rust
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub uv: [f32; 2],
}
```

- `pub const LAYOUT: wgpu::VertexBufferLayout<'static>` — Buffer slot 0 (`VertexStepMode::Vertex`, stride 20 bytes, `@location(0)` position, `@location(1)` uv).

---

## `Texture`, `FilterMode`, `WrapMode`, `TextureError` (`vellum::texture`)

```rust
pub enum FilterMode { Linear, Nearest }
pub enum WrapMode { ClampToEdge, Repeat, MirrorRepeat }

pub enum TextureError {
    InvalidDimensions { width: u32, height: u32 },
    InvalidDataLength { expected: usize, actual: usize },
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

impl Texture {
    pub fn from_rgba(rgba: &[u8], width: u32, height: u32, filter: FilterMode) -> Result<Self, TextureError>;
    pub fn from_bytes(bytes: &[u8], filter: FilterMode) -> Result<Self, TextureError>;
    pub fn write_region(&self, x: u32, y: u32, width: u32, height: u32, rgba_bytes: &[u8]) -> Result<(), TextureError>;
    pub fn with_wrap(mut self, wrap: WrapMode) -> Self;
    pub fn wrap_mode(&self) -> Option<WrapMode>;
    pub fn width(&self) -> u32;
    pub fn height(&self) -> u32;
    pub fn filter(&self) -> FilterMode;
    pub fn is_render_target(&self) -> bool;
    pub fn as_rgba(&self) -> &[u8];
}
```

- When `with_wrap()` is not called, `MeshBasicMaterial` automatically chooses `ClampToEdge` if transformed UVs stay inside `[0.0, 1.0]`, and `Repeat` if `uv_offset` / `uv_repeat` extend outside `[0.0, 1.0]`.
- `write_region(x, y, width, height, rgba_bytes)` uploads a rectangular RGBA8 sub-region via `queue.write_texture` immediately if the GPU texture exists, or queues the write until GPU upload.

---

## `RenderTarget` (`vellum::render_target`)

Offscreen RGBA8 render target that can be bound via `Renderer::set_render_target(Some(&target))` and also sampled as a `Texture` in materials.

```rust
impl RenderTarget {
    pub fn new(width: u32, height: u32) -> Self; // clamped to at least 1x1, FilterMode::Linear default
    pub fn with_filter(self, filter: FilterMode) -> Self;
    pub fn with_wrap(mut self, wrap: WrapMode) -> Self;
    pub fn width(&self) -> u32;
    pub fn height(&self) -> u32;
    pub fn filter(&self) -> FilterMode;
    pub fn wrap_mode(&self) -> Option<WrapMode>;
    pub fn texture(&self) -> Texture;
    pub fn write_region(&self, x: u32, y: u32, width: u32, height: u32, rgba_bytes: &[u8]) -> Result<(), TextureError>;
    pub async fn read_pixels(&self, x: u32, y: u32, width: u32, height: u32) -> Result<Vec<u8>, TextureError>;
}
```

- Implements `Clone`, `From<RenderTarget> for Texture`, and `From<&RenderTarget> for Texture`.
- GPU allocation occurs lazily when bound to a `Renderer` or sampled; newly allocated targets start initialized to transparent `[0.0, 0.0, 0.0, 0.0]`.
- `read_pixels(x, y, width, height)` asynchronously copies the requested sub-rectangle through a staging buffer and returns tightly-packed RGBA8 bytes (compatible with both native and WebGPU/WebGL2 `wasm32`).

---

## `BlendMode` & `LineTopology` (`vellum::materials`)

```rust
pub enum BlendMode {
    Normal,   // SrcAlpha, OneMinusSrcAlpha
    Additive, // SrcAlpha, One
    Multiply, // Alpha-aware multiply (Dst, Zero with alpha-lerped RGB in builtin shader)
    Erase,    // DestinationOut (Zero, OneMinusSrcAlpha) for reducing destination alpha/color
    Max,      // BlendOperation::Max (One, One, Max; premultiplied output in builtin shader)
}

pub enum LineTopology {
    LineList,
    LineStrip,
}
```

---

## `MeshBasicMaterial` (`vellum::materials::basic`)

```rust
#[derive(Clone, Debug)]
pub struct MeshBasicMaterial {
    pub color: [f32; 4],
    pub opacity: f32,
    pub blending: BlendMode,
    pub uv_offset: Vec2,
    pub uv_repeat: Vec2,
    pub texture: Option<Texture>,
}
```

Defaults: `color = [1.0; 4]`, `opacity = 1.0`, `blending = BlendMode::Normal`, `uv_offset = Vec2::ZERO`, `uv_repeat = Vec2::ONE`, `texture = None`.

Builders: `new()`, `with_color()`, `with_opacity()`, `with_blending()`, `with_uv_offset()`, `with_uv_repeat()`, `with_texture(impl Into<Texture>)`.

When `texture` is a `RenderTarget`-backed `Texture`, `MeshBasicMaterial` automatically un-premultiplies sampled RGB values by alpha before compositing so layered rendering stays free of dark halos.

---

## `ShaderMaterial` (`vellum::materials::shader`)

Allows running custom WGSL fragment shaders with user-defined uniform data and an optional texture (for procedural grids, brush textures, outlines, UV scrolling, color grading, etc.).

```rust
#[derive(Clone, Debug)]
pub struct ShaderMaterial {
    pub blending: BlendMode,
    pub texture: Option<Texture>,
    // ...
}
```

### Methods

```rust
pub fn new(wgsl: impl Into<String>) -> Self
pub fn with_uniforms<T: Pod>(mut self, uniforms: &T) -> Self
pub fn with_uniform_bytes(mut self, bytes: &[u8]) -> Self
pub fn with_blending(mut self, blending: BlendMode) -> Self
pub fn with_texture(mut self, texture: impl Into<Texture>) -> Self
pub fn set_uniforms<T: Pod>(&mut self, uniforms: &T)
pub fn set_uniform_bytes(&mut self, bytes: &[u8])
pub fn shader_id(&self) -> u64
pub fn wgsl(&self) -> &str
pub fn uniform_bytes(&self) -> &[u8]
```

### Shader Bindings

If `wgsl` does not already define `@vertex`, the renderer prepends standard 2D vertex declarations:

- `@group(0) @binding(0) var<uniform> camera: CameraUniform;` (`view_proj: mat4x4<f32>`)
- `@group(1) @binding(0) var<uniform> mesh: MeshUniform;` (`model: mat4x4<f32>`)
- `@group(1) @binding(1)` — **Your custom uniform buffer** (automatically padded to a 16-byte multiple, minimum 16 bytes)
- `@group(1) @binding(2) var t_diffuse: texture_2d<f32>;`
- `@group(1) @binding(3) var s_diffuse: sampler;`
- `InstanceInput` includes `@location(7) custom: vec4<f32>`.
- `VertexOutput`: `clip_position: vec4<f32>`, `uv: vec2<f32>`, `instance_color: vec4<f32>`, `world_position: vec3<f32>`, `custom: vec4<f32>`

Your WGSL should provide `@fragment fn fs_main(in: VertexOutput) -> @location(0) vec4<f32>`.

---

## `LineBasicMaterial` (`vellum::materials::line`)

Material for rendering line primitives (`LineList` or `LineStrip`) such as selection frames, guide lines, vector paths, and debug collision boxes.

```rust
#[derive(Clone, Debug)]
pub struct LineBasicMaterial {
    pub color: [f32; 4],
    pub opacity: f32,
    pub blending: BlendMode,
    pub topology: LineTopology,
}
```

Defaults: `color = [1.0; 4]`, `opacity = 1.0`, `blending = BlendMode::Normal`, `topology = LineTopology::LineList`.

Builders: `new()`, `with_color()`, `with_opacity()`, `with_blending()`, `with_topology()`.

---

## `Material` (`vellum::materials`)

```rust
#[derive(Clone, Debug)]
pub enum Material {
    Basic(MeshBasicMaterial),
    Shader(ShaderMaterial),
    Line(LineBasicMaterial),
}
```

Implements `From` for all three material types and provides `as_basic[_mut]()`, `as_shader[_mut]()`, `as_line[_mut]()`, and `blending()`.
