use std::sync::atomic::{AtomicU64, Ordering};

use bytemuck::Pod;
use glam::Vec2;

use crate::texture::Texture;

use super::{desired_address_mode_for_texture, BlendMode};

static NEXT_SHADER_ID: AtomicU64 = AtomicU64::new(1);

const SHADER_PRELUDE: &str = r#"
struct CameraUniform {
    view_proj: mat4x4<f32>,
}

struct MeshUniform {
    model: mat4x4<f32>,
}

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

@group(1) @binding(0)
var<uniform> mesh: MeshUniform;

@group(1) @binding(2)
var t_diffuse: texture_2d<f32>;

@group(1) @binding(3)
var s_diffuse: sampler;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
}

struct InstanceInput {
    @location(2) model_0: vec4<f32>,
    @location(3) model_1: vec4<f32>,
    @location(4) model_2: vec4<f32>,
    @location(5) model_3: vec4<f32>,
    @location(6) color: vec4<f32>,
    @location(7) custom: vec4<f32>,
}

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) instance_color: vec4<f32>,
    @location(2) world_position: vec3<f32>,
    @location(3) custom: vec4<f32>,
}

@vertex
fn vs_main(vertex: VertexInput, instance: InstanceInput) -> VertexOutput {
    let instance_model = mat4x4<f32>(
        instance.model_0,
        instance.model_1,
        instance.model_2,
        instance.model_3,
    );
    let world_pos = mesh.model * instance_model * vec4<f32>(vertex.position, 1.0);
    var out: VertexOutput;
    out.clip_position = camera.view_proj * world_pos;
    out.uv = vertex.uv;
    out.instance_color = instance.color;
    out.world_position = world_pos.xyz;
    out.custom = instance.custom;
    return out;
}
"#;

/// Custom WGSL fragment shader material with user-supplied uniform data and optional texture.
///
/// When `wgsl` does not define a `@vertex` entry point, the renderer automatically prepends
/// standard 2D declarations:
/// - `@group(0) @binding(0) var<uniform> camera: CameraUniform;` (`view_proj: mat4x4<f32>`)
/// - `@group(1) @binding(0) var<uniform> mesh: MeshUniform;` (`model: mat4x4<f32>`)
/// - `@group(1) @binding(2) var t_diffuse: texture_2d<f32>;`
/// - `@group(1) @binding(3) var s_diffuse: sampler;`
/// - `VertexOutput` (`clip_position`, `uv`, `instance_color`, `world_position`, `custom`) and `vs_main`
///
/// Custom uniform data is bound at `@group(1) @binding(1)`.
#[derive(Clone, Debug)]
pub struct ShaderMaterial {
    shader_id: u64,
    wgsl: String,
    uniform_data: Vec<u8>,
    pub blending: BlendMode,
    pub texture: Option<Texture>,
}

impl ShaderMaterial {
    /// Creates a new `ShaderMaterial` from WGSL fragment shader source (or full WGSL with `@vertex` + `@fragment`).
    pub fn new(wgsl: impl Into<String>) -> Self {
        Self {
            shader_id: NEXT_SHADER_ID.fetch_add(1, Ordering::Relaxed),
            wgsl: wgsl.into(),
            uniform_data: Vec::new(),
            blending: BlendMode::Normal,
            texture: None,
        }
    }

    pub fn with_uniforms<T: Pod>(mut self, uniforms: &T) -> Self {
        self.set_uniforms(uniforms);
        self
    }

    pub fn with_uniform_bytes(mut self, bytes: &[u8]) -> Self {
        self.set_uniform_bytes(bytes);
        self
    }

    pub fn with_blending(mut self, blending: BlendMode) -> Self {
        self.blending = blending;
        self
    }

    pub fn with_texture(mut self, texture: impl Into<Texture>) -> Self {
        self.texture = Some(texture.into());
        self
    }

    /// Replaces the custom uniform buffer contents with `uniforms`.
    pub fn set_uniforms<T: Pod>(&mut self, uniforms: &T) {
        self.set_uniform_bytes(bytemuck::bytes_of(uniforms));
    }

    /// Replaces the custom uniform buffer contents with raw bytes.
    pub fn set_uniform_bytes(&mut self, bytes: &[u8]) {
        self.uniform_data.clear();
        self.uniform_data.extend_from_slice(bytes);
    }

    pub fn shader_id(&self) -> u64 {
        self.shader_id
    }

    pub fn wgsl(&self) -> &str {
        &self.wgsl
    }

    pub fn uniform_bytes(&self) -> &[u8] {
        &self.uniform_data
    }

    /// Returns complete WGSL source ready for `ShaderModule` compilation.
    pub(crate) fn full_wgsl_source(&self) -> String {
        if self.wgsl.contains("@vertex") {
            self.wgsl.clone()
        } else {
            format!("{SHADER_PRELUDE}\n{}", self.wgsl)
        }
    }

    /// Returns `uniform_data` padded to at least 16 bytes and a multiple of 16 bytes for WebGL2/WebGPU compatibility.
    pub(crate) fn padded_uniform_bytes(&self) -> Vec<u8> {
        let target_len = self.uniform_data.len().max(16).next_multiple_of(16);
        let mut padded = Vec::with_capacity(target_len);
        padded.extend_from_slice(&self.uniform_data);
        padded.resize(target_len, 0);
        padded
    }

    pub(crate) fn desired_address_mode(&self) -> wgpu::AddressMode {
        desired_address_mode_for_texture(self.texture.as_ref(), Vec2::ZERO, Vec2::ONE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shader_material_pads_uniforms_to_16_bytes() {
        let mut shader = ShaderMaterial::new(
            "@fragment fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> { return vec4<f32>(1.0); }",
        )
        .with_uniforms(&42.0_f32);

        assert_eq!(shader.padded_uniform_bytes().len(), 16);
        assert!(shader.full_wgsl_source().contains("fn vs_main"));

        shader.set_uniform_bytes(&[1u8; 20]);
        assert_eq!(shader.padded_uniform_bytes().len(), 32);
    }
}
