//! Vertex layout and CPU-side mesh representation.
//!
//! One `Vertex` layout serves every material/geometry variant so pipelines
//! can share it: `position` (xyz, float32×3) at location 0, `uv`
//! (float32×2) at location 1, and `tint` (RGBA8 normalized) at location 2.
//! Normals arrive with the lighting work as a layout revision — not
//! sprinkled in now.

/// One vertex: position, atlas UV, and the biome tint colour (RGBA8).
///
/// The tint is applied per face by the mesher (biome colour data lives in the
/// resource layer and is multiplied into the albedo by the shader). Faces
/// without a biome tint use white (no multiplication).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub uv: [f32; 2],
    pub tint: [u8; 4],
    /// Baked block-light in `.x` (0–255); 255 = fully lit.
    pub light: [u8; 4],
}

/// Vertex buffer layout matching [`Vertex`].
pub fn vertex_buffer_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: [wgpu::VertexAttribute; 4] = [
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x3,
            offset: 0,
            shader_location: 0,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x2,
            offset: 12,
            shader_location: 1,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Unorm8x4,
            offset: 20,
            shader_location: 2,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Unorm8x4,
            offset: 24,
            shader_location: 3,
        },
    ];
    wgpu::VertexBufferLayout {
        array_stride: 28,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertex_layout_is_packed_and_stable() {
        assert_eq!(size_of::<Vertex>(), 28, "no hidden padding");
        assert_eq!(std::mem::offset_of!(Vertex, uv), 12);
        assert_eq!(std::mem::offset_of!(Vertex, tint), 20);
        assert_eq!(std::mem::offset_of!(Vertex, light), 24);
        let layout = vertex_buffer_layout();
        assert_eq!(layout.array_stride, 28);
        assert_eq!(layout.attributes.len(), 4);
        assert_eq!(layout.attributes[2].offset, 20);
        assert_eq!(layout.attributes[2].shader_location, 2);
        assert_eq!(layout.attributes[3].offset, 24);
        assert_eq!(layout.attributes[3].shader_location, 3);
    }
}
