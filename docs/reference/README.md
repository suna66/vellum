# slate API Reference

Detailed reference documentation for all public modules, types, and methods in the `slate` crate.

## Contents

- [Renderer / RenderError](renderer.md) — `wgpu` surface lifecycle, offscreen `RenderTarget` switching, scissor rect, pipeline cache, and frame submission
- [OrthographicCamera](camera.md) — Orthographic projection and view matrices with translation, rotation, and scale/flip
- [Geometries, Textures, RenderTargets & Materials](geometry-and-material.md) — `PlaneGeometry`, `LineGeometry`, `Texture`, `RenderTarget`, `MeshBasicMaterial`, `ShaderMaterial`, and `LineBasicMaterial`
- [Mesh / InstancedMesh / Scene](mesh-and-scene.md) — Single meshes, instanced meshes (with custom `vec4<f32>` attributes), and flat scene management

## Public Symbols (`slate::*`)

| Symbol | Module | Description |
| --- | --- | --- |
| `Renderer<'window>` | `slate::renderer` | `wgpu`-backed 2D renderer |
| `RenderError` | `slate::renderer` | Error type returned during renderer initialization |
| `RenderTarget` | `slate::render_target` | Offscreen RGBA8 render target that can also be sampled as a `Texture` |
| `OrthographicCamera` | `slate::camera` | 2D / orthographic camera |
| `Geometry` | `slate::geometries` | Enum wrapping `PlaneGeometry` or `LineGeometry` |
| `PlaneGeometry` | `slate::geometries` | 4-vertex, 6-index centered quad geometry |
| `LineGeometry` | `slate::geometries` | Geometry for `LineList` and `LineStrip` line primitives |
| `Vertex` | `slate::geometries` | Vertex struct used by geometries |
| `Texture` | `slate::texture` | Reference-counted RGBA8 2D texture (supports partial updates via `write_region`) |
| `FilterMode` | `slate::texture` | Texture sampling filter (`Linear` / `Nearest`) |
| `WrapMode` | `slate::texture` | Texture UV wrap mode (`ClampToEdge` / `Repeat` / `MirrorRepeat`) |
| `TextureError` | `slate::texture` | Error type returned when creating, updating, decoding, or reading back a `Texture` / `RenderTarget` |
| `Material` | `slate::materials` | Enum wrapping `MeshBasicMaterial`, `ShaderMaterial`, or `LineBasicMaterial` |
| `BlendMode` | `slate::materials` | Material blend mode (`Normal` / `Additive` / `Multiply` / `Erase` / `Max`) |
| `LineTopology` | `slate::materials` | Line primitive topology (`LineList` / `LineStrip`) |
| `MeshBasicMaterial` | `slate::materials` | Unlit material with tint, opacity, blend mode, UV offset/repeat, and optional texture |
| `ShaderMaterial` | `slate::materials` | Custom WGSL fragment shader material with custom uniform bytes |
| `LineBasicMaterial` | `slate::materials` | Solid-color line material for `LineList` / `LineStrip` primitives |
| `Mesh` | `slate::mesh` | Standard single-instance 2D mesh or line object |
| `InstancedMesh` | `slate::mesh` | Instanced 2D mesh with per-instance transforms, colors, and custom `vec4<f32>` data |
| `Scene` | `slate::scene` | Flat container holding `Mesh` and `InstancedMesh` objects |
| `SceneObject` | `slate::scene` | Enum stored in `Scene` (`Mesh` or `InstancedMesh`) |
| `ObjectId` | `slate::scene` | Opaque handle identifying an object inside a `Scene` |

## Shared Pipeline Conventions

- **Transform order**: `camera.view_proj * mesh.model * instance_model * vec4<f32>(vertex.position, 1.0)`
- **Clip space**: WebGPU right-handed NDC (`X in [-1, 1]`, `Y-up in [-1, 1]`, `Z in [0, 1]`)
- **Instance attributes**: `@location(2..=5)` model matrix columns, `@location(6)` `color: vec4<f32>`, `@location(7)` `custom: vec4<f32>`
- **Fragment output** (`MeshBasicMaterial` / `LineBasicMaterial`): `tex_color * material.color * vec4<f32>(1.0, 1.0, 1.0, opacity) * instance.color` (when sampling a `RenderTarget`-backed texture, `tex_color.rgb` is un-premultiplied by `tex_color.a` before compositing)
- **Blending**: Configurable per material via `BlendMode` (`Normal`, `Additive`, `Multiply`, `Erase`, `Max`)
- **Culling**: `cull_mode: None` so meshes, instances, or cameras with negative scale remain visible
- **Fallback texture**: When `texture` is `None`, an internal 1x1 white texture (`[255, 255, 255, 255]`) is bound
