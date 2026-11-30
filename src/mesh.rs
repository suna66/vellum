use std::sync::Mutex;

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Quat, Vec2, Vec3};
use wgpu::util::DeviceExt;

use crate::geometries::Geometry;
use crate::materials::{
    BlendMode, LineBasicMaterial, LineTopology, Material, MeshBasicMaterial, ShaderMaterial,
};
use crate::texture::Texture;

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub(crate) struct MeshUniform {
    pub model: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct InstanceRaw {
    pub model: [[f32; 4]; 4],
    pub color: [f32; 4],
    pub custom: [f32; 4],
}

impl Default for InstanceRaw {
    fn default() -> Self {
        Self {
            model: Mat4::IDENTITY.to_cols_array_2d(),
            color: [1.0, 1.0, 1.0, 1.0],
            custom: [0.0, 0.0, 0.0, 0.0],
        }
    }
}

impl InstanceRaw {
    const ATTRS: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![
        2 => Float32x4,
        3 => Float32x4,
        4 => Float32x4,
        5 => Float32x4,
        6 => Float32x4,
        7 => Float32x4,
    ];

    pub const LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<InstanceRaw>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &Self::ATTRS,
    };
}

/// Composes a 2D-friendly model matrix `T * R_z * S` in right-handed 3D coordinates.
pub(crate) fn compose_transform_2d(position: Vec3, rotation_z: f32, scale: Vec2) -> Mat4 {
    Mat4::from_scale_rotation_translation(
        Vec3::new(scale.x, scale.y, 1.0),
        Quat::from_rotation_z(rotation_z),
        position,
    )
}

pub(crate) struct RenderContext<'a> {
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub object_bind_group_layout: &'a wgpu::BindGroupLayout,
    pub fallback_texture: &'a Texture,
    pub texture_format: wgpu::TextureFormat,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum PipelineKind {
    Basic(BlendMode),
    Shader {
        shader_id: u64,
        blending: BlendMode,
    },
    Line {
        blending: BlendMode,
        topology: LineTopology,
        strip_index_format: Option<wgpu::IndexFormat>,
    },
}

pub(crate) struct PreparedDraw {
    pub vertex_buffer: wgpu::Buffer,
    pub index_buffer: wgpu::Buffer,
    pub instance_buffer: wgpu::Buffer,
    pub bind_group: wgpu::BindGroup,
    pub index_count: u32,
    pub index_format: wgpu::IndexFormat,
    pub instance_count: u32,
    pub pipeline_kind: PipelineKind,
    pub custom_shader: Option<(u64, String, BlendMode)>,
}

fn material_uniform_bytes(material: &Material) -> Vec<u8> {
    match material {
        Material::Basic(basic) => bytemuck::bytes_of(&basic.to_uniform()).to_vec(),
        Material::Line(line) => bytemuck::bytes_of(&line.to_uniform()).to_vec(),
        Material::Shader(shader) => shader.padded_uniform_bytes(),
    }
}

fn pipeline_kind_and_shader(
    material: &Material,
    index_format: wgpu::IndexFormat,
) -> (PipelineKind, Option<(u64, String, BlendMode)>) {
    match material {
        Material::Basic(basic) => (PipelineKind::Basic(basic.blending), None),
        Material::Line(line) => (
            PipelineKind::Line {
                blending: line.blending,
                topology: line.topology,
                strip_index_format: match line.topology {
                    LineTopology::LineList => None,
                    LineTopology::LineStrip => Some(index_format),
                },
            },
            None,
        ),
        Material::Shader(shader) => (
            PipelineKind::Shader {
                shader_id: shader.shader_id(),
                blending: shader.blending,
            },
            Some((
                shader.shader_id(),
                shader.full_wgsl_source(),
                shader.blending,
            )),
        ),
    }
}

#[derive(Debug)]
struct ObjectGpuState {
    mesh_uniform_buffer: wgpu::Buffer,
    material_uniform_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    bound_texture_id: u64,
    bound_address_mode: wgpu::AddressMode,
    instance_buffer: wgpu::Buffer,
}

impl ObjectGpuState {
    fn new(
        ctx: &RenderContext<'_>,
        model: Mat4,
        material: &Material,
        initial_instances: &[InstanceRaw],
        instance_usage: wgpu::BufferUsages,
    ) -> Self {
        let mesh_uniform = MeshUniform {
            model: model.to_cols_array_2d(),
        };
        let mesh_uniform_buffer =
            ctx.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Mesh Uniform Buffer"),
                    contents: bytemuck::bytes_of(&mesh_uniform),
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                });

        let mat_bytes = material_uniform_bytes(material);
        let material_uniform_buffer =
            ctx.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Material Uniform Buffer"),
                    contents: &mat_bytes,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                });

        let active_tex = material.texture().unwrap_or(ctx.fallback_texture);
        let address_mode = material.desired_address_mode();
        let (view, sampler) =
            active_tex.ensure_gpu(ctx.device, ctx.queue, ctx.texture_format, address_mode);
        let bind_group = create_object_bind_group(
            ctx.device,
            ctx.object_bind_group_layout,
            &mesh_uniform_buffer,
            &material_uniform_buffer,
            &view,
            &sampler,
        );

        let fallback_slice = [InstanceRaw::default()];
        let contents = if initial_instances.is_empty() {
            bytemuck::cast_slice(&fallback_slice)
        } else {
            bytemuck::cast_slice(initial_instances)
        };
        let instance_buffer = ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Instance Buffer"),
                contents,
                usage: instance_usage,
            });

        Self {
            mesh_uniform_buffer,
            material_uniform_buffer,
            bind_group,
            bound_texture_id: active_tex.id(),
            bound_address_mode: address_mode,
            instance_buffer,
        }
    }

    fn sync_object_and_material(
        &mut self,
        ctx: &RenderContext<'_>,
        model: Mat4,
        material: &Material,
    ) {
        let mesh_uniform = MeshUniform {
            model: model.to_cols_array_2d(),
        };
        ctx.queue.write_buffer(
            &self.mesh_uniform_buffer,
            0,
            bytemuck::bytes_of(&mesh_uniform),
        );

        let mat_bytes = material_uniform_bytes(material);
        let mut rebuild_bind_group = false;
        if mat_bytes.len() as u64 > self.material_uniform_buffer.size() {
            self.material_uniform_buffer =
                ctx.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("Material Uniform Buffer"),
                        contents: &mat_bytes,
                        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    });
            rebuild_bind_group = true;
        } else {
            ctx.queue
                .write_buffer(&self.material_uniform_buffer, 0, &mat_bytes);
        }

        let active_tex = material.texture().unwrap_or(ctx.fallback_texture);
        let address_mode = material.desired_address_mode();
        if rebuild_bind_group
            || self.bound_texture_id != active_tex.id()
            || self.bound_address_mode != address_mode
        {
            let (view, sampler) =
                active_tex.ensure_gpu(ctx.device, ctx.queue, ctx.texture_format, address_mode);
            self.bind_group = create_object_bind_group(
                ctx.device,
                ctx.object_bind_group_layout,
                &self.mesh_uniform_buffer,
                &self.material_uniform_buffer,
                &view,
                &sampler,
            );
            self.bound_texture_id = active_tex.id();
            self.bound_address_mode = address_mode;
        }
    }
}

fn create_object_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    mesh_uniform_buffer: &wgpu::Buffer,
    material_uniform_buffer: &wgpu::Buffer,
    texture_view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Object Material BindGroup"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: mesh_uniform_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: material_uniform_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(texture_view),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

/// A standard single-instance 2D mesh (or line object when paired with `LineBasicMaterial`).
#[derive(Debug)]
pub struct Mesh {
    pub geometry: Geometry,
    pub material: Material,
    pub position: Vec3,
    pub rotation_z: f32,
    pub scale: Vec2,
    pub visible: bool,
    gpu: Mutex<Option<ObjectGpuState>>,
}

impl Clone for Mesh {
    fn clone(&self) -> Self {
        Self {
            geometry: self.geometry.clone(),
            material: self.material.clone(),
            position: self.position,
            rotation_z: self.rotation_z,
            scale: self.scale,
            visible: self.visible,
            // Cloned meshes get their own independent GPU buffers and BindGroup.
            gpu: Mutex::new(None),
        }
    }
}

impl Mesh {
    /// Creates a new `Mesh` with default transform (`position = 0`, `rotation_z = 0`, `scale = 1`, `visible = true`).
    pub fn new(geometry: impl Into<Geometry>, material: impl Into<Material>) -> Self {
        Self {
            geometry: geometry.into(),
            material: material.into(),
            position: Vec3::ZERO,
            rotation_z: 0.0,
            scale: Vec2::ONE,
            visible: true,
            gpu: Mutex::new(None),
        }
    }

    pub fn as_basic_material(&self) -> Option<&MeshBasicMaterial> {
        self.material.as_basic()
    }

    pub fn as_basic_material_mut(&mut self) -> Option<&mut MeshBasicMaterial> {
        self.material.as_basic_mut()
    }

    pub fn as_shader_material(&self) -> Option<&ShaderMaterial> {
        self.material.as_shader()
    }

    pub fn as_shader_material_mut(&mut self) -> Option<&mut ShaderMaterial> {
        self.material.as_shader_mut()
    }

    pub fn as_line_material(&self) -> Option<&LineBasicMaterial> {
        self.material.as_line()
    }

    pub fn as_line_material_mut(&mut self) -> Option<&mut LineBasicMaterial> {
        self.material.as_line_mut()
    }

    pub fn model_matrix(&self) -> Mat4 {
        compose_transform_2d(self.position, self.rotation_z, self.scale)
    }

    pub(crate) fn prepare_draw(
        &self,
        ctx: &RenderContext<'_>,
        parent_world: Mat4,
    ) -> Option<PreparedDraw> {
        if !self.visible {
            return None;
        }

        let (vertex_buffer, index_buffer, index_count, index_format) =
            self.geometry.ensure_gpu_buffers(ctx.device)?;
        let model = parent_world * self.model_matrix();

        let mut guard = self
            .gpu
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match guard.as_mut() {
            Some(state) => {
                state.sync_object_and_material(ctx, model, &self.material);
            }
            None => {
                let single_instance = [InstanceRaw::default()];
                *guard = Some(ObjectGpuState::new(
                    ctx,
                    model,
                    &self.material,
                    &single_instance,
                    wgpu::BufferUsages::VERTEX,
                ));
            }
        }
        let state = guard.as_ref()?;
        let (pipeline_kind, custom_shader) = pipeline_kind_and_shader(&self.material, index_format);

        Some(PreparedDraw {
            vertex_buffer,
            index_buffer,
            instance_buffer: state.instance_buffer.clone(),
            bind_group: state.bind_group.clone(),
            index_count,
            index_format,
            instance_count: 1,
            pipeline_kind,
            custom_shader,
        })
    }
}

/// An instanced 2D mesh supporting up to `max_count` independently transformed and tinted instances.
#[derive(Debug)]
pub struct InstancedMesh {
    pub geometry: Geometry,
    pub material: Material,
    pub position: Vec3,
    pub rotation_z: f32,
    pub scale: Vec2,
    pub visible: bool,
    pub count: u32,
    max_count: u32,
    instances: Vec<InstanceRaw>,
    dirty_range: Mutex<Option<(u32, u32)>>,
    gpu: Mutex<Option<ObjectGpuState>>,
}

impl Clone for InstancedMesh {
    fn clone(&self) -> Self {
        Self {
            geometry: self.geometry.clone(),
            material: self.material.clone(),
            position: self.position,
            rotation_z: self.rotation_z,
            scale: self.scale,
            visible: self.visible,
            count: self.count,
            max_count: self.max_count,
            instances: self.instances.clone(),
            dirty_range: Mutex::new(if self.max_count > 0 {
                Some((0, self.max_count))
            } else {
                None
            }),
            // Cloned meshes get their own independent GPU buffers and BindGroup.
            gpu: Mutex::new(None),
        }
    }
}

impl InstancedMesh {
    /// Creates an `InstancedMesh` capable of rendering up to `max_count` instances.
    ///
    /// `count` defaults to `max_count`, and every instance starts with an identity transform
    /// and white color `[1.0, 1.0, 1.0, 1.0]`.
    pub fn new(
        geometry: impl Into<Geometry>,
        material: impl Into<Material>,
        max_count: u32,
    ) -> Self {
        let instances = vec![InstanceRaw::default(); max_count as usize];
        Self {
            geometry: geometry.into(),
            material: material.into(),
            position: Vec3::ZERO,
            rotation_z: 0.0,
            scale: Vec2::ONE,
            visible: true,
            count: max_count,
            max_count,
            instances,
            dirty_range: Mutex::new(None),
            gpu: Mutex::new(None),
        }
    }

    pub fn as_basic_material(&self) -> Option<&MeshBasicMaterial> {
        self.material.as_basic()
    }

    pub fn as_basic_material_mut(&mut self) -> Option<&mut MeshBasicMaterial> {
        self.material.as_basic_mut()
    }

    pub fn as_shader_material(&self) -> Option<&ShaderMaterial> {
        self.material.as_shader()
    }

    pub fn as_shader_material_mut(&mut self) -> Option<&mut ShaderMaterial> {
        self.material.as_shader_mut()
    }

    pub fn as_line_material(&self) -> Option<&LineBasicMaterial> {
        self.material.as_line()
    }

    pub fn as_line_material_mut(&mut self) -> Option<&mut LineBasicMaterial> {
        self.material.as_line_mut()
    }

    pub fn max_count(&self) -> u32 {
        self.max_count
    }

    pub fn model_matrix(&self) -> Mat4 {
        compose_transform_2d(self.position, self.rotation_z, self.scale)
    }

    /// Sets the local position, Z-axis rotation (radians), and scale (negative values flip) of `index`.
    ///
    /// Out-of-bounds indices (`index >= max_count`) are ignored.
    pub fn set_transform_at(&mut self, index: u32, position: Vec3, rotation_z: f32, scale: Vec2) {
        let matrix = compose_transform_2d(position, rotation_z, scale);
        self.set_matrix_at(index, matrix);
    }

    /// Sets the raw 4x4 transform matrix of instance `index`.
    ///
    /// Out-of-bounds indices (`index >= max_count`) are ignored.
    pub fn set_matrix_at(&mut self, index: u32, matrix: Mat4) {
        if let Some(instance) = self.instances.get_mut(index as usize) {
            instance.model = matrix.to_cols_array_2d();
            self.mark_dirty(index);
        }
    }

    /// Sets the RGBA multiplier color of instance `index`.
    ///
    /// Out-of-bounds indices (`index >= max_count`) are ignored.
    pub fn set_color_at(&mut self, index: u32, color: [f32; 4]) {
        if let Some(instance) = self.instances.get_mut(index as usize) {
            instance.color = color;
            self.mark_dirty(index);
        }
    }

    /// Sets the custom `vec4<f32>` payload (e.g. `[pressure, tilt_x, tilt_y, seed]`) of instance `index`.
    ///
    /// Out-of-bounds indices (`index >= max_count`) are ignored.
    pub fn set_custom_at(&mut self, index: u32, data: [f32; 4]) {
        if let Some(instance) = self.instances.get_mut(index as usize) {
            instance.custom = data;
            self.mark_dirty(index);
        }
    }

    fn mark_dirty(&mut self, index: u32) {
        let guard = self.dirty_range.get_mut();
        let range = match guard {
            Ok(inner) => inner,
            Err(poisoned) => poisoned.into_inner(),
        };
        *range = match *range {
            Some((start, end)) => Some((start.min(index), end.max(index + 1))),
            None => Some((index, index + 1)),
        };
    }

    pub(crate) fn prepare_draw(
        &self,
        ctx: &RenderContext<'_>,
        parent_world: Mat4,
    ) -> Option<PreparedDraw> {
        let active_count = self.count.min(self.max_count);
        if !self.visible || active_count == 0 {
            return None;
        }

        let (vertex_buffer, index_buffer, index_count, index_format) =
            self.geometry.ensure_gpu_buffers(ctx.device)?;
        let model = parent_world * self.model_matrix();

        let mut gpu_guard = self
            .gpu
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut dirty_guard = self
            .dirty_range
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        match gpu_guard.as_mut() {
            Some(state) => {
                state.sync_object_and_material(ctx, model, &self.material);
                if let Some((start, end)) = dirty_guard.take() {
                    let start_idx = start as usize;
                    let end_idx = (end as usize).min(self.instances.len());
                    if start_idx < end_idx {
                        let byte_offset =
                            (start_idx * std::mem::size_of::<InstanceRaw>()) as wgpu::BufferAddress;
                        ctx.queue.write_buffer(
                            &state.instance_buffer,
                            byte_offset,
                            bytemuck::cast_slice(&self.instances[start_idx..end_idx]),
                        );
                    }
                }
            }
            None => {
                *gpu_guard = Some(ObjectGpuState::new(
                    ctx,
                    model,
                    &self.material,
                    &self.instances,
                    wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                ));
                *dirty_guard = None;
            }
        }

        let state = gpu_guard.as_ref()?;
        let (pipeline_kind, custom_shader) = pipeline_kind_and_shader(&self.material, index_format);

        Some(PreparedDraw {
            vertex_buffer,
            index_buffer,
            instance_buffer: state.instance_buffer.clone(),
            bind_group: state.bind_group.clone(),
            index_count,
            index_format,
            instance_count: active_count,
            pipeline_kind,
            custom_shader,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometries::PlaneGeometry;

    #[test]
    fn mesh_transform_supports_flip_and_rotation() {
        let mut mesh = Mesh::new(PlaneGeometry::new(10.0, 10.0), MeshBasicMaterial::new());
        mesh.position = Vec3::new(20.0, 30.0, 0.0);
        mesh.scale = Vec2::new(-1.0, 1.0);
        let p = mesh
            .model_matrix()
            .transform_point3(Vec3::new(5.0, 2.0, 0.0));
        assert!((p.x - 15.0).abs() < 1e-5);
        assert!((p.y - 32.0).abs() < 1e-5);
    }

    #[test]
    fn instanced_mesh_tracks_dirty_range_and_bounds() {
        let mut inst =
            InstancedMesh::new(PlaneGeometry::new(10.0, 10.0), MeshBasicMaterial::new(), 5);
        assert_eq!(inst.max_count(), 5);
        assert_eq!(inst.count, 5);

        inst.set_transform_at(2, Vec3::new(10.0, 0.0, 0.0), 0.0, Vec2::new(-1.0, 1.0));
        inst.set_color_at(4, [0.5, 0.25, 0.75, 1.0]);
        inst.set_custom_at(3, [0.8, 0.1, -0.2, 42.0]);
        // Out-of-bounds writes should be ignored without panicking or widening dirty range.
        inst.set_transform_at(99, Vec3::ZERO, 0.0, Vec2::ONE);
        inst.set_color_at(99, [0.0; 4]);
        inst.set_custom_at(99, [1.0; 4]);

        let dirty = *inst.dirty_range.lock().unwrap();
        assert_eq!(dirty, Some((2, 5)));
        assert_eq!(inst.instances[4].color, [0.5, 0.25, 0.75, 1.0]);
        assert_eq!(inst.instances[3].custom, [0.8, 0.1, -0.2, 42.0]);
    }
}
