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

/// One atlas-sampled icon in normalized screen space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiIcon {
    pub min: [f32; 2],
    pub max: [f32; 2],
    /// `u0, v0, u1, v1` in atlas UV space.
    pub uv: [f32; 4],
    pub color: [f32; 4],
}

/// CPU overlay contents.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiOverlay {
    rects: Vec<UiRect>,
    icons: Vec<UiIcon>,
}

impl UiOverlay {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add an atlas-sampled icon.
    pub fn icon(&mut self, min: [f32; 2], max: [f32; 2], uv: [f32; 4], color: [f32; 4]) {
        self.icons.push(UiIcon {
            min,
            max,
            uv,
            color,
        });
    }

    pub fn clear(&mut self) {
        self.rects.clear();
        self.icons.clear();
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
        self.rects.is_empty() && self.icons.is_empty()
    }

    pub fn rects(&self) -> &[UiRect] {
        &self.rects
    }

    pub fn icons(&self) -> &[UiIcon] {
        &self.icons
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

    /// Expand icons to textured vertices/indices.
    pub fn icon_vertices(&self) -> (Vec<UiIconVertex>, Vec<u32>) {
        let mut vertices = Vec::with_capacity(self.icons.len() * 4);
        let mut indices = Vec::with_capacity(self.icons.len() * 6);
        for (i, icon) in self.icons.iter().enumerate() {
            let base = (i * 4) as u32;
            for (x, y, u, v) in [
                (icon.min[0], icon.min[1], icon.uv[0], icon.uv[1]),
                (icon.max[0], icon.min[1], icon.uv[2], icon.uv[1]),
                (icon.max[0], icon.max[1], icon.uv[2], icon.uv[3]),
                (icon.min[0], icon.max[1], icon.uv[0], icon.uv[3]),
            ] {
                vertices.push(UiIconVertex {
                    position: [x, y],
                    uv: [u, v],
                    color: icon.color,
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

/// GPU vertex for the textured UI icon pipeline.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct UiIconVertex {
    pub position: [f32; 2],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

const UI_ICON_ATTRS: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4];

pub fn icon_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<UiIconVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &UI_ICON_ATTRS,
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
    fn icons_expand_with_uvs_and_clear_with_the_overlay() {
        let mut overlay = UiOverlay::new();
        overlay.icon([0.0, 0.0], [0.1, 0.1], [0.2, 0.3, 0.4, 0.5], [1.0; 4]);
        let (v, i) = overlay.icon_vertices();
        assert_eq!(v.len(), 4);
        assert_eq!(i, vec![0, 1, 2, 0, 2, 3]);
        assert_eq!(v[0].uv, [0.2, 0.3]);
        assert_eq!(v[2].uv, [0.4, 0.5]);
        overlay.clear();
        assert!(overlay.is_empty());
        assert!(overlay.icon_vertices().0.is_empty());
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
