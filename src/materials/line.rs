use super::{BlendMode, LineTopology, MaterialUniform};

/// Material for rendering line primitives (`LineList` / `LineStrip`) such as selection frames,
/// guide lines, vector paths, and debug hitboxes.
#[derive(Clone, Debug)]
pub struct LineBasicMaterial {
    pub color: [f32; 4],
    pub opacity: f32,
    pub blending: BlendMode,
    pub topology: LineTopology,
}

impl Default for LineBasicMaterial {
    fn default() -> Self {
        Self {
            color: [1.0, 1.0, 1.0, 1.0],
            opacity: 1.0,
            blending: BlendMode::Normal,
            topology: LineTopology::LineList,
        }
    }
}

impl LineBasicMaterial {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_color(mut self, color: [f32; 4]) -> Self {
        self.color = color;
        self
    }

    pub fn with_opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }

    pub fn with_blending(mut self, blending: BlendMode) -> Self {
        self.blending = blending;
        self
    }

    pub fn with_topology(mut self, topology: LineTopology) -> Self {
        self.topology = topology;
        self
    }

    pub(crate) fn to_uniform(&self) -> MaterialUniform {
        MaterialUniform {
            color: self.color,
            opacity_and_pad: [self.opacity, 0.0, 0.0, 0.0],
            uv_transform: [0.0, 0.0, 1.0, 1.0],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_basic_material_defaults_and_builders() {
        let line = LineBasicMaterial::new()
            .with_color([0.0, 1.0, 0.5, 1.0])
            .with_opacity(0.75)
            .with_topology(LineTopology::LineStrip);

        assert_eq!(line.color, [0.0, 1.0, 0.5, 1.0]);
        assert_eq!(line.opacity, 0.75);
        assert_eq!(line.topology, LineTopology::LineStrip);
    }
}
