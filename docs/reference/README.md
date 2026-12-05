# vellum API Reference

Detailed reference documentation for all public modules, types, and methods in the `vellum` crate.

## Contents

- [Renderer / RenderError](renderer.md) — `wgpu` surface lifecycle, offscreen `RenderTarget` switching, scissor rect, pipeline cache, and frame submission
- [OrthographicCamera](camera.md) — Orthographic projection and view matrices with translation, rotation, and scale/flip
- [Geometries, Textures, RenderTargets & Materials](geometry-and-material.md) — `PlaneGeometry`, `LineGeometry`, `Texture`, `RenderTarget`, `MeshBasicMaterial`, `ShaderMaterial`, and `LineBasicMaterial`
- [Mesh / InstancedMesh / Group / Scene](mesh-and-scene.md) — Single meshes, instanced meshes (with custom `vec4<f32>` attributes), hierarchical `Group` nodes, and scene management
- [Physics](physics.md) — `PhysicsWorld`, `ColliderShape`, `PhysicsBodyDesc`, `CollisionEvent`, and wireframe `PhysicsDebugStyle` (`rapier2d` integration)

## Public Symbols (`vellum::*`)

| Symbol | Module | Description |
| --- | --- | --- |
| `Renderer<'window>` | `vellum::renderer` | `wgpu`-backed 2D renderer |
| `RenderError` | `vellum::renderer` | Error type returned during renderer initialization |
| `RenderTarget` | `vellum::render_target` | Offscreen RGBA8 render target that can also be sampled as a `Texture` |
| `OrthographicCamera` | `vellum::camera` | 2D / orthographic camera |
| `Geometry` | `vellum::geometries` | Enum wrapping `PlaneGeometry` or `LineGeometry` |
| `PlaneGeometry` | `vellum::geometries` | 4-vertex, 6-index centered quad geometry |
| `LineGeometry` | `vellum::geometries` | Geometry for `LineList` and `LineStrip` line primitives |
| `Vertex` | `vellum::geometries` | Vertex struct used by geometries |
| `Texture` | `vellum::texture` | Reference-counted RGBA8 2D texture (supports partial updates via `write_region`) |
| `FilterMode` | `vellum::texture` | Texture sampling filter (`Linear` / `Nearest`) |
| `WrapMode` | `vellum::texture` | Texture UV wrap mode (`ClampToEdge` / `Repeat` / `MirrorRepeat`) |
| `TextureError` | `vellum::texture` | Error type returned when creating, updating, decoding, or reading back a `Texture` / `RenderTarget` |
| `Material` | `vellum::materials` | Enum wrapping `MeshBasicMaterial`, `ShaderMaterial`, or `LineBasicMaterial` |
| `BlendMode` | `vellum::materials` | Material blend mode (`Normal` / `Additive` / `Multiply` / `Erase` / `Max`) |
| `LineTopology` | `vellum::materials` | Line primitive topology (`LineList` / `LineStrip`) |
| `MeshBasicMaterial` | `vellum::materials` | Unlit material with tint, opacity, blend mode, UV offset/repeat, and optional texture |
| `ShaderMaterial` | `vellum::materials` | Custom WGSL fragment shader material with custom uniform bytes |
| `LineBasicMaterial` | `vellum::materials` | Solid-color line material for `LineList` / `LineStrip` primitives |
| `Mesh` | `vellum::mesh` | Standard single-instance 2D mesh or line object |
| `InstancedMesh` | `vellum::mesh` | Instanced 2D mesh with per-instance transforms, colors, and custom `vec4<f32>` data |
| `Group` | `vellum::scene` | Hierarchical container node propagating transform and visibility to child objects |
| `Scene` | `vellum::scene` | Scene container holding `Mesh`, `InstancedMesh`, and `Group` objects |
| `SceneObject` | `vellum::scene` | Enum stored in `Scene` / `Group` (`Mesh`, `InstancedMesh`, or `Group`) |
| `ObjectId` | `vellum::scene` | Opaque handle identifying an object inside a `Scene` or `Group` |
| `PhysicsWorld` | `vellum::physics` | `rapier2d`-backed 2D physics world with `Scene` sync and wireframe debug groups |
| `PhysicsBodyId` | `vellum::physics` | Opaque handle identifying a physics body in `PhysicsWorld` |
| `PhysicsBodyDesc` | `vellum::physics` | Builder descriptor for creating rigid bodies, sensors, and mesh-fitted colliders |
| `BodyType` | `vellum::physics` | Rigid-body motion type (`Dynamic` / `Fixed` / `KinematicPosition` / `KinematicVelocity`) |
| `ColliderShape` | `vellum::physics` | 2D collider geometry (`Rect` / `Circle`) with `Mesh` fitting helpers |
| `CollisionEvent` | `vellum::physics` | Collision / sensor overlap event emitted during `PhysicsWorld::step()` |
| `CollisionEventKind` | `vellum::physics` | Event phase (`Started` / `Stopped`) |
| `PhysicsDebugStyle` | `vellum::physics` | Wireframe debug colors and geometry options for `PhysicsWorld` |

## Shared Pipeline Conventions

- **Transform order**: `camera.view_proj * mesh.model * instance_model * vec4<f32>(vertex.position, 1.0)`
- **Clip space**: WebGPU right-handed NDC (`X in [-1, 1]`, `Y-up in [-1, 1]`, `Z in [0, 1]`)
- **Instance attributes**: `@location(2..=5)` model matrix columns, `@location(6)` `color: vec4<f32>`, `@location(7)` `custom: vec4<f32>`
- **Fragment output** (`MeshBasicMaterial` / `LineBasicMaterial`): `tex_color * material.color * vec4<f32>(1.0, 1.0, 1.0, opacity) * instance.color` (when sampling a `RenderTarget`-backed texture, `tex_color.rgb` is un-premultiplied by `tex_color.a` before compositing)
- **Blending**: Configurable per material via `BlendMode` (`Normal`, `Additive`, `Multiply`, `Erase`, `Max`)
- **Culling**: `cull_mode: None` so meshes, instances, or cameras with negative scale remain visible
- **Fallback texture**: When `texture` is `None`, an internal 1x1 white texture (`[255, 255, 255, 255]`) is bound
