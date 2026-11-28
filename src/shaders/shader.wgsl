struct CameraUniform {
    view_proj: mat4x4<f32>,
}

struct MeshUniform {
    model: mat4x4<f32>,
}

struct MaterialUniform {
    color: vec4<f32>,
    opacity_and_pad: vec4<f32>,
    uv_transform: vec4<f32>,
}

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

@group(1) @binding(0)
var<uniform> mesh: MeshUniform;

@group(1) @binding(1)
var<uniform> material: MaterialUniform;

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
}

@vertex
fn vs_main(vertex: VertexInput, instance: InstanceInput) -> VertexOutput {
    let instance_model = mat4x4<f32>(
        instance.model_0,
        instance.model_1,
        instance.model_2,
        instance.model_3,
    );
    var out: VertexOutput;
    out.clip_position =
        camera.view_proj * mesh.model * instance_model * vec4<f32>(vertex.position, 1.0);
    out.uv = vertex.uv * material.uv_transform.zw + material.uv_transform.xy;
    out.instance_color = instance.color;
    return out;
}

fn sample_material_color(in: VertexOutput) -> vec4<f32> {
    var tex_color = textureSample(t_diffuse, s_diffuse, in.uv);
    // RenderTarget textures hold premultiplied alpha from hardware blending; un-premultiply so
    // compositing with Normal/Multiply/Max/Erase does not double-multiply alpha.
    if (material.opacity_and_pad.y > 0.5 && tex_color.a > 1e-5) {
        tex_color = vec4<f32>(tex_color.rgb / tex_color.a, tex_color.a);
    }
    let opacity = material.opacity_and_pad.x;
    return tex_color * material.color * vec4<f32>(1.0, 1.0, 1.0, opacity) * in.instance_color;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return sample_material_color(in);
}

@fragment
fn fs_multiply(in: VertexOutput) -> @location(0) vec4<f32> {
    let base = sample_material_color(in);
    let rgb = mix(vec3<f32>(1.0, 1.0, 1.0), base.rgb, base.a);
    return vec4<f32>(rgb, base.a);
}

@fragment
fn fs_max(in: VertexOutput) -> @location(0) vec4<f32> {
    let base = sample_material_color(in);
    return vec4<f32>(base.rgb * base.a, base.a);
}
