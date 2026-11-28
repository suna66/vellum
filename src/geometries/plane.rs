use std::sync::{Arc, Mutex};

use super::{GeometryGpuBuffers, Vertex};

#[derive(Debug)]
struct PlaneGeometryInner {
    width: f32,
    height: f32,
    vertices: [Vertex; 4],
    indices: [u16; 6],
    gpu: Mutex<Option<GeometryGpuBuffers>>,
}

/// A 4-vertex, 6-index rectangular quad centered at `(0, 0, 0)` with UV coordinates in `0.0..=1.0`.
#[derive(Clone, Debug)]
pub struct PlaneGeometry {
    inner: Arc<PlaneGeometryInner>,
}

impl PlaneGeometry {
    /// Creates a centered quad of size `width x height`.
    pub fn new(width: f32, height: f32) -> Self {
        let hw = width * 0.5;
        let hh = height * 0.5;
        let vertices = [
            // Top-left
            Vertex {
                position: [-hw, hh, 0.0],
                uv: [0.0, 0.0],
            },
            // Bottom-left
            Vertex {
                position: [-hw, -hh, 0.0],
                uv: [0.0, 1.0],
            },
            // Bottom-right
            Vertex {
                position: [hw, -hh, 0.0],
                uv: [1.0, 1.0],
            },
            // Top-right
            Vertex {
                position: [hw, hh, 0.0],
                uv: [1.0, 0.0],
            },
        ];
        let indices = [0, 1, 2, 0, 2, 3];

        Self {
            inner: Arc::new(PlaneGeometryInner {
                width,
                height,
                vertices,
                indices,
                gpu: Mutex::new(None),
            }),
        }
    }

    pub fn width(&self) -> f32 {
        self.inner.width
    }

    pub fn height(&self) -> f32 {
        self.inner.height
    }

    pub fn vertices(&self) -> &[Vertex; 4] {
        &self.inner.vertices
    }

    pub fn indices(&self) -> &[u16; 6] {
        &self.inner.indices
    }

    pub(crate) fn ensure_gpu_buffers(&self, device: &wgpu::Device) -> (wgpu::Buffer, wgpu::Buffer) {
        let mut guard = self
            .inner
            .gpu
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let buffers = guard.get_or_insert_with(|| {
            GeometryGpuBuffers::new(
                device,
                "PlaneGeometry Vertex Buffer",
                "PlaneGeometry Index Buffer",
                &self.inner.vertices,
                bytemuck::cast_slice(&self.inner.indices),
            )
        });
        (buffers.vertex_buffer.clone(), buffers.index_buffer.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plane_geometry_centered_with_valid_uvs() {
        let plane = PlaneGeometry::new(100.0, 50.0);
        assert_eq!(plane.width(), 100.0);
        assert_eq!(plane.height(), 50.0);
        assert_eq!(plane.vertices().len(), 4);
        assert_eq!(plane.indices(), &[0, 1, 2, 0, 2, 3]);

        assert_eq!(plane.vertices()[0].position, [-50.0, 25.0, 0.0]);
        assert_eq!(plane.vertices()[0].uv, [0.0, 0.0]);
        assert_eq!(plane.vertices()[2].position, [50.0, -25.0, 0.0]);
        assert_eq!(plane.vertices()[2].uv, [1.0, 1.0]);
    }
}
