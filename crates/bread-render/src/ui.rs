//! Minimal 2D UI overlay: solid rectangles in normalized screen space.
//!
//! The first playable HUD uses this for the crosshair, hotbar and touch-action
//! markers. Coordinates are top-left origin, 0..1 across the screen. No
//! textures, no text; a future HUD can replace this without touching world
//! rendering. BREAD-defined presentation, not a Bedrock parity claim.

use bytemuck::{Pod, Zeroable};

/// One screen-space rectangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiRect {
    pub min: [f32; 2],
    pub max: [f32; 2],
    /// Straight (non-premultiplied) RGBA.
    pub color: [f32; 4],
}

/// CPU overlay contents.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiOverlay {
    rects: Vec<UiRect>,
}

impl UiOverlay {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.rects.clear();
    }

    pub fn push(&mut self, rect: UiRect) {
        self.rects.push(rect);
    }

    pub fn rect(&mut self, min: [f32; 2], max: [f32; 2], color: [f32; 4]) {
        self.rects.push(UiRect { min, max, color });
    }

    pub fn len(&self) -> usize {
        self.rects.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }

    pub fn rects(&self) -> &[UiRect] {
        &self.rects
    }

    /// Expand to vertices/indices; two triangles per rectangle.
    pub fn vertices(&self) -> (Vec<UiVertex>, Vec<u32>) {
        let mut vertices = Vec::with_capacity(self.rects.len() * 4);
        let mut indices = Vec::with_capacity(self.rects.len() * 6);
        for (i, rect) in self.rects.iter().enumerate() {
            let base = (i * 4) as u32;
            for (x, y) in [
                (rect.min[0], rect.min[1]),
                (rect.max[0], rect.min[1]),
                (rect.max[0], rect.max[1]),
                (rect.min[0], rect.max[1]),
            ] {
                vertices.push(UiVertex {
                    position: [x, y],
                    color: rect.color,
                });
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        (vertices, indices)
    }
}

/// GPU vertex for the UI pipeline.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct UiVertex {
    pub position: [f32; 2],
    pub color: [f32; 4],
}

const UI_ATTRS: [wgpu::VertexAttribute; 2] =
    wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x4];

pub fn vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<UiVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &UI_ATTRS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangles_expand_to_quads_deterministically() {
        let mut overlay = UiOverlay::new();
        overlay.rect([0.0, 0.0], [0.1, 0.1], [1.0, 0.0, 0.0, 1.0]);
        overlay.rect([0.5, 0.5], [1.0, 1.0], [0.0, 1.0, 0.0, 0.5]);
        assert_eq!(overlay.len(), 2);
        let (v, i) = overlay.vertices();
        assert_eq!(v.len(), 8);
        assert_eq!(i, vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7]);
        assert_eq!(v[0].position, [0.0, 0.0]);
        assert_eq!(v[2].position, [0.1, 0.1]);
        assert_eq!(v[6].color, [0.0, 1.0, 0.0, 0.5]);
        let (v2, i2) = overlay.vertices();
        assert_eq!((v, i), (v2, i2));
    }

    #[test]
    fn clear_empties_the_overlay() {
        let mut overlay = UiOverlay::new();
        overlay.rect([0.0; 2], [1.0; 2], [1.0; 4]);
        overlay.clear();
        assert!(overlay.is_empty());
        assert!(overlay.vertices().0.is_empty());
    }

    #[test]
    fn vertex_layout_matches_vertex_size() {
        let layout = vertex_layout();
        assert_eq!(layout.array_stride, std::mem::size_of::<UiVertex>() as u64);
        assert_eq!(layout.attributes.len(), 2);
    }
}
