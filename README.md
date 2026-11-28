# vellum

`vellum` is a lightweight, Three.js-inspired 2D rendering library crate built with Rust and `wgpu` (v30).
It targets both native platforms and WebAssembly (`wasm32-unknown-unknown`, including Web Worker `OffscreenCanvas`).

## Features

- **Three.js-style API**: `Renderer`, `OrthographicCamera`, `PlaneGeometry`, `LineGeometry`, `MeshBasicMaterial`, `ShaderMaterial`, `LineBasicMaterial`, `Texture`, `Mesh`, `InstancedMesh`, and `Scene`.
- **Windowing-agnostic**: The core library has no dependency on `winit`; it accepts any `wgpu::SurfaceTarget` (as well as `HtmlCanvasElement` and `OffscreenCanvas` on `wasm32`).
- **Async initialization for WebGPU/WebGL2**: `Renderer::new` is `async`, supporting both browser main-thread canvases and Web Worker offscreen canvases.
- **Negative-scale flipping**: Back-face culling is disabled (`cull_mode: None`), so negative `scale.x` or `scale.y` values flip meshes, instances, and cameras cleanly without disappearing.
- **Unified instanced pipeline**: `Mesh` and `InstancedMesh` share a single render pipeline and WGSL shader; `InstancedMesh` tracks dirty index ranges and uploads only modified ranges to the GPU.

## Installation

Add `vellum` to your `Cargo.toml`:

```toml
[dependencies]
vellum = { path = "." } # or specify a version
glam = { version = "0.34", features = ["bytemuck"] }
wgpu = "30"
```

## Quick Start

### 1. Building a Camera, Scene, and Meshes

```rust
use glam::{Vec2, Vec3};
use vellum::{
    BlendMode, FilterMode, InstancedMesh, Mesh, MeshBasicMaterial, OrthographicCamera,
    PlaneGeometry, Scene, Texture,
};

// Orthographic camera matching an 800x600 viewport (origin at center, Y-up)
let mut camera = OrthographicCamera::new(-400.0, 400.0, 300.0, -300.0, -10.0, 10.0);

// Create a texture from encoded PNG/JPEG bytes (or raw RGBA8 bytes via Texture::from_rgba)
let png_bytes: &[u8] = include_bytes!("path/to/sprite.png");
let texture = Texture::from_bytes(png_bytes, FilterMode::Nearest)?;

// Standard Mesh (with UV sub-region / atlas slicing and additive blending options)
let mut sprite = Mesh::new(
    PlaneGeometry::new(64.0, 64.0),
    MeshBasicMaterial::new()
        .with_texture(texture.clone())
        .with_color([1.0, 1.0, 1.0, 1.0])
        .with_opacity(0.95)
        .with_blending(BlendMode::Normal)
        .with_uv_offset(Vec2::new(0.0, 0.0))
        .with_uv_repeat(Vec2::new(1.0, 1.0)),
);
sprite.position = Vec3::new(-100.0, 0.0, 0.0);
sprite.rotation_z = 0.5;
sprite.scale = Vec2::new(-1.0, 1.0); // Horizontal flip

// InstancedMesh
let mut bullets = InstancedMesh::new(
    PlaneGeometry::new(16.0, 16.0),
    MeshBasicMaterial::new().with_texture(texture),
    100,
);
bullets.count = 2; // Dynamically control active instance count
bullets.set_transform_at(0, Vec3::new(50.0, 20.0, 0.0), 0.0, Vec2::ONE);
bullets.set_color_at(0, [1.0, 0.4, 0.4, 1.0]);
bullets.set_transform_at(1, Vec3::new(80.0, -20.0, 0.0), 1.57, Vec2::new(-1.0, 1.0));
bullets.set_color_at(1, [0.4, 0.8, 1.0, 1.0]);

// Selection box & vector polyline using LineBasicMaterial
use vellum::{LineBasicMaterial, LineGeometry, LineTopology, ShaderMaterial};

let selection_box = Mesh::new(
    LineGeometry::rect(72.0, 72.0),
    LineBasicMaterial::new()
        .with_color([0.35, 0.95, 0.65, 1.0])
        .with_topology(LineTopology::LineList),
);

// Custom WGSL fragment shader with custom uniforms via ShaderMaterial
let custom_shader = ShaderMaterial::new(
    r#"
    struct Params { color: vec4<f32> }
    @group(1) @binding(1) var<uniform> u: Params;
    @fragment
    fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
        return u.color * vec4<f32>(in.uv, 1.0, 1.0);
    }
    "#,
)
.with_uniforms(&[0.5_f32, 0.8, 1.0, 1.0]);
let effect_quad = Mesh::new(PlaneGeometry::new(128.0, 128.0), custom_shader);

let mut scene = Scene::new();
let sprite_id = scene.add_mesh(sprite);
let bullets_id = scene.add_instanced_mesh(bullets);
scene.add_mesh(selection_box);
scene.add_mesh(effect_quad);
```

### 2. Initializing the Renderer and Rendering

```rust
use vellum::Renderer;

// Native (pass any wgpu::SurfaceTarget)
let mut renderer = Renderer::new(window, 800, 600).await?;
renderer.clear_color = wgpu::Color {
    r: 0.08,
    g: 0.10,
    b: 0.14,
    a: 1.0,
};

// Render a frame
renderer.render(&scene, &camera);

// Handle viewport resize (zero-sized dimensions are safely ignored)
renderer.resize(new_width, new_height);
camera.set_bounds(
    -(new_width as f32) * 0.5,
    new_width as f32 * 0.5,
    new_height as f32 * 0.5,
    -(new_height as f32) * 0.5,
);
```

### 3. Updating and Removing Scene Objects

Use the `ObjectId` returned by `Scene::add_mesh` or `Scene::add_instanced_mesh` to look up, mutate, or remove objects:

```rust
if let Some(mesh) = scene.get_mesh_mut(sprite_id) {
    mesh.position.x += 4.0;
}

if let Some(instanced) = scene.get_instanced_mesh_mut(bullets_id) {
    instanced.set_transform_at(0, Vec3::new(60.0, 20.0, 0.0), 0.2, Vec2::ONE);
}

scene.remove(sprite_id);
```

### 4. WebAssembly (Browser / Web Worker)

On `wasm32`, dedicated constructors are available for DOM canvases and offscreen canvases:

```rust
// Main thread (HtmlCanvasElement)
let renderer = Renderer::from_canvas(html_canvas, width, height).await?;

// Web Worker (OffscreenCanvas)
let renderer = Renderer::from_offscreen_canvas(offscreen_canvas, width, height).await?;
```

## Running the Native Demo

A minimal demo using `winit` 0.30 and `pollster` is provided in [examples/demo.rs](examples/demo.rs):

```bash
cargo run --example demo
```

## Development & Verification Commands

```bash
cargo fmt
cargo check --all-targets
cargo check --target wasm32-unknown-unknown
cargo clippy --all-targets -- -D warnings
cargo test
```

## API Reference

See [docs/reference/README.md](docs/reference/README.md) for the complete API reference.
