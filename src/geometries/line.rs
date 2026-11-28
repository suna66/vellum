use std::sync::{Arc, Mutex};

use glam::{Vec2, Vec3};

use super::{GeometryGpuBuffers, Vertex};

#[derive(Debug)]
struct LineGeometryInner {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    gpu: Mutex<Option<GeometryGpuBuffers>>,
}

/// Geometry for rendering line primitives (`LineList` or `LineStrip`) with `LineBasicMaterial`.
#[derive(Clone, Debug)]
pub struct LineGeometry {
    inner: Arc<LineGeometryInner>,
}

impl LineGeometry {
    /// Creates line geometry from arbitrary vertices and `u32` indices.
    pub fn from_indexed(vertices: Vec<Vertex>, indices: Vec<u32>) -> Self {
        Self {
            inner: Arc::new(LineGeometryInner {
                vertices,
                indices,
                gpu: Mutex::new(None),
            }),
        }
    }

    /// Creates sequential line geometry from 3D points (works for both `LineStrip` polylines and `LineList` pairs).
    pub fn from_points(points: &[Vec3]) -> Self {
        let denom = (points.len().saturating_sub(1)).max(1) as f32;
        let vertices: Vec<Vertex> = points
            .iter()
            .enumerate()
            .map(|(i, p)| Vertex {
                position: [p.x, p.y, p.z],
                uv: [i as f32 / denom, 0.0],
            })
            .collect();
        let indices: Vec<u32> = (0..points.len() as u32).collect();
        Self::from_indexed(vertices, indices)
    }

    /// Creates sequential line geometry from 2D points (`z = 0.0`).
    pub fn from_points_2d(points: &[Vec2]) -> Self {
        let points_3d: Vec<Vec3> = points.iter().map(|p| Vec3::new(p.x, p.y, 0.0)).collect();
        Self::from_points(&points_3d)
    }

    /// Creates `LineList`-ready geometry from pairs of 2D endpoints.
    pub fn from_segments_2d(segments: &[(Vec2, Vec2)]) -> Self {
        let mut vertices = Vec::with_capacity(segments.len() * 2);
        let mut indices = Vec::with_capacity(segments.len() * 2);
        for (a, b) in segments {
            let base = vertices.len() as u32;
            vertices.push(Vertex {
                position: [a.x, a.y, 0.0],
                uv: [0.0, 0.0],
            });
            vertices.push(Vertex {
                position: [b.x, b.y, 0.0],
                uv: [1.0, 0.0],
            });
            indices.push(base);
            indices.push(base + 1);
        }
        Self::from_indexed(vertices, indices)
    }

    /// Creates a centered rectangle outline (`width x height`) using `LineList` indices `[0, 1, 1, 2, 2, 3, 3, 0]`.
    pub fn rect(width: f32, height: f32) -> Self {
        let hw = width * 0.5;
        let hh = height * 0.5;
        let vertices = vec![
            Vertex {
                position: [-hw, hh, 0.0],
                uv: [0.0, 0.0],
            },
            Vertex {
                position: [-hw, -hh, 0.0],
                uv: [0.0, 1.0],
            },
            Vertex {
                position: [hw, -hh, 0.0],
                uv: [1.0, 1.0],
            },
            Vertex {
                position: [hw, hh, 0.0],
                uv: [1.0, 0.0],
            },
        ];
        let indices = vec![0, 1, 1, 2, 2, 3, 3, 0];
        Self::from_indexed(vertices, indices)
    }

    /// Creates a closed rectangle outline (`width x height`) using 5 sequential vertices for `LineStrip`.
    pub fn rect_strip(width: f32, height: f32) -> Self {
        let hw = width * 0.5;
        let hh = height * 0.5;
        Self::from_points_2d(&[
            Vec2::new(-hw, hh),
            Vec2::new(-hw, -hh),
            Vec2::new(hw, -hh),
            Vec2::new(hw, hh),
            Vec2::new(-hw, hh),
        ])
    }

    /// Creates a centered circle outline using `LineList` indices.
    pub fn circle(radius: f32, segments: u32) -> Self {
        let segs = segments.max(3);
        let mut vertices = Vec::with_capacity(segs as usize);
        let mut indices = Vec::with_capacity(segs as usize * 2);
        for i in 0..segs {
            let angle = (i as f32 / segs as f32) * std::f32::consts::TAU;
            vertices.push(Vertex {
                position: [angle.cos() * radius, angle.sin() * radius, 0.0],
                uv: [i as f32 / segs as f32, 0.0],
            });
            indices.push(i);
            indices.push((i + 1) % segs);
        }
        Self::from_indexed(vertices, indices)
    }

    pub fn vertices(&self) -> &[Vertex] {
        &self.inner.vertices
    }

    pub fn indices(&self) -> &[u32] {
        &self.inner.indices
    }

    pub(crate) fn ensure_gpu_buffers(
        &self,
        device: &wgpu::Device,
    ) -> Option<(wgpu::Buffer, wgpu::Buffer)> {
        if self.inner.vertices.is_empty() || self.inner.indices.is_empty() {
            return None;
        }
        let mut guard = self
            .inner
            .gpu
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let buffers = guard.get_or_insert_with(|| {
            GeometryGpuBuffers::new(
                device,
                "LineGeometry Vertex Buffer",
                "LineGeometry Index Buffer",
                &self.inner.vertices,
                bytemuck::cast_slice(&self.inner.indices),
            )
        });
        Some((buffers.vertex_buffer.clone(), buffers.index_buffer.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_geometry_constructors_build_valid_buffers() {
        let rect = LineGeometry::rect(40.0, 20.0);
        assert_eq!(rect.vertices().len(), 4);
        assert_eq!(rect.indices(), &[0, 1, 1, 2, 2, 3, 3, 0]);

        let strip = LineGeometry::rect_strip(40.0, 20.0);
        assert_eq!(strip.vertices().len(), 5);
        assert_eq!(strip.indices(), &[0, 1, 2, 3, 4]);

        let circle = LineGeometry::circle(10.0, 8);
        assert_eq!(circle.vertices().len(), 8);
        assert_eq!(circle.indices().len(), 16);

        let segments = LineGeometry::from_segments_2d(&[(Vec2::ZERO, Vec2::X)]);
        assert_eq!(segments.vertices().len(), 2);
        assert_eq!(segments.indices(), &[0, 1]);
    }
}
