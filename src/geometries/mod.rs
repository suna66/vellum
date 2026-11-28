pub mod line;
pub mod plane;

pub use line::LineGeometry;
pub use plane::PlaneGeometry;

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

/// A single vertex of a 2D mesh or line geometry.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub uv: [f32; 2],
}

impl Vertex {
    const ATTRS: [wgpu::VertexAttribute; 2] =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2];

    /// Vertex buffer layout for `VertexStepMode::Vertex`.
    pub const LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<Vertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &Self::ATTRS,
    };
}

#[derive(Debug)]
pub(crate) struct GeometryGpuBuffers {
    pub vertex_buffer: wgpu::Buffer,
    pub index_buffer: wgpu::Buffer,
}

impl GeometryGpuBuffers {
    pub(crate) fn new(
        device: &wgpu::Device,
        vertex_label: &str,
        index_label: &str,
        vertices: &[Vertex],
        indices_bytes: &[u8],
    ) -> Self {
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(vertex_label),
            contents: bytemuck::cast_slice(vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(index_label),
            contents: indices_bytes,
            usage: wgpu::BufferUsages::INDEX,
        });
        Self {
            vertex_buffer,
            index_buffer,
        }
    }
}

/// Supported geometry types that can be attached to `Mesh` or `InstancedMesh`.
#[derive(Clone, Debug)]
pub enum Geometry {
    Plane(PlaneGeometry),
    Line(LineGeometry),
}

impl From<PlaneGeometry> for Geometry {
    fn from(plane: PlaneGeometry) -> Self {
        Self::Plane(plane)
    }
}

impl From<LineGeometry> for Geometry {
    fn from(line: LineGeometry) -> Self {
        Self::Line(line)
    }
}

impl Geometry {
    pub(crate) fn ensure_gpu_buffers(
        &self,
        device: &wgpu::Device,
    ) -> Option<(wgpu::Buffer, wgpu::Buffer, u32, wgpu::IndexFormat)> {
        match self {
            Self::Plane(plane) => {
                let (vb, ib) = plane.ensure_gpu_buffers(device);
                Some((
                    vb,
                    ib,
                    plane.indices().len() as u32,
                    wgpu::IndexFormat::Uint16,
                ))
            }
            Self::Line(line) => {
                let (vb, ib) = line.ensure_gpu_buffers(device)?;
                Some((
                    vb,
                    ib,
                    line.indices().len() as u32,
                    wgpu::IndexFormat::Uint32,
                ))
            }
        }
    }
}
