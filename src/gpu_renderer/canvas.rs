//! The engine's batched screen-space pipeline. UI controls, glyphs, images and
//! gizmos use the same frame graph, texture cache and submission as game draws.
use super::*;
use crate::renderer::CanvasVertex;
pub(super) struct CanvasBatch {
    pub texture: TextureKey,
    pub vertices: Vec<CanvasVertex>,
    pub logical: [u32; 2],
}
pub(super) const VERTEX: &str = r#"#version 450
layout(location=0) in vec4 position;
layout(location=1) in vec4 color;
layout(location=2) in vec2 uv;
layout(location=3) in vec4 clip;
layout(location=4) in vec4 shape;
layout(location=5) in vec4 line;
layout(location=0) out vec4 v_color;
layout(location=1) out vec2 v_uv;
layout(location=2) out vec2 v_screen;
layout(location=3) flat out vec4 v_clip;
layout(location=4) flat out vec4 v_shape;
layout(location=5) flat out vec4 v_line;
void main() {
    gl_Position=vec4(position.xy,0.0,1.0);
    v_screen=position.zw;v_color=color;v_uv=uv;v_clip=clip;v_shape=shape;v_line=line;
}
"#;
pub(super) const FRAGMENT: &str = r#"#version 450
layout(binding=0) uniform texture2D Texture;
layout(binding=1) uniform sampler TextureSampler;
layout(location=0) in vec4 color;
layout(location=1) in vec2 uv;
layout(location=2) in vec2 screen;
layout(location=3) flat in vec4 clip;
layout(location=4) flat in vec4 shape;
layout(location=5) flat in vec4 line;
layout(location=0) out vec4 f_color;
void main() {
    if(screen.x<clip.x || screen.y<clip.y || screen.x>=clip.z || screen.y>=clip.w) discard;
    float coverage=1.0;vec4 sampled=vec4(1.0);
    if(shape.w < -0.5 && shape.w > -1.5) {
        sampled=texture(sampler2D(Texture,TextureSampler),uv);
    } else if(shape.w>=0.0) {
        vec2 p=shape.w>0.5 && shape.w<1.5 ? uv*(shape.xy+vec2(2.0))-vec2(1.0) : uv*shape.xy;
        if(shape.w>2.5) {
            vec2 ab=line.zw-line.xy;
            float t=clamp(dot(p-line.xy,ab)/max(dot(ab,ab),0.000001),0.0,1.0);
            coverage=clamp(1.0-length(p-line.xy-ab*t),0.0,1.0);
        } else if(shape.w>1.5) {
            coverage=clamp(shape.z+0.5-length(p-shape.xy*0.5),0.0,1.0);
        } else {
            float radius=min(shape.z,min(shape.x,shape.y)*0.5);
            vec2 q=abs(p-shape.xy*0.5)-(shape.xy*0.5-vec2(radius));
            float distance=length(max(q,vec2(0.0)))+min(max(q.x,q.y),0.0)-radius;
            coverage=shape.w>0.5 ? clamp(1.0-abs(distance),0.0,1.0) : clamp(0.5-distance,0.0,1.0);
        }
    }
    f_color=vec4(pow(max(color.rgb*sampled.rgb,vec3(0.0)),vec3(2.2)),color.a*sampled.a*coverage);
}
"#;
impl VulkanPresenter {
    fn canvas_pipeline(
        &mut self,
        width: u32,
        height: u32,
    ) -> Result<Arc<GraphicsPipeline>, String> {
        if let Some(pipeline) = &self.canvas_pipeline {
            return Ok(pipeline.clone());
        }
        let mut input = VertexInputState::new().binding(
            0,
            VertexInputBindingDescription {
                stride: std::mem::size_of::<CanvasVertex>() as u32,
                input_rate: VertexInputRate::Vertex,
            },
        );
        for (location, format, offset) in [
            (
                0,
                Format::R32G32B32A32_SFLOAT,
                std::mem::offset_of!(CanvasVertex, position),
            ),
            (
                1,
                Format::R32G32B32A32_SFLOAT,
                std::mem::offset_of!(CanvasVertex, color),
            ),
            (
                2,
                Format::R32G32_SFLOAT,
                std::mem::offset_of!(CanvasVertex, uv),
            ),
            (
                3,
                Format::R32G32B32A32_SFLOAT,
                std::mem::offset_of!(CanvasVertex, clip),
            ),
            (
                4,
                Format::R32G32B32A32_SFLOAT,
                std::mem::offset_of!(CanvasVertex, shape),
            ),
            (
                5,
                Format::R32G32B32A32_SFLOAT,
                std::mem::offset_of!(CanvasVertex, line),
            ),
        ] {
            input = input.attribute(
                location,
                VertexInputAttributeDescription {
                    binding: 0,
                    format,
                    offset: offset as u32,
                },
            );
        }
        let pipeline = Self::create_pipeline_with_sources_and_state(
            self.device.clone(),
            self.render_pass.clone(),
            width,
            height,
            self.msaa_samples,
            BuiltinShader::CanvasVertex.into(),
            BuiltinShader::CanvasFragment.into(),
            Some(Self::source_over_blend()),
            input,
            RasterizationState::default(),
            DepthMode::Disabled,
        )?;
        self.canvas_pipeline = Some(pipeline.clone());
        Ok(pipeline)
    }
    pub(super) fn record_canvas_batch(
        &mut self,
        builder: &mut AutoCommandBufferBuilder<PrimaryAutoCommandBuffer>,
        mut batch: CanvasBatch,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        if batch.vertices.is_empty() {
            return Ok(());
        }
        let logical = batch.logical;
        for vertex in &mut batch.vertices {
            vertex.position[0] = vertex.position[0] / logical[0].max(1) as f32 * 2.0 - 1.0;
            vertex.position[1] = 1.0 - vertex.position[1] / logical[1].max(1) as f32 * 2.0;
        }
        let count = batch.vertices.len() as u32;
        let vertices = Buffer::from_iter(
            self.memory_allocator.clone(),
            BufferCreateInfo {
                usage: BufferUsage::VERTEX_BUFFER,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_HOST
                    | MemoryTypeFilter::HOST_SEQUENTIAL_WRITE,
                ..Default::default()
            },
            batch.vertices,
        )
        .map_err(|error| error.to_string())?;
        let pipeline = self.canvas_pipeline(width, height)?;
        let cached = self
            .texture_cache
            .get(&batch.texture)
            .ok_or("canvas texture unavailable")?;
        let descriptor = PersistentDescriptorSet::new(
            &self.descriptor_set_allocator,
            pipeline.layout().set_layouts()[0].clone(),
            [
                WriteDescriptorSet::image_view(0, cached.view.clone()),
                WriteDescriptorSet::sampler(1, self.nearest_sampler.clone()),
            ],
            [],
        )
        .map_err(|error| error.to_string())?;
        builder
            .bind_pipeline_graphics(pipeline.clone())
            .map_err(|error| error.to_string())?
            .bind_descriptor_sets(
                PipelineBindPoint::Graphics,
                pipeline.layout().clone(),
                0,
                descriptor,
            )
            .map_err(|error| error.to_string())?
            .bind_vertex_buffers(0, vertices)
            .map_err(|error| error.to_string())?
            .draw(count, 1, 0, 0)
            .map_err(|error| error.to_string())?;
        Ok(())
    }
}

#[cfg(all(test, feature = "shader-compiler"))]
mod tests {
    use super::*;
    use naga::{
        front::glsl,
        valid::{Capabilities, ValidationFlags, Validator},
    };

    #[test]
    fn engine_canvas_shaders_parse_and_validate() {
        for (stage, source) in [
            (naga::ShaderStage::Vertex, VERTEX),
            (naga::ShaderStage::Fragment, FRAGMENT),
        ] {
            let module = glsl::Frontend::default()
                .parse(&glsl::Options::from(stage), source)
                .expect("canvas GLSL");
            Validator::new(ValidationFlags::all(), Capabilities::all())
                .validate(&module)
                .expect("canvas shader interface");
        }
    }
}
