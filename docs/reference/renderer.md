# Renderer / RenderError

Module: `vellum::renderer`

## `Renderer<'window>`

A Three.js-style 2D renderer powered by `wgpu` (v30). Renders both `Mesh` and `InstancedMesh` objects through unified render pipelines cached per `(PipelineKind, wgpu::TextureFormat)` and supports offscreen `RenderTarget`s as well as scissor-rect clipping.

### Public Fields

```rust
pub clear_color: wgpu::Color
```

Background clear color used when clearing or rendering to the screen surface. Defaults to `wgpu::Color::BLACK`.

### Constructors

#### `Renderer::new`

```rust
pub async fn new(
    target: impl Into<wgpu::SurfaceTarget<'window>>,
    width: u32,
    height: u32,
) -> Result<Self, RenderError>
```

Asynchronously initializes a `Renderer` for any `wgpu::SurfaceTarget` (for example, `Arc<winit::window::Window>`).

- Initial `width` and `height` are clamped to at least `1` during surface configuration.
- On `wasm32`, requests `wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits())` for WebGL2 and WebGPU compatibility.
- Prefers an sRGB surface format if available, falling back to the first supported surface format.

#### `Renderer::from_canvas` (`wasm32` only)

```rust
#[cfg(target_arch = "wasm32")]
pub async fn from_canvas(
    canvas: web_sys::HtmlCanvasElement,
    width: u32,
    height: u32,
) -> Result<Renderer<'static>, RenderError>
```

Initializes a `Renderer<'static>` from a DOM `web_sys::HtmlCanvasElement`.

#### `Renderer::from_offscreen_canvas` (`wasm32` only)

```rust
#[cfg(target_arch = "wasm32")]
pub async fn from_offscreen_canvas(
    canvas: web_sys::OffscreenCanvas,
    width: u32,
    height: u32,
) -> Result<Renderer<'static>, RenderError>
```

Initializes a `Renderer<'static>` from a Web Worker `web_sys::OffscreenCanvas`.

### Methods

#### `resize`

```rust
pub fn resize(&mut self, width: u32, height: u32)
```

Reconfigures the surface to `width x height`. Calls with `width == 0` or `height == 0` are ignored to avoid `wgpu` surface panics.

#### `set_render_target` / `render_target`

```rust
pub fn set_render_target(&mut self, target: Option<&RenderTarget>)
pub fn render_target(&self) -> Option<&RenderTarget>
```

Binds an offscreen `RenderTarget` (`Some(&rt)`) for subsequent `clear()` / `render()` calls, or `None` to return rendering to the screen surface. When `Some(&rt)` is passed, its GPU texture is lazily allocated if needed.

#### `set_scissor_rect` / `scissor_rect`

```rust
pub fn set_scissor_rect(&mut self, rect: Option<[u32; 4]>)
pub fn scissor_rect(&self) -> Option<[u32; 4]>
```

Restricts GPU fragment writes during `render()` to `[x, y, width, height]` in target pixel coordinates (top-left origin), or `None` to disable scissoring. Rectangles are automatically clamped to the active target bounds, and draw calls are skipped if the clamped width or height is `0`.

#### `clear`

```rust
pub fn clear(&mut self)
```

Clears the currently active render target:

- When a `RenderTarget` is bound, clears it to transparent `[0.0, 0.0, 0.0, 0.0]` (`wgpu::Color::TRANSPARENT`).
- When rendering to the screen surface, clears it with `self.clear_color` and presents.

#### `render`

```rust
pub fn render(&mut self, scene: &Scene, camera: &OrthographicCamera)
```

Renders all `visible == true` `Mesh` and `InstancedMesh` objects in `scene` using `camera`:

- When rendering to the screen surface (`render_target() == None`), clears the swapchain texture with `self.clear_color`, draws `scene`, and presents the frame:
  - If `get_current_texture()` returns `Outdated` or `Lost`, the surface is reconfigured and the frame is skipped.
  - If it returns `Suboptimal`, the frame is rendered and presented, then the surface is reconfigured.
  - If it returns `Timeout`, `Occluded`, or `Validation`, the frame is skipped without panicking.
- When rendering to an offscreen `RenderTarget` (`render_target() == Some(_)`), preserves existing target pixels (`wgpu::LoadOp::Load`) so incremental brush strokes and layer compositing passes accumulate; call `clear()` to reset the target to transparent.

#### `set_clear_color`

```rust
pub fn set_clear_color(&mut self, color: wgpu::Color)
```

Sets `self.clear_color`.

#### Accessors

```rust
pub fn width(&self) -> u32
pub fn height(&self) -> u32
pub fn device(&self) -> &wgpu::Device
pub fn queue(&self) -> &wgpu::Queue
```

---

## `RenderError`

Error type returned by `Renderer` constructors (implements `Debug`, `Display`, and `std::error::Error`).

```rust
pub enum RenderError {
    CreateSurface(wgpu::CreateSurfaceError),
    RequestAdapter(wgpu::RequestAdapterError),
    RequestDevice(wgpu::RequestDeviceError),
    UnsupportedSurface,
}
```

| Variant | Description |
| --- | --- |
| `CreateSurface` | `wgpu::Instance::create_surface` failed |
| `RequestAdapter` | No compatible GPU adapter was found |
| `RequestDevice` | Logical device and queue creation failed |
| `UnsupportedSurface` | The surface reported no supported texture formats |
