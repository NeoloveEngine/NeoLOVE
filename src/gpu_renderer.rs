use crate::assets::{CubemapHandle, ImageHandle};
use crate::platform::{Antialiasing, Color, SharedPlatformState, lock_platform_state};
use crate::renderer::{self, DrawCommand, Rect, SharedRenderState, TextureFilter, Vec2};
use bytemuck::{Pod, Zeroable};
use image::RgbaImage;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use vulkano::buffer::{Buffer, BufferContents, BufferCreateInfo, BufferUsage, Subbuffer};
use vulkano::command_buffer::allocator::StandardCommandBufferAllocator;
use vulkano::command_buffer::{
    AutoCommandBufferBuilder, BufferImageCopy, CommandBufferUsage, CopyBufferInfo,
    CopyBufferToImageInfo, CopyImageToBufferInfo, PrimaryAutoCommandBuffer, RenderPassBeginInfo, SubpassBeginInfo, SubpassContents,
    SubpassEndInfo,
};
use vulkano::descriptor_set::allocator::StandardDescriptorSetAllocator;
use vulkano::descriptor_set::{PersistentDescriptorSet, WriteDescriptorSet};
use vulkano::device::{Device, Queue};
use vulkano::format::{ClearValue, Format, FormatFeatures};
use vulkano::image::sampler::{Filter, Sampler, SamplerAddressMode, SamplerCreateInfo};
use vulkano::image::view::{ImageView, ImageViewCreateInfo, ImageViewType};
use vulkano::image::{
    Image, ImageAspects, ImageCreateFlags, ImageCreateInfo, ImageLayout, ImageSubresourceLayers,
    ImageUsage, SampleCount,
    SampleCounts,
};
use vulkano::memory::allocator::{AllocationCreateInfo, MemoryTypeFilter, StandardMemoryAllocator};
use vulkano::pipeline::graphics::color_blend::{
    AttachmentBlend, ColorBlendAttachmentState, ColorBlendState, ColorComponents,
};
use vulkano::pipeline::graphics::depth_stencil::{CompareOp, DepthState, DepthStencilState};
use vulkano::pipeline::graphics::input_assembly::{InputAssemblyState, PrimitiveTopology};
use vulkano::pipeline::graphics::multisample::MultisampleState;
use vulkano::pipeline::graphics::rasterization::{CullMode, FrontFace, RasterizationState};
use vulkano::pipeline::graphics::subpass::PipelineSubpassType;
use vulkano::pipeline::graphics::vertex_input::{
    Vertex, VertexInputAttributeDescription, VertexInputBindingDescription, VertexInputRate,
    VertexInputState,
};
use vulkano::pipeline::graphics::viewport::{Viewport, ViewportState};
use vulkano::pipeline::layout::PipelineDescriptorSetLayoutCreateInfo;
use vulkano::pipeline::{
    DynamicState, GraphicsPipeline, Pipeline, PipelineBindPoint, PipelineLayout,
    PipelineShaderStageCreateInfo,
};
use vulkano::render_pass::{Framebuffer, FramebufferCreateInfo, RenderPass, Subpass};
use vulkano::shader::{ShaderModule, ShaderModuleCreateInfo};
use vulkano::swapchain::{
    self, PresentMode, Surface, Swapchain, SwapchainCreateInfo, SwapchainPresentInfo,
};
use vulkano::sync::{self, GpuFuture, future::FenceSignalFuture};
use vulkano::{Validated, VulkanError};
use vulkano::{Version, VulkanLibrary, single_pass_renderpass};
use winit::event_loop::EventLoop;
use winit::window::Window;

const BUILTIN_VERTEX_SHADER: &str = r#"#version 450
layout(location = 0) in vec4 position;
layout(location = 1) in vec4 color;
layout(location = 2) in vec2 uv;

layout(location = 0) out vec4 v_color;
layout(location = 1) out vec2 v_uv;

void main() {
    gl_Position = position;
    v_color = color;
    v_uv = uv;
}
"#;

// For custom shaders that read the surface they are on.
const SURFACE_VERTEX_SHADER: &str = r#"#version 450
layout(location = 0) in vec4 position;
layout(location = 1) in vec4 color;
layout(location = 2) in vec2 uv;
layout(location = 3) in vec3 surface_position;
layout(location = 4) in vec3 surface_normal;
layout(location = 5) in vec3 surface_view;
layout(location = 6) in vec4 surface_base;

layout(location = 0) out vec4 v_color;
layout(location = 1) out vec2 v_uv;
layout(location = 2) out vec3 v_position;
layout(location = 3) out vec3 v_normal;
layout(location = 4) out vec3 v_view;
layout(location = 5) out vec4 v_base;

void main() {
    gl_Position = position;
    v_color = color;
    v_uv = uv;
    v_position = surface_position;
    v_normal = surface_normal;
    v_view = surface_view;
    v_base = surface_base;
}
"#;

// Pairs only with `BUILTIN_FRAGMENT_SHADER`: vulkano requires the stage
// interfaces to match exactly, so other fragment shaders (light composite,
// custom user shaders) keep `BUILTIN_VERTEX_SHADER` without this varying.
const SPRITE_VERTEX_SHADER: &str = r#"#version 450
layout(location = 0) in vec4 position;
layout(location = 1) in vec4 color;
layout(location = 2) in vec2 uv;
layout(location = 3) in float texel_aa;

layout(location = 0) out vec4 v_color;
layout(location = 1) out vec2 v_uv;
layout(location = 2) flat out float v_texel_aa;

void main() {
    gl_Position = position;
    v_color = color;
    v_uv = uv;
    v_texel_aa = texel_aa;
}
"#;

/// The fragment shader of 2D shapes, sprites and texts, with `$output` writing
/// the colour from `sampled`, `color` and `coverage`.
macro_rules! sprite_fragment_shader {
    ($output:literal) => {
        concat!(r#"#version 450
layout(binding = 0) uniform texture2D Texture;
layout(binding = 1) uniform sampler TextureSampler;

layout(location = 0) in vec4 color;
layout(location = 1) in vec2 uv;
layout(location = 2) flat in float texel_aa;
layout(location = 0) out vec4 f_color;

void main() {
    // Sharp bilinear: hold each texel's colour and blend only within one
    // screen pixel of a texel boundary. Derivatives are taken before the
    // branch so they stay defined.
    vec2 size = vec2(textureSize(sampler2D(Texture, TextureSampler), 0));
    vec2 texel = uv * size;
    vec2 texel_width = max(fwidth(texel), vec2(1e-5));
    vec2 sample_uv = uv;
    float coverage = 1.0;
    if (texel_aa > 1.5) {
        // A circle: uv runs from its centre, with the edge one away.
        sample_uv = vec2(0.5);
        float pixel = max(length(vec2(dFdx(uv.x), dFdy(uv.x))), 1e-6);
        float inside = (1.0 - length(uv)) / pixel;
        coverage = texel_aa > 3.5 ? 1.0 : texel_aa > 2.5
            ? step(0.0, inside)
            : clamp(inside + 0.5, 0.0, 1.0) * min(1.0, 3.14159265 / (pixel * pixel));
    } else if (texel_aa > 0.5) {
        vec2 seam = floor(texel + 0.5);
        sample_uv = (seam + clamp((texel - seam) / texel_width, -0.5, 0.5)) / size;
    }
    vec4 sampled = texture(sampler2D(Texture, TextureSampler), sample_uv);
    if (texel_aa > 1.5) {
        // Shapes have no texture, whatever texture their batch has.
        sampled = vec4(1.0);
    }
"#, $output, "}\n")
    };
}

const BUILTIN_FRAGMENT_SHADER: &str = sprite_fragment_shader!(
    r#"    vec3 linear_sample = pow(max(sampled.rgb, vec3(0.0)), vec3(2.2));
    vec3 linear_tint = pow(max(color.rgb, vec3(0.0)), vec3(2.2));
    f_color = vec4(linear_sample * linear_tint, sampled.a * color.a * coverage);
"#
);

/// Draws in display colours, as they are authored, which is how a HUD and 2D
/// scenes with post-processing blend.
const DISPLAY_FRAGMENT_SHADER: &str = sprite_fragment_shader!(
    r#"    f_color = vec4(sampled.rgb * color.rgb, sampled.a * color.a * coverage);
"#
);

// Light maps store linear multipliers, unlike ordinary authored RGBA images.
// Decoding them as sRGB would make the multiply composite far too dark.
const LIGHT_COMPOSITE_FRAGMENT_SHADER: &str = r#"#version 450
layout(binding = 0) uniform texture2D Texture;
layout(binding = 1) uniform sampler TextureSampler;

layout(location = 0) in vec4 color;
layout(location = 1) in vec2 uv;
layout(location = 0) out vec4 f_color;

void main() {
    f_color = texture(sampler2D(Texture, TextureSampler), uv) * color;
}
"#;

const HDR_SCENE_FORMAT: Format = Format::R16G16B16A16_SFLOAT;

const TONEMAP_FRAGMENT_SHADER: &str = r#"#version 450
layout(binding = 0) uniform texture2D HdrScene;
layout(binding = 1) uniform sampler HdrSampler;
layout(binding = 2) uniform TonemapUniforms {
    vec4 settings;
    vec4 alpha_settings;
    // Screen effects from the post-process stack (see NativeScreenEffects):
    // x, y logical frame size; z colour-effect count; w 1 when Pixelate
    // comes before chromatic aberration in the stack.
    vec4 effect_info;
    // x Pixelate block (logical px, 0 off); y, z chromatic offset (px).
    vec4 effect_uv;
    // Colour effects in stack order: (kind, a, b, c).
    vec4 effects[8];
};
layout(binding = 3) uniform texture2D BloomScene;
layout(binding = 4) uniform sampler BloomSampler;
layout(binding = 5) uniform texture2D HudScene;

layout(location = 0) in vec4 color;
layout(location = 1) in vec2 uv;
layout(location = 0) out vec4 f_color;

vec2 pixelated(vec2 p) {
    float block = effect_uv.x;
    if (block <= 1.0) return p;
    // The block's top-left pixel, like the CPU stack.
    return floor(p / block) * block + vec2(0.5);
}

vec2 sample_uv(vec2 p, vec2 offset) {
    vec2 size = max(effect_info.xy, vec2(1.0));
    vec2 q = effect_info.w > 0.5 ? pixelated(p + offset) : pixelated(p) + offset;
    return clamp(q, vec2(0.5), size - vec2(0.5)) / size;
}

float luma(vec3 c) { return dot(c, vec3(0.2126, 0.7152, 0.0722)); }

// These three match `post_process::tonemap`.
vec3 hable(vec3 x) {
    return (x * (0.15 * x + 0.05) + 0.004) / (x * (0.15 * x + 0.5) + 0.06) - 0.02 / 0.3;
}

vec3 agx(vec3 value) {
    vec3 x = vec3(
        dot(value, vec3(0.84247906, 0.0784336, 0.079223745)),
        dot(value, vec3(0.04232824, 0.8784686, 0.07916613)),
        dot(value, vec3(0.042375655, 0.0784336, 0.87914297))
    );
    x = clamp((log2(max(x, vec3(1e-10))) + 12.47393) / 16.5, 0.0, 1.0);
    vec3 x2 = x * x;
    vec3 x4 = x2 * x2;
    x = 15.5 * x4 * x2 - 40.14 * x4 * x + 31.96 * x4 - 6.868 * x2 * x
        + 0.4298 * x2 + 0.1191 * x - 0.00232;
    x = vec3(
        dot(x, vec3(1.196879, -0.09802088, -0.09902974)),
        dot(x, vec3(-0.05289685, 1.1519031, -0.09896118)),
        dot(x, vec3(-0.052971635, -0.09804345, 1.1510737))
    );
    return pow(clamp(x, 0.0, 1.0), vec3(2.2));
}

vec3 neutral(vec3 value) {
    float low = min(value.r, min(value.g, value.b));
    value -= low < 0.08 ? low - 6.25 * low * low : 0.04;
    float peak = max(value.r, max(value.g, value.b));
    if (peak < 0.76) return value;
    float new_peak = 1.0 - 0.0576 / (peak - 0.52);
    float fade = 1.0 - 1.0 / (0.15 * (peak - new_peak) + 1.0);
    return mix(value * new_peak / peak, vec3(new_peak), fade);
}

void main() {
    vec2 p = uv * max(effect_info.xy, vec2(1.0));
    vec2 base_uv = effect_info.x > 0.0 ? sample_uv(p, vec2(0.0)) : uv;
    vec4 hdr = texture(sampler2D(HdrScene, HdrSampler), base_uv);
    vec3 bloom = texture(sampler2D(BloomScene, BloomSampler), base_uv).rgb;
    if (effect_info.x > 0.0 && any(notEqual(effect_uv.yz, vec2(0.0)))) {
        hdr.r = texture(sampler2D(HdrScene, HdrSampler), sample_uv(p, effect_uv.yz)).r;
        hdr.b = texture(sampler2D(HdrScene, HdrSampler), sample_uv(p, -effect_uv.yz)).b;
    }
    if (alpha_settings.y > 0.5) hdr.rgb = hdr.a > 0.00001 ? hdr.rgb / hdr.a : vec3(0.0);
    float gamma = clamp(settings.z, 0.1, 8.0);
    // A frame in display colours becomes light first, like on the CPU.
    if (alpha_settings.w > 0.5) hdr.rgb = pow(clamp(hdr.rgb, 0.0, 1.0), vec3(gamma));
    vec3 mapped = max(hdr.rgb + bloom * max(settings.w, 0.0), vec3(0.0))
        * exp2(clamp(settings.x, -24.0, 24.0));
    int tonemap_operator = int(settings.y + 0.5);
    if (tonemap_operator == 1) {
        mapped = mapped / (vec3(1.0) + mapped);
    } else if (tonemap_operator == 2) {
        mapped = clamp(
            (mapped * (2.51 * mapped + vec3(0.03)))
                / (mapped * (2.43 * mapped + vec3(0.59)) + vec3(0.14)),
            vec3(0.0), vec3(1.0)
        );
    } else if (tonemap_operator == 3) {
        mapped = clamp(hable(mapped * 2.0) / hable(vec3(11.2)), 0.0, 1.0);
    } else if (tonemap_operator == 4) {
        mapped = agx(mapped);
    } else if (tonemap_operator == 5) {
        mapped = neutral(mapped);
    }
    vec3 output_rgb = pow(mapped, vec3(1.0 / gamma));
    // Colour effects work on the display-encoded image, as on the CPU.
    int effect_count = int(effect_info.z + 0.5);
    for (int i = 0; i < 8; i++) {
        if (i >= effect_count) break;
        vec4 e = effects[i];
        int kind = int(e.x + 0.5);
        vec3 c = clamp(output_rgb, 0.0, 1.0);
        if (kind == 1) {
            // Quantization with optional 4x4 ordered dither.
            float steps = max(e.y, 2.0) - 1.0;
            float dither = 0.0;
            if (e.z > 0.0) {
                ivec2 cell = ivec2(mod(floor(p), 4.0));
                int index = cell.y * 4 + cell.x;
                float bayer[16] = float[16](0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0,
                    3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
                dither = ((bayer[index] + 0.5) / 16.0 - 0.5) * e.z / steps;
            }
            c = round(clamp(c + dither, 0.0, 1.0) * steps) / steps;
        } else if (kind == 2) {
            // Vignette.
            vec2 size = max(effect_info.xy, vec2(2.0));
            vec2 n = floor(p) / (size - vec2(1.0)) * 2.0 - 1.0;
            float distance = length(n) / sqrt(2.0);
            float t = clamp((distance - e.z) / max(e.w, 0.0001), 0.0, 1.0);
            c *= 1.0 - t * t * (3.0 - 2.0 * t) * e.y;
        } else if (kind == 3) {
            c = mix(c, vec3(luma(c)), e.y);
        } else if (kind == 4) {
            c = mix(c, vec3(1.0) - c, e.y);
        } else if (kind == 5) {
            c = (c - 0.5) * (e.z + 1.0) + 0.5 + e.y;
            float gray = luma(c);
            c = gray + (c - gray) * (e.w + 1.0);
        }
        output_rgb = clamp(c, 0.0, 1.0);
    }
    float output_alpha = hdr.a;
    if (alpha_settings.z > 0.5) {
        // The screen-space framebuffer is already gamma-encoded and premultiplied.
        vec4 hud = texture(sampler2D(HudScene, HdrSampler), uv);
        output_rgb = hud.rgb + output_rgb * hdr.a * (1.0 - hud.a);
        output_alpha = hud.a + hdr.a * (1.0 - hud.a);
        if (alpha_settings.x < 0.5 && output_alpha > 0.00001) output_rgb /= output_alpha;
    } else if (alpha_settings.x > 0.5) output_rgb *= hdr.a;
    f_color = vec4(output_rgb, output_alpha);
}
"#;

const PERF_OVERLAY_FRAGMENT_SHADER: &str = r#"#version 450
layout(binding = 0) uniform texture2D Texture;
layout(binding = 1) uniform sampler TextureSampler;
layout(location = 0) in vec4 color;
layout(location = 1) in vec2 uv;
layout(location = 0) out vec4 f_color;

void main() {
    f_color = texture(sampler2D(Texture, TextureSampler), uv) * color;
}
"#;

const BLOOM_EXTRACT_FRAGMENT_SHADER: &str = r#"#version 450
layout(binding = 0) uniform texture2D Source;
layout(binding = 1) uniform sampler SourceSampler;
layout(binding = 2) uniform BloomUniforms {
    vec4 settings;
};

layout(location = 0) in vec4 color;
layout(location = 1) in vec2 uv;
layout(location = 0) out vec4 f_color;

void main() {
    vec2 texel = 1.0 / vec2(textureSize(sampler2D(Source, SourceSampler), 0));
    vec3 source = (
        texture(sampler2D(Source, SourceSampler), uv + texel * vec2(-0.5, -0.5)).rgb
        + texture(sampler2D(Source, SourceSampler), uv + texel * vec2(0.5, -0.5)).rgb
        + texture(sampler2D(Source, SourceSampler), uv + texel * vec2(-0.5, 0.5)).rgb
        + texture(sampler2D(Source, SourceSampler), uv + texel * vec2(0.5, 0.5)).rgb
    ) * 0.25;
    // The sun of an HDR sky is so bright that the blur would show its square
    // edges around every glint.
    if (settings.z > 0.0) {
        source *= min(1.0, settings.z / max(max(source.r, source.g), max(source.b, 0.0001)));
    }
    float luminance = dot(source, vec3(0.2126, 0.7152, 0.0722));
    float threshold = clamp(settings.x, 0.0, 1.0);
    float excess = luminance - threshold;
    if (settings.y > 0.5) {
        float knee = 0.15 * min(threshold, max(1.0 - threshold, 1.0 / 255.0));
        float ramp = clamp(excess + knee, 0.0, 2.0 * knee);
        excess = max(excess, ramp * ramp / max(4.0 * knee, 0.000001));
    }
    float contribution = clamp(
        excess / max(1.0 - threshold, 1.0 / 255.0),
        0.0,
        1.0
    );
    f_color = vec4(source * contribution, 1.0);
}
"#;

const BLOOM_BLUR_FRAGMENT_SHADER: &str = r#"#version 450
layout(binding = 0) uniform texture2D Source;
layout(binding = 1) uniform sampler SourceSampler;
layout(binding = 2) uniform BloomUniforms {
    vec4 settings;
};

layout(location = 0) in vec4 color;
layout(location = 1) in vec2 uv;
layout(location = 0) out vec4 f_color;

void main() {
    vec2 texel = 1.0 / vec2(textureSize(sampler2D(Source, SourceSampler), 0));
    vec2 direction = settings.xy * texel;
    int radius = int(clamp(settings.z, 1.0, 32.0) + 0.5);
    vec3 total = vec3(0.0);
    float weight = 0.0;
    for (int offset = -32; offset <= 32; ++offset) {
        if (abs(offset) > radius) {
            continue;
        }
        // Tent weights avoid the hard edge of a box kernel while preserving
        // the bounded radius and separability of the reference implementation.
        float sample_weight = float(radius + 1 - abs(offset));
        total += texture(
            sampler2D(Source, SourceSampler), uv + direction * float(offset)
        ).rgb * sample_weight;
        weight += sample_weight;
    }
    f_color = vec4(total / max(weight, 1.0), 1.0);
}
"#;

/// Roundness and sphericity in one float for the occluder slots: whole part
/// roundness × 1023, fraction sphericity (1 stored as 0.999).
fn pack_occluder_shape(roundness: f32, sphericity: f32) -> f32 {
    let roundness = if roundness.is_finite() { roundness.clamp(0.0, 1.0) } else { 0.0 };
    let sphericity = if sphericity.is_finite() { sphericity.clamp(0.0, 0.999) } else { 0.0 };
    (roundness * 1023.0).round() + sphericity
}

const MAX_NATIVE_MESH_LIGHTS: usize = 64;
const NATIVE_MESH_LIGHT_BASE_SLOT: usize = 16;
const MAX_NATIVE_SKIN_JOINTS: usize = 256;
const NATIVE_SHADOW_TILE_SIZE: u32 = crate::render3d::NATIVE_SHADOW_TILE_SIZE;
const NATIVE_SHADOW_MAP_WIDTH: u32 = NATIVE_SHADOW_TILE_SIZE * crate::render3d::SHADOW_ATLAS_COLUMNS;
const NATIVE_SHADOW_MAP_HEIGHT: u32 = NATIVE_SHADOW_TILE_SIZE * crate::render3d::SHADOW_ATLAS_ROWS;
const NATIVE_MESH_FOG_BASE_SLOT: usize = NATIVE_MESH_LIGHT_BASE_SLOT + MAX_NATIVE_MESH_LIGHTS * 4;
/// Whether occlusion applies, then its intensity, radius and bias.
const NATIVE_MESH_AO_CONFIG_SLOT: usize = NATIVE_MESH_FOG_BASE_SLOT + 2;
const NATIVE_MESH_REFLECTION_PROBE_SLOT: usize = NATIVE_MESH_AO_CONFIG_SLOT + 1;
const NATIVE_MESH_SHADOW_BASE_SLOT: usize = NATIVE_MESH_REFLECTION_PROBE_SLOT + 1;
const NATIVE_MESH_AMBIENT_SLOT: usize = NATIVE_MESH_SHADOW_BASE_SLOT + crate::render3d::MAX_SHADOW_MAPS_3D * 5;
/// Shadow tint then ambient-occlusion tint, linear. Their fourth components
/// hold the occluder grid's cells per unit, across and up.
const NATIVE_MESH_TINT_SLOT: usize = NATIVE_MESH_AMBIENT_SLOT + 2;
const NATIVE_MESH_UNIFORM_SLOTS: usize = NATIVE_MESH_TINT_SLOT + 2;
/// The shadow pass reads only the general slots before the lights.
const NATIVE_SHADOW_UNIFORM_SLOTS: usize = NATIVE_MESH_LIGHT_BASE_SLOT;

const NATIVE_MESH_VERTEX_SHADER: &str = r#"#version 450
layout(location = 0) in vec3 position;
layout(location = 1) in vec3 normal;
layout(location = 2) in vec2 uv;
layout(location = 3) in vec4 tangent;
layout(location = 4) in uvec4 joints;
layout(location = 5) in vec4 weights;
layout(location = 6) in vec4 instance_model_0;
layout(location = 7) in vec4 instance_model_1;
layout(location = 8) in vec4 instance_model_2;
layout(location = 9) in vec4 instance_model_3;
layout(location = 10) in vec4 instance_normal_0;
layout(location = 11) in vec4 instance_normal_1;
layout(location = 12) in vec4 instance_normal_2;
layout(location = 13) in vec4 instance_tint;

layout(binding = 2) uniform MeshUniforms {
    vec4 mesh_slots[340];
};

layout(location = 0) out vec3 v_world_position;
layout(location = 1) out vec3 v_world_normal;
layout(location = 2) out vec3 v_world_tangent;
layout(location = 3) out float v_tangent_sign;
layout(location = 4) out vec2 v_uv;
layout(location = 5) out vec4 v_tint;
// The procedural grid's frame: the world point turned back by the part's
// rotation about its origin, so grid lines run along a rotated part's faces.
layout(location = 6) out vec3 v_grid_position;
layout(location = 7) out vec3 v_grid_normal;
// Which occluder this part is, so it doesn't occlude itself.
layout(location = 8) flat out float v_occluder;
layout(location = 9) flat out float v_material;

layout(std430, binding = 19) readonly buffer SkinPalette {
    mat4 skin_joints[];
};

mat4 skin_matrix(uint joint) {
    return skin_joints[min(joint, uint(max(mesh_slots[15].z - 1.0, 0.0)))];
}

void main() {
    mat4 model = mat4(
        instance_model_0, instance_model_1, instance_model_2, instance_model_3
    );
    mat4 view_projection = mat4(
        mesh_slots[4], mesh_slots[5], mesh_slots[6], mesh_slots[7]
    );
    mat3 normal_matrix = mat3(
        instance_normal_0.xyz, instance_normal_1.xyz, instance_normal_2.xyz
    );
    vec3 local_position = position;
    vec3 local_normal = normal;
    vec3 local_tangent = tangent.xyz;
    float weight_sum = weights.x + weights.y + weights.z + weights.w;
    if (mesh_slots[15].y > 0.5 && weight_sum > 0.000001) {
        mat4 skin = skin_matrix(joints.x) * weights.x
            + skin_matrix(joints.y) * weights.y
            + skin_matrix(joints.z) * weights.z
            + skin_matrix(joints.w) * weights.w;
        local_position = (skin * vec4(position, 1.0)).xyz;
        local_normal = mat3(skin) * normal;
        local_tangent = mat3(skin) * tangent.xyz;
    }
    vec3 world_position = (model * vec4(local_position, 1.0)).xyz;
    vec3 transformed_normal = normal_matrix * local_normal;
    vec3 world_normal = transformed_normal
        * inversesqrt(max(dot(transformed_normal, transformed_normal), 0.00000001));
    vec3 transformed_tangent = normal_matrix * local_tangent;
    v_world_position = world_position;
    v_world_normal = world_normal;
    v_world_tangent = transformed_tangent
        * inversesqrt(max(dot(transformed_tangent, transformed_tangent), 0.00000001));
    v_tangent_sign = tangent.w;
    v_uv = uv;
    v_tint = instance_tint;
    v_occluder = instance_normal_0.w;
    v_material = instance_normal_1.w;
    mat3 rotation = mat3(
        model[0].xyz * inversesqrt(max(dot(model[0].xyz, model[0].xyz), 0.00000001)),
        model[1].xyz * inversesqrt(max(dot(model[1].xyz, model[1].xyz), 0.00000001)),
        model[2].xyz * inversesqrt(max(dot(model[2].xyz, model[2].xyz), 0.00000001))
    );
    mat3 unrotate = transpose(rotation);
    vec3 origin = model[3].xyz;
    v_grid_position = unrotate * (world_position - origin) + origin;
    v_grid_normal = unrotate * world_normal;
    gl_Position = view_projection * model * vec4(local_position, 1.0);
}
"#;

const NATIVE_MESH_FRAGMENT_SHADER: &str = r#"#version 450
layout(binding = 0) uniform texture2D BaseColorTexture;
layout(binding = 1) uniform sampler BaseColorSampler;
layout(binding = 2) uniform MeshUniforms {
    vec4 mesh_slots[340];
};
layout(binding = 3) uniform texture2D NormalTexture;
layout(binding = 4) uniform sampler NormalSampler;
layout(binding = 5) uniform texture2D MetallicRoughnessTexture;
layout(binding = 6) uniform sampler MetallicRoughnessSampler;
layout(binding = 7) uniform texture2D EmissiveTexture;
layout(binding = 8) uniform sampler EmissiveSampler;
layout(binding = 9) uniform texture2D ShadowMap;
layout(binding = 10) uniform sampler ShadowSampler;
layout(binding = 11) uniform texture2D EnvironmentMap;
layout(binding = 12) uniform sampler EnvironmentSampler;
layout(binding = 13) uniform textureCube EnvironmentCubemap;
layout(binding = 14) uniform sampler EnvironmentCubemapSampler;
layout(binding = 15) uniform textureCube ReflectionProbeCubemap;
layout(binding = 16) uniform sampler ReflectionProbeSampler;
// Occluder grid, built by OccluderGrid3D. Each occluder is three values:
// minimum and packed shape, maximum and source, then sine and cosine of its turn.
// Three per material: base colour; emissive, metallic; roughness, alpha
// cutoff, grid cell size, grid line strength.
layout(std430, binding = 20) readonly buffer Materials {
    vec4 material_values[];
};
layout(std430, binding = 17) readonly buffer Occluders {
    vec4 occluders[];
};
// Bucket mask, count of occluders checked everywhere, then start and count of
// every bucket, then the occluder indices they refer to.
layout(std430, binding = 18) readonly buffer OccluderCells {
    uint occluder_cells[];
};

layout(location = 0) in vec3 world_position;
layout(location = 1) in vec3 world_normal_input;
layout(location = 2) in vec3 world_tangent_input;
layout(location = 3) in float tangent_sign;
layout(location = 4) in vec2 uv;
layout(location = 5) in vec4 tint;
layout(location = 6) in vec3 grid_position;
layout(location = 7) in vec3 grid_normal;
layout(location = 8) flat in float occluder_source;
layout(location = 9) flat in float material_index;
layout(location = 0) out vec4 f_color;

vec3 sample_environment(vec3 input_direction) {
    vec3 direction = normalize(input_direction);
    float yaw = mesh_slots[15].w;
    float yaw_sin = sin(yaw);
    float yaw_cos = cos(yaw);
    direction = vec3(
        direction.x * yaw_cos - direction.z * yaw_sin,
        direction.y,
        direction.x * yaw_sin + direction.z * yaw_cos
    );
    vec3 encoded = vec3(0.0);
    if (mesh_slots[12].z > 1.5 && mesh_slots[12].z < 2.5) {
        encoded = texture(
            samplerCube(EnvironmentCubemap, EnvironmentCubemapSampler), direction
        ).rgb;
    } else if (mesh_slots[12].z > 0.5 && mesh_slots[12].z < 1.5) {
        vec2 panorama_uv = vec2(
            fract(atan(direction.z, direction.x) / 6.28318530718 + 0.5),
            clamp(0.5 - asin(clamp(direction.y, -1.0, 1.0)) / 3.14159265359, 0.0, 1.0)
        );
        encoded = texture(
            sampler2D(EnvironmentMap, EnvironmentSampler), panorama_uv
        ).rgb;
    }
    vec3 global_environment = pow(max(encoded, vec3(0.0)), vec3(2.2))
        * max(mesh_slots[12].w, 0.0);
    float hemisphere = clamp(normalize(input_direction).y * 0.5 + 0.5, 0.0, 1.0);
    global_environment += mix(mesh_slots[337].rgb, mesh_slots[336].rgb, hemisphere);
    vec4 probe = mesh_slots[275];
    if (probe.w < 0.5 || probe.x <= 0.0) {
        return global_environment;
    }
    vec3 probe_direction = normalize(input_direction);
    float probe_sin = sin(probe.z);
    float probe_cos = cos(probe.z);
    probe_direction = vec3(
        probe_direction.x * probe_cos - probe_direction.z * probe_sin,
        probe_direction.y,
        probe_direction.x * probe_sin + probe_direction.z * probe_cos
    );
    vec3 local_environment = pow(max(texture(
        samplerCube(ReflectionProbeCubemap, ReflectionProbeSampler), probe_direction
    ).rgb, vec3(0.0)), vec3(2.2)) * max(probe.y, 0.0);
    return mix(global_environment, local_environment, clamp(probe.x, 0.0, 1.0));
}

vec3 sample_environment_lobe(vec3 direction, float spread) {
    direction = normalize(direction);
    vec3 helper = abs(direction.y) < 0.95 ? vec3(0.0, 1.0, 0.0) : vec3(1.0, 0.0, 0.0);
    vec3 tangent = normalize(cross(helper, direction));
    vec3 bitangent = cross(direction, tangent);
    float bounded_spread = clamp(spread, 0.0, 1.0);
    vec3 total = sample_environment(direction) * 4.0;
    total += sample_environment(normalize(direction + tangent * bounded_spread));
    total += sample_environment(normalize(direction - tangent * bounded_spread));
    total += sample_environment(normalize(direction + bitangent * bounded_spread));
    total += sample_environment(normalize(direction - bitangent * bounded_spread));
    return total * 0.125;
}

vec3 hdr_sky(vec3 direction, float lod) {
    float yaw_sin = sin(mesh_slots[15].w);
    float yaw_cos = cos(mesh_slots[15].w);
    direction = normalize(vec3(
        direction.x * yaw_cos - direction.z * yaw_sin,
        direction.y,
        direction.x * yaw_sin + direction.z * yaw_cos
    ));
    // Straight up has no longitude, which atan leaves open.
    if (direction.x == 0.0 && direction.z == 0.0) direction.x = 1.0e-9;
    // The sampler repeats, which only the longitude may do. A pole is between
    // the pixels on both sides of it.
    int coarser = int(ceil(lod));
    float edge = 0.5 / float(textureSize(sampler2D(EnvironmentMap, EnvironmentSampler), coarser).y);
    float latitude = 0.5 - asin(clamp(direction.y, -1.0, 1.0)) / 3.14159265359;
    vec2 panorama_uv = vec2(
        atan(direction.z, direction.x) / 6.28318530718 + 0.5,
        clamp(latitude, edge, 1.0 - edge)
    );
    vec3 light = textureLod(sampler2D(EnvironmentMap, EnvironmentSampler), panorama_uv, lod).rgb;
    float beyond = abs(latitude - panorama_uv.y) / (2.0 * edge);
    if (beyond > 0.0) {
        panorama_uv.x += 0.5;
        light = mix(light, textureLod(sampler2D(EnvironmentMap, EnvironmentSampler),
            panorama_uv, lod).rgb, beyond);
    }
    return light;
}

// Mirrors hdri::reflection_level.
float hdr_reflection_level(float roughest, float roughness) {
    float sharpest = max(roughest - 5.0, 0.0);
    float first = roughest - 3.0;
    return roughness < 0.25
        ? mix(sharpest, first, roughness * 4.0)
        : first + (min(roughness, 1.0) - 0.25) * 4.0;
}

// Mirrors PbrEnvironment::shade_hdr_sky.
vec3 hdr_sky_light(vec3 base, vec3 f0, float metallic, float roughness, vec3 normal_value,
        vec3 reflected, float n_dot_v) {
    float roughest = mesh_slots[336].w;
    vec3 scattered = hdr_sky(normal_value, roughest + 1.0);
    vec3 mirrored = hdr_sky(reflected, hdr_reflection_level(roughest, roughness));
    float smoothness = 1.0 - roughness;
    float shadowing = min(smoothness * smoothness, exp2(-9.28 * n_dot_v)) * smoothness
        + 0.0425 - 0.0275 * roughness;
    vec3 reflectance = f0 * (-1.04 * shadowing + 1.04 - 0.572 * roughness)
        + vec3(1.04 * shadowing + 0.022 * roughness - 0.04);
    vec3 diffuse = base * (1.0 - metallic) * (vec3(1.0) - reflectance);
    return min((scattered * diffuse + mirrored * reflectance) * max(mesh_slots[12].w, 0.0),
        vec3(60000.0));
}

// Mirrors render3d::world_grid_factor: a world-space grid projected along
// the surface normal, anti-aliased over one pixel and faded before moire.
float grid_line(float coordinate, float period, float half_width, float cells, float fade_start) {
    float scaled = coordinate / period;
    float distance_to_line = abs(fract(scaled + 0.5) - 0.5) * period;
    float coverage = clamp(0.5 - (distance_to_line - half_width) / max(cells, 0.0001), 0.0, 1.0);
    float fade = 1.0 - smoothstep(fade_start, fade_start * 3.5, cells / period);
    return coverage * fade;
}

float grid_darkness(vec2 plane, float cells, float strength) {
    float minor = max(grid_line(plane.x, 1.0, 0.018, cells, 0.1),
        grid_line(plane.y, 1.0, 0.018, cells, 0.1));
    float major = max(grid_line(plane.x, 4.0, 0.03, cells, 0.1),
        grid_line(plane.y, 4.0, 0.03, cells, 0.1));
    return max(minor * strength, major * min(strength * 1.7, 1.0));
}

float grid_factor(vec3 position, vec3 normal_value, float footprint, float cell_size, float strength) {
    vec3 weights = pow(abs(normalize(normal_value)), vec3(4.0));
    weights /= max(weights.x + weights.y + weights.z, 0.000001);
    vec3 cell_position = position / cell_size;
    float cells = max(footprint, 0.000001) / cell_size;
    float darkness = weights.x * grid_darkness(cell_position.yz, cells, strength)
        + weights.y * grid_darkness(cell_position.xz, cells, strength)
        + weights.z * grid_darkness(cell_position.xy, cells, strength);
    return clamp(1.0 - darkness, 0.0, 1.0);
}

// Mirrors AmbientOccluder3D::closest_point_local: box, elliptic prism and
// ellipsoid blended by roundness and sphericity, in the occluder's frame.
vec3 occluder_closest(vec3 p, vec3 minimum, vec3 maximum, float roundness, float sphericity) {
    vec3 boxed = clamp(p, minimum, maximum);
    if (roundness <= 0.0 && sphericity <= 0.0) {
        return boxed;
    }
    vec3 center = (minimum + maximum) * 0.5;
    vec3 half_size = max((maximum - minimum) * 0.5, vec3(0.0001));
    vec3 offset = p - center;
    vec2 uv_value = offset.xz / half_size.xz;
    float norm = length(uv_value);
    vec2 ellipse = norm > 1.0 ? center.xz + uv_value / norm * half_size.xz : p.xz;
    vec3 prism = vec3(mix(boxed.x, ellipse.x, roundness), boxed.y, mix(boxed.z, ellipse.y, roundness));
    float scaled_length = length(offset / half_size);
    vec3 ellipsoid = scaled_length > 1.0 ? center + offset / scaled_length : p;
    return mix(prism, ellipsoid, clamp(sphericity, 0.0, 1.0));
}

// How much of the ambient light one occluder leaves, from 0 to 1.
float occluder_visibility(uint index, vec3 normal_value) {
    vec4 low = occluders[index * 3u];
    vec4 high = occluders[index * 3u + 1u];
    if (high.w == occluder_source) {
        return 1.0;
    }
    float intensity = clamp(mesh_slots[274].y, 0.0, 1.0);
    float radius = max(mesh_slots[274].z, 0.001);
    float bias = max(mesh_slots[274].w, 0.0);
    vec3 minimum = low.xyz;
    vec3 maximum = high.xyz;
    vec3 center = (minimum + maximum) * 0.5;
    vec3 offset_world = world_position - center;
    // Most listed occluders are out of reach: reject them before the costly part.
    vec3 half_size = (maximum - minimum) * 0.5;
    float reach = length(half_size) + radius;
    if (dot(offset_world, offset_world) > reach * reach) {
        return 1.0;
    }
    // low.w packs roundness (whole part, of 1023) and sphericity (fraction).
    float shape = max(low.w, 0.0);
    float roundness = clamp(floor(shape) / 1023.0, 0.0, 1.0);
    float sphericity = fract(shape) >= 0.999 ? 1.0 : fract(shape);
    vec2 turn = occluders[index * 3u + 2u].xy;
    vec3 local_point = vec3(
        center.x + offset_world.x * turn.y - offset_world.z * turn.x,
        world_position.y,
        center.z + offset_world.x * turn.x + offset_world.z * turn.y
    );
    vec3 local_closest = occluder_closest(local_point, minimum, maximum, roundness, sphericity);
    vec3 offset_local = local_closest - center;
    vec3 closest = vec3(
        center.x + offset_local.x * turn.y + offset_local.z * turn.x,
        local_closest.y,
        center.z - offset_local.x * turn.x + offset_local.z * turn.y
    );
    vec3 closest_delta = closest - world_position;
    float distance_to_bounds = length(closest_delta);
    if (distance_to_bounds > radius) {
        return 1.0;
    }
    vec3 interior = center - world_position - closest_delta;
    vec3 direction = closest_delta + clamp(interior, -radius * 0.12, radius * 0.12);
    direction /= max(length(direction), 0.000001);
    // Mirrors ambient_occlusion_visibility_3d: half-weighted at right
    // angles so creases where parts meet a floor darken too.
    // The inset leans towards the occluder's centre, behind a wall
    // standing on it: take the straight line when that is better.
    float facing = dot(normal_value, direction);
    if (distance_to_bounds > 0.000001) {
        facing = max(facing, dot(normal_value, closest_delta / distance_to_bounds));
    }
    float alignment = pow(clamp(facing * 0.5 + 0.5, 0.0, 1.0), 0.6);
    float extent = max(length(half_size), 0.0001);
    float angular_size = clamp(
        extent / (extent + max(distance_to_bounds, bias)), 0.0, 1.0
    );
    float proximity = clamp(
        1.0 - max(distance_to_bounds - bias, 0.0) / max(radius - bias, 0.0001),
        0.0,
        1.0
    );
    float falloff = proximity * proximity * (3.0 - 2.0 * proximity);
    float occlusion = alignment * falloff * angular_size * intensity;
    return 1.0 - clamp(occlusion, 0.0, intensity);
}

float ambient_visibility(vec3 normal_value) {
    if (mesh_slots[274].x < 0.5) {
        return 1.0;
    }
    float visibility = 1.0;
    uint wide = occluder_cells[1];
    for (uint index = 0u; index < wide; ++index) {
        visibility *= occluder_visibility(index, normal_value);
    }
    // Mirrors `hash` in occluder_grid.rs.
    vec3 scale = vec3(mesh_slots[338].w, mesh_slots[339].w, mesh_slots[338].w);
    ivec3 cell = ivec3(floor(world_position * scale));
    uint bucket = ((uint(cell.x) * 73856093u) ^ (uint(cell.y) * 19349663u)
        ^ (uint(cell.z) * 83492791u)) & occluder_cells[0];
    uint start = occluder_cells[2u + bucket * 2u];
    uint count = occluder_cells[3u + bucket * 2u];
    for (uint entry = 0u; entry < count; ++entry) {
        visibility *= occluder_visibility(occluder_cells[start + entry], normal_value);
    }
    float intensity = clamp(mesh_slots[274].y, 0.0, 1.0);
    return clamp(max(visibility, 1.0 - intensity), 0.0, 1.0);
}

void main() {
    vec4 sampled_base = texture(sampler2D(BaseColorTexture, BaseColorSampler), uv);
    sampled_base.rgb = pow(max(sampled_base.rgb, vec3(0.0)), vec3(2.2));
    // MeshRenderer3D tint is a final renderer modulation, matching Scene View
    // and the software runtime. Keep it out of the dielectric Fresnel term so
    // white specular energy cannot bypass a pure-red (or otherwise channel-
    // constrained) authored tint under bright lights.
    int material = int(material_index + 0.5) * 3;
    vec4 base_factor = material_values[material];
    vec4 emissive_metallic = material_values[material + 1];
    vec4 roughness_cutoff_grid = material_values[material + 2];
    vec4 base = sampled_base * base_factor;
    // Derivatives are taken in uniform control flow, before any branch.
    float grid_footprint = length(fwidth(world_position)) * 0.5;
    if (roughness_cutoff_grid.z > 0.0) {
        base.rgb *= grid_factor(grid_position, grid_normal, grid_footprint,
            roughness_cutoff_grid.z, clamp(roughness_cutoff_grid.w, 0.0, 1.0));
    }
    base.a *= tint.a;
    float alpha_mode = mesh_slots[12].y;
    if (alpha_mode > 0.5 && alpha_mode < 1.5 && base.a < roughness_cutoff_grid.y) {
        discard;
    }
    if (alpha_mode < 1.5) base.a = tint.a;

    vec3 normal_value = world_normal_input
        * inversesqrt(max(dot(world_normal_input, world_normal_input), 0.00000001));
    vec3 tangent_value = world_tangent_input
        - normal_value * dot(normal_value, world_tangent_input);
    tangent_value *= inversesqrt(max(dot(tangent_value, tangent_value), 0.00000001));
    if (!gl_FrontFacing) {
        normal_value = -normal_value;
        tangent_value = -tangent_value;
    }
    if (mesh_slots[11].z > 0.5) {
        vec3 mapped = texture(sampler2D(NormalTexture, NormalSampler), uv).xyz * 2.0 - 1.0;
        mapped *= inversesqrt(max(dot(mapped, mapped), 0.00000001));
        vec3 bitangent = cross(normal_value, tangent_value) * tangent_sign;
        normal_value = mat3(tangent_value, bitangent, normal_value) * mapped;
        normal_value *= inversesqrt(max(dot(normal_value, normal_value), 0.00000001));
    }

    float metallic = clamp(emissive_metallic.w, 0.0, 1.0);
    float roughness = clamp(roughness_cutoff_grid.x, 0.045, 1.0);
    if (mesh_slots[11].w > 0.5) {
        vec4 packed = texture(
            sampler2D(MetallicRoughnessTexture, MetallicRoughnessSampler), uv
        );
        roughness = clamp(roughness * packed.g, 0.045, 1.0);
        metallic = clamp(metallic * packed.b, 0.0, 1.0);
    }

    vec3 view_delta = mesh_slots[13].xyz - world_position;
    vec3 view_direction = view_delta
        * inversesqrt(max(dot(view_delta, view_delta), 0.00000001));
    float n_dot_v = max(dot(normal_value, view_direction), 0.0001);
    vec3 f0 = mix(vec3(0.04), base.rgb, metallic);
    vec3 outgoing = mesh_slots[12].z > 0.5
        ? vec3(0.0)
        : vec3(0.03) * base.rgb * (1.0 - metallic);
    int light_count = int(clamp(mesh_slots[15].x, 0.0, 64.0));

    if (light_count == 0 && mesh_slots[12].z < 0.5) {
        // Match studio_diffuse and shade_pbr_pixel in render3d.rs.
        vec3 key_direction = vec3(0.48, 0.64, 0.60);
        float key = max(dot(normal_value, key_direction), 0.0);
        float back = max(dot(normal_value, vec3(-0.8, 0.36, -0.48)), 0.0);
        outgoing = base.rgb * (0.24 + 0.13 * normal_value.y + 0.72 * key + 0.34 * back * back);
        float gloss = 1.0 - roughness;
        if (gloss > 0.0) {
            vec3 reflected = 2.0 * n_dot_v * normal_value - view_direction;
            float sky = 0.32 + 0.24 * reflected.y;
            float spot = pow(max(dot(reflected, key_direction), 0.0), 4.0 + 96.0 * gloss * gloss);
            vec3 specular = mix(f0, vec3(1.0), pow(max(1.0 - n_dot_v, 0.0), 5.0));
            outgoing = mix(outgoing, vec3(sky + 2.5 * spot), gloss * specular);
        }
    }

    for (int light_index = 0; light_index < 64; ++light_index) {
        if (light_index >= light_count) {
            break;
        }
        int light_base = 16 + light_index * 4;
        vec4 position_kind = mesh_slots[light_base];
        vec4 direction_intensity = mesh_slots[light_base + 1];
        vec4 color_range = mesh_slots[light_base + 2];
        vec4 spot = mesh_slots[light_base + 3];
        vec3 light_direction;
        float attenuation = 1.0;
        if (position_kind.w < 0.5) {
            vec3 raw_direction = -direction_intensity.xyz;
            light_direction = raw_direction
                * inversesqrt(max(dot(raw_direction, raw_direction), 0.00000001));
        } else {
            vec3 delta = position_kind.xyz - world_position;
            float distance_squared = dot(delta, delta);
            float range = max(color_range.w, 0.0001);
            float normalized_distance = clamp(sqrt(distance_squared) / range, 0.0, 1.0);
            attenuation = pow(1.0 - normalized_distance * normalized_distance, spot.z);
            light_direction = delta
                * inversesqrt(max(distance_squared, 0.00000001));
        }
        if (position_kind.w > 1.5) {
            vec3 from_light = -light_direction;
            vec3 raw_spot_direction = direction_intensity.xyz;
            vec3 spot_direction = raw_spot_direction
                * inversesqrt(max(dot(raw_spot_direction, raw_spot_direction), 0.00000001));
            float alignment = dot(spot_direction, from_light);
            float outer = cos(max(spot.x, 0.001) * 0.5);
            float inner = clamp(spot.y, outer, 1.0);
            float cone = inner <= outer + 0.000001
                ? (alignment >= outer ? 1.0 : 0.0)
                : clamp((alignment - outer) / (inner - outer), 0.0, 1.0);
            attenuation *= cone;
        }

        float n_dot_l = max(dot(normal_value, light_direction), 0.0);
        vec3 half_delta = view_direction + light_direction;
        vec3 half_direction = half_delta
            * inversesqrt(max(dot(half_delta, half_delta), 0.00000001));
        float n_dot_h = max(dot(normal_value, half_direction), 0.0);
        float h_dot_v = max(dot(half_direction, view_direction), 0.0);
        float alpha = roughness * roughness;
        float alpha_squared = alpha * alpha;
        float distribution_denominator =
            n_dot_h * n_dot_h * (alpha_squared - 1.0) + 1.0;
        float distribution = alpha_squared / max(
            3.14159265359 * distribution_denominator * distribution_denominator,
            0.000001
        );
        float geometry_k = (roughness + 1.0) * (roughness + 1.0) * 0.125;
        float geometry_view = n_dot_v / (n_dot_v * (1.0 - geometry_k) + geometry_k);
        float geometry_light = n_dot_l / (n_dot_l * (1.0 - geometry_k) + geometry_k);
        vec3 fresnel = f0 + (vec3(1.0) - f0) * pow(1.0 - h_dot_v, 5.0);
        vec3 specular = distribution * geometry_view * geometry_light * fresnel
            / max(4.0 * n_dot_v * n_dot_l, 0.0001);
        vec3 diffuse_weight = (vec3(1.0) - fresnel) * (1.0 - metallic);
        float visibility = 1.0;
        if (mesh_slots[14].w > 0.5) {
            int map_count = int(mesh_slots[14].x + 0.5);
            float remaining = 1.0;
            float point_margin = -1.0;
            bool point_light = position_kind.w > 0.5 && position_kind.w < 1.5;
            for (int map_index = 0; map_index < map_count; ++map_index) {
                int base = 276 + map_index * 5;
                vec4 config = mesh_slots[base + 4];
                if (light_index != int(config.x + 0.5)) continue;
                mat4 light_projection = mat4(
                    mesh_slots[base], mesh_slots[base + 1],
                    mesh_slots[base + 2], mesh_slots[base + 3]
                );
                vec4 clip = light_projection * vec4(world_position, 1.0);
                if (clip.w <= 0.0) continue;
                vec3 ndc = clip.xyz / clip.w;
                if (ndc.z < 0.0 || ndc.z > 1.0 || any(greaterThanEqual(abs(ndc.xy), vec2(1.0)))) {
                    continue;
                }
                float margin = 1.0 - max(abs(ndc.x), abs(ndc.y));
                if (point_light && margin <= point_margin) continue;
                vec2 atlas_size = vec2(textureSize(sampler2D(ShadowMap, ShadowSampler), 0));
                vec2 tile_size = atlas_size / vec2(4.0, 3.0);
                vec2 tile_origin = vec2(map_index % 4, map_index / 4) * tile_size;
                // Naga flips vertex clip Y for the positive-height Vulkan viewport.
                // Apply the same convention when addressing the depth atlas.
                vec2 pixel = (vec2(ndc.x, -ndc.y) * 0.5 + 0.5) * tile_size - 0.5;
                float slope = sqrt(max(0.0, 1.0 - n_dot_l * n_dot_l)) / max(n_dot_l, 0.15);
                // The filter compares against texels up to `reach` away, so
                // a sloped receiver needs that much more depth bias or it
                // shadows itself in stripes (acne).
                float reach = 0.5 + max(config.w, 0.0);
                float receiver;
                if (abs(light_projection[0][3]) + abs(light_projection[1][3])
                        + abs(light_projection[2][3]) < 1e-6) {
                    // Orthographic (directional): convert texels to depth
                    // with the projection's own scales.
                    float texel_world = 2.0 / (tile_size.x * max(length(vec3(
                        light_projection[0][0], light_projection[1][0], light_projection[2][0]
                    )), 1e-6));
                    float depth_per_world = length(vec3(
                        light_projection[0][2], light_projection[1][2], light_projection[2][2]
                    ));
                    receiver = ndc.z - config.y
                        - slope * reach * texel_world * depth_per_world;
                } else {
                    receiver = ndc.z - (config.y + slope * reach * 0.5 / tile_size.x)
                        / max(1.0, clip.w * clip.w);
                }
                float covered = 0.0;
                if (config.w <= 0.0) {
                    vec2 texel = clamp(floor(pixel + 0.5), vec2(0.0), tile_size - 1.0);
                    float stored = textureLod(sampler2D(ShadowMap, ShadowSampler),
                        (tile_origin + texel + 0.5) / atlas_size, 0.0).r;
                    covered = receiver > stored ? 1.0 : 0.0;
                } else {
                    // 3x3 tent of bilinear comparisons spaced config.w texels
                    // apart: continuous in position at any softness.
                    for (int y = -1; y <= 1; ++y) {
                        for (int x = -1; x <= 1; ++x) {
                            vec2 tap = pixel + vec2(x, y) * config.w;
                            vec2 base_texel = floor(tap);
                            vec2 blend = tap - base_texel;
                            vec4 occluded;
                            for (int corner = 0; corner < 4; ++corner) {
                                vec2 texel = clamp(base_texel + vec2(corner & 1, corner >> 1),
                                    vec2(0.0), tile_size - 1.0);
                                float stored = textureLod(sampler2D(ShadowMap, ShadowSampler),
                                    (tile_origin + texel + 0.5) / atlas_size, 0.0).r;
                                occluded[corner] = receiver > stored ? 1.0 : 0.0;
                            }
                            float tap_covered = mix(
                                mix(occluded.x, occluded.y, blend.x),
                                mix(occluded.z, occluded.w, blend.x),
                                blend.y
                            );
                            covered += tap_covered * (2.0 - abs(float(x))) * (2.0 - abs(float(y)));
                        }
                    }
                    covered /= 16.0;
                }
                if (point_light) {
                    // Select the cube face with the greatest interior margin.
                    point_margin = margin;
                    visibility = 1.0 - covered * config.z;
                } else {
                    float edge = clamp(margin * 10.0, 0.0, 1.0);
                    visibility -= covered * config.z * edge * remaining;
                    remaining *= 1.0 - edge;
                    if (remaining <= 0.0) break;
                }
            }
        }
        // Shadowed light fades to the environment's shadow colour.
        vec3 radiance = color_range.rgb * max(direction_intensity.w, 0.0)
            * attenuation * mix(mesh_slots[338].rgb, vec3(1.0), clamp(visibility, 0.0, 1.0));
        outgoing += (diffuse_weight * base.rgb / 3.14159265359 + specular * spot.w)
            * radiance * n_dot_l;
    }

    if (mesh_slots[12].z > 0.5) {
        vec3 reflection_direction = reflect(-view_direction, normal_value);
        bool is_hdr = mesh_slots[12].z > 3.5;
        float probe_share = mesh_slots[275].w < 0.5 ? 0.0 : clamp(mesh_slots[275].x, 0.0, 1.0);
        vec3 fill = mesh_slots[336].rgb + mesh_slots[337].rgb;
        // Under an HDR sky, only probes and the ambient colours need these.
        if (!is_hdr || probe_share > 0.0 || fill.r + fill.g + fill.b > 0.0) {
            vec3 diffuse_environment = sample_environment_lobe(normal_value, 0.8);
            vec3 specular_environment = sample_environment_lobe(
                reflection_direction, roughness * roughness
            );
            vec3 environment_fresnel = f0 + (vec3(1.0) - f0) * pow(1.0 - n_dot_v, 5.0);
            outgoing += diffuse_environment * base.rgb * (1.0 - metallic) * 0.35;
            outgoing += specular_environment * environment_fresnel;
        }
        if (is_hdr) {
            outgoing += hdr_sky_light(base.rgb, f0, metallic, roughness, normal_value,
                reflection_direction, n_dot_v) * (1.0 - probe_share);
        }
    }

    // Same linear-light surface modes as render3d::SurfaceShader.
    int surface = int(mesh_slots[13].w);
    if (surface == 2) {
        vec3 weights = vec3(0.2126, 0.7152, 0.0722);
        float level = dot(outgoing, weights) / max(dot(base.rgb, weights), 0.001);
        outgoing = base.rgb * (level < 0.22 ? 0.10 : level < 0.48 ? 0.32 : level < 0.75 ? 0.62 : 1.0);
    } else if (surface == 3) {
        outgoing += vec3(0.75 * pow(max(1.0 - n_dot_v, 0.0), 3.0));
    }
    outgoing = surface == 4 ? base.rgb
        : outgoing * mix(mesh_slots[339].rgb, vec3(1.0), ambient_visibility(normal_value));
    vec3 emissive = emissive_metallic.xyz;
    if (mesh_slots[12].x > 0.5) {
        vec3 sampled_emissive = texture(
            sampler2D(EmissiveTexture, EmissiveSampler), uv
        ).rgb;
        emissive *= pow(max(sampled_emissive, vec3(0.0)), vec3(2.2));
    }
    vec3 final_color = max(outgoing + emissive, vec3(0.0)) * tint.rgb;
    if (mesh_slots[272].w > 0.5) {
        float fog_distance = length(view_delta);
        // Linear fog keeps its start and end in the slot, the others density.
        float fog_mode = mesh_slots[272].w;
        float fog_amount;
        if (fog_mode < 1.5) {
            float fog_start = mesh_slots[273].x;
            float fog_end = max(mesh_slots[273].y, fog_start + 0.0001);
            fog_amount = clamp((fog_distance - fog_start) / (fog_end - fog_start), 0.0, 1.0);
        } else if (fog_mode < 2.5) {
            fog_amount = 1.0 - exp(-mesh_slots[273].x * fog_distance);
        } else {
            float scaled = mesh_slots[273].x * fog_distance;
            fog_amount = 1.0 - exp(-(scaled * scaled));
        }
        fog_amount *= exp(-mesh_slots[273].w * max(world_position.y - mesh_slots[273].z, 0.0));
        final_color = mix(final_color, mesh_slots[272].rgb, clamp(fog_amount, 0.0, 1.0));
    }
    f_color = vec4(final_color, base.a);
}
"#;

const NATIVE_SHADOW_VERTEX_SHADER: &str = r#"#version 450
layout(location = 0) in vec3 position;
layout(location = 2) in vec2 uv;
layout(location = 0) out vec2 shadow_uv;
layout(location = 4) in uvec4 joints;
layout(location = 5) in vec4 weights;
layout(location = 6) in vec4 instance_model_0;
layout(location = 7) in vec4 instance_model_1;
layout(location = 8) in vec4 instance_model_2;
layout(location = 9) in vec4 instance_model_3;

layout(binding = 0) uniform ShadowUniforms {
    vec4 mesh_slots[16];
};

layout(std430, binding = 3) readonly buffer SkinPalette {
    mat4 skin_joints[];
};

mat4 skin_matrix(uint joint) {
    return skin_joints[min(joint, uint(max(mesh_slots[15].z - 1.0, 0.0)))];
}

void main() {
    mat4 model = mat4(
        instance_model_0, instance_model_1, instance_model_2, instance_model_3
    );
    vec3 local_position = position;
    float weight_sum = weights.x + weights.y + weights.z + weights.w;
    if (mesh_slots[15].y > 0.5 && weight_sum > 0.000001) {
        mat4 skin = skin_matrix(joints.x) * weights.x
            + skin_matrix(joints.y) * weights.y
            + skin_matrix(joints.z) * weights.z
            + skin_matrix(joints.w) * weights.w;
        local_position = (skin * vec4(position, 1.0)).xyz;
    }
    mat4 light_view_projection = mat4(
        mesh_slots[4], mesh_slots[5], mesh_slots[6], mesh_slots[7]
    );
    shadow_uv = uv;
    gl_Position = light_view_projection * model * vec4(local_position, 1.0);
}
"#;

const NATIVE_SHADOW_FRAGMENT_SHADER: &str = r#"#version 450
layout(location = 0) in vec2 shadow_uv;
layout(binding = 0) uniform ShadowUniforms {
    vec4 mesh_slots[16];
};
layout(binding = 1) uniform texture2D ShadowAlbedo;
layout(binding = 2) uniform sampler ShadowAlbedoSampler;
void main() {
    if (mesh_slots[12].y > 0.5) {
        float alpha = texture(sampler2D(ShadowAlbedo, ShadowAlbedoSampler), shadow_uv).a;
        if (alpha * mesh_slots[9].a < mesh_slots[11].y) discard;
    }
}
"#;

const EQUIRECTANGULAR_ENVIRONMENT_FRAGMENT_SHADER: &str = r#"#version 450
layout(binding = 0) uniform texture2D Texture;
layout(binding = 1) uniform sampler TextureSampler;
layout(binding = 2) uniform EnvironmentUniforms {
    vec4 slots[16];
};

layout(location = 0) in vec4 color;
layout(location = 1) in vec2 uv;
layout(location = 0) out vec4 f_color;

void main() {
    vec2 plane = vec2(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    vec3 direction = normalize(
        slots[2].xyz + slots[0].xyz * plane.x * slots[3].x
        + slots[1].xyz * plane.y * slots[3].y
    );
    float yaw_sin = slots[3].z;
    float yaw_cos = slots[3].w;
    direction = vec3(
        direction.x * yaw_cos - direction.z * yaw_sin,
        direction.y,
        direction.x * yaw_sin + direction.z * yaw_cos
    );
    float panorama_u = fract(atan(direction.z, direction.x) / 6.28318530718 + 0.5);
    float panorama_v = clamp(0.5 - asin(clamp(direction.y, -1.0, 1.0)) / 3.14159265359, 0.0, 1.0);
    vec4 sampled = texture(sampler2D(Texture, TextureSampler), vec2(panorama_u, panorama_v));
    // An HDR sky is light already. Keep it below what the scene can hold.
    vec3 linear_sample = slots[4].y > 0.5
        ? min(sampled.rgb, vec3(60000.0 / max(slots[4].x, 1.0)))
        : pow(max(sampled.rgb, vec3(0.0)), vec3(2.2));
    f_color = vec4(linear_sample * max(slots[4].x, 0.0), sampled.a);
}
"#;

const CUBEMAP_ENVIRONMENT_FRAGMENT_SHADER: &str = r#"#version 450
layout(binding = 0) uniform texture2D FallbackTexture;
layout(binding = 1) uniform sampler FallbackSampler;
layout(binding = 2) uniform EnvironmentUniforms {
    vec4 slots[16];
};
layout(binding = 3) uniform textureCube CubemapTexture;
layout(binding = 4) uniform sampler CubemapSampler;

layout(location = 0) in vec4 color;
layout(location = 1) in vec2 uv;
layout(location = 0) out vec4 f_color;

void main() {
    vec2 plane = vec2(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    vec3 direction = normalize(
        slots[2].xyz + slots[0].xyz * plane.x * slots[3].x
        + slots[1].xyz * plane.y * slots[3].y
    );
    float yaw_sin = slots[3].z;
    float yaw_cos = slots[3].w;
    direction = vec3(
        direction.x * yaw_cos - direction.z * yaw_sin,
        direction.y,
        direction.x * yaw_sin + direction.z * yaw_cos
    );
    vec4 sampled = texture(samplerCube(CubemapTexture, CubemapSampler), direction);
    // The shared transient descriptor always binds its base texture at 0/1.
    // Consume the white fallback alpha so shader reflection retains those
    // bindings instead of optimizing them out of the descriptor-set layout.
    float fallback_alpha = texture(sampler2D(FallbackTexture, FallbackSampler), uv).a;
    vec3 linear_sample = pow(max(sampled.rgb, vec3(0.0)), vec3(2.2));
    f_color = vec4(
        linear_sample * max(slots[4].x, 0.0),
        sampled.a * fallback_alpha
    );
}
"#;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Zeroable, Pod, Vertex)]
struct GpuVertex {
    #[format(R32G32B32A32_SFLOAT)]
    position: [f32; 4],
    #[format(R32G32B32A32_SFLOAT)]
    color: [f32; 4],
    #[format(R32G32_SFLOAT)]
    uv: [f32; 2],
    /// 1.0 selects "sharp bilinear" sampling in the built-in fragment
    /// shader: nearest-looking texels with anti-aliased texel boundaries.
    /// Used for rotated nearest-filtered sprites (drawn with the linear
    /// sampler) so pixel art does not crawl when it spins.
    /// 2.0 draws a circle within the quad, and 3.0 one without smooth edges.
    /// 4.0 is any other shape without a texture.
    #[format(R32_SFLOAT)]
    texel_aa: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Zeroable, Pod, Vertex)]
struct NativeMeshVertex {
    #[format(R32G32B32_SFLOAT)]
    position: [f32; 3],
    #[format(R32G32B32_SFLOAT)]
    normal: [f32; 3],
    #[format(R32G32_SFLOAT)]
    uv: [f32; 2],
    #[format(R32G32B32A32_SFLOAT)]
    tangent: [f32; 4],
    #[format(R32G32B32A32_UINT)]
    joints: [u32; 4],
    #[format(R32G32B32A32_SFLOAT)]
    weights: [f32; 4],
}

impl NativeMeshVertex {
    fn new(vertex: crate::mesh::Vertex, influences: Option<crate::mesh::SkinWeights>) -> Self {
        let influences = influences.unwrap_or_default();
        Self {
            position: vertex.position,
            normal: vertex.normal,
            uv: vertex.uv,
            tangent: vertex.tangent,
            joints: influences.joints.map(u32::from),
            weights: influences.weights,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Zeroable, Pod, Vertex)]
struct NativeMeshInstance {
    #[format(R32G32B32A32_SFLOAT)]
    model_0: [f32; 4],
    #[format(R32G32B32A32_SFLOAT)]
    model_1: [f32; 4],
    #[format(R32G32B32A32_SFLOAT)]
    model_2: [f32; 4],
    #[format(R32G32B32A32_SFLOAT)]
    model_3: [f32; 4],
    #[format(R32G32B32A32_SFLOAT)]
    normal_0: [f32; 4],
    #[format(R32G32B32A32_SFLOAT)]
    normal_1: [f32; 4],
    #[format(R32G32B32A32_SFLOAT)]
    normal_2: [f32; 4],
    #[format(R32G32B32A32_SFLOAT)]
    tint: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct TextureKey(u64);

/// The key of the presenter's one white pixel, which it uploads first.
const WHITE_TEXTURE: TextureKey = TextureKey(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct CubemapTextureKey(u64);

/// What a vertex has besides `GpuVertex` for custom shaders on meshes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Zeroable, Pod, Vertex)]
struct GpuSurfaceVertex {
    #[format(R32G32B32_SFLOAT)]
    surface_position: [f32; 3],
    #[format(R32G32B32_SFLOAT)]
    surface_normal: [f32; 3],
    #[format(R32G32B32_SFLOAT)]
    surface_view: [f32; 3],
    #[format(R32G32B32A32_SFLOAT)]
    surface_base: [f32; 4],
}

impl From<crate::shader::Surface> for GpuSurfaceVertex {
    fn from(surface: crate::shader::Surface) -> Self {
        Self {
            surface_position: surface.position,
            surface_normal: surface.normal,
            surface_view: surface.view,
            surface_base: surface.base_color,
        }
    }
}

struct TextureBatch {
    texture: TextureKey,
    filter: TextureFilter,
    vertices: Vec<GpuVertex>,
    shader: BatchShaderState,
    /// One for each vertex if the shader reads them and this is a mesh.
    surface: Vec<GpuSurfaceVertex>,
}

thread_local! {
    /// Memory of vertex lists that were drawn, for the next frame's. Lists of
    /// many vertices would otherwise be copied each time they outgrow theirs.
    static SPARE_VERTICES: std::cell::RefCell<Vec<Vec<GpuVertex>>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// An empty vertex list, with room if there is any to reuse.
fn spare_vertices() -> Vec<GpuVertex> {
    SPARE_VERTICES.with_borrow_mut(Vec::pop).unwrap_or_default()
}

impl Drop for TextureBatch {
    fn drop(&mut self) {
        // Small lists are quick to make, and huge ones take too much memory.
        if (512..1 << 20).contains(&self.vertices.capacity()) {
            let mut vertices = std::mem::take(&mut self.vertices);
            vertices.clear();
            let _ = SPARE_VERTICES.try_with(|spare| {
                let mut spare = spare.borrow_mut();
                if spare.len() < 8 {
                    spare.push(vertices);
                }
            });
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, BufferContents)]
struct NativeMeshUniformBuffer {
    slots: [[f32; 4]; NATIVE_MESH_UNIFORM_SLOTS],
}

#[repr(C)]
#[derive(Clone, Copy, BufferContents)]
struct NativeShadowUniformBuffer {
    slots: [[f32; 4]; NATIVE_SHADOW_UNIFORM_SLOTS],
}

/// Joint matrices, column by column.
type SkinPalette = Subbuffer<[[f32; 16]]>;

/// A frame's occluder grid on the GPU.
#[derive(Clone)]
struct NativeOccluders {
    shapes: Subbuffer<[[f32; 4]]>,
    cells: Subbuffer<[u32]>,
    /// Cells per unit, across and up.
    scale: [f32; 2],
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct NativeMeshBatchKey {
    mesh_identity: usize,
    mesh_revision: u64,
    first_index: u32,
    index_count: u32,
    /// Alpha mode and which maps the material has. Its numbers are in the
    /// frame's material table, so parts differing only there share a draw.
    material_flags: [u8; 2],
    texture: TextureKey,
    normal_texture: TextureKey,
    metallic_roughness_texture: TextureKey,
    emissive_texture: TextureKey,
    environment_texture: TextureKey,
    environment_cubemap: CubemapTextureKey,
    reflection_probe_cubemap: CubemapTextureKey,
    double_sided: bool,
    receives_shadows: bool,
    filter: Option<TextureFilter>,
    surface_shader: u8,
    view_projection_bits: [u32; 16],
}

/// Everything besides its transform and tint that decides how a mesh is drawn.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct NativeMeshReuseKey {
    mesh_identity: usize,
    mesh_revision: u64,
    materials: MaterialRevisions,
    double_sided: bool,
    receives_shadows: bool,
    filter: Option<TextureFilter>,
    surface_shader: u8,
    view: u32,
}

/// Identity and revision of each material override. Most meshes have at most
/// one, which needs no allocation.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct MaterialRevisions {
    count: usize,
    first: Option<(usize, u64)>,
    rest: Vec<Option<(usize, u64)>>,
}

impl MaterialRevisions {
    fn new(materials: &[Option<crate::mesh::MaterialHandle>]) -> Result<Self, String> {
        let revision = |material: &Option<crate::mesh::MaterialHandle>| {
            material
                .as_ref()
                .map(|material| material.revision().map(|revision| (material.identity(), revision)))
                .transpose()
                .map_err(|error| error.to_string())
        };
        Ok(Self {
            count: materials.len(),
            first: materials.first().map(revision).transpose()?.flatten(),
            rest: materials.iter().skip(1).map(revision).collect::<Result<_, _>>()?,
        })
    }
}

type FastMap<K, V> = HashMap<K, V, std::hash::BuildHasherDefault<crate::hierarchy::IdHasher>>;

#[derive(Clone)]
struct NativeMeshBatch {
    key: NativeMeshBatchKey,
    vertex_buffer: Subbuffer<[NativeMeshVertex]>,
    index_buffer: Subbuffer<[u32]>,
    first_index: u32,
    index_count: u32,
    texture: TextureKey,
    normal_texture: TextureKey,
    metallic_roughness_texture: TextureKey,
    emissive_texture: TextureKey,
    environment_texture: TextureKey,
    environment_cubemap: CubemapTextureKey,
    reflection_probe_cubemap: CubemapTextureKey,
    filter: TextureFilter,
    uniforms: Box<NativeMeshUniformBuffer>,
    skin: Option<SkinPalette>,
    double_sided: bool,
    instances: Vec<NativeMeshInstance>,
    instancing_allowed: bool,
    transparent: bool,
    sort_depth: f32,
}

#[derive(Clone)]
struct NativeShadowBatch {
    geometry_stamp: (u64, u64),
    pose_stamp: Option<(usize, u64)>,
    tile: usize,
    texture: TextureKey,
    texture_revision: u64,
    filter: TextureFilter,
    vertex_buffer: Subbuffer<[NativeMeshVertex]>,
    index_buffer: Subbuffer<[u32]>,
    first_index: u32,
    index_count: u32,
    uniforms: NativeShadowUniformBuffer,
    skin: Option<SkinPalette>,
    instances: Vec<NativeMeshInstance>,
}

/// The maps and batches the shadow atlas was last drawn from.
struct ShadowFrame {
    maps: NativeShadowConfig,
    batches: Vec<NativeShadowBatch>,
}

impl ShadowFrame {
    /// Whether drawing `self` again would give the same atlas as `other`.
    fn draws_same(&self, other: &Self) -> bool {
        self.maps == other.maps
            && self.batches.len() == other.batches.len()
            && self.batches.iter().zip(&other.batches).all(|(a, b)| a.draws_same(b))
    }
}

impl NativeShadowBatch {
    fn draws_same(&self, other: &Self) -> bool {
        self.geometry_stamp == other.geometry_stamp
            && self.pose_stamp == other.pose_stamp
            && self.tile == other.tile
            && self.first_index == other.first_index
            && self.index_count == other.index_count
            && (self.texture, self.texture_revision) == (other.texture, other.texture_revision)
            && self.filter == other.filter
            // Base alpha, cutoff and whether the texture masks.
            && self.uniforms.slots == other.uniforms.slots
            && self.instances.len() == other.instances.len()
            && self.instances.iter().zip(&other.instances).all(|(a, b)| {
                (a.model_0, a.model_1, a.model_2, a.model_3) == (b.model_0, b.model_1, b.model_2, b.model_3)
            })
    }
}

/// How to draw one submesh of a mesh.
enum NativeMeshPart {
    /// Another instance of the batch at this index.
    Joins(usize, NativeMeshInstance),
    New(NativeMeshBatch),
}

/// One material in the mesh shader's `Materials` table.
type MaterialValues = [[f32; 4]; 3];

/// The materials of a frame, each once.
#[derive(Default)]
struct MaterialTable {
    values: Vec<[f32; 4]>,
    indices: FastMap<[u32; 12], u32>,
    /// The upload of `values` as of `uploaded_values`.
    uploaded: Option<Subbuffer<[[f32; 4]]>>,
    uploaded_values: Vec<[f32; 4]>,
}

impl MaterialTable {
    fn clear(&mut self) {
        self.values.clear();
        self.indices.clear();
    }

    fn index(&mut self, values: MaterialValues) -> u32 {
        let bits: [u32; 12] = bytemuck::cast(values);
        *self.indices.entry(bits).or_insert_with(|| {
            self.values.extend(values);
            (self.values.len() / values.len() - 1) as u32
        })
    }
}

/// Where the shadows of one submesh go, by shadow map.
struct ShadowPart {
    batches: [Option<usize>; crate::render3d::MAX_SHADOW_MAPS_3D],
}

type NativeShadowConfig = [Option<crate::render3d::ShadowMap3D>; crate::render3d::MAX_SHADOW_MAPS_3D];

#[derive(Clone, Copy, Debug)]
struct NativeEnvironmentLighting {
    panorama_texture: TextureKey,
    cubemap_texture: CubemapTextureKey,
    mode: f32,
    intensity: f32,
    rotation_radians: f32,
    /// The level of an HDR panorama that the roughest materials reflect.
    hdr_level: f32,
    fog: Option<crate::environment3d::Fog3D>,
    ambient: Option<[[f32; 3]; 2]>,
    reflection_probe: Option<NativeReflectionProbeLighting>,
    /// Environment3D shadow colour, linear (black: plain shadows).
    shadow_tint: [f32; 3],
}

#[derive(Clone, Copy, Debug)]
struct NativeReflectionProbeLighting {
    cubemap_texture: CubemapTextureKey,
    intensity: f32,
    rotation_radians: f32,
    blend_weight: f32,
}

#[derive(Clone, Debug)]
struct NativeReflectionProbe {
    probe: crate::render3d::ReflectionProbe3D,
    cubemap_texture: CubemapTextureKey,
}

#[derive(Clone, Copy)]
struct NativeAmbientOcclusion {
    settings: crate::environment3d::AmbientOcclusion3D,
    /// Occluder grid cells per unit, across and up.
    scale: [f32; 2],
}

#[derive(Clone, Copy, Default)]
struct NativeMaterialTextureKeys {
    base_color: Option<TextureKey>,
    normal: Option<TextureKey>,
    metallic_roughness: Option<TextureKey>,
    emissive: Option<TextureKey>,
}

/// Draws the 2D batches of a frame from one buffer.
struct TransientDraws {
    vertices: Subbuffer<[GpuVertex]>,
    /// The first vertex of the next batch.
    first: u32,
    /// The pipeline of the last batch. `None` once anything but a 2D batch
    /// was drawn, which can also leave another vertex buffer.
    pipeline: Option<Arc<GraphicsPipeline>>,
}

impl TransientDraws {
    fn new(vertices: Subbuffer<[GpuVertex]>) -> Self {
        Self { vertices, first: 0, pipeline: None }
    }
}

/// The draws of a frame, while its commands are gone through.
#[derive(Default)]
struct BatchList {
    batches: Vec<RenderBatch>,
    /// The batch that the next shape may join.
    current: Option<TextureBatch>,
    /// Shapes are trimmed to it, in clip space.
    clip: Option<[f32; 4]>,
}

impl BatchList {
    /// Whatever comes next is drawn separately.
    fn close(&mut self) {
        self.batches.extend(self.current.take().map(RenderBatch::Transient));
    }

    fn finish(mut self) -> Vec<RenderBatch> {
        self.close();
        self.batches
    }
}

enum RenderBatch {
    Canvas(canvas::CanvasBatch),
    Transient(TextureBatch),
    NativeMesh(NativeMeshBatch),
}

#[derive(Clone)]
struct CachedGpuMesh {
    revision: u64,
    vertex_buffer: Subbuffer<[NativeMeshVertex]>,
    index_buffer: Subbuffer<[u32]>,
    bytes: usize,
    last_used: u64,
}

/// An image that the current frame draws.
#[derive(Clone, Copy)]
struct FrameImage {
    texture: TextureKey,
    size: (u32, u32),
    has_mipmaps: bool,
}

struct CachedTexture {
    has_alpha: bool,
    revision: u64,
    view: Arc<ImageView>,
    descriptor_nearest: Arc<PersistentDescriptorSet>,
    descriptor_linear: Arc<PersistentDescriptorSet>,
    descriptor_smooth: Arc<PersistentDescriptorSet>,
}

impl CachedTexture {
    /// Whether every smaller version there can be is there. Render targets
    /// never have any.
    fn has_mipmaps(&self) -> bool {
        let image = self.view.image();
        let [width, height, _] = image.extent();
        !image.usage().intersects(ImageUsage::TRANSFER_DST)
            || image.mip_levels() == vulkano::image::max_mip_levels([width, height, 1])
    }
}

struct CachedCubemap {
    revisions: [u64; 6],
    view: Arc<ImageView>,
    last_used: u64,
}

fn native_gpu_skinning(snapshot: &crate::mesh::MeshSnapshot) -> bool {
    snapshot.geometry_revision == 0
        && snapshot.mesh.armature.as_ref().is_some_and(|armature| {
            !armature.joints.is_empty()
                && armature.joints.len() <= MAX_NATIVE_SKIN_JOINTS
                && armature.pose_palette.len() == armature.joints.len()
        })
}

fn native_mesh_upload_revision(snapshot: &crate::mesh::MeshSnapshot) -> u64 {
    if native_gpu_skinning(snapshot) {
        snapshot.geometry_revision
    } else {
        snapshot.revision
    }
}

fn environment_scaled_color(color: Color, intensity: f32) -> Color {
    let intensity = if intensity.is_finite() {
        intensity.max(0.0)
    } else {
        1.0
    };
    Color::rgba(
        (color.r as f32 * intensity).clamp(0.0, 255.0).round() as u8,
        (color.g as f32 * intensity).clamp(0.0, 255.0).round() as u8,
        (color.b as f32 * intensity).clamp(0.0, 255.0).round() as u8,
        color.a,
    )
}

fn environment_clear_color(
    environment: &crate::environment3d::Environment3D,
    fallback: Color,
) -> Color {
    if environment.enabled && environment.mode == crate::environment3d::EnvironmentMode3D::Solid {
        environment_scaled_color(environment.solid, environment.intensity)
    } else {
        fallback
    }
}

// The native HDR path does bloom and tone mapping first, in linear light. 2D
// scenes are drawn in display colours instead and go through every effect in
// its authored order, like in the software renderer.
fn needs_2d_post_process(
    commands: &[DrawCommand],
    stack: &crate::post_process::PostProcessStack,
) -> bool {
    stack.enabled
        && stack.effects.iter().any(|pass| pass.enabled)
        && !commands.iter().any(|command| {
            matches!(
                command,
                DrawCommand::Mesh3D(_) | DrawCommand::Particles3D(_)
            ) || renderer::command_uses_custom_shader(command)
        })
}

fn native_tonemap_settings(stack: &crate::post_process::PostProcessStack) -> NativeTonemapSettings {
    if !stack.enabled {
        return NativeTonemapSettings::default();
    }
    stack
        .effects
        .iter()
        .rev()
        .find_map(|pass| {
            if !pass.enabled {
                return None;
            }
            let crate::post_process::Effect::ExposureTonemap(config) = pass.effect else {
                return None;
            };
            Some(config.into())
        })
        .unwrap_or_default()
}

fn native_bloom_settings(
    stack: &crate::post_process::PostProcessStack,
) -> Option<NativeBloomSettings> {
    if !stack.enabled {
        return None;
    }
    stack.effects.iter().rev().find_map(|pass| {
        if !pass.enabled {
            return None;
        }
        let crate::post_process::Effect::Bloom(config) = pass.effect else {
            return None;
        };
        let intensity = if config.intensity.is_finite() {
            config.intensity.clamp(0.0, 64.0)
        } else {
            0.0
        };
        let radius = config.radius.min(64);
        if intensity == 0.0 || radius == 0 {
            return None;
        }
        Some(NativeBloomSettings {
            soft: config.soft,
            threshold: if config.threshold.is_finite() {
                config.threshold.clamp(0.0, 1.0)
            } else {
                0.0
            },
            intensity,
            // Targets are half resolution, so retain the authored full-size
            // footprint with a bounded 1..32 sample radius per axis.
            radius: radius.div_ceil(2) as f32,
        })
    })
}

/// A prepared light-map composite: the multiply pipeline, the uploaded light-map
/// texture descriptor, and a fullscreen quad. Drawn last, it multiplies the
/// light over the finished scene.
#[derive(Clone)]
struct LightComposite {
    pipeline: Arc<GraphicsPipeline>,
    descriptor: Arc<PersistentDescriptorSet>,
    vertex_buffer: vulkano::buffer::Subbuffer<[GpuVertex]>,
}

struct CachedLightComposite {
    generation: u64,
    composite: LightComposite,
}

// Generated images (camera frames, procedural images, and rasterized text)
// must not pin Vulkan textures forever after their Luau handles disappear.
// Keep a generous working set, but retire entries that have not participated
// in a frame for several seconds.
const GPU_TEXTURE_IDLE_FRAMES: u64 = 300;
const GPU_IMAGE_CACHE_LIMIT: usize = 256;
const GPU_CUBEMAP_CACHE_LIMIT: usize = 32;
const GPU_TEXT_CACHE_LIMIT: usize = 256;
const GPU_MESH_IDLE_FRAMES: u64 = 600;
const GPU_MESH_CACHE_LIMIT: usize = 512;
const GPU_MESH_CACHE_BYTE_LIMIT: usize = 512 * 1024 * 1024;

/// Log a GPU-composite failure once. Lighting then falls back to unlit rather
/// than failing the frame.
fn warn_light_composite_once(error: &str) {
    use std::sync::Once;
    static WARN: Once = Once::new();
    WARN.call_once(|| {
        eprintln!("lighting: GPU composite unavailable, rendering scene unlit ({error})");
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum DepthMode {
    Disabled,
    Opaque,
    Transparent,
}

/// How a batch is drawn. Shapes compare it to see whether they can share a
/// draw, so the parts only custom shaders have are kept elsewhere.
#[derive(Clone, Debug)]
struct BatchShaderState {
    depth: DepthMode,
    custom: Option<Arc<CustomShaderState>>,
}

#[derive(Debug, PartialEq)]
struct CustomShaderState {
    pipeline_key: u64,
    fragment_source: ShaderSource,
    uses_uniform_buffer: bool,
    uses_surface: bool,
    uniform_slots: [[f32; 4]; crate::shader::MAX_SHADER_FLOAT_UNIFORMS],
    extra_textures: Vec<(u32, TextureKey)>,
    extra_cubemaps: Vec<(u32, CubemapTextureKey)>,
}

impl PartialEq for BatchShaderState {
    fn eq(&self, other: &Self) -> bool {
        self.depth == other.depth
            && match (&self.custom, &other.custom) {
                (Some(custom), Some(other)) => Arc::ptr_eq(custom, other) || custom == other,
                (None, None) => true,
                _ => false,
            }
    }
}

impl BatchShaderState {
    fn default_pipeline() -> Self {
        Self { depth: DepthMode::Disabled, custom: None }
    }

    fn pipeline_key(&self) -> u64 {
        self.custom.as_ref().map_or(0, |custom| custom.pipeline_key)
    }
}

#[repr(C)]
#[derive(Clone, Copy, BufferContents)]
struct ShaderUniformBuffer {
    slots: [[f32; 4]; crate::shader::MAX_SHADER_FLOAT_UNIFORMS],
}

#[repr(C)]
#[derive(Clone, Copy, BufferContents)]
struct TonemapUniformBuffer {
    /// exposure stops, operator (0 none / 1 Reinhard / 2 ACES), gamma, unused
    settings: [f32; 4],
    alpha_settings: [f32; 4],
    effect_info: [f32; 4],
    effect_uv: [f32; 4],
    effects: [[f32; 4]; NATIVE_SCREEN_EFFECTS],
}

/// Colour effects the present shader can apply in one pass.
const NATIVE_SCREEN_EFFECTS: usize = 8;

/// The post-process stack's screen effects, in the present shader's terms.
/// Pixelate and chromatic aberration move where the frame is sampled; the
/// rest recolour each pixel in stack order. A stack with any other effect
/// goes through `screen_effects.rs` instead.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct NativeScreenEffects {
    pixelate: f32,
    chromatic: [f32; 2],
    pixelate_first: bool,
    count: usize,
    effects: [[f32; 4]; NATIVE_SCREEN_EFFECTS],
}

impl NativeScreenEffects {
    fn is_empty(&self) -> bool {
        self.pixelate <= 1.0 && self.chromatic == [0.0, 0.0] && self.count == 0
    }

    fn uniforms(&self, logical: [u32; 2]) -> ([f32; 4], [f32; 4], [[f32; 4]; NATIVE_SCREEN_EFFECTS]) {
        if self.is_empty() {
            return ([0.0; 4], [0.0; 4], [[0.0; 4]; NATIVE_SCREEN_EFFECTS]);
        }
        (
            [
                logical[0].max(1) as f32,
                logical[1].max(1) as f32,
                self.count as f32,
                self.pixelate_first as u8 as f32,
            ],
            [self.pixelate, self.chromatic[0], self.chromatic[1], 0.0],
            self.effects,
        )
    }
}

fn native_screen_effects(stack: &crate::post_process::PostProcessStack) -> NativeScreenEffects {
    use crate::post_process::Effect;
    let mut out = NativeScreenEffects::default();
    if !stack.enabled {
        return out;
    }
    let finite = |value: f32, fallback: f32| if value.is_finite() { value } else { fallback };
    let mut pixelate_at = None;
    let mut chromatic_at = None;
    for (index, pass) in stack.effects.iter().enumerate() {
        if !pass.enabled {
            continue;
        }
        let colour = match pass.effect {
            Effect::Pixelate(config) => {
                out.pixelate = config.block_size.clamp(1, 4096) as f32;
                pixelate_at = Some(index);
                None
            }
            Effect::ChromaticAberration(config) => {
                let distance = finite(config.offset_pixels, 0.0).clamp(-4096.0, 4096.0);
                if distance.abs() >= 0.5 {
                    let angle = finite(config.angle_degrees, 0.0).to_radians();
                    out.chromatic = [
                        (distance * angle.cos()).round(),
                        (distance * angle.sin()).round(),
                    ];
                    chromatic_at = Some(index);
                }
                None
            }
            Effect::Quantization(config) => Some([
                1.0,
                config.levels.max(2) as f32,
                finite(config.dither_strength, 0.0).clamp(0.0, 1.0),
                0.0,
            ]),
            Effect::Vignette(config) => Some([
                2.0,
                finite(config.strength, 0.0).clamp(0.0, 1.0),
                finite(config.radius, 0.0).clamp(0.0, 1.0),
                finite(config.softness, 0.0).clamp(0.0001, 1.0),
            ]),
            Effect::Grayscale(config) => {
                Some([3.0, finite(config.amount, 0.0).clamp(0.0, 1.0), 0.0, 0.0])
            }
            Effect::Invert(config) => {
                Some([4.0, finite(config.amount, 0.0).clamp(0.0, 1.0), 0.0, 0.0])
            }
            Effect::BrightnessContrastSaturation(config) => Some([
                5.0,
                finite(config.brightness, 0.0).clamp(-1.0, 1.0),
                finite(config.contrast, 0.0).clamp(-1.0, 4.0),
                finite(config.saturation, 0.0).clamp(-1.0, 4.0),
            ]),
            // Bloom and tonemapping run natively; the effect chain has the rest.
            _ => None,
        };
        if let Some(effect) = colour
            && out.count < NATIVE_SCREEN_EFFECTS
        {
            out.effects[out.count] = effect;
            out.count += 1;
        }
    }
    out.pixelate_first = matches!((pixelate_at, chromatic_at), (Some(p), Some(c)) if p < c);
    out
}

/// Which part of finishing a frame the tone-map shader does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TonemapStage {
    /// Tone-map the scene and lay the HUD over it.
    Whole,
    /// Tone-map the scene for the effect chain.
    Develop,
    /// The same for a frame that is in display colours already.
    DevelopDisplay,
    /// Lay the HUD over what the effect chain made.
    Finish,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct NativeTonemapSettings {
    exposure: f32,
    operator: f32,
    gamma: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct NativeBloomSettings {
    soft: bool,
    threshold: f32,
    intensity: f32,
    radius: f32,
}

impl From<crate::post_process::ExposureTonemapConfig> for NativeTonemapSettings {
    fn from(config: crate::post_process::ExposureTonemapConfig) -> Self {
        Self {
            exposure: if config.exposure.is_finite() { config.exposure.clamp(-24.0, 24.0) } else { 0.0 },
            operator: config.operator as u8 as f32,
            gamma: if config.gamma.is_finite() { config.gamma.clamp(0.1, 8.0) } else { 2.2 },
        }
    }
}

impl Default for NativeTonemapSettings {
    fn default() -> Self {
        Self {
            exposure: 0.0,
            operator: 0.0,
            gamma: 2.2,
        }
    }
}

mod builtin_shaders;
#[cfg(all(test, feature = "shader-compiler"))]
pub(crate) use builtin_shaders::check_fragment as check_fragment_shader;
use builtin_shaders::{BuiltinShader, ShaderSource};
mod render_target;
mod screen_effects;
mod canvas;
mod text_atlas;
mod texture_uploads;
#[cfg(all(test, target_os = "linux"))]
pub(crate) mod benchmark;
#[cfg(all(test, target_os = "linux"))]
mod benchmark_2d;

struct PerfOverlayDraw {
    pipeline: Arc<GraphicsPipeline>,
    descriptor: Arc<PersistentDescriptorSet>,
    viewport: Viewport,
}

pub(crate) struct VulkanPresenter {
    offscreen_targets: HashMap<usize, render_target::RenderTarget>,
    transparent_window: bool,
    premultiplied_window_alpha: bool,
    device: Arc<Device>,
    queue: Arc<Queue>,
    swapchain: Arc<Swapchain>,
    images: Vec<Arc<Image>>,
    memory_allocator: Arc<StandardMemoryAllocator>,
    command_buffer_allocator: StandardCommandBufferAllocator,
    descriptor_set_allocator: StandardDescriptorSetAllocator,
    previous_submission: Option<FenceSignalFuture<Box<dyn GpuFuture>>>,
    /// Linear floating-point scene pass. It is intentionally singular while
    /// frame submission is serialized; move to per-frame targets with multiple
    /// in-flight frames.
    render_pass: Arc<RenderPass>,
    hdr_framebuffer: Arc<Framebuffer>,
    hdr_view: Arc<ImageView>,
    present_render_pass: Arc<RenderPass>,
    offscreen_render_pass: Arc<RenderPass>,
    present_framebuffers: Vec<Arc<Framebuffer>>,
    present_pipeline: Arc<GraphicsPipeline>,
    perf_pipeline: Option<Arc<GraphicsPipeline>>,
    perf_texture: Option<TextureKey>,
    present_vertex_buffer: Subbuffer<[GpuVertex]>,
    /// Optional RGBA8 tonemapped target and host buffer used only by embedded
    /// Game View/readback tests. Normal windowed Vulkan pays no copy cost.
    capture_enabled: bool,
    /// Render and capture frames without ever presenting them, so an
    /// editor-embedded game never maps its window (Wayland shows any window
    /// that presents, even one created invisible).
    headless: bool,
    /// This frame's screen effects for the present shader, and the logical
    /// frame size their pixel units refer to.
    screen_effects: NativeScreenEffects,
    screen_effects_size: [u32; 2],
    /// Passes for effects the present shader cannot do by itself.
    frame_effects: Option<screen_effects::FrameEffects>,
    effect_pipelines: Option<screen_effects::EffectPipelines>,
    depth_render_pass: Option<(SampleCount, Arc<RenderPass>)>,
    effect_targets: Option<screen_effects::EffectTargets>,
    capture_render_pass: Option<Arc<RenderPass>>,
    capture_framebuffer: Option<Arc<Framebuffer>>,
    capture_view: Option<Arc<ImageView>>,
    capture_pipeline: Option<Arc<GraphicsPipeline>>,
    capture_buffer: Option<Subbuffer<[u8]>>,
    capture_pixels: Vec<u8>,
    capture_extent: [u32; 2],
    bloom_render_pass: Arc<RenderPass>,
    bloom_framebuffers: [Arc<Framebuffer>; 2],
    bloom_views: [Arc<ImageView>; 2],
    bloom_extract_pipeline: Arc<GraphicsPipeline>,
    bloom_blur_pipeline: Arc<GraphicsPipeline>,
    bloom_extent: [u32; 2],
    pipeline: Arc<GraphicsPipeline>,
    canvas_pipeline: Option<Arc<GraphicsPipeline>>,
    native_mesh_pipelines: [[Arc<GraphicsPipeline>; 2]; 2],
    shadow_framebuffer: Arc<Framebuffer>,
    shadow_view: Arc<ImageView>,
    shadow_pipeline: Arc<GraphicsPipeline>,
    shadow_initialized: bool,
    shadow_frame: Option<ShadowFrame>,
    /// Occluders of the last frame that used ambient occlusion, their radius,
    /// and the grid built from them.
    occluder_cache: Option<(Vec<crate::render3d::AmbientOccluder3D>, f32, NativeOccluders)>,
    /// Bound where a mesh has no skin or a scene has no ambient occlusion.
    empty_occluders: Option<NativeOccluders>,
    materials: MaterialTable,
    frame_occluders: Option<NativeOccluders>,
    empty_skin: Option<SkinPalette>,
    /// Joint matrices by mesh, with the revision they were uploaded for.
    skin_cache: HashMap<usize, (u64, SkinPalette, u64)>,
    /// Lazily-created multiply-blend pipeline for the light-map composite.
    composite_pipeline: Option<Arc<GraphicsPipeline>>,
    /// Draws 2D batches in display colours. Made when a frame needs it.
    display_pipeline: Option<Arc<GraphicsPipeline>>,
    light_map_cache: crate::lighting::LightMapCache,
    light_composite_cache: Option<CachedLightComposite>,
    /// The light map of `light_composite_cache`, until a frame has uploaded it.
    light_map_upload: Option<(Subbuffer<[u8]>, Arc<Image>)>,
    /// Draws a HUD that has custom shaders.
    hud_renderer: Option<renderer::SoftwareRenderer>,
    hud_texture: Option<TextureKey>,
    recreate_swapchain: bool,
    nearest_sampler: Arc<Sampler>,
    linear_sampler: Arc<Sampler>,
    /// Trilinear (and anisotropic, when the device allows it) sampler used by
    /// `TextureFilter::Smooth`; reads the mip chain built at upload time.
    smooth_sampler: Arc<Sampler>,
    /// Repeating variants for 3D material textures: glTF and box-mapped
    /// materials tile UVs outside [0, 1].
    repeat_samplers: [Arc<Sampler>; 3],
    supported_samples: SampleCounts,
    msaa_samples: SampleCount,
    white_texture: TextureKey,
    white_cubemap: CubemapTextureKey,
    texture_cache: FastMap<TextureKey, CachedTexture>,
    cubemap_cache: HashMap<CubemapTextureKey, CachedCubemap>,
    cubemap_cache_keys: HashMap<[usize; 6], CubemapTextureKey>,
    shader_cache: HashMap<(u64, DepthMode), Arc<GraphicsPipeline>>,
    frame_shader_states: HashMap<usize, BatchShaderState>,
    /// The images this frame draws, which are looked up once each.
    frame_images: FastMap<usize, FrameImage>,
    image_cache_keys: FastMap<usize, TextureKey>,
    image_cache_last_used: FastMap<usize, u64>,
    /// The skies among the images, by image, with the frame that last used them.
    hdr_textures: FastMap<usize, (TextureKey, u64)>,
    pending_uploads: texture_uploads::PendingUploads,
    text_atlas: text_atlas::TextAtlas,
    /// Texts with a texture of their own.
    text_cache: HashMap<u64, TextureKey>,
    text_cache_last_used: HashMap<u64, u64>,
    mesh_cache: HashMap<u64, CachedGpuMesh>,
    mesh_cache_bytes: usize,
    frame_serial: u64,
    next_texture_key: u64,
    next_cubemap_key: u64,
}

/// Vulkan on a Mac is MoltenVK, which leaves out a few features and is only
/// listed for programs that ask for such drivers. vulkano ignores this where the
/// loader doesn't know it.
pub(crate) const VULKAN_INSTANCE_FLAGS: vulkano::instance::InstanceCreateFlags =
    vulkano::instance::InstanceCreateFlags::ENUMERATE_PORTABILITY;

/// The computer's Vulkan loader. A Mac has none of its own: this uses the
/// MoltenVK that a game brings along, or else the one from the Vulkan SDK or
/// Homebrew, whose folder macOS doesn't search on Apple silicon.
pub(crate) fn vulkan_library() -> Result<Arc<VulkanLibrary>, String> {
    #[cfg(target_os = "macos")]
    {
        let load = |path: std::path::PathBuf| {
            // SAFETY: these files are the Khronos loader or MoltenVK.
            let loader = unsafe { vulkano::library::DynamicLibraryLoader::new(path) }.ok()?;
            VulkanLibrary::with_loader(loader).ok()
        };
        let game = std::env::var_os("NEOLOVE_LAUNCHER_PATH")
            .map(std::path::PathBuf::from)
            .and_then(|game| Some(game.parent()?.to_path_buf()));
        if let Some(library) = game.and_then(|folder| {
            ["../Frameworks/libMoltenVK.dylib", "vulkan/libMoltenVK.dylib"]
                .into_iter()
                .find_map(|name| load(folder.join(name)))
        }) {
            return Ok(library);
        }
        if let Ok(library) = VulkanLibrary::new() {
            return Ok(library);
        }
        ["libvulkan.1.dylib", "libMoltenVK.dylib"]
            .into_iter()
            .find_map(|name| load(std::path::Path::new("/opt/homebrew/lib").join(name)))
            .ok_or_else(|| "MoltenVK was not found; `brew install molten-vk` installs it".into())
    }
    #[cfg(not(target_os = "macos"))]
    VulkanLibrary::new().map_err(|error| error.to_string())
}

impl VulkanPresenter {
    #[cfg(not(neolove_packaged))]
    pub(crate) fn presentation_queue(&self) -> Arc<Queue> {
        self.queue.clone()
    }

    #[cfg(not(neolove_packaged))]
    pub(crate) fn finish_presenting(&mut self) -> Result<(), String> {
        self.wait_for_previous_submission()?;
        self.queue
            .with(|mut queue| queue.wait_idle())
            .map_err(|error| error.to_string())
    }

    pub(crate) fn device_name(&self) -> &str {
        &self.device.physical_device().properties().device_name
    }
    pub(crate) fn new(
        event_loop: &EventLoop<()>,
        window: Arc<Window>,
    ) -> Result<(Self, Arc<Surface>), String> {
        Self::new_transparent(event_loop, window, false)
    }

    pub(crate) fn new_transparent(
        event_loop: &EventLoop<()>,
        window: Arc<Window>,
        transparent: bool,
    ) -> Result<(Self, Arc<Surface>), String> {
        Self::with_library(vulkan_library()?, event_loop, window, transparent)
    }

    /// A software Vulkan driver shipped beside the game, for computers without
    /// a working GPU driver: `vulkan/*.json` names the driver, and an optional
    /// `vulkan/vulkan-1.dll` or `vulkan/libvulkan.so.1` is the loader when the
    /// system has none. Mesa's lavapipe runs shaders far faster than the
    /// built-in software renderer, which interprets them pixel by pixel.
    pub(crate) fn new_bundled_software(
        event_loop: &EventLoop<()>,
        window: Arc<Window>,
    ) -> Result<(Self, Arc<Surface>), String> {
        let folder = std::env::var_os("NEOLOVE_LAUNCHER_PATH")
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::current_exe().ok())
            .and_then(|path| path.parent().map(|parent| parent.join("vulkan")))
            .ok_or("no game folder")?;
        let manifest = std::fs::read_dir(&folder)
            .map_err(|_| format!("no bundled Vulkan driver in {}", folder.display()))?
            .flatten()
            .map(|entry| entry.path())
            .find(|path| path.extension().is_some_and(|extension| extension == "json"))
            .ok_or_else(|| format!("no Vulkan driver manifest in {}", folder.display()))?;
        // SAFETY: only this thread touches the environment while the window starts.
        unsafe {
            std::env::set_var("VK_DRIVER_FILES", &manifest);
            std::env::set_var("VK_ICD_FILENAMES", &manifest);
        }
        let loader = folder.join(if cfg!(windows) {
            "vulkan-1.dll"
        } else if cfg!(target_os = "macos") {
            "libvulkan.1.dylib"
        } else {
            "libvulkan.so.1"
        });
        let library = if loader.is_file() {
            // SAFETY: the loader is the Khronos Vulkan loader shipped with the game.
            let loader = unsafe { vulkano::library::DynamicLibraryLoader::new(&loader) }
                .map_err(|e| e.to_string())?;
            VulkanLibrary::with_loader(loader).map_err(|e| e.to_string())?
        } else {
            VulkanLibrary::new().map_err(|e| e.to_string())?
        };
        Self::with_library(library, event_loop, window, false)
    }

    fn with_library(
        library: Arc<VulkanLibrary>,
        event_loop: &EventLoop<()>,
        window: Arc<Window>,
        transparent: bool,
    ) -> Result<(Self, Arc<Surface>), String> {
        let instance = vulkano::instance::Instance::new(
            library,
            vulkano::instance::InstanceCreateInfo {
                flags: VULKAN_INSTANCE_FLAGS,
                enabled_extensions: Surface::required_extensions(event_loop),
                max_api_version: Some(Version::V1_1),
                ..Default::default()
            },
        )
        .map_err(|e| e.to_string())?;
        Self::from_instance(instance, window, transparent)
    }

    pub(crate) fn from_instance(instance: Arc<vulkano::instance::Instance>, window: Arc<Window>, transparent: bool) -> Result<(Self, Arc<Surface>), String> {
        Self::from_instance_with_queue(instance, window, transparent, None)
    }

    pub(crate) fn from_instance_with_queue(
        instance: Arc<vulkano::instance::Instance>,
        window: Arc<Window>,
        transparent: bool,
        shared_queue: Option<Arc<Queue>>,
    ) -> Result<(Self, Arc<Surface>), String> {
        let surface = Surface::from_window(instance.clone(), window).map_err(|e| e.to_string())?;

        let (device, queue) = if let Some(queue) = shared_queue {
            let device = queue.device().clone();
            if !device
                .physical_device()
                .surface_support(queue.queue_family_index(), &surface)
                .map_err(|error| error.to_string())?
            {
                return Err("the editor Vulkan queue cannot present to this window".into());
            }
            (device, queue)
        } else {
            let device_extensions = vulkano::device::DeviceExtensions {
                khr_swapchain: true,
                ..Default::default()
            };

            let (physical, queue_family_index) = instance
                .enumerate_physical_devices()
                .map_err(|e| e.to_string())?
                .filter(|physical| physical.supported_extensions().contains(&device_extensions))
                .filter_map(|physical| {
                    physical
                        .queue_family_properties()
                        .iter()
                        .enumerate()
                        .position(|(index, family)| {
                            family
                                .queue_flags
                                .intersects(vulkano::device::QueueFlags::GRAPHICS)
                                && physical
                                    .surface_support(index as u32, &surface)
                                    .unwrap_or(false)
                        })
                        .map(|index| (physical, index as u32))
                })
                .min_by_key(|(physical, _)| match physical.properties().device_type {
                    vulkano::device::physical::PhysicalDeviceType::DiscreteGpu => 0,
                    vulkano::device::physical::PhysicalDeviceType::IntegratedGpu => 1,
                    vulkano::device::physical::PhysicalDeviceType::VirtualGpu => 2,
                    vulkano::device::physical::PhysicalDeviceType::Cpu => 3,
                    _ => 4,
                })
                .ok_or_else(|| "no suitable Vulkan physical device found".to_string())?;

            let (device, mut queues) = Device::new(
                physical.clone(),
                vulkano::device::DeviceCreateInfo {
                    enabled_extensions: device_extensions,
                    // Anisotropic filtering keeps smooth-filtered sprites and
                    // 3D textures sharp at glancing angles; optional.
                    enabled_features: vulkano::device::Features {
                        sampler_anisotropy: physical.supported_features().sampler_anisotropy,
                        ..vulkano::device::Features::empty()
                    },
                    queue_create_infos: vec![vulkano::device::QueueCreateInfo {
                        queue_family_index,
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            )
            .map_err(|e| e.to_string())?;
            let queue = queues
                .next()
                .ok_or_else(|| "failed to create Vulkan queue".to_string())?;
            (device, queue)
        };
        let physical = device.physical_device();
        let supported_samples = physical.properties().framebuffer_color_sample_counts
            & physical.properties().framebuffer_depth_sample_counts;
        let msaa_samples = preferred_sample_count(Antialiasing::High, supported_samples);

        let surface_caps = physical
            .surface_capabilities(&surface, Default::default())
            .map_err(|e| e.to_string())?;
        let surface_formats = physical
            .surface_formats(&surface, Default::default())
            .map_err(|e| e.to_string())?;
        let present_modes: Vec<_> = physical
            .surface_present_modes(&surface, Default::default())
            .map_err(|e| e.to_string())?
            .collect();
        let image_format = surface_formats
            .iter()
            .find(|(format, _)| *format == Format::B8G8R8A8_UNORM)
            .map(|(format, _)| *format)
            .unwrap_or(surface_formats[0].0);
        let size = surface
            .object()
            .and_then(|object| object.downcast_ref::<Window>())
            .map(|window| window.inner_size())
            .ok_or_else(|| "surface window missing".to_string())?;
        let min_image_count = surface_caps
            .max_image_count
            .map(|limit| limit.min(surface_caps.min_image_count.max(2)))
            .unwrap_or(surface_caps.min_image_count.max(2));
        let image_usage = surface_caps.supported_usage_flags
            & (ImageUsage::COLOR_ATTACHMENT | ImageUsage::TRANSFER_DST);
        if !image_usage.intersects(ImageUsage::COLOR_ATTACHMENT) {
            return Err(format!(
                "surface does not support color-attachment swapchain images; supported usage flags: {:?}",
                surface_caps.supported_usage_flags
            ));
        }
        let present_mode = if present_modes.contains(&PresentMode::Immediate) {
            PresentMode::Immediate
        } else {
            PresentMode::Fifo
        };

        use vulkano::swapchain::CompositeAlpha;
        let composite_alpha = if transparent {
            [CompositeAlpha::PreMultiplied, CompositeAlpha::PostMultiplied].into_iter()
                .find(|candidate| surface_caps.supported_composite_alpha.into_iter().any(|alpha| alpha == *candidate))
                .ok_or_else(|| "This Vulkan surface does not support transparent window compositing".to_string())?
        } else {
            surface_caps.supported_composite_alpha.into_iter().next()
                .ok_or_else(|| "no supported composite alpha".to_string())?
        };
        let (swapchain, images) = Swapchain::new(
            device.clone(),
            surface.clone(),
            SwapchainCreateInfo {
                min_image_count,
                image_format,
                image_extent: [size.width.max(1), size.height.max(1)],
                image_usage,
                composite_alpha,
                present_mode,
                pre_transform: surface_caps.current_transform,
                ..Default::default()
            },
        )
        .map_err(|e| {
            format!(
                "swapchain creation failed: {e}; usage={image_usage:?}; present_mode={present_mode:?}; supported_present_modes={present_modes:?}"
            )
        })?;

        let memory_allocator = Arc::new(StandardMemoryAllocator::new_default(device.clone()));
        let command_buffer_allocator =
            StandardCommandBufferAllocator::new(device.clone(), Default::default());
        let descriptor_set_allocator =
            StandardDescriptorSetAllocator::new(device.clone(), Default::default());
        let render_pass = Self::create_render_pass(device.clone(), msaa_samples)?;
        let (hdr_framebuffer, hdr_view) = Self::create_hdr_framebuffer(
            render_pass.clone(),
            memory_allocator.clone(),
            [size.width.max(1), size.height.max(1), 1],
            msaa_samples,
        )?;
        let present_render_pass = Self::create_output_render_pass(
            device.clone(),
            swapchain.image_format(),
            ImageLayout::PresentSrc,
        )?;
        let offscreen_render_pass = Self::create_output_render_pass(
            device.clone(),
            swapchain.image_format(),
            ImageLayout::ShaderReadOnlyOptimal,
        )?;
        let present_framebuffers =
            Self::create_present_framebuffers(&images, present_render_pass.clone())?;
        let bloom_render_pass = Self::create_bloom_render_pass(device.clone())?;
        let bloom_extent = Self::bloom_extent(size.width, size.height);
        let (bloom_framebuffers, bloom_views) = Self::create_bloom_targets(
            bloom_render_pass.clone(),
            memory_allocator.clone(),
            bloom_extent,
        )?;
        let pipeline = Self::create_pipeline(
            device.clone(),
            render_pass.clone(),
            size.width,
            size.height,
            msaa_samples,
        )?;
        let native_mesh_pipelines = Self::create_native_mesh_pipelines(
            device.clone(),
            render_pass.clone(),
            size.width,
            size.height,
            msaa_samples,
        )?;
        let present_pipeline = Self::create_present_pipeline(
            device.clone(),
            present_render_pass.clone(),
            size.width,
            size.height,
        )?;
        let present_vertex_buffer = Self::create_fullscreen_quad(memory_allocator.clone())?;
        let bloom_extract_pipeline = Self::create_bloom_pipeline(
            device.clone(),
            bloom_render_pass.clone(),
            bloom_extent,
            BuiltinShader::BloomExtract,
        )?;
        let bloom_blur_pipeline = Self::create_bloom_pipeline(
            device.clone(),
            bloom_render_pass.clone(),
            bloom_extent,
            BuiltinShader::BloomBlur,
        )?;
        let (shadow_render_pass, shadow_framebuffer, shadow_view) =
            Self::create_shadow_target(device.clone(), memory_allocator.clone())?;
        let shadow_pipeline =
            Self::create_shadow_pipeline(device.clone(), shadow_render_pass.clone())?;

        let nearest_sampler = Sampler::new(
            device.clone(),
            SamplerCreateInfo {
                mag_filter: Filter::Nearest,
                min_filter: Filter::Nearest,
                address_mode: [SamplerAddressMode::ClampToEdge; 3],
                ..Default::default()
            },
        )
        .map_err(|e| e.to_string())?;
        let linear_sampler = Sampler::new(
            device.clone(),
            SamplerCreateInfo {
                mag_filter: Filter::Linear,
                min_filter: Filter::Linear,
                address_mode: [SamplerAddressMode::ClampToEdge; 3],
                ..Default::default()
            },
        )
        .map_err(|e| e.to_string())?;
        let anisotropy = device.enabled_features().sampler_anisotropy.then(|| {
            device
                .physical_device()
                .properties()
                .max_sampler_anisotropy
                .clamp(1.0, 8.0)
        });
        let smooth_sampler = Sampler::new(
            device.clone(),
            SamplerCreateInfo {
                mag_filter: Filter::Linear,
                min_filter: Filter::Linear,
                mipmap_mode: vulkano::image::sampler::SamplerMipmapMode::Linear,
                lod: 0.0..=vulkano::image::sampler::LOD_CLAMP_NONE,
                anisotropy,
                address_mode: [SamplerAddressMode::ClampToEdge; 3],
                ..Default::default()
            },
        )
        .map_err(|e| e.to_string())?;

        let repeat_sampler = |filter: Filter, mipmapped: bool| {
            Sampler::new(
                device.clone(),
                SamplerCreateInfo {
                    mag_filter: filter,
                    min_filter: filter,
                    mipmap_mode: vulkano::image::sampler::SamplerMipmapMode::Linear,
                    lod: if mipmapped {
                        0.0..=vulkano::image::sampler::LOD_CLAMP_NONE
                    } else {
                        0.0..=0.0
                    },
                    anisotropy: if mipmapped { anisotropy } else { None },
                    address_mode: [SamplerAddressMode::Repeat; 3],
                    ..Default::default()
                },
            )
            .map_err(|e| e.to_string())
        };
        let repeat_samplers = [
            repeat_sampler(Filter::Nearest, false)?,
            repeat_sampler(Filter::Linear, false)?,
            repeat_sampler(Filter::Linear, true)?,
        ];

        let mut presenter = Self {
            offscreen_targets: HashMap::new(),
            transparent_window: transparent,
            premultiplied_window_alpha: transparent && composite_alpha == CompositeAlpha::PreMultiplied,
            device: device.clone(),
            queue,
            swapchain,
            images,
            memory_allocator,
            command_buffer_allocator,
            descriptor_set_allocator,
            previous_submission: None,
            render_pass,
            hdr_framebuffer,
            hdr_view,
            present_render_pass,
            offscreen_render_pass,
            present_framebuffers,
            present_pipeline,
            perf_pipeline: None,
            perf_texture: None,
            present_vertex_buffer,
            capture_enabled: false,
            headless: false,
            screen_effects: NativeScreenEffects::default(),
            screen_effects_size: [1, 1],
            frame_effects: None,
            effect_pipelines: None,
            depth_render_pass: None,
            effect_targets: None,
            capture_render_pass: None,
            capture_framebuffer: None,
            capture_view: None,
            capture_pipeline: None,
            capture_buffer: None,
            capture_pixels: Vec::new(),
            capture_extent: [0, 0],
            bloom_render_pass,
            bloom_framebuffers,
            bloom_views,
            bloom_extract_pipeline,
            bloom_blur_pipeline,
            bloom_extent,
            pipeline,
            canvas_pipeline: None,
            native_mesh_pipelines,
            shadow_framebuffer,
            shadow_view,
            shadow_pipeline,
            shadow_initialized: false,
            shadow_frame: None,
            occluder_cache: None,
            empty_occluders: None,
            frame_occluders: None,
            materials: MaterialTable::default(),
            empty_skin: None,
            skin_cache: HashMap::new(),
            composite_pipeline: None,
            display_pipeline: None,
            light_map_cache: crate::lighting::LightMapCache::default(),
            light_composite_cache: None,
            light_map_upload: None,
            hud_renderer: None,
            hud_texture: None,
            recreate_swapchain: false,
            nearest_sampler,
            linear_sampler,
            smooth_sampler,
            repeat_samplers,
            supported_samples,
            msaa_samples,
            white_texture: WHITE_TEXTURE,
            white_cubemap: CubemapTextureKey(0),
            texture_cache: FastMap::default(),
            cubemap_cache: HashMap::new(),
            cubemap_cache_keys: HashMap::new(),
            shader_cache: HashMap::new(),
            frame_shader_states: HashMap::new(),
            frame_images: FastMap::default(),
            image_cache_keys: FastMap::default(),
            image_cache_last_used: FastMap::default(),
            hdr_textures: FastMap::default(),
            pending_uploads: Default::default(),
            text_atlas: Default::default(),
            text_cache: HashMap::new(),
            text_cache_last_used: HashMap::new(),
            mesh_cache: HashMap::new(),
            mesh_cache_bytes: 0,
            frame_serial: 0,
            next_texture_key: 1,
            next_cubemap_key: 1,
        };
        presenter.init_white_texture()?;
        presenter.init_white_cubemap()?;

        Ok((presenter, surface))
    }

    /// The most precise depth format the device can render to. 16-bit depth
    /// can't separate surfaces a few centimetres apart at normal viewing
    /// distances, so shorelines and decals z-fight; prefer 32-bit float.
    fn scene_depth_format(device: &Arc<Device>) -> Format {
        [Format::D32_SFLOAT, Format::X8_D24_UNORM_PACK32, Format::D16_UNORM]
            .into_iter()
            .find(|&format| {
                device
                    .physical_device()
                    .format_properties(format)
                    .is_ok_and(|properties| {
                        // Depth of field reads the depth back.
                        properties.optimal_tiling_features.contains(
                            FormatFeatures::DEPTH_STENCIL_ATTACHMENT | FormatFeatures::SAMPLED_IMAGE,
                        )
                    })
            })
            .unwrap_or(Format::D16_UNORM)
    }

    /// Like the scene's render pass, but its depth can be read afterwards.
    fn render_pass_keeping_depth(&mut self) -> Result<Arc<RenderPass>, String> {
        let samples = self.msaa_samples;
        if let Some((known, render_pass)) = &self.depth_render_pass
            && *known == samples
        {
            return Ok(render_pass.clone());
        }
        let mut info = self.render_pass_create_info();
        for attachment in &mut info.attachments {
            if attachment.format.aspects().intersects(ImageAspects::DEPTH) {
                attachment.store_op = vulkano::render_pass::AttachmentStoreOp::Store;
                attachment.final_layout = ImageLayout::ShaderReadOnlyOptimal;
            }
        }
        let render_pass =
            RenderPass::new(self.device.clone(), info).map_err(|error| error.to_string())?;
        self.depth_render_pass = Some((samples, render_pass.clone()));
        Ok(render_pass)
    }

    fn render_pass_create_info(&self) -> vulkano::render_pass::RenderPassCreateInfo {
        vulkano::render_pass::RenderPassCreateInfo {
            attachments: self.render_pass.attachments().to_vec(),
            subpasses: self.render_pass.subpasses().to_vec(),
            dependencies: self.render_pass.dependencies().to_vec(),
            ..Default::default()
        }
    }

    fn create_render_pass(
        device: Arc<Device>,
        msaa_samples: SampleCount,
    ) -> Result<Arc<RenderPass>, String> {
        let depth_format = Self::scene_depth_format(&device);
        if msaa_samples == SampleCount::Sample1 {
            return single_pass_renderpass!(
                device,
                attachments: {
                    color: {
                        format: HDR_SCENE_FORMAT,
                        samples: 1,
                        load_op: Clear,
                        store_op: Store,
                        final_layout: ImageLayout::ShaderReadOnlyOptimal,
                    },
                    depth: {
                        format: depth_format,
                        samples: 1,
                        load_op: Clear,
                        store_op: DontCare,
                    }
                },
                pass: {
                    color: [color],
                    depth_stencil: {depth}
                }
            )
            .map_err(|e| e.to_string());
        }

        single_pass_renderpass!(
            device,
            attachments: {
                color_msaa: {
                    format: HDR_SCENE_FORMAT,
                    samples: u32::from(msaa_samples),
                    load_op: Clear,
                    store_op: DontCare,
                },
                color_resolve: {
                    format: HDR_SCENE_FORMAT,
                    samples: 1,
                    load_op: DontCare,
                    store_op: Store,
                    final_layout: ImageLayout::ShaderReadOnlyOptimal,
                },
                depth: {
                    format: depth_format,
                    samples: u32::from(msaa_samples),
                    load_op: Clear,
                    store_op: DontCare,
                }
            },
            pass: {
                color: [color_msaa],
                color_resolve: [color_resolve],
                depth_stencil: {depth}
            }
        )
        .map_err(|e| e.to_string())
    }

    fn create_hdr_framebuffer(
        render_pass: Arc<RenderPass>,
        memory_allocator: Arc<StandardMemoryAllocator>,
        extent: [u32; 3],
        msaa_samples: SampleCount,
    ) -> Result<(Arc<Framebuffer>, Arc<ImageView>), String> {
        let hdr_image = Image::new(
            memory_allocator.clone(),
            ImageCreateInfo {
                format: HDR_SCENE_FORMAT,
                extent,
                // Vulkano's multisample resolve path may use a transfer layout
                // for the single-sample destination, so advertise both roles.
                usage: ImageUsage::COLOR_ATTACHMENT
                    | ImageUsage::SAMPLED
                    | ImageUsage::TRANSFER_DST,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_DEVICE,
                ..Default::default()
            },
        )
        .map_err(|e| format!("HDR scene image creation failed: {e}"))?;
        let hdr_view = ImageView::new_default(hdr_image).map_err(|e| e.to_string())?;
        let depth_format = render_pass
            .attachments()
            .iter()
            .map(|attachment| attachment.format)
            .find(|format| format.aspects().intersects(ImageAspects::DEPTH))
            .unwrap_or(Format::D16_UNORM);
        let depth_image = Image::new(
            memory_allocator.clone(),
            ImageCreateInfo {
                format: depth_format,
                extent,
                usage: ImageUsage::DEPTH_STENCIL_ATTACHMENT | ImageUsage::SAMPLED,
                samples: msaa_samples,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_DEVICE,
                ..Default::default()
            },
        )
        .map_err(|e| e.to_string())?;
        let depth_view = ImageView::new_default(depth_image).map_err(|e| e.to_string())?;
        let attachments = if msaa_samples == SampleCount::Sample1 {
            vec![hdr_view.clone(), depth_view]
        } else {
            let msaa_image = Image::new(
                memory_allocator,
                ImageCreateInfo {
                    format: HDR_SCENE_FORMAT,
                    extent,
                    usage: ImageUsage::COLOR_ATTACHMENT,
                    samples: msaa_samples,
                    ..Default::default()
                },
                AllocationCreateInfo {
                    memory_type_filter: MemoryTypeFilter::PREFER_DEVICE,
                    ..Default::default()
                },
            )
            .map_err(|e| e.to_string())?;
            let msaa_view = ImageView::new_default(msaa_image).map_err(|e| e.to_string())?;
            vec![msaa_view, hdr_view.clone(), depth_view]
        };
        let framebuffer = Framebuffer::new(
            render_pass,
            FramebufferCreateInfo {
                attachments,
                ..Default::default()
            },
        )
        .map_err(|e| e.to_string())?;
        Ok((framebuffer, hdr_view))
    }

    fn create_output_render_pass(
        device: Arc<Device>,
        image_format: Format,
        final_layout: ImageLayout,
    ) -> Result<Arc<RenderPass>, String> {
        single_pass_renderpass!(
            device,
            attachments: {
                output: {
                    format: image_format,
                    samples: 1,
                    load_op: DontCare,
                    store_op: Store,
                    final_layout: final_layout,
                }
            },
            pass: {
                color: [output],
                depth_stencil: {}
            }
        )
        .map_err(|e| e.to_string())
    }

    fn create_capture_render_pass(device: Arc<Device>) -> Result<Arc<RenderPass>, String> {
        single_pass_renderpass!(
            device,
            attachments: {
                output: {
                    format: Format::R8G8B8A8_UNORM,
                    samples: 1,
                    load_op: DontCare,
                    store_op: Store,
                    final_layout: ImageLayout::TransferSrcOptimal,
                }
            },
            pass: {
                color: [output],
                depth_stencil: {}
            }
        )
        .map_err(|error| format!("capture render pass creation failed: {error}"))
    }

    fn ensure_capture_resources(&mut self, width: u32, height: u32) -> Result<(), String> {
        if !self.capture_enabled {
            return Ok(());
        }
        let extent = [width.max(1), height.max(1)];
        if self.capture_extent == extent
            && self.capture_framebuffer.is_some()
            && self.capture_view.is_some()
            && self.capture_pipeline.is_some()
            && self.capture_buffer.is_some()
        {
            return Ok(());
        }
        let render_pass = match self.capture_render_pass.clone() {
            Some(render_pass) => render_pass,
            None => {
                let render_pass = Self::create_capture_render_pass(self.device.clone())?;
                self.capture_render_pass = Some(render_pass.clone());
                render_pass
            }
        };
        let image = Image::new(
            self.memory_allocator.clone(),
            ImageCreateInfo {
                format: Format::R8G8B8A8_UNORM,
                extent: [extent[0], extent[1], 1],
                usage: ImageUsage::COLOR_ATTACHMENT | ImageUsage::TRANSFER_SRC,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_DEVICE,
                ..Default::default()
            },
        )
        .map_err(|error| format!("capture image creation failed: {error}"))?;
        let view = ImageView::new_default(image)
            .map_err(|error| format!("capture image view creation failed: {error}"))?;
        let framebuffer = Framebuffer::new(
            render_pass.clone(),
            FramebufferCreateInfo {
                attachments: vec![view.clone()],
                ..Default::default()
            },
        )
        .map_err(|error| format!("capture framebuffer creation failed: {error}"))?;
        let pipeline =
            Self::create_present_pipeline(self.device.clone(), render_pass, extent[0], extent[1])?;
        let byte_len = u64::from(extent[0])
            .checked_mul(u64::from(extent[1]))
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| "capture framebuffer byte size overflow".to_string())?;
        let buffer = Buffer::new_slice::<u8>(
            self.memory_allocator.clone(),
            BufferCreateInfo {
                usage: BufferUsage::TRANSFER_DST,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_HOST
                    | MemoryTypeFilter::HOST_RANDOM_ACCESS,
                ..Default::default()
            },
            byte_len,
        )
        .map_err(|error| format!("capture readback buffer creation failed: {error}"))?;
        self.capture_framebuffer = Some(framebuffer);
        self.capture_view = Some(view);
        self.capture_pipeline = Some(pipeline);
        self.capture_buffer = Some(buffer);
        self.capture_pixels.resize(byte_len as usize, 0);
        self.capture_extent = extent;
        Ok(())
    }

    fn create_present_framebuffers(
        images: &[Arc<Image>],
        render_pass: Arc<RenderPass>,
    ) -> Result<Vec<Arc<Framebuffer>>, String> {
        images
            .iter()
            .map(|image| {
                let view = ImageView::new_default(image.clone()).map_err(|e| e.to_string())?;
                Framebuffer::new(
                    render_pass.clone(),
                    FramebufferCreateInfo {
                        attachments: vec![view],
                        ..Default::default()
                    },
                )
                .map_err(|e| e.to_string())
            })
            .collect()
    }

    fn create_bloom_render_pass(device: Arc<Device>) -> Result<Arc<RenderPass>, String> {
        single_pass_renderpass!(
            device,
            attachments: {
                bloom: {
                    format: HDR_SCENE_FORMAT,
                    samples: 1,
                    load_op: DontCare,
                    store_op: Store,
                    final_layout: ImageLayout::ShaderReadOnlyOptimal,
                }
            },
            pass: {
                color: [bloom],
                depth_stencil: {}
            }
        )
        .map_err(|e| e.to_string())
    }

    fn bloom_extent(width: u32, height: u32) -> [u32; 2] {
        [
            width.max(1).saturating_add(1) / 2,
            height.max(1).saturating_add(1) / 2,
        ]
    }

    fn create_bloom_targets(
        render_pass: Arc<RenderPass>,
        memory_allocator: Arc<StandardMemoryAllocator>,
        extent: [u32; 2],
    ) -> Result<([Arc<Framebuffer>; 2], [Arc<ImageView>; 2]), String> {
        let mut framebuffers = Vec::with_capacity(2);
        let mut views = Vec::with_capacity(2);
        for _ in 0..2 {
            let image = Image::new(
                memory_allocator.clone(),
                ImageCreateInfo {
                    format: HDR_SCENE_FORMAT,
                    extent: [extent[0].max(1), extent[1].max(1), 1],
                    usage: ImageUsage::COLOR_ATTACHMENT | ImageUsage::SAMPLED,
                    ..Default::default()
                },
                AllocationCreateInfo {
                    memory_type_filter: MemoryTypeFilter::PREFER_DEVICE,
                    ..Default::default()
                },
            )
            .map_err(|e| format!("bloom image creation failed: {e}"))?;
            let view = ImageView::new_default(image).map_err(|e| e.to_string())?;
            let framebuffer = Framebuffer::new(
                render_pass.clone(),
                FramebufferCreateInfo {
                    attachments: vec![view.clone()],
                    ..Default::default()
                },
            )
            .map_err(|e| e.to_string())?;
            views.push(view);
            framebuffers.push(framebuffer);
        }
        Ok((
            framebuffers
                .try_into()
                .map_err(|_| "expected two bloom framebuffers".to_string())?,
            views
                .try_into()
                .map_err(|_| "expected two bloom image views".to_string())?,
        ))
    }

    fn create_shadow_target(
        device: Arc<Device>,
        memory_allocator: Arc<StandardMemoryAllocator>,
    ) -> Result<(Arc<RenderPass>, Arc<Framebuffer>, Arc<ImageView>), String> {
        let required = FormatFeatures::DEPTH_STENCIL_ATTACHMENT | FormatFeatures::SAMPLED_IMAGE;
        let format = [Format::D32_SFLOAT, Format::D16_UNORM]
            .into_iter()
            .find(|&format| {
                device
                    .physical_device()
                    .format_properties(format)
                    .is_ok_and(|properties| properties.optimal_tiling_features.contains(required))
            })
            .ok_or("device has no sampleable shadow depth format")?;
        let render_pass = single_pass_renderpass!(
            device,
            attachments: {
                shadow_depth: {
                    format: format,
                    samples: 1,
                    load_op: Clear,
                    store_op: Store,
                    final_layout: ImageLayout::ShaderReadOnlyOptimal,
                }
            },
            pass: {
                color: [],
                depth_stencil: {shadow_depth}
            }
        )
        .map_err(|error| format!("shadow render pass creation failed: {error:?}"))?;
        // A one-pixel placeholder keeps the descriptor valid in 2D and
        // unshadowed scenes. Allocate the full atlas on first use.
        let (framebuffer, view) =
            Self::create_shadow_framebuffer(render_pass.clone(), memory_allocator, format, [1, 1])?;
        Ok((render_pass, framebuffer, view))
    }

    fn create_shadow_framebuffer(
        render_pass: Arc<RenderPass>,
        memory_allocator: Arc<StandardMemoryAllocator>,
        format: Format,
        extent: [u32; 2],
    ) -> Result<(Arc<Framebuffer>, Arc<ImageView>), String> {
        let image = Image::new(
            memory_allocator,
            ImageCreateInfo {
                format,
                extent: [extent[0], extent[1], 1],
                usage: ImageUsage::DEPTH_STENCIL_ATTACHMENT | ImageUsage::SAMPLED,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_DEVICE,
                ..Default::default()
            },
        )
        .map_err(|error| format!("shadow image creation failed: {error:?}"))?;
        let view = ImageView::new_default(image)
            .map_err(|error| format!("shadow image view creation failed: {error:?}"))?;
        let framebuffer = Framebuffer::new(
            render_pass.clone(),
            FramebufferCreateInfo {
                attachments: vec![view.clone()],
                ..Default::default()
            },
        )
        .map_err(|error| format!("shadow framebuffer creation failed: {error:?}"))?;
        Ok((framebuffer, view))
    }

    fn create_shadow_pipeline(
        device: Arc<Device>,
        render_pass: Arc<RenderPass>,
    ) -> Result<Arc<GraphicsPipeline>, String> {
        let vertex = Self::compile_shader_module(
            device.clone(),
            &BuiltinShader::ShadowVertex.into(),
            "neolove_shadow_vertex.glsl",
        )?;
        let vertex_entry = vertex
            .entry_point("main")
            .ok_or_else(|| "missing shadow vertex shader entry point".to_string())?;
        let fragment = Self::compile_shader_module(
            device.clone(),
            &BuiltinShader::ShadowFragment.into(),
            "neolove_shadow_fragment.glsl",
        )?;
        let fragment_entry = fragment
            .entry_point("main")
            .ok_or_else(|| "missing shadow fragment shader entry point".to_string())?;
        let stages = [
            PipelineShaderStageCreateInfo::new(vertex_entry),
            PipelineShaderStageCreateInfo::new(fragment_entry),
        ];
        let layout = PipelineLayout::new(
            device.clone(),
            PipelineDescriptorSetLayoutCreateInfo::from_stages(&stages)
                .into_pipeline_layout_create_info(device.clone())
                .map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        let subpass = Subpass::from(render_pass, 0)
            .ok_or_else(|| "missing shadow render subpass".to_string())?;
        GraphicsPipeline::new(
            device,
            None,
            vulkano::pipeline::graphics::GraphicsPipelineCreateInfo {
                stages: stages.into_iter().collect(),
                vertex_input_state: Some(Self::native_mesh_vertex_input_state()?),
                input_assembly_state: Some(InputAssemblyState {
                    topology: PrimitiveTopology::TriangleList,
                    ..Default::default()
                }),
                viewport_state: Some({
                    let mut state = ViewportState::default();
                    state.viewports[0] = Viewport {
                        offset: [0.0, 0.0],
                        extent: [NATIVE_SHADOW_MAP_WIDTH as f32, NATIVE_SHADOW_MAP_HEIGHT as f32],
                        depth_range: 0.0..=1.0,
                    };
                    state
                }),
                rasterization_state: Some(RasterizationState {
                    cull_mode: CullMode::None,
                    front_face: FrontFace::Clockwise,
                    ..RasterizationState::default()
                }),
                multisample_state: Some(MultisampleState {
                    rasterization_samples: SampleCount::Sample1,
                    ..Default::default()
                }),
                depth_stencil_state: Some(DepthStencilState {
                    depth: Some(DepthState {
                        write_enable: true,
                        compare_op: CompareOp::LessOrEqual,
                    }),
                    ..Default::default()
                }),
                color_blend_state: None,
                dynamic_state: [DynamicState::Viewport].into_iter().collect(),
                subpass: Some(PipelineSubpassType::BeginRenderPass(subpass)),
                ..vulkano::pipeline::graphics::GraphicsPipelineCreateInfo::layout(layout)
            },
        )
        .map_err(|error| format!("shadow graphics pipeline creation failed: {error:?}"))
    }

    fn create_pipeline(
        device: Arc<Device>,
        render_pass: Arc<RenderPass>,
        width: u32,
        height: u32,
        msaa_samples: SampleCount,
    ) -> Result<Arc<GraphicsPipeline>, String> {
        Self::create_pipeline_with_sources(
            device,
            render_pass,
            width,
            height,
            msaa_samples,
            BuiltinShader::SpriteVertex.into(),
            BuiltinShader::SpriteFragment.into(),
            Self::source_over_blend(),
        )
    }

    fn create_present_pipeline(
        device: Arc<Device>,
        render_pass: Arc<RenderPass>,
        width: u32,
        height: u32,
    ) -> Result<Arc<GraphicsPipeline>, String> {
        Self::create_pipeline_with_sources_and_state(
            device,
            render_pass,
            width,
            height,
            SampleCount::Sample1,
            BuiltinShader::PlainVertex.into(),
            BuiltinShader::Tonemap.into(),
            None,
            Self::gpu_vertex_input_state()?,
            RasterizationState::default(),
            DepthMode::Disabled,
        )
    }

    fn create_bloom_pipeline(
        device: Arc<Device>,
        render_pass: Arc<RenderPass>,
        extent: [u32; 2],
        fragment_source: BuiltinShader,
    ) -> Result<Arc<GraphicsPipeline>, String> {
        Self::create_pipeline_with_sources_and_state(
            device,
            render_pass,
            extent[0],
            extent[1],
            SampleCount::Sample1,
            BuiltinShader::PlainVertex.into(),
            fragment_source.into(),
            None,
            Self::gpu_vertex_input_state()?,
            RasterizationState::default(),
            DepthMode::Disabled,
        )
    }

    fn create_fullscreen_quad(
        memory_allocator: Arc<StandardMemoryAllocator>,
    ) -> Result<Subbuffer<[GpuVertex]>, String> {
        let white = [1.0; 4];
        Buffer::from_iter(
            memory_allocator,
            BufferCreateInfo {
                usage: BufferUsage::VERTEX_BUFFER,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_HOST
                    | MemoryTypeFilter::HOST_SEQUENTIAL_WRITE,
                ..Default::default()
            },
            [
                GpuVertex {
                    position: [-1.0, 1.0, 0.0, 1.0],
                    color: white,
                    uv: [0.0, 0.0],
                    texel_aa: 0.0,
                },
                GpuVertex {
                    position: [1.0, 1.0, 0.0, 1.0],
                    color: white,
                    uv: [1.0, 0.0],
                    texel_aa: 0.0,
                },
                GpuVertex {
                    position: [1.0, -1.0, 0.0, 1.0],
                    color: white,
                    uv: [1.0, 1.0],
                    texel_aa: 0.0,
                },
                GpuVertex {
                    position: [-1.0, 1.0, 0.0, 1.0],
                    color: white,
                    uv: [0.0, 0.0],
                    texel_aa: 0.0,
                },
                GpuVertex {
                    position: [1.0, -1.0, 0.0, 1.0],
                    color: white,
                    uv: [1.0, 1.0],
                    texel_aa: 0.0,
                },
                GpuVertex {
                    position: [-1.0, -1.0, 0.0, 1.0],
                    color: white,
                    uv: [0.0, 1.0],
                    texel_aa: 0.0,
                },
            ],
        )
        .map_err(|e| e.to_string())
    }

    fn compile_shader_module(
        device: Arc<Device>,
        source: &ShaderSource,
        label: &str,
    ) -> Result<Arc<ShaderModule>, String> {
        let words = builtin_shaders::spirv(source, label)?;
        unsafe { ShaderModule::new(device, ShaderModuleCreateInfo::new(&words)) }
            .map_err(|e| e.to_string())
    }

    fn surface_vertex_input_state() -> Result<VertexInputState, String> {
        let plain = GpuVertex::per_vertex();
        let surface = GpuSurfaceVertex::per_vertex();
        let mut state = VertexInputState::new();
        for (binding, layout) in [&plain, &surface].into_iter().enumerate() {
            state = state.binding(
                binding as u32,
                VertexInputBindingDescription { stride: layout.stride, input_rate: layout.input_rate },
            );
        }
        let members = ["position", "color", "uv"].map(|name| (0, &plain, name)).into_iter().chain(
            ["surface_position", "surface_normal", "surface_view", "surface_base"]
                .map(|name| (1, &surface, name)),
        );
        for (location, (binding, layout, name)) in members.enumerate() {
            let member = layout.members.get(name)
                .ok_or_else(|| format!("vertex layout missing {name} field"))?;
            state = state.attribute(
                location as u32,
                VertexInputAttributeDescription { binding, format: member.format, offset: member.offset as u32 },
            );
        }
        Ok(state)
    }

    fn gpu_vertex_input_state() -> Result<VertexInputState, String> {
        let description = GpuVertex::per_vertex();
        let position = description
            .members
            .get("position")
            .ok_or_else(|| "vertex layout missing position field".to_string())?;
        let color = description
            .members
            .get("color")
            .ok_or_else(|| "vertex layout missing color field".to_string())?;
        let uv = description
            .members
            .get("uv")
            .ok_or_else(|| "vertex layout missing uv field".to_string())?;
        let texel_aa = description
            .members
            .get("texel_aa")
            .ok_or_else(|| "vertex layout missing texel_aa field".to_string())?;
        Ok(VertexInputState::new()
            .binding(
                0,
                VertexInputBindingDescription {
                    stride: description.stride,
                    input_rate: description.input_rate,
                },
            )
            .attribute(
                0,
                VertexInputAttributeDescription {
                    binding: 0,
                    format: position.format,
                    offset: position.offset as u32,
                },
            )
            .attribute(
                1,
                VertexInputAttributeDescription {
                    binding: 0,
                    format: color.format,
                    offset: color.offset as u32,
                },
            )
            .attribute(
                2,
                VertexInputAttributeDescription {
                    binding: 0,
                    format: uv.format,
                    offset: uv.offset as u32,
                },
            )
            .attribute(
                3,
                VertexInputAttributeDescription {
                    binding: 0,
                    format: texel_aa.format,
                    offset: texel_aa.offset as u32,
                },
            ))
    }

    fn native_mesh_vertex_input_state() -> Result<VertexInputState, String> {
        let description = NativeMeshVertex::per_vertex();
        let instance = NativeMeshInstance::per_vertex();
        let position = description
            .members
            .get("position")
            .ok_or_else(|| "native mesh layout missing position field".to_string())?;
        let normal = description
            .members
            .get("normal")
            .ok_or_else(|| "native mesh layout missing normal field".to_string())?;
        let uv = description
            .members
            .get("uv")
            .ok_or_else(|| "native mesh layout missing uv field".to_string())?;
        let tangent = description
            .members
            .get("tangent")
            .ok_or_else(|| "native mesh layout missing tangent field".to_string())?;
        let joints = description
            .members
            .get("joints")
            .ok_or_else(|| "native mesh layout missing joints field".to_string())?;
        let weights = description
            .members
            .get("weights")
            .ok_or_else(|| "native mesh layout missing weights field".to_string())?;
        let mut state = VertexInputState::new()
            .binding(
                0,
                VertexInputBindingDescription {
                    stride: description.stride,
                    input_rate: description.input_rate,
                },
            )
            .attribute(
                0,
                VertexInputAttributeDescription {
                    binding: 0,
                    format: position.format,
                    offset: position.offset as u32,
                },
            )
            .attribute(
                1,
                VertexInputAttributeDescription {
                    binding: 0,
                    format: normal.format,
                    offset: normal.offset as u32,
                },
            )
            .attribute(
                2,
                VertexInputAttributeDescription {
                    binding: 0,
                    format: uv.format,
                    offset: uv.offset as u32,
                },
            )
            .attribute(
                3,
                VertexInputAttributeDescription {
                    binding: 0,
                    format: tangent.format,
                    offset: tangent.offset as u32,
                },
            )
            .attribute(
                4,
                VertexInputAttributeDescription {
                    binding: 0,
                    format: joints.format,
                    offset: joints.offset as u32,
                },
            )
            .attribute(
                5,
                VertexInputAttributeDescription {
                    binding: 0,
                    format: weights.format,
                    offset: weights.offset as u32,
                },
            )
            .binding(
                1,
                VertexInputBindingDescription {
                    stride: instance.stride,
                    input_rate: VertexInputRate::Instance { divisor: 1 },
                },
            );
        for (location, name) in [
            "model_0", "model_1", "model_2", "model_3", "normal_0", "normal_1", "normal_2", "tint",
        ]
        .into_iter()
        .enumerate()
        {
            let attribute = instance
                .members
                .get(name)
                .ok_or_else(|| format!("native instance layout missing {name} field"))?;
            state = state.attribute(
                location as u32 + 6,
                VertexInputAttributeDescription {
                    binding: 1,
                    format: attribute.format,
                    offset: attribute.offset as u32,
                },
            );
        }
        Ok(state)
    }

    fn create_pipeline_with_sources(
        device: Arc<Device>,
        render_pass: Arc<RenderPass>,
        width: u32,
        height: u32,
        msaa_samples: SampleCount,
        vertex_source: ShaderSource,
        fragment_source: ShaderSource,
        blend: AttachmentBlend,
    ) -> Result<Arc<GraphicsPipeline>, String> {
        Self::create_pipeline_with_sources_and_state(
            device,
            render_pass,
            width,
            height,
            msaa_samples,
            vertex_source,
            fragment_source,
            Some(blend),
            Self::gpu_vertex_input_state()?,
            RasterizationState::default(),
            DepthMode::Disabled,
        )
    }

    fn create_native_mesh_pipelines(
        device: Arc<Device>, render_pass: Arc<RenderPass>, width: u32, height: u32,
        samples: SampleCount,
    ) -> Result<[[Arc<GraphicsPipeline>; 2]; 2], String> {
        let create = |transparent, double_sided| Self::create_native_mesh_pipeline(
            device.clone(), render_pass.clone(), width, height, samples, double_sided,
            if transparent { DepthMode::Transparent } else { DepthMode::Opaque },
        );
        Ok([[create(false, false)?, create(false, true)?],
            [create(true, false)?, create(true, true)?]])
    }

    fn create_native_mesh_pipeline(
        device: Arc<Device>,
        render_pass: Arc<RenderPass>,
        width: u32,
        height: u32,
        msaa_samples: SampleCount,
        double_sided: bool,
        depth: DepthMode,
    ) -> Result<Arc<GraphicsPipeline>, String> {
        let rasterization_state = native_mesh_rasterization_state(double_sided);
        Self::create_pipeline_with_sources_and_state(
            device,
            render_pass,
            width,
            height,
            msaa_samples,
            BuiltinShader::MeshVertex.into(),
            BuiltinShader::MeshFragment.into(),
            Some(Self::source_over_blend()),
            Self::native_mesh_vertex_input_state()?,
            rasterization_state,
            depth,
        )
    }

    fn create_pipeline_with_sources_and_state(
        device: Arc<Device>,
        render_pass: Arc<RenderPass>,
        width: u32,
        height: u32,
        msaa_samples: SampleCount,
        vertex_source: ShaderSource,
        fragment_source: ShaderSource,
        blend: Option<AttachmentBlend>,
        vertex_input_state: VertexInputState,
        rasterization_state: RasterizationState,
        depth: DepthMode,
    ) -> Result<Arc<GraphicsPipeline>, String> {
        let vs = Self::compile_shader_module(
            device.clone(),
            &vertex_source,
            "neolove_builtin_vertex.glsl",
        )?;
        let fs = Self::compile_shader_module(
            device.clone(),
            &fragment_source,
            "neolove_fragment.glsl",
        )?;
        let vs_entry = vs
            .entry_point("main")
            .ok_or_else(|| "missing vertex shader entry point".to_string())?;
        let fs_entry = fs
            .entry_point("main")
            .ok_or_else(|| "missing fragment shader entry point".to_string())?;
        let stages = [
            PipelineShaderStageCreateInfo::new(vs_entry.clone()),
            PipelineShaderStageCreateInfo::new(fs_entry.clone()),
        ];
        let layout = PipelineLayout::new(
            device.clone(),
            PipelineDescriptorSetLayoutCreateInfo::from_stages(&stages)
                .into_pipeline_layout_create_info(device.clone())
                .map_err(|error| format!("pipeline layout derivation failed: {error:?}"))?,
        )
        .map_err(|error| format!("pipeline layout creation failed: {error:?}"))?;
        let subpass = Subpass::from(render_pass.clone(), 0)
            .ok_or_else(|| "missing render subpass".to_string())?;

        GraphicsPipeline::new(
            device,
            None,
            vulkano::pipeline::graphics::GraphicsPipelineCreateInfo {
                stages: stages.into_iter().collect(),
                vertex_input_state: Some(vertex_input_state),
                input_assembly_state: Some(InputAssemblyState {
                    topology: PrimitiveTopology::TriangleList,
                    ..Default::default()
                }),
                viewport_state: Some({
                    let mut state = ViewportState::default();
                    state.viewports[0] = Viewport {
                        offset: [0.0, 0.0],
                        extent: [width.max(1) as f32, height.max(1) as f32],
                        depth_range: 0.0..=1.0,
                    };
                    state
                }),
                rasterization_state: Some(rasterization_state),
                multisample_state: Some(MultisampleState {
                    rasterization_samples: msaa_samples,
                    ..Default::default()
                }),
                depth_stencil_state: render_pass.subpasses()[0].depth_stencil_attachment.as_ref().map(|_| DepthStencilState {
                    depth: (depth != DepthMode::Disabled).then_some(DepthState {
                        write_enable: depth == DepthMode::Opaque,
                        compare_op: CompareOp::LessOrEqual,
                    }),
                    ..Default::default()
                }),
                color_blend_state: Some(ColorBlendState::with_attachment_states(
                    1,
                    ColorBlendAttachmentState {
                        blend,
                        color_write_mask: ColorComponents::all(),
                        color_write_enable: true,
                    },
                )),
                dynamic_state: [DynamicState::Viewport].into_iter().collect(),
                subpass: Some(PipelineSubpassType::BeginRenderPass(subpass)),
                ..vulkano::pipeline::graphics::GraphicsPipelineCreateInfo::layout(layout)
            },
        )
        .map_err(|error| format!("graphics pipeline creation failed: {error:?}"))
    }

    // RGB is accumulated premultiplied, while alpha tracks coverage. Vulkano's
    // alpha() preset multiplies source alpha by itself, which makes translucent
    // content too transparent when the desktop compositor consumes the result.
    fn source_over_blend() -> AttachmentBlend {
        use vulkano::pipeline::graphics::color_blend::BlendFactor;
        AttachmentBlend {
            src_alpha_blend_factor: BlendFactor::One,
            ..AttachmentBlend::alpha()
        }
    }

    /// The multiply blend used to composite the light map: `result = src * dst`,
    /// with the destination alpha preserved.
    fn multiply_blend() -> AttachmentBlend {
        use vulkano::pipeline::graphics::color_blend::{BlendFactor, BlendOp};
        AttachmentBlend {
            src_color_blend_factor: BlendFactor::DstColor,
            dst_color_blend_factor: BlendFactor::Zero,
            color_blend_op: BlendOp::Add,
            src_alpha_blend_factor: BlendFactor::Zero,
            dst_alpha_blend_factor: BlendFactor::One,
            alpha_blend_op: BlendOp::Add,
        }
    }

    fn pipeline_for_batch(
        &mut self,
        shader: &BatchShaderState,
        width: u32,
        height: u32,
    ) -> Result<Arc<GraphicsPipeline>, String> {
        let key = (shader.pipeline_key(), shader.depth);
        if key == (0, DepthMode::Disabled) {
            return Ok(self.pipeline.clone());
        }
        if let Some(pipeline) = self.shader_cache.get(&key) {
            return Ok(pipeline.clone());
        }

        let (vertex_shader, vertex_input) = match &shader.custom {
            Some(custom) if custom.uses_surface => (BuiltinShader::SurfaceVertex, Self::surface_vertex_input_state()?),
            Some(_) => (BuiltinShader::PlainVertex, Self::gpu_vertex_input_state()?),
            None => (BuiltinShader::SpriteVertex, Self::gpu_vertex_input_state()?),
        };
        let pipeline = Self::create_pipeline_with_sources_and_state(
            self.device.clone(), self.render_pass.clone(), width, height, self.msaa_samples,
            vertex_shader.into(),
            shader.custom.as_ref().map_or(BuiltinShader::SpriteFragment.into(), |custom| custom.fragment_source.clone()),
            Some(Self::source_over_blend()), vertex_input,
            RasterizationState::default(), shader.depth,
        )?;
        self.shader_cache.insert(key, pipeline.clone());
        Ok(pipeline)
    }

    fn init_white_texture(&mut self) -> Result<(), String> {
        let white = RgbaImage::from_pixel(1, 1, image::Rgba([255, 255, 255, 255]));
        let key = self.upload_rgba_texture(WHITE_TEXTURE, 0, &white)?;
        self.white_texture = key;
        Ok(())
    }

    fn init_white_cubemap(&mut self) -> Result<(), String> {
        let faces = std::array::from_fn(|_| {
            Arc::new(RgbaImage::from_pixel(
                1,
                1,
                image::Rgba([255, 255, 255, 255]),
            ))
        });
        let key = self.upload_cubemap_texture(CubemapTextureKey(0), [0; 6], &faces, 1)?;
        self.white_cubemap = key;
        Ok(())
    }

    fn recreate(&mut self, width: u32, height: u32) -> Result<(), String> {
        let (swapchain, images) = self
            .swapchain
            .recreate(SwapchainCreateInfo {
                image_extent: [width.max(1), height.max(1)],
                ..self.swapchain.create_info()
            })
            .map_err(|e| e.to_string())?;
        self.swapchain = swapchain;
        self.images = images;
        (self.hdr_framebuffer, self.hdr_view) = Self::create_hdr_framebuffer(
            self.render_pass.clone(),
            self.memory_allocator.clone(),
            [width.max(1), height.max(1), 1],
            self.msaa_samples,
        )?;
        self.bloom_extent = Self::bloom_extent(width, height);
        (self.bloom_framebuffers, self.bloom_views) = Self::create_bloom_targets(
            self.bloom_render_pass.clone(),
            self.memory_allocator.clone(),
            self.bloom_extent,
        )?;
        self.present_framebuffers =
            Self::create_present_framebuffers(&self.images, self.present_render_pass.clone())?;
        self.pipeline = Self::create_pipeline(
            self.device.clone(),
            self.render_pass.clone(),
            width.max(1),
            height.max(1),
            self.msaa_samples,
        )?;
        self.native_mesh_pipelines = Self::create_native_mesh_pipelines(
            self.device.clone(),
            self.render_pass.clone(),
            width.max(1),
            height.max(1),
            self.msaa_samples,
        )?;
        self.present_pipeline = Self::create_present_pipeline(
            self.device.clone(),
            self.present_render_pass.clone(),
            width.max(1),
            height.max(1),
        )?;
        self.perf_pipeline = None;
        self.shader_cache.clear();
        self.canvas_pipeline = None;
        self.composite_pipeline = None;
        self.display_pipeline = None;
        self.light_composite_cache = None;
        self.recreate_swapchain = false;
        Ok(())
    }

    fn set_antialiasing(
        &mut self,
        antialiasing: Antialiasing,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let samples = preferred_sample_count(antialiasing, self.supported_samples);
        if samples == self.msaa_samples {
            return Ok(());
        }
        self.msaa_samples = samples;
        self.offscreen_targets.clear();
        self.render_pass = Self::create_render_pass(self.device.clone(), samples)?;
        (self.hdr_framebuffer, self.hdr_view) = Self::create_hdr_framebuffer(
            self.render_pass.clone(),
            self.memory_allocator.clone(),
            [width.max(1), height.max(1), 1],
            samples,
        )?;
        self.pipeline = Self::create_pipeline(
            self.device.clone(),
            self.render_pass.clone(),
            width.max(1),
            height.max(1),
            samples,
        )?;
        self.native_mesh_pipelines = Self::create_native_mesh_pipelines(
            self.device.clone(),
            self.render_pass.clone(),
            width.max(1),
            height.max(1),
            samples,
        )?;
        self.shader_cache.clear();
        self.canvas_pipeline = None;
        self.composite_pipeline = None;
        self.display_pipeline = None;
        self.light_composite_cache = None;
        Ok(())
    }

    pub(crate) fn render(
        &mut self,
        platform: &SharedPlatformState,
        render_state: &SharedRenderState,
        surface_width: u32,
        surface_height: u32,
        logical_width: u32,
        logical_height: u32,
    ) -> Result<(), String> {
        self.render_with_overlay(
            platform, render_state, surface_width, surface_height, logical_width, logical_height, None,
        )
    }

    pub(crate) fn render_with_overlay(
        &mut self,
        platform: &SharedPlatformState,
        render_state: &SharedRenderState,
        surface_width: u32,
        surface_height: u32,
        logical_width: u32,
        logical_height: u32,
        overlay: Option<&crate::perf_overlay::PerfOverlay>,
    ) -> Result<(), String> {
        self.render_frame(
            platform,
            render_state,
            surface_width,
            surface_height,
            logical_width,
            logical_height,
            !self.headless,
            overlay,
        )
    }

    pub(crate) fn prepare_surface(
        &mut self,
        platform: &SharedPlatformState,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        if self.recreate_swapchain || self.swapchain.image_extent() != [width.max(1), height.max(1)]
        {
            self.recreate(width, height)?;
        }
        let antialiasing = lock_platform_state(platform).antialiasing();
        self.set_antialiasing(antialiasing, width, height)
    }

    fn render_frame(
        &mut self,
        platform: &SharedPlatformState,
        render_state: &SharedRenderState,
        surface_width: u32,
        surface_height: u32,
        logical_width: u32,
        logical_height: u32,
        present: bool,
        overlay: Option<&crate::perf_overlay::PerfOverlay>,
    ) -> Result<(), String> {
        if present || self.headless {
            self.prepare_surface(platform, surface_width, surface_height)?;
            self.ensure_capture_resources(surface_width, surface_height)?;
        }

        self.frame_serial = self.frame_serial.wrapping_add(1);
        self.frame_shader_states.clear();
        self.frame_images.clear();
        self.begin_text_atlas();

        let all_commands = renderer::drain_commands_without_remembering(render_state)?;
        let platform_clear_color = lock_platform_state(platform).clear_color();
        let (
            config,
            lights,
            occluders,
            lights_3d,
            reflection_probes_3d,
            environment,
            camera_3d,
            mut tonemap,
            mut bloom,
            post_process_2d,
            hud_start,
        ) = {
            let mut state = render_state
                .lock()
                .map_err(|_| "render state lock poisoned".to_string())?;
            let (config, lights, occluders) = state.take_lighting();
            let lights_3d = state.take_lights_3d();
            let reflection_probes_3d = state.take_reflection_probes_3d();
            let environment = state.environment_3d();
            let camera_3d = state.camera_3d();
            let tonemap = native_tonemap_settings(state.post_process());
            let bloom = native_bloom_settings(state.post_process());
            let hud_start = state.hud_start();
            let (scene, _) = renderer::split_hud_commands(&all_commands, hud_start);
            let post_process_2d =
                !environment.enabled && needs_2d_post_process(scene, state.post_process());
            self.frame_effects = if post_process_2d {
                Some(screen_effects::FrameEffects::in_display_colors(state.post_process()))
            } else {
                screen_effects::FrameEffects::new(state.post_process(), state.depth_lens())
            };
            self.screen_effects = if self.frame_effects.is_some() {
                NativeScreenEffects::default()
            } else {
                native_screen_effects(state.post_process())
            };
            (
                config,
                lights,
                occluders,
                lights_3d,
                reflection_probes_3d,
                environment,
                camera_3d,
                tonemap,
                bloom,
                post_process_2d,
                hud_start,
            )
        };
        if post_process_2d {
            // Both are passes of the effect chain.
            tonemap = NativeTonemapSettings::default();
            bloom = None;
        }
        // Draw the HUD along with the scene in ordinary frames. Full-frame
        // effects need it composited in display colours after them.
        self.screen_effects_size = [logical_width.max(1), logical_height.max(1)];
        let separate_hud = config.enabled || post_process_2d || bloom.is_some()
            || tonemap != NativeTonemapSettings::default()
            || !self.screen_effects.is_empty()
            || self.frame_effects.is_some();
        let (width, height) = (logical_width.max(1), logical_height.max(1));
        let (commands, hud) = renderer::split_hud_commands(&all_commands, if separate_hud { hud_start } else { None });
        // Custom shaders give linear colours, so the software renderer has to
        // draw a HUD with one.
        let hud_on_gpu = !hud.is_empty() && !hud.iter().any(renderer::command_uses_custom_shader);
        if hud_on_gpu && self.frame_effects.is_none() {
            // The scene's target is reused for the HUD, so empty it first.
            self.frame_effects = Some(screen_effects::FrameEffects::default());
        }
        let hud_view = if hud.is_empty() || hud_on_gpu {
            None
        } else {
            let software = self.hud_renderer.get_or_insert_with(|| renderer::SoftwareRenderer::new(width, height));
            software.resize(width, height);
            software.set_antialiasing(lock_platform_state(platform).antialiasing());
            software.clear_transparent();
            software.draw_2d_overlay(hud.iter())?;
            let image = RgbaImage::from_raw(width, height, software.pixels().to_vec())
                .ok_or_else(|| "invalid HUD framebuffer".to_string())?;
            let key = match self.hud_texture {
                Some(key) => key,
                None => {
                    let key = self.allocate_texture_key();
                    self.hud_texture = Some(key);
                    key
                }
            };
            self.upload_rgba_texture(key, self.frame_serial, &image)?;
            Some(self.texture_cache[&key].view.clone())
        };
        #[cfg(not(neolove_2d))]
        let clear_color = environment_clear_color(&environment, platform_clear_color);
        #[cfg(neolove_2d)]
        let clear_color = platform_clear_color;
        #[cfg(not(neolove_2d))]
        let shadow = native_shadow_config(
            &lights_3d,
            camera_3d,
            logical_width.max(1) as f32 / logical_height.max(1) as f32,
        );
        #[cfg(not(neolove_2d))]
        if shadow.is_some() && self.shadow_framebuffer.extent() == [1, 1] {
            let (framebuffer, view) = Self::create_shadow_framebuffer(
                self.shadow_framebuffer.render_pass().clone(),
                self.memory_allocator.clone(),
                self.shadow_view.image().format(),
                [NATIVE_SHADOW_MAP_WIDTH, NATIVE_SHADOW_MAP_HEIGHT],
            )?;
            self.shadow_framebuffer = framebuffer;
            self.shadow_view = view;
            self.shadow_initialized = false;
        }
        #[cfg(not(neolove_2d))]
        let batches = self
            .build_batches(
                commands,
                width,
                height,
                &lights_3d,
                &reflection_probes_3d,
                &environment,
                camera_3d,
                shadow,
            )
            .map_err(|error| format!("3D batch preparation failed: {error}"))?;
        #[cfg(neolove_2d)]
        let batches = self.build_batches_2d(commands, width, height)?;
        let hud_batches =
            if hud_on_gpu { self.build_batches_2d(hud, width, height)? } else { Vec::new() };
        #[cfg(not(neolove_2d))]
        let shadow_frame = {
            let batches = self.build_shadow_batches(commands, shadow)
                .map_err(|error| format!("shadow batch preparation failed: {error}"))?;
            shadow.map(|maps| ShadowFrame { maps, batches })
        };
        #[cfg(neolove_2d)]
        let shadow_frame: Option<ShadowFrame> = None;
        #[cfg(not(neolove_2d))]
        let update_shadow_map = !self.shadow_initialized
            || match (&shadow_frame, &self.shadow_frame) {
                (Some(next), Some(last)) => !next.draws_same(last),
                (next, _) => next.is_some(),
            };
        #[cfg(neolove_2d)]
        let update_shadow_map = false;
        let shadow_batches: &[NativeShadowBatch] = match &shadow_frame {
            Some(frame) if update_shadow_map => &frame.batches,
            _ => &[],
        };
        self.prune_gpu_mesh_cache();
        self.prune_dynamic_texture_caches();
        renderer::remember_last_frame_commands(render_state, all_commands)?;

        // Build the per-pixel light map and prepare its GPU composite. Any
        // failure here is non-fatal: the scene simply renders unlit rather than
        // taking down the frame.
        // Drawn in display colours, a lit scene keeps what is brighter than
        // white until the lights are applied, like in the software renderer.
        self.light_map_cache.set_over_bright(post_process_2d);
        let light_map = crate::lighting::render_light_map_cached(
            width,
            height,
            &config,
            &lights,
            &occluders,
            &mut self.light_map_cache,
        );
        let light_composite = if let Some((generation, map)) = light_map {
            if let Some(cached) = self
                .light_composite_cache
                .as_ref()
                .filter(|cached| cached.generation == generation)
            {
                Some(cached.composite.clone())
            } else {
                match self.prepare_light_composite(&map) {
                    Ok(composite) => {
                        self.light_composite_cache = Some(CachedLightComposite {
                            generation,
                            composite: composite.clone(),
                        });
                        Some(composite)
                    }
                    Err(error) => {
                        warn_light_composite_once(&error);
                        None
                    }
                }
            }
        } else {
            None
        };

        let (image_index, suboptimal, acquire_future): (_, _, Box<dyn GpuFuture>) = if present {
            match swapchain::acquire_next_image(self.swapchain.clone(), None) {
                Ok((index, suboptimal, future)) => (index, suboptimal, future.boxed()),
                Err(Validated::Error(VulkanError::OutOfDate)) => {
                    self.recreate_swapchain = true;
                    return Ok(());
                }
                Err(error) => return Err(format!("swapchain image acquisition failed: {error}")),
            }
        } else {
            (0, false, sync::now(self.device.clone()).boxed())
        };

        let overlay = overlay
            .filter(|overlay| overlay.revision != 0)
            .map(|overlay| {
                self.prepare_perf_overlay(
                    overlay,
                    [surface_width.max(1), surface_height.max(1)],
                    [logical_width.max(1), logical_height.max(1)],
                )
            })
            .transpose()?;
        let command_buffer = self
            .build_command_buffer(
                image_index as usize,
                surface_width.max(1),
                surface_height.max(1),
                clear_color,
                update_shadow_map,
                shadow_batches,
                batches,
                hud_batches,
                light_composite,
                tonemap,
                bloom,
                hud_view,
                overlay,
            )
            .map_err(|error| format!("frame command recording failed: {error}"))?;

        // These submissions reuse attachments across separate command buffers.
        // Vulkano 0.34 can lose track of an earlier attachment use when an
        // intervening command buffer does not access that image. Record while
        // the previous submit runs, then retire it before reusing GPU targets.
        self.wait_for_previous_submission()?;
        let future = acquire_future
            .then_execute(self.queue.clone(), command_buffer)
            .map_err(|error| format!("frame queue submission failed: {error:?}"))?
            .boxed();
        let future = if present {
            future
                .then_swapchain_present(
                    self.queue.clone(),
                    SwapchainPresentInfo::swapchain_image_index(
                        self.swapchain.clone(),
                        image_index,
                    ),
                )
                .boxed()
        } else {
            future
        };
        match future.then_signal_fence_and_flush() {
            Ok(future) => {
                self.previous_submission = Some(future);
                self.text_atlas.submitted();
                self.pending_uploads.submitted();
                self.shadow_initialized = true;
                self.shadow_frame = shadow_frame;
                if self.capture_enabled {
                    self.wait_for_previous_submission()?;
                    if let Some(buffer) = self.capture_buffer.as_ref() {
                        let bytes = buffer
                            .read()
                            .map_err(|error| format!("capture readback map failed: {error}"))?;
                        self.capture_pixels.clear();
                        self.capture_pixels.extend_from_slice(&bytes);
                    }
                }
            }
            Err(Validated::Error(VulkanError::OutOfDate)) => {
                self.recreate_swapchain = true;
                self.shadow_initialized = false;
                self.shadow_frame = None;
            }
            Err(error) => return Err(format!("frame submission failed: {error}")),
        }

        if suboptimal {
            self.recreate_swapchain = true;
        }

        Ok(())
    }

    fn wait_for_previous_submission(&mut self) -> Result<(), String> {
        if let Some(previous) = self.previous_submission.take() {
            previous
                .wait(None)
                .map_err(|error| format!("waiting for Vulkan frame completion failed: {error}"))?;
        }
        Ok(())
    }

    pub(crate) fn set_headless(&mut self, headless: bool) {
        self.headless = headless;
    }

    pub(crate) fn set_frame_capture_enabled(&mut self, enabled: bool) {
        self.capture_enabled = enabled;
        if !enabled {
            self.capture_pixels.clear();
        }
    }

    pub(crate) fn captured_pixels(&self) -> Option<(u32, u32, &[u8])> {
        let [width, height] = self.capture_extent;
        let expected = width as usize * height as usize * 4;
        (self.capture_enabled && expected > 0 && self.capture_pixels.len() == expected).then_some((
            width,
            height,
            self.capture_pixels.as_slice(),
        ))
    }

    pub(crate) fn request_swapchain_recreate(&mut self) {
        self.recreate_swapchain = true;
    }

    /// Upload the light map and assemble everything needed to composite it: the
    /// multiply pipeline (created once), a fresh texture descriptor, and a
    /// fullscreen quad. Returns `Err` on any Vulkan failure so the caller can
    /// fall back to an unlit frame.
    fn prepare_light_composite(
        &mut self,
        map: &crate::lighting::LightMapImage,
    ) -> Result<LightComposite, String> {
        if self.composite_pipeline.is_none() {
            self.composite_pipeline = Some(Self::create_pipeline_with_sources(
                self.device.clone(),
                self.render_pass.clone(),
                1,
                1,
                self.msaa_samples,
                BuiltinShader::PlainVertex.into(),
                BuiltinShader::LightComposite.into(),
                Self::multiply_blend(),
            )?);
        }
        let pipeline = self
            .composite_pipeline
            .clone()
            .ok_or_else(|| "light composite pipeline was not initialized".to_string())?;

        // The frame that uses the light map also uploads it, so nothing waits.
        let image = Image::new(
            self.memory_allocator.clone(),
            ImageCreateInfo {
                format: if map.over_bright {
                    Format::E5B9G9R9_UFLOAT_PACK32
                } else {
                    Format::R8G8B8A8_UNORM
                },
                extent: [map.width.max(1), map.height.max(1), 1],
                usage: ImageUsage::TRANSFER_DST | ImageUsage::SAMPLED,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_DEVICE,
                ..Default::default()
            },
        )
        .map_err(|e| e.to_string())?;
        let upload = Buffer::new_slice::<u8>(
            self.memory_allocator.clone(),
            BufferCreateInfo {
                usage: BufferUsage::TRANSFER_SRC,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_HOST
                    | MemoryTypeFilter::HOST_SEQUENTIAL_WRITE,
                ..Default::default()
            },
            map.texels.len() as u64,
        )
        .map_err(|e| e.to_string())?;
        upload.write().map_err(|e| e.to_string())?.copy_from_slice(&map.texels);
        self.light_map_upload = Some((upload, image.clone()));

        let view = ImageView::new_default(image).map_err(|e| e.to_string())?;
        let layout = pipeline
            .layout()
            .set_layouts()
            .first()
            .cloned()
            .ok_or_else(|| "composite pipeline missing descriptor set layout".to_string())?;
        let descriptor = PersistentDescriptorSet::new(
            &self.descriptor_set_allocator,
            layout,
            [
                WriteDescriptorSet::image_view(0, view),
                WriteDescriptorSet::sampler(1, self.linear_sampler.clone()),
            ],
            [],
        )
        .map_err(|e| e.to_string())?;

        // Fullscreen quad. Positions follow the same convention as the scene
        // (NDC +1 is screen top); UVs map the light map top-left to screen
        // top-left. A linear sampler upscales the downsampled map smoothly.
        let white = [1.0f32; 4];
        let verts = [
            GpuVertex {
                position: [-1.0, 1.0, 0.0, 1.0],
                color: white,
                uv: [0.0, 0.0],
                texel_aa: 0.0,
            },
            GpuVertex {
                position: [1.0, 1.0, 0.0, 1.0],
                color: white,
                uv: [1.0, 0.0],
                texel_aa: 0.0,
            },
            GpuVertex {
                position: [1.0, -1.0, 0.0, 1.0],
                color: white,
                uv: [1.0, 1.0],
                texel_aa: 0.0,
            },
            GpuVertex {
                position: [-1.0, 1.0, 0.0, 1.0],
                color: white,
                uv: [0.0, 0.0],
                texel_aa: 0.0,
            },
            GpuVertex {
                position: [1.0, -1.0, 0.0, 1.0],
                color: white,
                uv: [1.0, 1.0],
                texel_aa: 0.0,
            },
            GpuVertex {
                position: [-1.0, -1.0, 0.0, 1.0],
                color: white,
                uv: [0.0, 1.0],
                texel_aa: 0.0,
            },
        ];
        let vertex_buffer = Buffer::from_iter(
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
            verts,
        )
        .map_err(|e| e.to_string())?;

        Ok(LightComposite {
            pipeline,
            descriptor,
            vertex_buffer,
        })
    }

    fn prepare_perf_overlay(
        &mut self,
        overlay: &crate::perf_overlay::PerfOverlay,
        surface: [u32; 2],
        logical: [u32; 2],
    ) -> Result<PerfOverlayDraw, String> {
        let pipeline = if let Some(pipeline) = self.perf_pipeline.as_ref() {
            pipeline.clone()
        } else {
            let blend = AttachmentBlend {
                src_color_blend_factor: vulkano::pipeline::graphics::color_blend::BlendFactor::One,
                ..Self::source_over_blend()
            };
            let pipeline = Self::create_pipeline_with_sources(
                self.device.clone(), self.present_render_pass.clone(), surface[0], surface[1],
                SampleCount::Sample1, BuiltinShader::PlainVertex.into(),
                BuiltinShader::PerfOverlay.into(), blend,
            )?;
            self.perf_pipeline = Some(pipeline.clone());
            pipeline
        };
        let texture = if let Some(texture) = self.perf_texture {
            texture
        } else {
            let texture = self.allocate_texture_key();
            self.perf_texture = Some(texture);
            texture
        };
        if self.texture_cache.get(&texture).map(|cached| cached.revision) != Some(overlay.revision) {
            self.upload_rgba_texture(texture, overlay.revision, &overlay.image)?;
        }
        let scale = std::array::from_fn::<_, 2, _>(|i| surface[i] as f32 / logical[i] as f32);
        let inset = crate::perf_overlay::INSET as f32;
        Ok(PerfOverlayDraw {
            pipeline,
            descriptor: self.texture_cache[&texture].descriptor_linear.clone(),
            viewport: Viewport {
                offset: [inset * scale[0], inset * scale[1]],
                extent: [overlay.image.width() as f32 * scale[0], overlay.image.height() as f32 * scale[1]],
                depth_range: 0.0..=1.0,
            },
        })
    }

    fn build_command_buffer(
        &mut self,
        image_index: usize,
        width: u32,
        height: u32,
        clear: Color,
        update_shadow_map: bool,
        shadow_batches: &[NativeShadowBatch],
        batches: Vec<RenderBatch>,
        hud_batches: Vec<RenderBatch>,
        light_composite: Option<LightComposite>,
        tonemap: NativeTonemapSettings,
        bloom: Option<NativeBloomSettings>,
        mut hud_view: Option<Arc<ImageView>>,
        overlay: Option<PerfOverlayDraw>,
    ) -> Result<Arc<PrimaryAutoCommandBuffer>, String> {
        let empty_skin = self.empty_skin()?;
        let materials = self.upload_materials()?;
        let occluders = match self.frame_occluders.take() {
            Some(occluders) => occluders,
            None => self.empty_occluders()?,
        };
        let mut builder = AutoCommandBufferBuilder::primary(
            &self.command_buffer_allocator,
            self.queue.queue_family_index(),
            CommandBufferUsage::OneTimeSubmit,
        )
        .map_err(|e| e.to_string())?;

        self.pending_uploads.record(&mut builder)?;
        self.upload_text_atlas(&mut builder)?;
        if light_composite.is_some()
            && let Some((upload, image)) = self.light_map_upload.take()
        {
            builder
                .copy_buffer_to_image(CopyBufferToImageInfo::buffer_image(upload, image))
                .map_err(|error| format!("light map upload failed: {error}"))?;
        }

        // Both passes use the same instance layout. Pack in submission order
        // so every draw can bind a slice without a separate allocation/map.
        let instance_buffer = {
            let shadows = shadow_batches.iter()
                .filter(|batch| update_shadow_map && batch.index_count != 0)
                .map(|batch| batch.instances.as_slice());
            let meshes = batches.iter().filter_map(|batch| match batch {
                RenderBatch::NativeMesh(mesh) if mesh.index_count != 0 => Some(mesh.instances.as_slice()),
                _ => None,
            });
            let streams = shadows.chain(meshes);
            let count = streams.clone().map(|instances| instances.len()).sum::<usize>();
            if count == 0 {
                None
            } else {
                let buffer = Buffer::new_slice::<NativeMeshInstance>(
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
                    count as u64,
                ).map_err(|error| format!("instance allocation failed: {error}"))?;
                {
                    let mut mapped = buffer.write()
                        .map_err(|error| format!("instance upload failed: {error}"))?;
                    let mut offset = 0;
                    for instances in streams {
                        let end = offset + instances.len();
                        mapped[offset..end].copy_from_slice(instances);
                        offset = end;
                    }
                }
                Some(buffer)
            }
        };
        let mut instance_offset = 0_u64;
        let mut take_instances = |count: u32| {
            let start = instance_offset;
            instance_offset += u64::from(count);
            instance_buffer.as_ref().expect("nonempty instance stream")
                .clone().slice(start..instance_offset)
        };

        if update_shadow_map {
            builder
                .begin_render_pass(
                    RenderPassBeginInfo {
                        clear_values: vec![Some(ClearValue::Depth(1.0))],
                        ..RenderPassBeginInfo::framebuffer(self.shadow_framebuffer.clone())
                    },
                    SubpassBeginInfo {
                        contents: SubpassContents::Inline,
                        ..Default::default()
                    },
                )
                .map_err(|error| error.to_string())?;
            for batch in shadow_batches {
                if batch.index_count == 0 || batch.instances.is_empty() {
                    continue;
                }
                builder.set_viewport(
                    0,
                    [Viewport {
                        offset: [
                            (batch.tile % crate::render3d::SHADOW_ATLAS_COLUMNS as usize) as f32 * NATIVE_SHADOW_TILE_SIZE as f32,
                            (batch.tile / crate::render3d::SHADOW_ATLAS_COLUMNS as usize) as f32 * NATIVE_SHADOW_TILE_SIZE as f32,
                        ],
                        extent: [NATIVE_SHADOW_TILE_SIZE as f32; 2],
                        depth_range: 0.0..=1.0,
                    }].into_iter().collect(),
                ).map_err(|error| error.to_string())?;
                let descriptor = self.descriptor_for_shadow(
                    batch.uniforms,
                    batch.skin.clone().unwrap_or_else(|| empty_skin.clone()),
                    batch.texture,
                    batch.filter,
                )?;
                let instance_count = u32::try_from(batch.instances.len())
                    .map_err(|_| "shadow instance count exceeds u32".to_string())?;
                let instance_buffer = take_instances(instance_count);
                builder
                    .bind_pipeline_graphics(self.shadow_pipeline.clone())
                    .map_err(|error| error.to_string())?
                    .bind_descriptor_sets(
                        PipelineBindPoint::Graphics,
                        self.shadow_pipeline.layout().clone(),
                        0,
                        descriptor,
                    )
                    .map_err(|error| error.to_string())?
                    .bind_vertex_buffers(0, (batch.vertex_buffer.clone(), instance_buffer))
                    .map_err(|error| error.to_string())?
                    .bind_index_buffer(batch.index_buffer.clone())
                    .map_err(|error| error.to_string())?
                    .draw_indexed(batch.index_count, instance_count, batch.first_index, 0, 0)
                    .map_err(|error| error.to_string())?;
            }
            builder
                .end_render_pass(SubpassEndInfo::default())
                .map_err(|error| error.to_string())?;
        }

        let keep_depth = self
            .frame_effects
            .as_ref()
            .is_some_and(screen_effects::FrameEffects::needs_depth);
        let display_colors = self
            .frame_effects
            .as_ref()
            .is_some_and(screen_effects::FrameEffects::starts_in_display_colors);
        let gamma = if display_colors { 1.0 } else { 2.2 };
        let clear_values = self.scene_clear_values([
            (clear.r as f32 / 255.0).powf(gamma),
            (clear.g as f32 / 255.0).powf(gamma),
            (clear.b as f32 / 255.0).powf(gamma),
            clear.a as f32 / 255.0,
        ]);

        builder
            .begin_render_pass(
                RenderPassBeginInfo {
                    clear_values,
                    render_pass: if keep_depth {
                        self.render_pass_keeping_depth()?
                    } else {
                        self.hdr_framebuffer.render_pass().clone()
                    },
                    ..RenderPassBeginInfo::framebuffer(self.hdr_framebuffer.clone())
                },
                SubpassBeginInfo {
                    contents: SubpassContents::Inline,
                    ..Default::default()
                },
            )
            .map_err(|e| e.to_string())?;

        builder
            .set_viewport(
                0,
                [Viewport {
                    offset: [0.0, 0.0],
                    extent: [width as f32, height as f32],
                    depth_range: 0.0..=1.0,
                }]
                .into_iter()
                .collect(),
            )
            .map_err(|e| e.to_string())?;

        // Upload all transient 2D/text vertices through one host allocation.
        // Texture changes can create many batches in sprite-heavy games; one
        // allocation per batch made allocator/validation overhead dominate the
        // actual draws even though every batch uses the same vertex layout.
        let transient_vertex_count = batches
            .iter()
            .chain(&hud_batches)
            .map(|batch| match batch {
                RenderBatch::Transient(batch) => batch.vertices.len() as u64,
                RenderBatch::NativeMesh(_) | RenderBatch::Canvas(_) => 0,
            })
            .sum::<u64>();
        let transient_vertex_buffer = if transient_vertex_count == 0 {
            None
        } else {
            let buffer = Buffer::new_slice::<GpuVertex>(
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
                transient_vertex_count,
            )
            .map_err(|error| format!("transient vertex allocation failed: {error}"))?;
            {
                let mut mapped = buffer
                    .write()
                    .map_err(|error| format!("transient vertex upload failed: {error}"))?;
                let mut offset = 0;
                for batch in batches.iter().chain(&hud_batches) {
                    let RenderBatch::Transient(batch) = batch else {
                        continue;
                    };
                    let end = offset + batch.vertices.len();
                    mapped[offset..end].copy_from_slice(&batch.vertices);
                    offset = end;
                }
            }
            Some(buffer)
        };
        let mut transient = transient_vertex_buffer.map(TransientDraws::new);

        for batch in batches {
            match batch {
                RenderBatch::Canvas(batch) => {
                    self.record_canvas_batch(&mut builder,batch,width,height)?;
                }
                RenderBatch::Transient(batch) => {
                    let Some(draws) = &mut transient else { continue };
                    self.record_transient_batch(&mut builder, &batch, draws, display_colors, width, height)?;
                    continue;
                }
                RenderBatch::NativeMesh(batch) => {
                    if batch.index_count == 0 || batch.instances.is_empty() {
                        continue;
                    }
                    let pipeline = self.native_mesh_pipelines[batch.transparent as usize]
                        [batch.double_sided as usize].clone();
                    let descriptor = self.descriptor_for_native_mesh(
                        pipeline.clone(),
                        batch.texture,
                        batch.normal_texture,
                        batch.metallic_roughness_texture,
                        batch.emissive_texture,
                        batch.environment_texture,
                        batch.environment_cubemap,
                        batch.reflection_probe_cubemap,
                        batch.filter,
                        *batch.uniforms,
                        batch.skin.unwrap_or_else(|| empty_skin.clone()),
                        &occluders,
                        materials.clone(),
                    )?;
                    let instance_count = u32::try_from(batch.instances.len())
                        .map_err(|_| "native mesh instance count exceeds u32".to_string())?;
                    let instance_buffer = take_instances(instance_count);
                    builder
                        .bind_pipeline_graphics(pipeline.clone())
                        .map_err(|error| format!("native mesh pipeline bind failed: {error:?}"))?
                        .bind_descriptor_sets(
                            PipelineBindPoint::Graphics,
                            pipeline.layout().clone(),
                            0,
                            descriptor,
                        )
                        .map_err(|error| format!("native mesh descriptor bind failed: {error:?}"))?
                        .bind_vertex_buffers(0, (batch.vertex_buffer, instance_buffer))
                        .map_err(|error| {
                            format!("native mesh vertex-buffer bind failed: {error:?}")
                        })?
                        .bind_index_buffer(batch.index_buffer)
                        .map_err(|error| {
                            format!("native mesh index-buffer bind failed: {error:?}")
                        })?
                        .draw_indexed(batch.index_count, instance_count, batch.first_index, 0, 0)
                        .map_err(|error| format!("native mesh draw failed: {error:?}"))?;
                }
            }
            // Something else is bound now.
            if let Some(draws) = &mut transient {
                draws.pipeline = None;
            }
        }

        // Composite the light map over the finished scene (multiply blend).
        let lit = light_composite.is_some();
        if let Some(composite) = light_composite {
            builder
                .bind_pipeline_graphics(composite.pipeline.clone())
                .map_err(|e| e.to_string())?
                .bind_descriptor_sets(
                    PipelineBindPoint::Graphics,
                    composite.pipeline.layout().clone(),
                    0,
                    composite.descriptor.clone(),
                )
                .map_err(|e| e.to_string())?
                .bind_vertex_buffers(0, composite.vertex_buffer.clone())
                .map_err(|e| e.to_string())?
                .draw(6, 1, 0, 0)
                .map_err(|e| e.to_string())?;
        }

        builder
            .end_render_pass(SubpassEndInfo::default())
            .map_err(|e| e.to_string())?;

        let bloom_output = if let Some(settings) = bloom {
            let hdr_sky = self.hdr_textures.values().any(|(_, used)| *used == self.frame_serial);
            let brightest = if hdr_sky { 8.0 } else { 0.0 };
            let extract_descriptor = self.descriptor_for_post_process(
                self.bloom_extract_pipeline.clone(),
                self.hdr_view.clone(),
                [settings.threshold, settings.soft as u8 as f32, brightest, 0.0],
            )?;
            builder
                .begin_render_pass(
                    RenderPassBeginInfo {
                        clear_values: vec![None],
                        ..RenderPassBeginInfo::framebuffer(self.bloom_framebuffers[0].clone())
                    },
                    SubpassBeginInfo {
                        contents: SubpassContents::Inline,
                        ..Default::default()
                    },
                )
                .map_err(|e| e.to_string())?
                .set_viewport(
                    0,
                    [Viewport {
                        offset: [0.0, 0.0],
                        extent: [self.bloom_extent[0] as f32, self.bloom_extent[1] as f32],
                        depth_range: 0.0..=1.0,
                    }]
                    .into_iter()
                    .collect(),
                )
                .map_err(|e| e.to_string())?
                .bind_pipeline_graphics(self.bloom_extract_pipeline.clone())
                .map_err(|e| e.to_string())?
                .bind_descriptor_sets(
                    PipelineBindPoint::Graphics,
                    self.bloom_extract_pipeline.layout().clone(),
                    0,
                    extract_descriptor,
                )
                .map_err(|e| e.to_string())?
                .bind_vertex_buffers(0, self.present_vertex_buffer.clone())
                .map_err(|e| e.to_string())?
                .draw(6, 1, 0, 0)
                .map_err(|e| e.to_string())?;
            builder
                .end_render_pass(SubpassEndInfo::default())
                .map_err(|e| e.to_string())?;

            let horizontal_descriptor = self.descriptor_for_post_process(
                self.bloom_blur_pipeline.clone(),
                self.bloom_views[0].clone(),
                [1.0, 0.0, settings.radius, 0.0],
            )?;
            builder
                .begin_render_pass(
                    RenderPassBeginInfo {
                        clear_values: vec![None],
                        ..RenderPassBeginInfo::framebuffer(self.bloom_framebuffers[1].clone())
                    },
                    SubpassBeginInfo {
                        contents: SubpassContents::Inline,
                        ..Default::default()
                    },
                )
                .map_err(|e| e.to_string())?
                .set_viewport(
                    0,
                    [Viewport {
                        offset: [0.0, 0.0],
                        extent: [self.bloom_extent[0] as f32, self.bloom_extent[1] as f32],
                        depth_range: 0.0..=1.0,
                    }]
                    .into_iter()
                    .collect(),
                )
                .map_err(|e| e.to_string())?
                .bind_pipeline_graphics(self.bloom_blur_pipeline.clone())
                .map_err(|e| e.to_string())?
                .bind_descriptor_sets(
                    PipelineBindPoint::Graphics,
                    self.bloom_blur_pipeline.layout().clone(),
                    0,
                    horizontal_descriptor,
                )
                .map_err(|e| e.to_string())?
                .bind_vertex_buffers(0, self.present_vertex_buffer.clone())
                .map_err(|e| e.to_string())?
                .draw(6, 1, 0, 0)
                .map_err(|e| e.to_string())?;
            builder
                .end_render_pass(SubpassEndInfo::default())
                .map_err(|e| e.to_string())?;

            let vertical_descriptor = self.descriptor_for_post_process(
                self.bloom_blur_pipeline.clone(),
                self.bloom_views[1].clone(),
                [0.0, 1.0, settings.radius, 0.0],
            )?;
            builder
                .begin_render_pass(
                    RenderPassBeginInfo {
                        clear_values: vec![None],
                        ..RenderPassBeginInfo::framebuffer(self.bloom_framebuffers[0].clone())
                    },
                    SubpassBeginInfo {
                        contents: SubpassContents::Inline,
                        ..Default::default()
                    },
                )
                .map_err(|e| e.to_string())?
                .set_viewport(
                    0,
                    [Viewport {
                        offset: [0.0, 0.0],
                        extent: [self.bloom_extent[0] as f32, self.bloom_extent[1] as f32],
                        depth_range: 0.0..=1.0,
                    }]
                    .into_iter()
                    .collect(),
                )
                .map_err(|e| e.to_string())?
                .bind_pipeline_graphics(self.bloom_blur_pipeline.clone())
                .map_err(|e| e.to_string())?
                .bind_descriptor_sets(
                    PipelineBindPoint::Graphics,
                    self.bloom_blur_pipeline.layout().clone(),
                    0,
                    vertical_descriptor,
                )
                .map_err(|e| e.to_string())?
                .bind_vertex_buffers(0, self.present_vertex_buffer.clone())
                .map_err(|e| e.to_string())?
                .draw(6, 1, 0, 0)
                .map_err(|e| e.to_string())?;
            builder
                .end_render_pass(SubpassEndInfo::default())
                .map_err(|e| e.to_string())?;
            Some((self.bloom_views[0].clone(), settings.intensity))
        } else {
            None
        };

        let chain = self.frame_effects.take();
        let (scene_view, stage, tonemap, bloom_output) = match &chain {
            Some(effects) => (
                self.record_effect_chain(&mut builder, effects, tonemap, bloom_output.as_ref(), lit)?,
                TonemapStage::Finish,
                // The chain is tone-mapped and display-encoded already.
                NativeTonemapSettings { gamma: 1.0, ..Default::default() },
                None,
            ),
            None => (self.hdr_view.clone(), TonemapStage::Whole, tonemap, bloom_output),
        };

        if !hud_batches.is_empty() {
            if let Some(draws) = &mut transient {
                draws.pipeline = None;
            }
            // The effect chain has read the scene, so its target is free.
            builder
                .begin_render_pass(
                    RenderPassBeginInfo {
                        clear_values: self.scene_clear_values([0.0; 4]),
                        ..RenderPassBeginInfo::framebuffer(self.hdr_framebuffer.clone())
                    },
                    SubpassBeginInfo { contents: SubpassContents::Inline, ..Default::default() },
                )
                .map_err(|e| e.to_string())?
                .set_viewport(
                    0,
                    [Viewport {
                        offset: [0.0, 0.0],
                        extent: [width as f32, height as f32],
                        depth_range: 0.0..=1.0,
                    }]
                    .into_iter()
                    .collect(),
                )
                .map_err(|e| e.to_string())?;
            for batch in &hud_batches {
                let RenderBatch::Transient(batch) = batch else { continue };
                let Some(draws) = &mut transient else { continue };
                self.record_transient_batch(&mut builder, batch, draws, true, width, height)?;
            }
            builder
                .end_render_pass(SubpassEndInfo::default())
                .map_err(|e| e.to_string())?;
            hud_view = Some(self.hdr_view.clone());
        }

        // A headless presenter never acquires a swapchain image, so it only
        // draws the captured copy below.
        if !self.headless {
            let tonemap_descriptor = self.descriptor_for_tonemap(
                self.present_pipeline.clone(),
                &scene_view,
                stage,
                tonemap,
                bloom_output.as_ref(),
                hud_view.as_ref(),
            )?;
            builder
                .begin_render_pass(
                    RenderPassBeginInfo {
                        clear_values: vec![None],
                        ..RenderPassBeginInfo::framebuffer(
                            self.present_framebuffers[image_index].clone(),
                        )
                    },
                    SubpassBeginInfo {
                        contents: SubpassContents::Inline,
                        ..Default::default()
                    },
                )
                .map_err(|e| e.to_string())?
                .set_viewport(
                    0,
                    [Viewport {
                        offset: [0.0, 0.0],
                        extent: [width as f32, height as f32],
                        depth_range: 0.0..=1.0,
                    }]
                    .into_iter()
                    .collect(),
                )
                .map_err(|e| e.to_string())?
                .bind_pipeline_graphics(self.present_pipeline.clone())
                .map_err(|e| e.to_string())?
                .bind_descriptor_sets(
                    PipelineBindPoint::Graphics,
                    self.present_pipeline.layout().clone(),
                    0,
                    tonemap_descriptor,
                )
                .map_err(|e| e.to_string())?
                .bind_vertex_buffers(0, self.present_vertex_buffer.clone())
                .map_err(|e| e.to_string())?
                .draw(6, 1, 0, 0)
                .map_err(|e| e.to_string())?;
            if let Some(overlay) = overlay {
                builder
                    .set_viewport(0, [overlay.viewport].into_iter().collect())
                    .map_err(|e| e.to_string())?
                    .bind_pipeline_graphics(overlay.pipeline.clone())
                    .map_err(|e| e.to_string())?
                    .bind_descriptor_sets(
                        PipelineBindPoint::Graphics, overlay.pipeline.layout().clone(), 0, overlay.descriptor,
                    )
                    .map_err(|e| e.to_string())?
                    .bind_vertex_buffers(0, self.present_vertex_buffer.clone())
                    .map_err(|e| e.to_string())?
                    .draw(6, 1, 0, 0)
                    .map_err(|e| e.to_string())?;
            }
            builder
                .end_render_pass(SubpassEndInfo::default())
                .map_err(|e| e.to_string())?;
        }

        if self.capture_enabled
            && let (Some(framebuffer), Some(view), Some(pipeline), Some(buffer)) = (
                self.capture_framebuffer.clone(),
                self.capture_view.clone(),
                self.capture_pipeline.clone(),
                self.capture_buffer.clone(),
            )
        {
            let descriptor =
                self.descriptor_for_tonemap(pipeline.clone(), &scene_view, stage, tonemap, bloom_output.as_ref(), hud_view.as_ref())?;
            builder
                .begin_render_pass(
                    RenderPassBeginInfo {
                        clear_values: vec![None],
                        ..RenderPassBeginInfo::framebuffer(framebuffer)
                    },
                    SubpassBeginInfo {
                        contents: SubpassContents::Inline,
                        ..Default::default()
                    },
                )
                .map_err(|error| format!("begin capture render pass: {error}"))?
                .set_viewport(
                    0,
                    [Viewport {
                        offset: [0.0, 0.0],
                        extent: [width as f32, height as f32],
                        depth_range: 0.0..=1.0,
                    }]
                    .into_iter()
                    .collect(),
                )
                .map_err(|error| format!("set capture viewport: {error}"))?
                .bind_pipeline_graphics(pipeline.clone())
                .map_err(|error| format!("bind capture pipeline: {error}"))?
                .bind_descriptor_sets(
                    PipelineBindPoint::Graphics,
                    pipeline.layout().clone(),
                    0,
                    descriptor,
                )
                .map_err(|error| format!("bind capture descriptors: {error}"))?
                .bind_vertex_buffers(0, self.present_vertex_buffer.clone())
                .map_err(|error| format!("bind capture quad: {error}"))?
                .draw(6, 1, 0, 0)
                .map_err(|error| format!("draw capture tonemap pass: {error}"))?
                .end_render_pass(SubpassEndInfo::default())
                .map_err(|error| format!("end capture render pass: {error}"))?
                .copy_image_to_buffer(CopyImageToBufferInfo::image_buffer(
                    view.image().clone(),
                    buffer,
                ))
                .map_err(|error| format!("copy capture image to host buffer: {error}"))?;
        }
        builder.build().map_err(|e| e.to_string())
    }

    /// What the attachments of the scene's render pass start as.
    fn scene_clear_values(&self, color: [f32; 4]) -> Vec<Option<ClearValue>> {
        let (color, depth) = (Some(ClearValue::Float(color)), Some(ClearValue::Depth(1.0)));
        if self.msaa_samples == SampleCount::Sample1 {
            vec![color, depth]
        } else {
            vec![color, None, depth]
        }
    }

    /// Draws a 2D batch, whose vertices follow those of the last one.
    fn record_transient_batch(
        &mut self,
        builder: &mut AutoCommandBufferBuilder<PrimaryAutoCommandBuffer>,
        batch: &TextureBatch,
        draws: &mut TransientDraws,
        display_colors: bool,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        if batch.vertices.is_empty() {
            return Ok(());
        }
        let pipeline = if display_colors {
            self.display_pipeline(width, height)
        } else {
            self.pipeline_for_batch(&batch.shader, width, height)
        }
        .map_err(|error| format!("transient pipeline creation failed: {error}"))?;
        let descriptor = self
            .descriptor_for_batch(pipeline.clone(), batch.texture, batch.filter, &batch.shader)
            .map_err(|error| format!("transient descriptor creation failed: {error}"))?;
        if draws.pipeline.is_none() {
            builder
                .bind_vertex_buffers(0, draws.vertices.clone())
                .map_err(|error| format!("transient vertex-buffer bind failed: {error:?}"))?;
        }
        if !draws.pipeline.as_ref().is_some_and(|bound| Arc::ptr_eq(bound, &pipeline)) {
            builder
                .bind_pipeline_graphics(pipeline.clone())
                .map_err(|error| format!("transient pipeline bind failed: {error:?}"))?;
        }
        if let Some(descriptor) = descriptor {
            builder
                .bind_descriptor_sets(
                    PipelineBindPoint::Graphics,
                    pipeline.layout().clone(),
                    0,
                    descriptor,
                )
                .map_err(|error| format!("transient descriptor bind failed: {error:?}"))?;
        }
        let count = batch.vertices.len() as u32;
        if batch.shader.custom.as_ref().is_some_and(|custom| custom.uses_surface) {
            let surface = if batch.surface.len() == batch.vertices.len() {
                batch.surface.clone()
            } else {
                batch.vertices.iter()
                    .map(|vertex| crate::shader::Surface::flat(vertex.color).into())
                    .collect()
            };
            let surface = Buffer::from_iter(
                self.memory_allocator.clone(),
                BufferCreateInfo { usage: BufferUsage::VERTEX_BUFFER, ..Default::default() },
                AllocationCreateInfo {
                    memory_type_filter: MemoryTypeFilter::PREFER_HOST
                        | MemoryTypeFilter::HOST_SEQUENTIAL_WRITE,
                    ..Default::default()
                },
                surface,
            )
            .map_err(|error| format!("surface vertex allocation failed: {error}"))?;
            let first = u64::from(draws.first);
            builder
                .bind_vertex_buffers(
                    0, (draws.vertices.clone().slice(first..first + u64::from(count)), surface),
                )
                .map_err(|error| format!("surface vertex-buffer bind failed: {error:?}"))?
                .draw(count, 1, 0, 0)
                .map_err(|error| format!("surface draw failed: {error:?}"))?;
            draws.first += count;
            // The next batch needs the whole vertex buffer again.
            draws.pipeline = None;
            return Ok(());
        }
        builder
            .draw(count, 1, draws.first, 0)
            .map_err(|error| format!("transient draw failed: {error:?}"))?;
        draws.first += count;
        draws.pipeline = Some(pipeline);
        Ok(())
    }

    fn display_pipeline(&mut self, width: u32, height: u32) -> Result<Arc<GraphicsPipeline>, String> {
        if let Some(pipeline) = &self.display_pipeline {
            return Ok(pipeline.clone());
        }
        let pipeline = Self::create_pipeline_with_sources(
            self.device.clone(), self.render_pass.clone(), width, height, self.msaa_samples,
            BuiltinShader::SpriteVertex.into(), BuiltinShader::SpriteDisplayFragment.into(),
            Self::source_over_blend(),
        )?;
        self.display_pipeline = Some(pipeline.clone());
        Ok(pipeline)
    }

    fn descriptor_for_tonemap(
        &self,
        pipeline: Arc<GraphicsPipeline>,
        scene: &Arc<ImageView>,
        stage: TonemapStage,
        settings: NativeTonemapSettings,
        bloom: Option<&(Arc<ImageView>, f32)>,
        hud_view: Option<&Arc<ImageView>>,
    ) -> Result<Arc<PersistentDescriptorSet>, String> {
        let layout = pipeline
            .layout()
            .set_layouts()
            .first()
            .cloned()
            .ok_or_else(|| "tone-map pipeline missing descriptor layout".to_string())?;
        let uniform = Buffer::from_data(
            self.memory_allocator.clone(),
            BufferCreateInfo {
                usage: BufferUsage::UNIFORM_BUFFER,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_HOST
                    | MemoryTypeFilter::HOST_SEQUENTIAL_WRITE,
                ..Default::default()
            },
            {
                // The effect chain is done with these before it finishes.
                let effects = match stage {
                    TonemapStage::Whole | TonemapStage::Develop => self.screen_effects,
                    TonemapStage::DevelopDisplay | TonemapStage::Finish => Default::default(),
                };
                let (effect_info, effect_uv, effects) = effects.uniforms(self.screen_effects_size);
                TonemapUniformBuffer {
                    alpha_settings: [
                        (self.premultiplied_window_alpha
                            && matches!(stage, TonemapStage::Whole | TonemapStage::Finish)) as u8 as f32,
                        (self.transparent_window && Arc::ptr_eq(scene, &self.hdr_view)) as u8 as f32,
                        hud_view.is_some() as u8 as f32,
                        (stage == TonemapStage::DevelopDisplay) as u8 as f32,
                    ],
                    settings: [
                        settings.exposure,
                        settings.operator,
                        settings.gamma,
                        bloom.map(|(_, intensity)| *intensity).unwrap_or(0.0),
                    ],
                    effect_info,
                    effect_uv,
                    effects,
                }
            },
        )
        .map_err(|e| e.to_string())?;
        let fallback_bloom = self
            .texture_cache
            .get(&self.white_texture)
            .ok_or_else(|| "white fallback texture is missing".to_string())?;
        PersistentDescriptorSet::new(
            &self.descriptor_set_allocator,
            layout,
            [
                WriteDescriptorSet::image_view(0, scene.clone()),
                WriteDescriptorSet::sampler(1, self.linear_sampler.clone()),
                WriteDescriptorSet::buffer(2, uniform),
                WriteDescriptorSet::image_view(
                    3,
                    bloom
                        .map(|(view, _)| view.clone())
                        .unwrap_or_else(|| fallback_bloom.view.clone()),
                ),
                WriteDescriptorSet::sampler(4, self.linear_sampler.clone()),
                WriteDescriptorSet::image_view(5, hud_view.cloned().unwrap_or_else(|| fallback_bloom.view.clone())),
            ],
            [],
        )
        .map_err(|e| e.to_string())
    }

    fn descriptor_for_post_process(
        &self,
        pipeline: Arc<GraphicsPipeline>,
        source: Arc<ImageView>,
        settings: [f32; 4],
    ) -> Result<Arc<PersistentDescriptorSet>, String> {
        let layout = pipeline
            .layout()
            .set_layouts()
            .first()
            .cloned()
            .ok_or_else(|| "post-process pipeline missing descriptor layout".to_string())?;
        let uniform = Buffer::from_data(
            self.memory_allocator.clone(),
            BufferCreateInfo {
                usage: BufferUsage::UNIFORM_BUFFER,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_HOST
                    | MemoryTypeFilter::HOST_SEQUENTIAL_WRITE,
                ..Default::default()
            },
            TonemapUniformBuffer {
                settings,
                alpha_settings: [0.0; 4],
                effect_info: [0.0; 4],
                effect_uv: [0.0; 4],
                effects: [[0.0; 4]; NATIVE_SCREEN_EFFECTS],
            },
        )
        .map_err(|e| e.to_string())?;
        PersistentDescriptorSet::new(
            &self.descriptor_set_allocator,
            layout,
            [
                WriteDescriptorSet::image_view(0, source),
                WriteDescriptorSet::sampler(1, self.linear_sampler.clone()),
                WriteDescriptorSet::buffer(2, uniform),
            ],
            [],
        )
        .map_err(|e| e.to_string())
    }

    fn descriptor_for_batch(
        &self,
        pipeline: Arc<GraphicsPipeline>,
        texture: TextureKey,
        filter: TextureFilter,
        shader: &BatchShaderState,
    ) -> Result<Option<Arc<PersistentDescriptorSet>>, String> {
        if shader.pipeline_key() == 0 {
            return self
                .descriptor_for(texture, filter)
                .map(Some)
                .ok_or_else(|| "missing cached texture descriptor".to_string());
        }

        let Some(layout) = pipeline.layout().set_layouts().first().cloned() else {
            // An output computed from constants, color or UV can have no resources.
            return Ok(None);
        };
        let bindings = layout.bindings();
        if bindings.is_empty() {
            return Ok(None);
        }
        let sampler = match filter {
            TextureFilter::Nearest => self.nearest_sampler.clone(),
            TextureFilter::Linear => self.linear_sampler.clone(),
            TextureFilter::Smooth => self.smooth_sampler.clone(),
        };
        let mut writes = Vec::with_capacity(bindings.len());
        if bindings.contains_key(&0) {
            let base_texture = self.texture_cache.get(&texture)
                .ok_or("missing cached base texture")?;
            writes.push(WriteDescriptorSet::image_view(0, base_texture.view.clone()));
        }
        if bindings.contains_key(&1) {
            writes.push(WriteDescriptorSet::sampler(1, sampler.clone()));
        }

        let custom = shader.custom.as_deref();
        if let Some(custom) = custom.filter(|custom| custom.uses_uniform_buffer && bindings.contains_key(&2)) {
            let uniform_buffer = Buffer::from_data(
                self.memory_allocator.clone(),
                BufferCreateInfo {
                    usage: BufferUsage::UNIFORM_BUFFER,
                    ..Default::default()
                },
                AllocationCreateInfo {
                    memory_type_filter: MemoryTypeFilter::PREFER_HOST
                        | MemoryTypeFilter::HOST_SEQUENTIAL_WRITE,
                    ..Default::default()
                },
                ShaderUniformBuffer {
                    slots: custom.uniform_slots,
                },
            )
            .map_err(|e| e.to_string())?;
            writes.push(WriteDescriptorSet::buffer(2, uniform_buffer));
        }

        for (binding, texture_key) in custom.iter().flat_map(|custom| &custom.extra_textures) {
            if bindings.contains_key(binding) {
                let cached = self.texture_cache.get(texture_key)
                    .ok_or_else(|| format!("missing cached texture for shader binding {binding}"))?;
                writes.push(WriteDescriptorSet::image_view(*binding, cached.view.clone()));
            }
            if bindings.contains_key(&(*binding + 1)) {
                let extra_sampler = if custom.is_some_and(|custom| custom.extra_cubemaps.is_empty()) {
                    self.linear_sampler.clone()
                } else {
                    sampler.clone()
                };
                writes.push(WriteDescriptorSet::sampler(*binding + 1, extra_sampler));
            }
        }
        for (binding, cubemap_key) in custom.iter().flat_map(|custom| &custom.extra_cubemaps) {
            let cached = self
                .cubemap_cache
                .get(cubemap_key)
                .ok_or_else(|| format!("missing cached cubemap for shader binding {binding}"))?;
            writes.push(WriteDescriptorSet::image_view(
                *binding,
                cached.view.clone(),
            ));
            writes.push(WriteDescriptorSet::sampler(*binding + 1, sampler.clone()));
        }

        PersistentDescriptorSet::new(&self.descriptor_set_allocator, layout, writes, [])
            .map(Some)
            .map_err(|error| format!("transient descriptor validation failed: {error:?}"))
    }

    fn descriptor_for_native_mesh(
        &self,
        pipeline: Arc<GraphicsPipeline>,
        texture: TextureKey,
        normal_texture: TextureKey,
        metallic_roughness_texture: TextureKey,
        emissive_texture: TextureKey,
        environment_texture: TextureKey,
        environment_cubemap: CubemapTextureKey,
        reflection_probe_cubemap: CubemapTextureKey,
        filter: TextureFilter,
        uniforms: NativeMeshUniformBuffer,
        skin: SkinPalette,
        occluders: &NativeOccluders,
        materials: Subbuffer<[[f32; 4]]>,
    ) -> Result<Arc<PersistentDescriptorSet>, String> {
        let layout = pipeline
            .layout()
            .set_layouts()
            .first()
            .cloned()
            .ok_or_else(|| "native mesh pipeline missing descriptor layout".to_string())?;
        let cached = self
            .texture_cache
            .get(&texture)
            .ok_or_else(|| "native mesh texture is missing from the GPU cache".to_string())?;
        let normal = self.texture_cache.get(&normal_texture).ok_or_else(|| {
            "native mesh normal texture is missing from the GPU cache".to_string()
        })?;
        let metallic_roughness = self
            .texture_cache
            .get(&metallic_roughness_texture)
            .ok_or_else(|| {
                "native mesh metallic/roughness texture is missing from the GPU cache".to_string()
            })?;
        let emissive = self.texture_cache.get(&emissive_texture).ok_or_else(|| {
            "native mesh emissive texture is missing from the GPU cache".to_string()
        })?;
        let environment = self
            .texture_cache
            .get(&environment_texture)
            .ok_or_else(|| {
                "native mesh environment texture is missing from the GPU cache".to_string()
            })?;
        // The blurred levels of an HDR sky are small enough to show a seam.
        let environment_sampler = if environment.view.format() == texture_uploads::HDR_FORMAT {
            self.repeat_samplers[2].clone()
        } else {
            self.linear_sampler.clone()
        };
        let environment_cubemap =
            self.cubemap_cache
                .get(&environment_cubemap)
                .ok_or_else(|| {
                    "native mesh environment cubemap is missing from the GPU cache".to_string()
                })?;
        let reflection_probe_cubemap = self
            .cubemap_cache
            .get(&reflection_probe_cubemap)
            .ok_or_else(|| {
                "native mesh reflection-probe cubemap is missing from the GPU cache".to_string()
            })?;
        let sampler = match filter {
            TextureFilter::Nearest => self.repeat_samplers[0].clone(),
            TextureFilter::Linear => self.repeat_samplers[1].clone(),
            TextureFilter::Smooth => self.repeat_samplers[2].clone(),
        };
        let uniform_buffer = Buffer::from_data(
            self.memory_allocator.clone(),
            BufferCreateInfo {
                usage: BufferUsage::UNIFORM_BUFFER,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_HOST
                    | MemoryTypeFilter::HOST_SEQUENTIAL_WRITE,
                ..Default::default()
            },
            uniforms,
        )
        .map_err(|error| error.to_string())?;
        PersistentDescriptorSet::new(
            &self.descriptor_set_allocator,
            layout,
            [
                WriteDescriptorSet::image_view(0, cached.view.clone()),
                WriteDescriptorSet::sampler(1, sampler.clone()),
                WriteDescriptorSet::buffer(2, uniform_buffer),
                WriteDescriptorSet::image_view(3, normal.view.clone()),
                WriteDescriptorSet::sampler(4, sampler.clone()),
                WriteDescriptorSet::image_view(5, metallic_roughness.view.clone()),
                WriteDescriptorSet::sampler(6, sampler.clone()),
                WriteDescriptorSet::image_view(7, emissive.view.clone()),
                WriteDescriptorSet::sampler(8, sampler),
                WriteDescriptorSet::image_view(9, self.shadow_view.clone()),
                WriteDescriptorSet::sampler(10, self.nearest_sampler.clone()),
                WriteDescriptorSet::image_view(11, environment.view.clone()),
                WriteDescriptorSet::sampler(12, environment_sampler),
                WriteDescriptorSet::image_view(13, environment_cubemap.view.clone()),
                WriteDescriptorSet::sampler(14, self.linear_sampler.clone()),
                WriteDescriptorSet::image_view(15, reflection_probe_cubemap.view.clone()),
                WriteDescriptorSet::sampler(16, self.linear_sampler.clone()),
                WriteDescriptorSet::buffer(17, occluders.shapes.clone()),
                WriteDescriptorSet::buffer(18, occluders.cells.clone()),
                WriteDescriptorSet::buffer(19, skin),
                WriteDescriptorSet::buffer(20, materials),
            ],
            [],
        )
        .map_err(|error| format!("native mesh descriptor creation failed: {error:?}"))
    }

    /// A buffer the shaders only read, filled from the CPU.
    fn storage_buffer<T: BufferContents + Copy>(&self, values: &[T]) -> Result<Subbuffer<[T]>, String> {
        Buffer::from_iter(
            self.memory_allocator.clone(),
            BufferCreateInfo {
                usage: BufferUsage::STORAGE_BUFFER,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_DEVICE
                    | MemoryTypeFilter::HOST_SEQUENTIAL_WRITE,
                ..Default::default()
            },
            values.iter().copied(),
        )
        .map_err(|error| error.to_string())
    }

    /// The joint matrices of a GPU-skinned mesh. Every pass and shadow map
    /// shares one upload, which lasts until the pose changes.
    fn skin_palette(
        &mut self,
        identity: usize,
        snapshot: &crate::mesh::MeshSnapshot,
    ) -> Result<Option<SkinPalette>, String> {
        let Some(armature) = snapshot.mesh.armature.as_ref().filter(|_| native_gpu_skinning(snapshot)) else {
            return Ok(None);
        };
        let frame = self.frame_serial;
        if let Some((revision, palette, used)) = self.skin_cache.get_mut(&identity)
            && *revision == snapshot.revision
        {
            *used = frame;
            return Ok(Some(palette.clone()));
        }
        let palette = self.storage_buffer(&armature.pose_palette)?;
        self.skin_cache.insert(identity, (snapshot.revision, palette.clone(), frame));
        Ok(Some(palette))
    }

    /// The frame's materials, reusing the upload while none has changed.
    fn upload_materials(&mut self) -> Result<Subbuffer<[[f32; 4]]>, String> {
        if self.materials.values.is_empty() {
            self.materials.values.extend([[0.0; 4]; 3]);
        }
        if let Some(uploaded) = &self.materials.uploaded
            && self.materials.uploaded_values == self.materials.values
        {
            return Ok(uploaded.clone());
        }
        let uploaded = self.storage_buffer(&self.materials.values)?;
        self.materials.uploaded_values.clone_from(&self.materials.values);
        self.materials.uploaded = Some(uploaded.clone());
        Ok(uploaded)
    }

    fn empty_skin(&mut self) -> Result<SkinPalette, String> {
        if self.empty_skin.is_none() {
            self.empty_skin = Some(self.storage_buffer(&[[0.0f32; 16]])?);
        }
        Ok(self.empty_skin.clone().expect("the empty skin was just created"))
    }

    /// Occluders of the current scene, reusing the upload while nothing that
    /// casts a contact shadow has moved.
    fn native_occluders(
        &mut self,
        occluders: Vec<crate::render3d::AmbientOccluder3D>,
        radius: f32,
    ) -> Result<NativeOccluders, String> {
        if let Some((cached, cached_radius, native)) = &self.occluder_cache
            && *cached_radius == radius
            && *cached == occluders
        {
            return Ok(native.clone());
        }
        let native = self.upload_occluders(&crate::render3d::occluder_grid::OccluderGrid3D::new(&occluders, radius))?;
        self.occluder_cache = Some((occluders, radius, native.clone()));
        Ok(native)
    }

    fn empty_occluders(&mut self) -> Result<NativeOccluders, String> {
        if self.empty_occluders.is_none() {
            let grid = crate::render3d::occluder_grid::OccluderGrid3D::new(&[], 1.0);
            self.empty_occluders = Some(self.upload_occluders(&grid)?);
        }
        Ok(self.empty_occluders.clone().expect("the empty grid was just created"))
    }

    fn upload_occluders(
        &self,
        grid: &crate::render3d::occluder_grid::OccluderGrid3D,
    ) -> Result<NativeOccluders, String> {
        let (shapes, cells) = native_occluder_data(grid);
        Ok(NativeOccluders {
            shapes: self.storage_buffer(&shapes)?,
            cells: self.storage_buffer(&cells)?,
            scale: grid.cell.map(f32::recip),
        })
    }

    fn descriptor_for_shadow(
        &self,
        uniforms: NativeShadowUniformBuffer,
        skin: SkinPalette,
        texture: TextureKey,
        filter: TextureFilter,
    ) -> Result<Arc<PersistentDescriptorSet>, String> {
        let layout = self
            .shadow_pipeline
            .layout()
            .set_layouts()
            .first()
            .cloned()
            .ok_or_else(|| "shadow pipeline missing descriptor layout".to_string())?;
        let uniform_buffer = Buffer::from_data(
            self.memory_allocator.clone(),
            BufferCreateInfo {
                usage: BufferUsage::UNIFORM_BUFFER,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_HOST
                    | MemoryTypeFilter::HOST_SEQUENTIAL_WRITE,
                ..Default::default()
            },
            uniforms,
        )
        .map_err(|error| error.to_string())?;
        let cached = self
            .texture_cache
            .get(&texture)
            .ok_or("missing shadow texture")?;
        let sampler = match filter {
            TextureFilter::Nearest => self.nearest_sampler.clone(),
            TextureFilter::Linear => self.linear_sampler.clone(),
            TextureFilter::Smooth => self.smooth_sampler.clone(),
        };
        PersistentDescriptorSet::new(
            &self.descriptor_set_allocator,
            layout,
            [
                WriteDescriptorSet::buffer(0, uniform_buffer),
                WriteDescriptorSet::image_view(1, cached.view.clone()),
                WriteDescriptorSet::sampler(2, sampler),
                WriteDescriptorSet::buffer(3, skin),
            ],
            [],
        )
        .map_err(|error| error.to_string())
    }

    fn descriptor_for(
        &self,
        texture: TextureKey,
        filter: TextureFilter,
    ) -> Option<Arc<PersistentDescriptorSet>> {
        let cached = self.texture_cache.get(&texture)?;
        Some(match filter {
            TextureFilter::Nearest => cached.descriptor_nearest.clone(),
            TextureFilter::Linear => cached.descriptor_linear.clone(),
            TextureFilter::Smooth => cached.descriptor_smooth.clone(),
        })
    }

    fn ensure_gpu_mesh(
        &mut self,
        identity: u64,
        upload_revision: u64,
        mesh: &crate::mesh::MeshData,
        gpu_skinning: bool,
    ) -> Result<CachedGpuMesh, String> {
        if let Some(cached) = self.mesh_cache.get_mut(&identity)
            && cached.revision == upload_revision
        {
            cached.last_used = self.frame_serial;
            return Ok(cached.clone());
        }
        if mesh.vertices.is_empty() || mesh.indices.is_empty() {
            return Err("cannot upload an empty indexed mesh".to_string());
        }

        let vertices = if gpu_skinning {
            let armature = mesh
                .armature
                .as_ref()
                .ok_or_else(|| "GPU-skinned mesh has no armature".to_string())?;
            armature
                .bind_vertices
                .iter()
                .copied()
                .zip(armature.vertex_weights.iter().copied())
                .map(|(vertex, weights)| NativeMeshVertex::new(vertex, Some(weights)))
                .collect::<Vec<_>>()
        } else {
            mesh.vertices
                .iter()
                .copied()
                .map(|vertex| NativeMeshVertex::new(vertex, None))
                .collect::<Vec<_>>()
        };
        let vertex_upload = Buffer::from_iter(
            self.memory_allocator.clone(),
            BufferCreateInfo {
                usage: BufferUsage::TRANSFER_SRC,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_HOST
                    | MemoryTypeFilter::HOST_SEQUENTIAL_WRITE,
                ..Default::default()
            },
            vertices,
        )
        .map_err(|error| error.to_string())?;
        let index_upload = Buffer::from_iter(
            self.memory_allocator.clone(),
            BufferCreateInfo {
                usage: BufferUsage::TRANSFER_SRC,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_HOST
                    | MemoryTypeFilter::HOST_SEQUENTIAL_WRITE,
                ..Default::default()
            },
            mesh.indices.iter().copied(),
        )
        .map_err(|error| error.to_string())?;
        let vertex_buffer = Buffer::new_slice::<NativeMeshVertex>(
            self.memory_allocator.clone(),
            BufferCreateInfo {
                usage: BufferUsage::TRANSFER_DST | BufferUsage::VERTEX_BUFFER,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_DEVICE,
                ..Default::default()
            },
            mesh.vertices.len() as u64,
        )
        .map_err(|error| error.to_string())?;
        let index_buffer = Buffer::new_slice::<u32>(
            self.memory_allocator.clone(),
            BufferCreateInfo {
                usage: BufferUsage::TRANSFER_DST | BufferUsage::INDEX_BUFFER,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_DEVICE,
                ..Default::default()
            },
            mesh.indices.len() as u64,
        )
        .map_err(|error| error.to_string())?;
        let mut builder = AutoCommandBufferBuilder::primary(
            &self.command_buffer_allocator,
            self.queue.queue_family_index(),
            CommandBufferUsage::OneTimeSubmit,
        )
        .map_err(|error| error.to_string())?;
        builder
            .copy_buffer(CopyBufferInfo::buffers(
                vertex_upload,
                vertex_buffer.clone(),
            ))
            .map_err(|error| error.to_string())?
            .copy_buffer(CopyBufferInfo::buffers(index_upload, index_buffer.clone()))
            .map_err(|error| error.to_string())?;
        let command_buffer = builder.build().map_err(|error| error.to_string())?;
        sync::now(self.device.clone())
            .then_execute(self.queue.clone(), command_buffer)
            .map_err(|error| error.to_string())?
            .then_signal_fence_and_flush()
            .map_err(|error| error.to_string())?
            .wait(None)
            .map_err(|error| error.to_string())?;

        let bytes = mesh
            .vertices
            .len()
            .saturating_mul(std::mem::size_of::<NativeMeshVertex>())
            .saturating_add(
                mesh.indices
                    .len()
                    .saturating_mul(std::mem::size_of::<u32>()),
            );
        let cached = CachedGpuMesh {
            revision: upload_revision,
            vertex_buffer,
            index_buffer,
            bytes,
            last_used: self.frame_serial,
        };
        if let Some(previous) = self.mesh_cache.insert(identity, cached.clone()) {
            self.mesh_cache_bytes = self.mesh_cache_bytes.saturating_sub(previous.bytes);
        }
        self.mesh_cache_bytes = self.mesh_cache_bytes.saturating_add(bytes);
        Ok(cached)
    }

    fn native_mesh_batches(
        &mut self,
        command: &crate::render3d::Mesh3DCommand,
        lights: &[crate::render3d::Light3D],
        camera: crate::render3d::Camera3D,
        shadow: Option<NativeShadowConfig>,
        environment: Option<NativeEnvironmentLighting>,
        ambient_occlusion: Option<crate::environment3d::AmbientOcclusion3D>,
        occluder_scale: [f32; 2],
        source_index: usize,
        snapshot: &crate::mesh::MeshSnapshot,
        known: &FastMap<NativeMeshBatchKey, usize>,
    ) -> Result<Vec<NativeMeshPart>, String> {
        let mesh = &snapshot.mesh;
        let explicit_texture = command
            .texture
            .as_ref()
            .map(|image| self.texture_for_image(image))
            .transpose()?;
        let material_overrides = command.material_override_snapshots()?;
        let material_count = mesh.materials.len().max(material_overrides.len());
        let mut resolved_materials = Vec::with_capacity(material_count);
        let mut material_textures = Vec::with_capacity(material_count);
        for index in 0..material_count {
            let material = material_overrides
                .get(index)
                .and_then(Option::as_ref)
                .map(|snapshot| snapshot.material.clone())
                .or_else(|| mesh.materials.get(index).cloned().map(Arc::new));
            let Some(material) = material else {
                resolved_materials.push(None);
                material_textures.push(NativeMaterialTextureKeys::default());
                continue;
            };
            let base_color = if explicit_texture.is_none() {
                material
                    .base_color_texture
                    .as_ref()
                    .and_then(|binding| binding.image.as_ref())
                    .map(|image| self.texture_for_image(image))
                    .transpose()?
            } else {
                None
            };
            let normal = material
                .normal_texture
                .as_ref()
                .and_then(|binding| binding.image.as_ref())
                .map(|image| self.texture_for_image(image))
                .transpose()?;
            let metallic_roughness = material
                .metallic_roughness_texture
                .as_ref()
                .and_then(|binding| binding.image.as_ref())
                .map(|image| self.texture_for_image(image))
                .transpose()?;
            let emissive = material
                .emissive_texture
                .as_ref()
                .and_then(|binding| binding.image.as_ref())
                .map(|image| self.texture_for_image(image))
                .transpose()?;
            material_textures.push(NativeMaterialTextureKeys {
                base_color,
                normal,
                metallic_roughness,
                emissive,
            });
            resolved_materials.push(Some(material));
        }
        let gpu_skinning = native_gpu_skinning(snapshot);
        let native_ambient_occlusion = ambient_occlusion
            .filter(|_| command.receives_shadows)
            .map(|settings| NativeAmbientOcclusion { settings, scale: occluder_scale });
        let skin = self.skin_palette(command.mesh.identity(), snapshot)?;
        let upload_revision = native_mesh_upload_revision(snapshot);
        let cached = self.ensure_gpu_mesh(
            snapshot.geometry_identity,
            upload_revision,
            mesh,
            gpu_skinning,
        )?;
        let mut batches = Vec::with_capacity(mesh.submeshes.len());
        for submesh in &mesh.submeshes {
            let material_slot = submesh.material.or_else(|| {
                material_overrides
                    .first()
                    .and_then(Option::as_ref)
                    .map(|_| 0)
            });
            let material = material_slot
                .and_then(|index| resolved_materials.get(index))
                .and_then(Option::as_deref);
            let material_texture = material_slot
                .and_then(|index| material_textures.get(index))
                .copied()
                .unwrap_or_default();
            let texture = explicit_texture
                .or(material_texture.base_color)
                .unwrap_or(self.white_texture);
            let normal_texture = material_texture.normal.unwrap_or(self.white_texture);
            let metallic_roughness_texture = material_texture
                .metallic_roughness
                .unwrap_or(self.white_texture);
            let emissive_texture = material_texture.emissive.unwrap_or(self.white_texture);
            let environment_texture = environment
                .map(|environment| environment.panorama_texture)
                .unwrap_or(self.white_texture);
            let environment_cubemap = environment
                .map(|environment| environment.cubemap_texture)
                .unwrap_or(self.white_cubemap);
            let reflection_probe_cubemap = environment
                .and_then(|environment| environment.reflection_probe)
                .map(|probe| probe.cubemap_texture)
                .unwrap_or(self.white_cubemap);
            let double_sided = command.double_sided
                || material
                    .map(|material| material.double_sided)
                    .unwrap_or(false);
            let has_alpha = material.is_none()
                && self.texture_cache.get(&texture).is_some_and(|texture| texture.has_alpha);
            let blends = material
                .is_some_and(|material| matches!(material.alpha_mode, crate::mesh::AlphaMode::Blend));
            let instancing_allowed = command.tint.a == 255
                && !gpu_skinning
                && !has_alpha
                && !blends
                && environment.is_none_or(|environment| environment.reflection_probe.is_none());
            let material_index = self.materials.index(native_material_values(material));
            let mut instance = native_mesh_instance(command, source_index);
            instance.set_material(material_index);
            let flags = native_material_flags(material);
            let key = NativeMeshBatchKey {
                    mesh_identity: command.mesh.identity(),
                    mesh_revision: snapshot.revision,
                    first_index: submesh.first_index,
                    index_count: submesh.index_count,
                    material_flags: flags,
                    texture,
                    normal_texture,
                    metallic_roughness_texture,
                    emissive_texture,
                    environment_texture,
                    environment_cubemap,
                    reflection_probe_cubemap,
                    double_sided,
                    receives_shadows: command.receives_shadows,
                    filter: command.filter,
                    surface_shader: command.surface_shader as u8,
                    view_projection_bits: matrix_bits(command.view_projection),
            };
            if instancing_allowed && let Some(&index) = known.get(&key) {
                batches.push(NativeMeshPart::Joins(index, instance));
                continue;
            }
            batches.push(NativeMeshPart::New(NativeMeshBatch {
                key,
                vertex_buffer: cached.vertex_buffer.clone(),
                index_buffer: cached.index_buffer.clone(),
                first_index: submesh.first_index,
                index_count: submesh.index_count,
                texture,
                normal_texture,
                metallic_roughness_texture,
                emissive_texture,
                environment_texture,
                environment_cubemap,
                reflection_probe_cubemap,
                // Mipmapped trilinear filtering keeps distant and angled
                // surfaces from shimmering as the camera moves.
                filter: if texture == self.white_texture {
                    TextureFilter::Nearest
                } else {
                    command.filter.unwrap_or(TextureFilter::Smooth)
                },
                uniforms: Box::new(native_mesh_uniforms(
                    command,
                    material,
                    lights,
                    camera,
                    shadow,
                    environment,
                    skin.as_ref().map(|palette| palette.len() as usize),
                    native_ambient_occlusion,
                )),
                skin: skin.clone(),
                double_sided,
                instances: vec![instance],
                transparent: command.tint.a < 255 || blends || has_alpha,
                sort_depth: projected_mesh_depth(command, mesh.bounds.center),
                instancing_allowed,
            }));
        }
        Ok(batches)
    }

    fn build_shadow_batches(
        &mut self,
        commands: &[DrawCommand],
        shadow: Option<NativeShadowConfig>,
    ) -> Result<Vec<NativeShadowBatch>, String> {
        let Some(shadow) = shadow else {
            return Ok(Vec::new());
        };
        let mut snapshots = FastMap::<usize, crate::mesh::MeshSnapshot>::default();
        let mut known = FastMap::<NativeMeshReuseKey, Vec<ShadowPart>>::default();
        let mut batches: Vec<NativeShadowBatch> = Vec::new();
        let mut reusable = HashMap::new();
        for command in commands {
            let DrawCommand::Mesh3D(command) = command else {
                continue;
            };
            if !command.casts_shadows || command.tint.a < 255 {
                continue;
            }
            let identity = command.mesh.identity();
            let snapshot = match snapshots.entry(identity) {
                std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    entry.insert(command.mesh.snapshot().map_err(|error| error.to_string())?)
                }
            };
            if snapshot.mesh.indices.is_empty() {
                continue;
            }
            let bounds = snapshot.mesh.bounds;
            let visible_maps = shadow.iter().enumerate().filter(|(_, config)| {
                config.as_ref().is_some_and(|config| {
                    crate::render3d::bounds_visible(
                        bounds,
                        config.projection.view_projection.mul(command.model),
                    )
                })
            }).fold(0u32, |maps, (tile, _)| maps | 1 << tile);
            if visible_maps == 0 {
                continue;
            }
            let instance = native_mesh_instance(command, 0);
            // A mesh drawn like an earlier one joins that one's batches.
            let key = NativeMeshReuseKey {
                mesh_identity: identity,
                mesh_revision: snapshot.revision,
                materials: MaterialRevisions::new(&command.materials)?,
                filter: command.filter,
                double_sided: false,
                receives_shadows: false,
                surface_shader: 0,
                view: 0,
            };
            let tiles = || (0..crate::render3d::MAX_SHADOW_MAPS_3D).filter(move |tile| visible_maps & 1 << tile != 0);
            let shareable = command.texture.is_none();
            if shareable
                && let Some(parts) = known.get(&key)
                && parts.iter().all(|part| tiles().all(|tile| part.batches[tile].is_some()))
            {
                for part in parts {
                    for tile in tiles() {
                        let index = part.batches[tile].expect("checked above");
                        batches[index].instances.push(instance);
                    }
                }
                continue;
            }
            let gpu_skinning = native_gpu_skinning(snapshot);
            let revision = native_mesh_upload_revision(snapshot);
            let cached = self.ensure_gpu_mesh(
                snapshot.geometry_identity,
                revision,
                &snapshot.mesh,
                gpu_skinning,
            )?;
            let skin = self.skin_palette(identity, snapshot)?;
            let materials = command.resolved_materials()?;
            let explicit_texture = command
                .texture
                .as_ref()
                .map(|image| self.texture_for_image(image))
                .transpose()?;
            let mut parts = Vec::with_capacity(snapshot.mesh.submeshes.len());
            for submesh in &snapshot.mesh.submeshes {
                if submesh.index_count == 0 {
                    continue;
                }
                let slot = submesh.material.or_else(|| {
                    command
                        .materials
                        .first()
                        .and_then(Option::as_ref)
                        .map(|_| 0)
                });
                let material = slot
                    .and_then(|slot| materials.get(slot))
                    .and_then(Option::as_deref);
                let alpha_mode = material.map(|material| material.alpha_mode);
                let mask =
                    material.filter(|material| material.alpha_mode == crate::mesh::AlphaMode::Mask);
                let alpha_texture =
                    if mask.is_some() || alpha_mode == Some(crate::mesh::AlphaMode::Blend) {
                        if let Some(texture) = explicit_texture {
                            Some(texture)
                        } else {
                            material
                                .and_then(|material| material.base_color_texture.as_ref())
                                .and_then(|binding| binding.image.as_ref())
                                .map(|image| self.texture_for_image(image))
                                .transpose()?
                        }
                    } else {
                        explicit_texture
                    };
                let has_alpha = alpha_texture.is_some_and(|texture| {
                    self.texture_cache
                        .get(&texture)
                        .is_some_and(|texture| texture.has_alpha)
                });
                if (alpha_mode == Some(crate::mesh::AlphaMode::Blend)
                    && (has_alpha || material.is_some_and(|material| material.base_color[3] < 1.0)))
                    || (material.is_none() && has_alpha)
                {
                    continue;
                }
                let texture = if mask.is_some() {
                    alpha_texture.unwrap_or(self.white_texture)
                } else {
                    self.white_texture
                };
                let filter = command.filter.unwrap_or(TextureFilter::Smooth);
                let mut part = ShadowPart { batches: Default::default() };
                for tile in tiles() {
                    let Some(config) = &shadow[tile] else { continue };
                    let key = (
                        tile,
                        snapshot.geometry_identity,
                        revision,
                        submesh.first_index,
                        submesh.index_count,
                        texture,
                        filter,
                        mask.map(|material| {
                            (
                                material.base_color[3].to_bits(),
                                material.alpha_cutoff.to_bits(),
                            )
                        }),
                    );
                    if !gpu_skinning && let Some(&index) = reusable.get(&key) {
                        part.batches[tile] = Some(index);
                        let batch: &mut NativeShadowBatch = &mut batches[index];
                        batch.instances.push(instance);
                        continue;
                    }
                    let mut uniforms =
                        native_shadow_uniforms(
                            config.projection.view_projection,
                            skin.as_ref().map(|palette| palette.len() as usize),
                        );
                    if let Some(material) = mask {
                        uniforms.slots[9][3] = material.base_color[3];
                        uniforms.slots[11][1] = material.alpha_cutoff;
                        uniforms.slots[12][1] = 1.0;
                    }
                    if !gpu_skinning {
                        part.batches[tile] = Some(batches.len());
                        reusable.insert(key, batches.len());
                    }
                    batches.push(NativeShadowBatch {
                        geometry_stamp: (snapshot.geometry_identity, revision),
                        pose_stamp: gpu_skinning.then_some((identity, snapshot.revision)),
                        tile,
                        texture,
                        texture_revision: self.texture_cache.get(&texture).map_or(0, |texture| texture.revision),
                        filter,
                        vertex_buffer: cached.vertex_buffer.clone(),
                        index_buffer: cached.index_buffer.clone(),
                        first_index: submesh.first_index,
                        index_count: submesh.index_count,
                        uniforms,
                        skin: skin.clone(),
                        instances: vec![instance],
                    });
                }
                parts.push(part);
            }
            if shareable && !gpu_skinning {
                // Another instance may have reached other maps already.
                let known = known.entry(key).or_insert_with(Vec::new);
                if known.len() != parts.len() {
                    *known = parts;
                } else {
                    for (known, part) in known.iter_mut().zip(parts) {
                        for (known, batch) in known.batches.iter_mut().zip(part.batches) {
                            *known = known.or(batch);
                        }
                    }
                }
            }
        }
        Ok(batches)
    }

    fn prune_gpu_mesh_cache(&mut self) {
        let idle_before = self.frame_serial.saturating_sub(GPU_MESH_IDLE_FRAMES);
        self.skin_cache.retain(|_, (_, _, used)| *used >= idle_before);
        let mut entries = self
            .mesh_cache
            .iter()
            .map(|(identity, cached)| (*identity, cached.last_used, cached.bytes))
            .collect::<Vec<_>>();
        entries.sort_unstable_by_key(|entry| entry.1);

        let mut remove = entries
            .iter()
            .filter(|entry| entry.1 < idle_before)
            .map(|entry| entry.0)
            .collect::<std::collections::HashSet<_>>();
        let mut retained_count = self.mesh_cache.len().saturating_sub(remove.len());
        let mut retained_bytes = self.mesh_cache_bytes.saturating_sub(
            entries
                .iter()
                .filter(|entry| remove.contains(&entry.0))
                .map(|entry| entry.2)
                .sum(),
        );
        for (identity, _, bytes) in entries {
            if retained_count <= GPU_MESH_CACHE_LIMIT && retained_bytes <= GPU_MESH_CACHE_BYTE_LIMIT
            {
                break;
            }
            if remove.insert(identity) {
                retained_count = retained_count.saturating_sub(1);
                retained_bytes = retained_bytes.saturating_sub(bytes);
            }
        }
        for identity in remove {
            if let Some(cached) = self.mesh_cache.remove(&identity) {
                self.mesh_cache_bytes = self.mesh_cache_bytes.saturating_sub(cached.bytes);
            }
        }
    }

    /// The batches of commands that draw in 2D only. Packaged 2D games use it
    /// for the whole scene, so that none of the 3D preparation is linked, and
    /// other games for a HUD that is drawn after the scene's effects.
    fn build_batches_2d(
        &mut self,
        commands: &[DrawCommand],
        width: u32,
        height: u32,
    ) -> Result<Vec<RenderBatch>, String> {
        let mut list = BatchList::default();
        for command in commands {
            if let DrawCommand::Clip(next) = command {
                list.clip = next.map(|rect| clip_bounds(rect, width, height));
            } else if renderer::command_intersects_viewport(command, width, height) {
                self.push_command_2d(command, width, height, &mut list)?;
            }
        }
        Ok(list.finish())
    }

    /// Adds what a 2D command draws to `list`.
    fn push_command_2d(
        &mut self,
        command: &DrawCommand,
        width: u32,
        height: u32,
        list: &mut BatchList,
    ) -> Result<(), String> {
        match command {
            DrawCommand::Canvas(draw) => {
                list.close();
                let texture=self.texture_for_image(&draw.image)?;
                list.batches.push(RenderBatch::Canvas(canvas::CanvasBatch{texture,vertices:draw.vertices.clone(),logical:[width,height]}));
            }

            DrawCommand::Rect {
                x,
                y,
                w,
                h,
                rotation,
                offset,
                color,
                shader,
            } => {
                let pivot_x = x + w * offset.x;
                let pivot_y = y + h * offset.y;
                let vertices = quad_vertices(
                    width,
                    height,
                    renderer::rotated_rect_corners(
                        Rect { x: *x, y: *y, w: *w, h: *h },
                        Vec2 { x: pivot_x, y: pivot_y },
                        *rotation,
                    ),
                    [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                    *color,
                );
                let shader = self.batch_shader_for_command(shader.as_ref())?;
                push_vertices(
                    list,
                    self.white_texture,
                    TextureFilter::Nearest,
                    shader,
                    vertices,
                );
            }
            DrawCommand::RoundedRect { bounds, pivot, rotation, color, radius } => {
                push_vertices(
                    list,
                    self.white_texture,
                    TextureFilter::Nearest,
                    BatchShaderState::default_pipeline(),
                    rounded_rect_vertices(width, height, *bounds, *pivot, *rotation, *radius, *color),
                );
            }
            DrawCommand::Triangle {
                a,
                b,
                c,
                color,
                shader,
            } => {
                let shader = self.batch_shader_for_command(shader.as_ref())?;
                push_vertices(
                    list,
                    self.white_texture,
                    TextureFilter::Nearest,
                    shader,
                    [
                        vertex_from_point(width, height, *a, *color, [0.0, 0.0]),
                        vertex_from_point(width, height, *b, *color, [1.0, 0.0]),
                        vertex_from_point(width, height, *c, *color, [0.5, 1.0]),
                    ],
                );
            }
            DrawCommand::Circle {
                center,
                radius,
                color,
                shader,
            } => {
                let vertices = circle_vertices(
                    width,
                    height,
                    *center,
                    *radius,
                    *color,
                    shader.is_some(),
                    self.msaa_samples != SampleCount::Sample1,
                );
                let shader = self.batch_shader_for_command(shader.as_ref())?;
                push_vertices(
                    list,
                    self.white_texture,
                    TextureFilter::Nearest,
                    shader,
                    vertices,
                );
            }
            DrawCommand::Image {
                image,
                dest,
                source,
                rotation,
                pivot,
                tint,
                filter,
                shader,
            } => {
                let FrameImage { texture, size, .. } = self.image_for_filter(image, *filter)?;
                let mut vertices = quad_vertices(
                    width,
                    height,
                    image_corners(*dest, *rotation, *pivot),
                    image_uvs(size, *source),
                    *tint,
                );
                let filter = sharp_rotated_filter(&mut vertices, *filter, *rotation, shader.is_some());
                let shader = self.batch_shader_for_command(shader.as_ref())?;
                push_vertices(
                    list,
                    texture,
                    filter,
                    shader,
                    vertices,
                );
            }
            DrawCommand::Text(request) => {
                let Some(sprite) = renderer::rasterize_text_sprite(request) else {
                    return Ok(());
                };
                let (texture, [left, top, right, bottom]) = self.texture_for_text(request, sprite.image.as_ref())?;
                let vertices = quad_vertices(
                    width,
                    height,
                    image_corners(sprite.dest, sprite.rotation, sprite.pivot),
                    [[left, top], [right, top], [right, bottom], [left, bottom]],
                    Color::WHITE,
                );
                push_vertices(
                    list,
                    texture,
                    sprite.filter,
                    BatchShaderState::default_pipeline(),
                    vertices,
                );
            }
            DrawCommand::Mesh3D(_) | DrawCommand::Particles3D(_) | DrawCommand::Clip(_) => {}
        }
        Ok(())
    }

    fn build_batches(
        &mut self,
        commands: &[DrawCommand],
        width: u32,
        height: u32,
        lights_3d: &[crate::render3d::Light3D],
        reflection_probes_3d: &[crate::render3d::ReflectionProbe3D],
        environment: &crate::environment3d::Environment3D,
        camera_3d: crate::render3d::Camera3D,
        shadow: Option<NativeShadowConfig>,
    ) -> Result<Vec<RenderBatch>, String> {
        let mut list = BatchList::default();
        let mut particles = Vec::new();
        self.materials.clear();
        let mut native_batch_indices = FastMap::<NativeMeshBatchKey, usize>::default();
        let mut native_mesh_snapshots = FastMap::<usize, crate::mesh::MeshSnapshot>::default();
        let mut native_mesh_reuse = FastMap::<NativeMeshReuseKey, Vec<(usize, u32)>>::default();
        // Normally every mesh of a frame uses the same camera matrix.
        let mut views: Vec<crate::render3d::Mat4> = Vec::new();

        let environment_intensity = if environment.intensity.is_finite() {
            environment.intensity.max(0.0)
        } else {
            1.0
        };
        let environment_rotation = if environment.rotation_degrees.is_finite() {
            environment.rotation_degrees.to_radians()
        } else {
            0.0
        };
        let fog =
            (environment.enabled && environment.fog.enabled).then(|| environment.fog.sanitized());
        let ambient_occlusion = (environment.enabled && environment.ambient_occlusion.enabled)
            .then(|| environment.ambient_occlusion.sanitized());
        let ambient_occluders = ambient_occlusion
            .map(|_| crate::render3d::gather_ambient_occluders_3d(commands.iter()))
            .unwrap_or_default();
        // Custom-shader meshes are lit on the CPU and need the list itself.
        let occluders = match ambient_occlusion {
            Some(settings) if !ambient_occluders.is_empty() => {
                self.native_occluders(ambient_occluders.clone(), settings.radius)?
            }
            _ => self.empty_occluders()?,
        };
        let occluder_scale = occluders.scale;
        self.frame_occluders = Some(occluders);
        let mut native_reflection_probes = Vec::with_capacity(reflection_probes_3d.len());
        for probe in reflection_probes_3d {
            native_reflection_probes.push(NativeReflectionProbe {
                probe: probe.clone().sanitized(),
                cubemap_texture: self.cubemap_for_handle(&probe.cubemap)?,
            });
        }
        let ambient = environment.enabled.then(|| environment.ambient.linear_colors()).flatten();
        let shadow_tint = if environment.enabled {
            crate::environment3d::linear_rgb(environment.shadow_color)
        } else {
            [0.0; 3]
        };
        let environment_lighting = if environment.enabled {
            match environment.mode {
                crate::environment3d::EnvironmentMode3D::Equirectangular => environment
                    .equirectangular
                    .as_ref()
                    .and_then(|image| self.texture_for_panorama(image).ok())
                    .map(|(texture, hdr_level)| NativeEnvironmentLighting {
                        panorama_texture: texture,
                        cubemap_texture: self.white_cubemap,
                        mode: if hdr_level.is_some() { 4.0 } else { 1.0 },
                        intensity: environment_intensity,
                        rotation_radians: environment_rotation,
                        hdr_level: hdr_level.unwrap_or(0.0),
                        fog,
                        ambient,
                        reflection_probe: None,
                        shadow_tint,
                    }),
                crate::environment3d::EnvironmentMode3D::Cubemap => environment
                    .cubemap
                    .as_ref()
                    .and_then(|cubemap| self.cubemap_for_handle(cubemap).ok())
                    .map(|cubemap| NativeEnvironmentLighting {
                        panorama_texture: self.white_texture,
                        cubemap_texture: cubemap,
                        mode: 2.0,
                        intensity: environment_intensity,
                        rotation_radians: environment_rotation,
                        hdr_level: 0.0,
                        fog,
                        ambient,
                        reflection_probe: None,
                        shadow_tint,
                    }),
                _ => None,
            }
        } else {
            None
        }
        .or_else(|| {
            (fog.is_some() || ambient.is_some() || shadow_tint != [0.0; 3]).then_some(NativeEnvironmentLighting {
                panorama_texture: self.white_texture,
                cubemap_texture: self.white_cubemap,
                mode: if ambient.is_some() { 3.0 } else { 0.0 },
                intensity: 0.0,
                rotation_radians: 0.0,
                hdr_level: 0.0,
                fog,
                ambient,
                reflection_probe: None,
                shadow_tint,
            })
        });

        let background = self.environment_batch(environment, camera_3d, width, height);

        for (source_index, command) in commands.iter().enumerate() {
            if let DrawCommand::Clip(next) = command {
                list.clip = next.map(|rect| clip_bounds(rect, width, height));
                continue;
            }
            // Opaque custom-shader meshes are depth tested like native meshes,
            // so they don't break native batching either.
            if !matches!(command, DrawCommand::Mesh3D(command)
                if command.shader.is_none() || custom_shader_mesh_is_opaque(command))
            {
                if !renderer::command_intersects_viewport(command, width, height) {
                    continue;
                }
                native_batch_indices.clear();
                native_mesh_reuse.clear();
            }
            match command {
                DrawCommand::Mesh3D(command) => {
                    if command.shader.is_none() {
                        list.close();
                        let mesh_identity = command.mesh.identity();
                        let snapshot = match native_mesh_snapshots.entry(mesh_identity) {
                            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                            std::collections::hash_map::Entry::Vacant(entry) => {
                                entry.insert(command.mesh.snapshot().map_err(|e| e.to_string())?)
                            }
                        };
                        // Reject before resolving materials, probes or instance keys.
                        if snapshot.mesh.indices.is_empty()
                            || !crate::render3d::bounds_visible(
                                snapshot.mesh.bounds,
                                command.view_projection.mul(command.model),
                            )
                        {
                            continue;
                        }
                        let view = match views.iter().rposition(|view| *view == command.view_projection) {
                            Some(index) => index as u32,
                            None => {
                                views.push(command.view_projection);
                                views.len() as u32 - 1
                            }
                        };
                        let reuse_key = NativeMeshReuseKey {
                            mesh_identity,
                            mesh_revision: snapshot.revision,
                            materials: MaterialRevisions::new(&command.materials)?,
                            double_sided: command.double_sided,
                            receives_shadows: command.receives_shadows,
                            filter: command.filter,
                            surface_shader: command.surface_shader as u8,
                            view,
                        };
                        let selected_reflection_probe = if reflection_probes_3d.is_empty() {
                            None
                        } else {
                            crate::render3d::mesh_world_bounds_3d(command)
                                .ok()
                                .and_then(|receiver| {
                                    crate::render3d::select_reflection_probe_3d(
                                        receiver.center,
                                        reflection_probes_3d,
                                    )
                                })
                        };
                        let command_environment_lighting = selected_reflection_probe
                            .map(|selection| {
                                let selected = &native_reflection_probes[selection.index];
                                let mut lighting =
                                    environment_lighting.unwrap_or(NativeEnvironmentLighting {
                                        panorama_texture: self.white_texture,
                                        cubemap_texture: self.white_cubemap,
                                        mode: 0.0,
                                        intensity: 0.0,
                                        rotation_radians: 0.0,
                                        hdr_level: 0.0,
                                        fog,
                                        ambient: None,
                                        reflection_probe: None,
                                        shadow_tint,
                                    });
                                lighting.reflection_probe = Some(NativeReflectionProbeLighting {
                                    cubemap_texture: selected.cubemap_texture,
                                    intensity: selected.probe.intensity,
                                    rotation_radians: selected.probe.rotation_degrees.to_radians(),
                                    blend_weight: selection.weight,
                                });
                                lighting
                            })
                            .or(environment_lighting);
                        if command.texture.is_none()
                            && command.tint.a == 255
                            && selected_reflection_probe.is_none()
                            && let Some(indices) = native_mesh_reuse.get(&reuse_key)
                        {
                            let mut instance = native_mesh_instance(command, source_index);
                            // The batch list is append-only until the final ordering pass.
                            for &(index, material) in indices {
                                instance.set_material(material);
                                let RenderBatch::NativeMesh(existing) = &mut list.batches[index] else {
                                    unreachable!("instance batch changed type");
                                };
                                existing.instances.push(instance);
                            }
                            continue;
                        }

                        let mut reusable_indices = Vec::new();
                        let mut all_instancing_allowed = command.texture.is_none();
                        for part in self.native_mesh_batches(
                            command,
                            lights_3d,
                            camera_3d,
                            shadow,
                            command_environment_lighting,
                            ambient_occlusion,
                            occluder_scale,
                            source_index,
                            snapshot,
                            &native_batch_indices,
                        )? {
                            match part {
                                NativeMeshPart::Joins(index, instance) => {
                                    let RenderBatch::NativeMesh(existing) = &mut list.batches[index] else {
                                        unreachable!("instance batch changed type");
                                    };
                                    existing.instances.push(instance);
                                    reusable_indices.push((index, instance.material()));
                                }
                                NativeMeshPart::New(batch) => {
                                    all_instancing_allowed &= batch.instancing_allowed;
                                    if batch.instancing_allowed {
                                        reusable_indices.push((list.batches.len(), batch.instances[0].material()));
                                        native_batch_indices.insert(batch.key.clone(), list.batches.len());
                                    }
                                    list.batches.push(RenderBatch::NativeMesh(batch));
                                }
                            }
                        }
                        if selected_reflection_probe.is_none()
                            && all_instancing_allowed
                            && !reusable_indices.is_empty()
                        {
                            native_mesh_reuse.insert(reuse_key, reusable_indices);
                        }
                        continue;
                    }
                    let explicit_texture = command
                        .texture
                        .as_ref()
                        .map(|image| self.texture_for_image(image))
                        .transpose()?;
                    let material_textures = if explicit_texture.is_some() {
                        Vec::new()
                    } else {
                        command
                            .material_base_color_textures()?
                            .into_iter()
                            .map(|image| {
                                image
                                    .as_ref()
                                    .map(|image| self.texture_for_image(image))
                                    .transpose()
                            })
                            .collect::<Result<Vec<_>, String>>()?
                    };
                    let shader = self.batch_shader_for_command(command.shader.as_ref())?;
                    let mut triangles = crate::render3d::project_mesh(command, lights_3d)?;
                    if command.receives_shadows
                        && let Some(settings) = ambient_occlusion
                        && let Ok(receiver) = crate::render3d::mesh_world_bounds_3d(command)
                    {
                        let selected = crate::render3d::select_ambient_occluders_3d(
                            source_index,
                            receiver,
                            &ambient_occluders,
                            settings.radius,
                        );
                        crate::render3d::apply_ambient_occlusion_to_projected_triangles(
                            &mut triangles,
                            settings,
                            &selected,
                        );
                    }
                    if let Some(fog) = fog {
                        crate::render3d::apply_fog_to_projected_triangles(
                            &mut triangles,
                            command.camera_position,
                            fog,
                        );
                    }
                    list.close();
                    let filter = command.filter.unwrap_or(TextureFilter::Linear);
                    let uses_surface = shader.custom.as_ref().is_some_and(|custom| custom.uses_surface);
                    let surface_of = |triangle: &crate::render3d::ProjectedTriangle| {
                        let surface = triangle.surface(command.camera_position);
                        surface.into_iter().filter(move |_| uses_surface).map(GpuSurfaceVertex::from)
                    };
                    if custom_shader_mesh_is_opaque(command) {
                        // Opaque: depth testing orders it, so the whole mesh is
                        // one draw per texture instead of one sorted draw per
                        // triangle.
                        let mut opaque_shader = shader.clone();
                        opaque_shader.depth = DepthMode::Opaque;
                        let mut by_texture: Vec<TextureBatch> = Vec::new();
                        for triangle in triangles {
                            let texture = explicit_texture.or_else(|| triangle.material
                                .and_then(|index| material_textures.get(index)).copied().flatten())
                                .unwrap_or(self.white_texture);
                            let surface = surface_of(&triangle);
                            let vertices = triangle.vertices.into_iter().map(|vertex| GpuVertex {
                                position: vertex.clip_position, color: vertex.color, uv: vertex.uv, texel_aa: 0.0,
                            });
                            match by_texture.iter_mut().find(|batch| batch.texture == texture) {
                                Some(batch) => {
                                    batch.vertices.extend(vertices);
                                    batch.surface.extend(surface);
                                }
                                None => by_texture.push(TextureBatch {
                                    texture, filter, shader: opaque_shader.clone(),
                                    vertices: vertices.collect(), surface: surface.collect(),
                                }),
                            }
                        }
                        list.batches.extend(by_texture.into_iter().map(RenderBatch::Transient));
                    } else {
                        // Translucent: sort this mesh's triangles back to front
                        // and draw each run of one texture as a single batch.
                        // Meshes are then ordered against each other by depth.
                        let depth_of = |triangle: &crate::render3d::ProjectedTriangle| {
                            triangle.vertices.iter()
                                .map(|vertex| vertex.clip_position[2] / vertex.clip_position[3].max(1.0e-6))
                                .sum::<f32>()
                        };
                        let mut triangles = triangles;
                        triangles.sort_by(|a, b| depth_of(b).total_cmp(&depth_of(a)));
                        let mut transparent_shader = shader.clone();
                        transparent_shader.depth = DepthMode::Transparent;
                        let mut run: Option<TextureBatch> = None;
                        for triangle in triangles {
                            let texture = explicit_texture.or_else(|| triangle.material
                                .and_then(|index| material_textures.get(index)).copied().flatten())
                                .unwrap_or(self.white_texture);
                            if run.as_ref().is_some_and(|batch| batch.texture != texture) {
                                list.batches.extend(run.take().map(RenderBatch::Transient));
                            }
                            let batch = run.get_or_insert_with(|| TextureBatch {
                                texture, filter, shader: transparent_shader.clone(), vertices: Vec::new(),
                                surface: Vec::new(),
                            });
                            batch.surface.extend(surface_of(&triangle));
                            batch.vertices.extend(triangle.vertices.into_iter().map(|vertex| GpuVertex {
                                position: vertex.clip_position, color: vertex.color, uv: vertex.uv, texel_aa: 0.0,
                            }));
                        }
                        list.batches.extend(run.map(RenderBatch::Transient));
                    }
                }
                DrawCommand::Particles3D(command) => {
                    list.close();
                    let texture = match command.texture.as_ref() {
                        Some(image) => self.texture_for_image(image)?,
                        None => self.white_texture,
                    };
                    let view = crate::render3d::ParticleView::new(command)?;
                    particles.push(ParticleRun {
                        after: list.batches.len(), texture, filter: command.filter,
                        depths: view.depths().collect(),
                        quad: Box::new(move |index| {
                            let corners = view.corners(index, fog);
                            [0, 1, 2, 0, 2, 3].map(|corner: usize| GpuVertex {
                                position: corners[corner].clip_position, color: corners[corner].color,
                                uv: corners[corner].uv, texel_aa: 0.0,
                            })
                        }),
                    });
                }
                command => self.push_command_2d(command, width, height, &mut list)?,
            }
        }

        let mut batches = order_scene_batches(list.finish(), &particles);
        if let Some(background) = background {
            batches.insert(0, RenderBatch::Transient(background));
        }
        Ok(batches)
    }

    fn environment_batch(
        &mut self,
        environment: &crate::environment3d::Environment3D,
        camera: crate::render3d::Camera3D,
        width: u32,
        height: u32,
    ) -> Option<TextureBatch> {
        use crate::environment3d::EnvironmentMode3D;

        if !environment.enabled || environment.mode == EnvironmentMode3D::Solid {
            return None;
        }
        let rgba = |color: Color| {
            let color = environment_scaled_color(color, environment.intensity);
            [
                color.r as f32 / 255.0,
                color.g as f32 / 255.0,
                color.b as f32 / 255.0,
                color.a as f32 / 255.0,
            ]
        };
        let fullscreen = |top: [f32; 4], bottom: [f32; 4]| {
            [
                GpuVertex {
                    position: [-1.0, 1.0, 1.0, 1.0],
                    color: top,
                    uv: [0.0, 0.0],
                    texel_aa: 0.0,
                },
                GpuVertex {
                    position: [1.0, 1.0, 1.0, 1.0],
                    color: top,
                    uv: [1.0, 0.0],
                    texel_aa: 0.0,
                },
                GpuVertex {
                    position: [1.0, -1.0, 1.0, 1.0],
                    color: bottom,
                    uv: [1.0, 1.0],
                    texel_aa: 0.0,
                },
                GpuVertex {
                    position: [-1.0, 1.0, 1.0, 1.0],
                    color: top,
                    uv: [0.0, 0.0],
                    texel_aa: 0.0,
                },
                GpuVertex {
                    position: [1.0, -1.0, 1.0, 1.0],
                    color: bottom,
                    uv: [1.0, 1.0],
                    texel_aa: 0.0,
                },
                GpuVertex {
                    position: [-1.0, -1.0, 1.0, 1.0],
                    color: bottom,
                    uv: [0.0, 1.0],
                    texel_aa: 0.0,
                },
            ]
        };
        let white_texture = self.white_texture;
        let gradient = || {
            let top = rgba(environment.top);
            let bottom = rgba(environment.bottom);
            let color = |v| {
                let t = crate::environment3d::sky_mix(camera, v);
                std::array::from_fn(|i| top[i] + (bottom[i] - top[i]) * t)
            };
            let mut vertices = Vec::with_capacity(32 * 6);
            for band in 0..32 {
                let v = band as f32 / 32.0;
                let next = (band + 1) as f32 / 32.0;
                for mut vertex in fullscreen(color(v), color(next)) {
                    vertex.position[1] = 1.0 - 2.0 * if vertex.uv[1] == 0.0 { v } else { next };
                    vertices.push(vertex);
                }
            }
            TextureBatch {
                texture: white_texture,
                filter: TextureFilter::Linear,
                vertices,
                surface: Vec::new(),
                shader: BatchShaderState::default_pipeline(),
            }
        };

        let rotation = crate::render3d::Mat4::rotation_euler_degrees(camera.euler);
        let right = rotation.transform_direction(crate::render3d::Vec3::new(1.0, 0.0, 0.0));
        let up = rotation.transform_direction(crate::render3d::Vec3::new(0.0, 1.0, 0.0));
        let forward = rotation.transform_direction(crate::render3d::Vec3::new(0.0, 0.0, -1.0));
        let aspect = width.max(1) as f32 / height.max(1) as f32;
        let half_height = (camera.fov.clamp(1.0, 179.0).to_radians() * 0.5).tan();
        let yaw = environment.rotation_degrees.to_radians();
        let (yaw_sin, yaw_cos) = yaw.sin_cos();
        let mut uniform_slots = [[0.0; 4]; crate::shader::MAX_SHADER_FLOAT_UNIFORMS];
        uniform_slots[0] = [right.x, right.y, right.z, 0.0];
        uniform_slots[1] = [up.x, up.y, up.z, 0.0];
        uniform_slots[2] = [forward.x, forward.y, forward.z, 0.0];
        uniform_slots[3] = [half_height * aspect, half_height, yaw_sin, yaw_cos];
        uniform_slots[4][0] = environment.intensity.max(0.0);
        let (texture, fragment_source, extra_cubemaps) = match environment.mode {
            EnvironmentMode3D::Equirectangular => {
                let Some(image) = environment.equirectangular.as_ref() else {
                    return Some(gradient());
                };
                let Ok((texture, hdr_level)) = self.texture_for_panorama(image) else {
                    return Some(gradient());
                };
                uniform_slots[4][1] = f32::from(u8::from(hdr_level.is_some()));
                (
                    texture,
                    BuiltinShader::EquirectangularSky,
                    Vec::new(),
                )
            }
            EnvironmentMode3D::Cubemap => {
                let Some(cubemap) = environment.cubemap.as_ref() else {
                    return Some(gradient());
                };
                let Ok(cubemap) = self.cubemap_for_handle(cubemap) else {
                    return Some(gradient());
                };
                (
                    self.white_texture,
                    BuiltinShader::CubemapSky,
                    vec![(3, cubemap)],
                )
            }
            _ => return Some(gradient()),
        };
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        fragment_source.hash(&mut hasher);
        Some(TextureBatch {
            texture,
            filter: TextureFilter::Linear,
            vertices: fullscreen([1.0; 4], [1.0; 4]).into(),
            surface: Vec::new(),
            shader: BatchShaderState {
                depth: DepthMode::Disabled,
                custom: Some(Arc::new(CustomShaderState {
                    pipeline_key: hasher.finish(),
                    fragment_source: fragment_source.into(),
                    uses_uniform_buffer: true,
                    uses_surface: false,
                    uniform_slots,
                    extra_textures: Vec::new(),
                    extra_cubemaps,
                })),
            },
        })
    }

    fn batch_shader_for_command(
        &mut self,
        shader: Option<&crate::shader::ShaderHandle>,
    ) -> Result<BatchShaderState, String> {
        let Some(shader) = shader else {
            return Ok(BatchShaderState::default_pipeline());
        };

        let identity = Arc::as_ptr(&shader.uniforms) as usize;
        if let Some(state) = self.frame_shader_states.get(&identity) {
            return Ok(state.clone());
        }
        let snapshot = shader.snapshot_for_runtime()?;
        let mut extra_textures = Vec::with_capacity(snapshot.texture_bindings.len());
        for (binding, image) in snapshot.texture_bindings {
            let texture = match image {
                Some(image) => self.texture_for_image(&image)?,
                None => self.white_texture,
            };
            extra_textures.push((binding, texture));
        }

        let state = BatchShaderState {
            depth: DepthMode::Disabled,
            custom: Some(Arc::new(CustomShaderState {
                pipeline_key: snapshot.pipeline_key,
                fragment_source: ShaderSource::Custom(snapshot.fragment_source),
                uses_uniform_buffer: snapshot.uses_uniform_buffer,
                uses_surface: snapshot.uses_surface,
                uniform_slots: snapshot.uniform_slots,
                extra_textures,
                extra_cubemaps: Vec::new(),
            })),
        };
        self.frame_shader_states.insert(identity, state.clone());
        Ok(state)
    }

    fn texture_for_image(&mut self, image: &ImageHandle) -> Result<TextureKey, String> {
        Ok(self.image_for_filter(image, TextureFilter::Smooth)?.texture)
    }

    /// The texture and size of an image that is only drawn with `filter`.
    fn image_for_filter(
        &mut self,
        image: &ImageHandle,
        filter: TextureFilter,
    ) -> Result<FrameImage, String> {
        let id = image.id().map_err(|e| e.to_string())?;
        if let Some(known) = self.frame_images.get(&id)
            && (known.has_mipmaps || filter != TextureFilter::Smooth)
        {
            return Ok(*known);
        }
        let size = image.dimensions().map_err(|e| e.to_string())?;
        self.image_cache_last_used.insert(id, self.frame_serial);
        let revision = image.revision().map_err(|e| e.to_string())?;
        let known = self.image_cache_keys.get(&id).copied();
        let cached = known.and_then(|key| Some((key, self.texture_cache.get(&key)?)));
        // An image that was drawn smoothly once probably will be again.
        let has_mipmaps = cached.is_some_and(|(_, cached)| cached.has_mipmaps());
        let mipmaps = filter == TextureFilter::Smooth || has_mipmaps;
        if let Some((key, cached)) = cached
            && cached.revision == revision
            && has_mipmaps == mipmaps
        {
            let known = FrameImage { texture: key, size, has_mipmaps };
            self.frame_images.insert(id, known);
            return Ok(known);
        }

        let key = known.unwrap_or_else(|| self.allocate_texture_key());
        let rgba = image.clone_rgba_image().map_err(|e| e.to_string())?;
        let key = self.upload_sprite_texture(key, revision, rgba, mipmaps)?;
        self.image_cache_keys.insert(id, key);
        let known = FrameImage { texture: key, size, has_mipmaps: mipmaps };
        self.frame_images.insert(id, known);
        Ok(known)
    }

    fn texture_for_text(
        &mut self,
        request: &renderer::TextRenderRequest,
        rgba: &RgbaImage,
    ) -> Result<(TextureKey, text_atlas::Place), String> {
        let hash = renderer::text_sprite_cache_id(request);
        if let Some(placed) = self.place_text(hash, rgba)? {
            return Ok(placed);
        }
        let whole = [0.0, 0.0, 1.0, 1.0];
        self.text_cache_last_used.insert(hash, self.frame_serial);
        if let Some(key) = self.text_cache.get(&hash).copied() {
            return Ok((key, whole));
        }
        let key = self.allocate_texture_key();
        let key = self.upload_rgba_texture(key, 0, rgba)?;
        self.text_cache.insert(hash, key);
        Ok((key, whole))
    }

    fn prune_dynamic_texture_caches(&mut self) {
        let frame = self.frame_serial;

        let mut stale_cubemaps = self
            .cubemap_cache
            .iter()
            .filter_map(|(&key, cached)| {
                (key != self.white_cubemap
                    && frame.wrapping_sub(cached.last_used) > GPU_TEXTURE_IDLE_FRAMES)
                    .then_some((key, cached.last_used))
            })
            .collect::<Vec<_>>();
        let retained_cubemaps = self
            .cubemap_cache
            .len()
            .saturating_sub(1)
            .saturating_sub(stale_cubemaps.len());
        if retained_cubemaps > GPU_CUBEMAP_CACHE_LIMIT {
            let mut remaining = self
                .cubemap_cache
                .iter()
                .filter_map(|(&key, cached)| {
                    (key != self.white_cubemap
                        && cached.last_used != frame
                        && !stale_cubemaps.iter().any(|(stale, _)| *stale == key))
                    .then_some((key, cached.last_used))
                })
                .collect::<Vec<_>>();
            remaining.sort_unstable_by_key(|(_, last_used)| *last_used);
            stale_cubemaps.extend(
                remaining
                    .into_iter()
                    .take(retained_cubemaps - GPU_CUBEMAP_CACHE_LIMIT),
            );
        }
        for (key, _) in stale_cubemaps {
            self.cubemap_cache.remove(&key);
            self.cubemap_cache_keys
                .retain(|_, cached_key| *cached_key != key);
        }

        let mut stale_images: Vec<(usize, u64)> = self
            .image_cache_last_used
            .iter()
            .filter_map(|(&id, &last_used)| {
                (frame.wrapping_sub(last_used) > GPU_TEXTURE_IDLE_FRAMES).then_some((id, last_used))
            })
            .collect();
        if self
            .image_cache_keys
            .len()
            .saturating_sub(stale_images.len())
            > GPU_IMAGE_CACHE_LIMIT
        {
            let mut remaining: Vec<(usize, u64)> = self
                .image_cache_last_used
                .iter()
                .filter_map(|(&id, &last_used)| {
                    (last_used != frame
                        && !stale_images.iter().any(|(stale_id, _)| *stale_id == id))
                    .then_some((id, last_used))
                })
                .collect();
            remaining.sort_unstable_by_key(|(_, last_used)| *last_used);
            let excess = self
                .image_cache_keys
                .len()
                .saturating_sub(stale_images.len())
                .saturating_sub(GPU_IMAGE_CACHE_LIMIT);
            stale_images.extend(remaining.into_iter().take(excess));
        }
        for (id, _) in stale_images {
            self.image_cache_last_used.remove(&id);
            self.offscreen_targets.remove(&id);
            if let Some(key) = self.image_cache_keys.remove(&id) {
                self.texture_cache.remove(&key);
            }
        }

        self.hdr_textures.retain(|_, (key, last_used)| {
            let used = frame.wrapping_sub(*last_used) <= GPU_TEXTURE_IDLE_FRAMES;
            if !used {
                self.texture_cache.remove(key);
            }
            used
        });

        let mut stale_text: Vec<(u64, u64)> = self
            .text_cache_last_used
            .iter()
            .filter_map(|(&hash, &last_used)| {
                (frame.wrapping_sub(last_used) > GPU_TEXTURE_IDLE_FRAMES)
                    .then_some((hash, last_used))
            })
            .collect();
        if self.text_cache.len().saturating_sub(stale_text.len()) > GPU_TEXT_CACHE_LIMIT {
            let mut remaining: Vec<(u64, u64)> = self
                .text_cache_last_used
                .iter()
                .filter_map(|(&hash, &last_used)| {
                    (last_used != frame
                        && !stale_text.iter().any(|(stale_hash, _)| *stale_hash == hash))
                    .then_some((hash, last_used))
                })
                .collect();
            remaining.sort_unstable_by_key(|(_, last_used)| *last_used);
            let excess = self
                .text_cache
                .len()
                .saturating_sub(stale_text.len())
                .saturating_sub(GPU_TEXT_CACHE_LIMIT);
            stale_text.extend(remaining.into_iter().take(excess));
        }
        for (hash, _) in stale_text {
            self.text_cache_last_used.remove(&hash);
            if let Some(key) = self.text_cache.remove(&hash) {
                self.texture_cache.remove(&key);
            }
        }
    }

    fn allocate_texture_key(&mut self) -> TextureKey {
        let key = TextureKey(self.next_texture_key);
        self.next_texture_key = self.next_texture_key.wrapping_add(1);
        key
    }

    fn allocate_cubemap_key(&mut self) -> CubemapTextureKey {
        let key = CubemapTextureKey(self.next_cubemap_key);
        self.next_cubemap_key = self.next_cubemap_key.wrapping_add(1);
        key
    }

    fn cubemap_for_handle(&mut self, cubemap: &CubemapHandle) -> Result<CubemapTextureKey, String> {
        let snapshot = cubemap.snapshot().map_err(|error| error.to_string())?;
        if let Some(key) = self.cubemap_cache_keys.get(&snapshot.identities).copied()
            && let Some(cached) = self.cubemap_cache.get_mut(&key)
            && cached.revisions == snapshot.revisions
        {
            cached.last_used = self.frame_serial;
            return Ok(key);
        }
        let key = self
            .cubemap_cache_keys
            .get(&snapshot.identities)
            .copied()
            .unwrap_or_else(|| self.allocate_cubemap_key());
        self.upload_cubemap_texture(key, snapshot.revisions, &snapshot.faces, snapshot.size)?;
        self.cubemap_cache_keys.insert(snapshot.identities, key);
        Ok(key)
    }

    fn upload_cubemap_texture(
        &mut self,
        key: CubemapTextureKey,
        revisions: [u64; 6],
        faces: &[Arc<RgbaImage>; 6],
        size: u32,
    ) -> Result<CubemapTextureKey, String> {
        let image = Image::new(
            self.memory_allocator.clone(),
            ImageCreateInfo {
                flags: ImageCreateFlags::CUBE_COMPATIBLE,
                format: Format::R8G8B8A8_UNORM,
                extent: [size.max(1), size.max(1), 1],
                array_layers: 6,
                usage: ImageUsage::TRANSFER_DST | ImageUsage::SAMPLED,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_DEVICE,
                ..Default::default()
            },
        )
        .map_err(|error| format!("cubemap image creation failed: {error:?}"))?;
        let bytes = faces
            .iter()
            .flat_map(|face| face.as_raw().iter().copied())
            .collect::<Vec<_>>();
        let upload = Buffer::from_iter(
            self.memory_allocator.clone(),
            BufferCreateInfo {
                usage: BufferUsage::TRANSFER_SRC,
                ..Default::default()
            },
            AllocationCreateInfo {
                memory_type_filter: MemoryTypeFilter::PREFER_HOST
                    | MemoryTypeFilter::HOST_SEQUENTIAL_WRITE,
                ..Default::default()
            },
            bytes,
        )
        .map_err(|error| format!("cubemap staging allocation failed: {error:?}"))?;
        let mut builder = AutoCommandBufferBuilder::primary(
            &self.command_buffer_allocator,
            self.queue.queue_family_index(),
            CommandBufferUsage::OneTimeSubmit,
        )
        .map_err(|error| format!("cubemap command allocation failed: {error:?}"))?;
        builder
            .copy_buffer_to_image(
                CopyBufferToImageInfo::buffer_image(upload, image.clone()),
            )
            .map_err(|error| format!("cubemap buffer-to-image copy failed: {error:?}"))?;
        let command_buffer = builder
            .build()
            .map_err(|error| format!("cubemap upload command build failed: {error:?}"))?;
        sync::now(self.device.clone())
            .then_execute(self.queue.clone(), command_buffer)
            .map_err(|error| format!("cubemap upload submit failed: {error:?}"))?
            .then_signal_fence_and_flush()
            .map_err(|error| format!("cubemap upload flush failed: {error:?}"))?
            .wait(None)
            .map_err(|error| format!("cubemap upload wait failed: {error:?}"))?;
        let mut view_info = ImageViewCreateInfo::from_image(&image);
        view_info.view_type = ImageViewType::Cube;
        let view = ImageView::new(image, view_info)
            .map_err(|error| format!("cubemap view creation failed: {error:?}"))?;
        self.cubemap_cache.insert(
            key,
            CachedCubemap {
                revisions,
                view,
                last_used: self.frame_serial,
            },
        );
        Ok(key)
    }

    fn cache_texture_view(
        &mut self,
        key: TextureKey,
        revision: u64,
        has_alpha: bool,
        view: Arc<ImageView>,
    ) -> Result<(), String> {
        let layout = self
            .pipeline
            .layout()
            .set_layouts()
            .first()
            .cloned()
            .ok_or_else(|| "pipeline missing descriptor set layout".to_string())?;
        let descriptor_nearest = PersistentDescriptorSet::new(
            &self.descriptor_set_allocator,
            layout.clone(),
            [
                WriteDescriptorSet::image_view(0, view.clone()),
                WriteDescriptorSet::sampler(1, self.nearest_sampler.clone()),
            ],
            [],
        )
        .map_err(|e| e.to_string())?;
        let descriptor_linear = PersistentDescriptorSet::new(
            &self.descriptor_set_allocator,
            layout.clone(),
            [
                WriteDescriptorSet::image_view(0, view.clone()),
                WriteDescriptorSet::sampler(1, self.linear_sampler.clone()),
            ],
            [],
        )
        .map_err(|e| e.to_string())?;
        let descriptor_smooth = PersistentDescriptorSet::new(
            &self.descriptor_set_allocator,
            layout,
            [
                WriteDescriptorSet::image_view(0, view.clone()),
                WriteDescriptorSet::sampler(1, self.smooth_sampler.clone()),
            ],
            [],
        )
        .map_err(|e| e.to_string())?;
        self.texture_cache.insert(
            key,
            CachedTexture {
                has_alpha,
                revision,
                view,
                descriptor_nearest,
                descriptor_linear,
                descriptor_smooth,
            },
        );
        Ok(())
    }
}

fn native_mesh_rasterization_state(double_sided: bool) -> RasterizationState {
    RasterizationState {
        cull_mode: if double_sided {
            CullMode::None
        } else {
            CullMode::Back
        },
        // NeoLOVE and the software renderer treat positive signed clip-space
        // area as the front shell. Vulkan preserves that CCW classification
        // for this viewport; declaring clockwise here culls the front shell
        // and exposes the back of closed meshes instead. Both variants must
        // agree because the fragment shader also uses gl_FrontFacing to orient
        // two-sided normals when culling is disabled.
        front_face: FrontFace::CounterClockwise,
        ..RasterizationState::default()
    }
}

fn preferred_sample_count(antialiasing: Antialiasing, supported: SampleCounts) -> SampleCount {
    match antialiasing {
        Antialiasing::Off => SampleCount::Sample1,
        Antialiasing::Standard if supported.intersects(SampleCounts::SAMPLE_2) => {
            SampleCount::Sample2
        }
        Antialiasing::Ultra if supported.intersects(SampleCounts::SAMPLE_8) => SampleCount::Sample8,
        Antialiasing::High | Antialiasing::Ultra if supported.intersects(SampleCounts::SAMPLE_4) => {
            SampleCount::Sample4
        }
        Antialiasing::High | Antialiasing::Ultra if supported.intersects(SampleCounts::SAMPLE_2) => {
            SampleCount::Sample2
        }
        Antialiasing::Standard | Antialiasing::High | Antialiasing::Ultra => SampleCount::Sample1,
    }
}

fn write_matrix_columns(
    slots: &mut [[f32; 4]],
    first_slot: usize,
    matrix: crate::render3d::Mat4,
) {
    for (column, values) in matrix_columns(matrix).into_iter().enumerate() {
        slots[first_slot + column] = values;
    }
}

fn matrix_columns(matrix: crate::render3d::Mat4) -> [[f32; 4]; 4] {
    std::array::from_fn(|column| {
        [
            matrix.values[0][column],
            matrix.values[1][column],
            matrix.values[2][column],
            matrix.values[3][column],
        ]
    })
}

fn matrix_bits(matrix: crate::render3d::Mat4) -> [u32; 16] {
    let mut bits = [0; 16];
    for (index, value) in matrix.values.into_iter().flatten().enumerate() {
        bits[index] = value.to_bits();
    }
    bits
}

fn native_shadow_config(
    lights: &[crate::render3d::Light3D],
    camera: crate::render3d::Camera3D,
    aspect: f32,
) -> Option<NativeShadowConfig> {
    let maps = crate::render3d::shadow_maps_3d(lights, camera, aspect, NATIVE_SHADOW_TILE_SIZE);
    maps[0].is_some().then_some(maps)
}

/// `source` is the command's position in the frame. The shader compares it with
/// each occluder's to keep a part from occluding itself.
fn native_mesh_instance(command: &crate::render3d::Mesh3DCommand, source: usize) -> NativeMeshInstance {
    let model = matrix_columns(command.model);
    let normal = crate::render3d::NormalMatrix::from_model(command.model).values();
    NativeMeshInstance {
        model_0: model[0],
        model_1: model[1],
        model_2: model[2],
        model_3: model[3],
        normal_0: [normal[0][0], normal[1][0], normal[2][0], source as f32],
        normal_1: [normal[0][1], normal[1][1], normal[2][1], 0.0],
        normal_2: [normal[0][2], normal[1][2], normal[2][2], 0.0],
        tint: [
            command.tint.r as f32 / 255.0,
            command.tint.g as f32 / 255.0,
            command.tint.b as f32 / 255.0,
            command.tint.a as f32 / 255.0,
        ],
    }
}

impl NativeMeshInstance {
    fn set_material(&mut self, index: u32) {
        self.normal_1[3] = index as f32;
    }

    fn material(&self) -> u32 {
        self.normal_1[3] as u32
    }
}

/// What the mesh shader reads from its `Materials` table.
fn native_material_values(material: Option<&crate::mesh::MeshMaterial>) -> MaterialValues {
    let Some(material) = material else {
        return [[1.0; 4], [0.0; 4], [1.0, 0.5, 0.0, 0.0]];
    };
    let [red, green, blue] = material.emissive;
    let grid = material.grid.and_then(|grid| grid.sanitized());
    let (cell_size, line_strength) = grid.map_or((0.0, 0.0), |grid| (grid.cell_size, grid.line_strength));
    [
        material.base_color,
        [red, green, blue, material.metallic],
        [material.roughness, material.alpha_cutoff, cell_size, line_strength],
    ]
}

/// The alpha mode, then a bit each for the normal, metallic-roughness and
/// emissive maps.
fn native_material_flags(material: Option<&crate::mesh::MeshMaterial>) -> [u8; 2] {
    let Some(material) = material else { return [2, 0] };
    let mapped = |binding: &Option<crate::mesh::TextureBinding>| {
        binding.as_ref().is_some_and(|binding| binding.tex_coord == 0 && binding.image.is_some()) as u8
    };
    let alpha_mode = match material.alpha_mode {
        crate::mesh::AlphaMode::Opaque => 0,
        crate::mesh::AlphaMode::Mask => 1,
        crate::mesh::AlphaMode::Blend => 2,
    };
    let maps = mapped(&material.normal_texture)
        | mapped(&material.metallic_roughness_texture) << 1
        | mapped(&material.emissive_texture) << 2;
    [alpha_mode, maps]
}

/// The occluder grid as the mesh shader reads it: shapes, then lookup table.
fn native_occluder_data(
    grid: &crate::render3d::occluder_grid::OccluderGrid3D,
) -> (Vec<[f32; 4]>, Vec<u32>) {
    let mut shapes = Vec::with_capacity(grid.occluders.len() * 3);
    for occluder in &grid.occluders {
        let yaw = if occluder.yaw.is_finite() { occluder.yaw } else { 0.0 };
        shapes.push([
            occluder.min.x,
            occluder.min.y,
            occluder.min.z,
            pack_occluder_shape(occluder.roundness, occluder.sphericity),
        ]);
        shapes.push([occluder.max.x, occluder.max.y, occluder.max.z, occluder.source_index as f32]);
        shapes.push([yaw.sin(), yaw.cos(), 0.0, 0.0]);
    }
    if shapes.is_empty() {
        shapes.push([0.0; 4]);
    }
    let first_index = 2 + grid.buckets.len() as u32 * 2;
    let mut cells = Vec::with_capacity(first_index as usize + grid.indices.len());
    cells.extend([grid.buckets.len() as u32 - 1, grid.wide as u32]);
    cells.extend(grid.buckets.iter().flat_map(|[start, count]| [first_index + start, *count]));
    cells.extend(&grid.indices);
    (shapes, cells)
}

fn native_mesh_uniforms(
    command: &crate::render3d::Mesh3DCommand,
    material: Option<&crate::mesh::MeshMaterial>,
    lights: &[crate::render3d::Light3D],
    camera: crate::render3d::Camera3D,
    shadow: Option<NativeShadowConfig>,
    environment: Option<NativeEnvironmentLighting>,
    skin_joints: Option<usize>,
    ambient_occlusion: Option<NativeAmbientOcclusion>,
) -> NativeMeshUniformBuffer {
    let mut slots = [[0.0; 4]; NATIVE_MESH_UNIFORM_SLOTS];
    write_matrix_columns(&mut slots, 0, command.model);
    write_matrix_columns(&mut slots, 4, command.view_projection);
    slots[8] = [
        command.tint.r as f32 / 255.0,
        command.tint.g as f32 / 255.0,
        command.tint.b as f32 / 255.0,
        command.tint.a as f32 / 255.0,
    ];
    let [alpha_mode, maps] = native_material_flags(material);
    let mapped = |bit: u8| (maps >> bit & 1) as f32;
    slots[11] = [0.0, 0.0, mapped(0), mapped(1)];
    slots[12] = [mapped(2), alpha_mode as f32, 0.0, 0.0];
    if let Some(environment) = environment {
        // A local probe can illuminate a scene even without a global sky image.
        slots[12][2] = if environment.mode == 0.0 && environment.reflection_probe.is_some() {
            3.0
        } else {
            environment.mode
        };
        let tint = environment.shadow_tint;
        slots[NATIVE_MESH_TINT_SLOT] = [tint[0], tint[1], tint[2], 0.0];
        if let Some([sky, ground]) = environment.ambient {
            slots[NATIVE_MESH_AMBIENT_SLOT] = [sky[0], sky[1], sky[2], 0.0];
            slots[NATIVE_MESH_AMBIENT_SLOT + 1] = [ground[0], ground[1], ground[2], 0.0];
        }
        slots[12][3] = environment.intensity;
        slots[NATIVE_MESH_AMBIENT_SLOT][3] = environment.hdr_level;
        slots[15][3] = environment.rotation_radians;
        if let Some(fog) = environment.fog {
            let fog = fog.sanitized();
            let encoded = fog.color_channels();
            slots[NATIVE_MESH_FOG_BASE_SLOT] = [
                encoded[0].powf(2.2),
                encoded[1].powf(2.2),
                encoded[2].powf(2.2),
                match fog.mode {
                    crate::environment3d::FogMode3D::Linear => 1.0,
                    crate::environment3d::FogMode3D::Exponential => 2.0,
                    crate::environment3d::FogMode3D::ExponentialSquared => 3.0,
                },
            ];
            let linear = fog.mode == crate::environment3d::FogMode3D::Linear;
            slots[NATIVE_MESH_FOG_BASE_SLOT + 1] = [
                if linear { fog.start_distance } else { fog.density },
                fog.end_distance,
                fog.height,
                fog.height_falloff,
            ];
        }
    }
    if let Some(ambient_occlusion) = ambient_occlusion {
        let settings = ambient_occlusion.settings.sanitized();
        slots[NATIVE_MESH_AO_CONFIG_SLOT] =
            [1.0, settings.intensity, settings.radius, settings.bias];
        slots[NATIVE_MESH_TINT_SLOT][3] = ambient_occlusion.scale[0];
        let tint = crate::environment3d::linear_rgb(settings.color);
        slots[NATIVE_MESH_TINT_SLOT + 1] = [tint[0], tint[1], tint[2], ambient_occlusion.scale[1]];
    }
    if let Some(probe) = environment.and_then(|environment| environment.reflection_probe) {
        slots[NATIVE_MESH_REFLECTION_PROBE_SLOT] = [
            probe.blend_weight.clamp(0.0, 1.0),
            probe.intensity.max(0.0),
            probe.rotation_radians,
            1.0,
        ];
    }
    slots[13] = [
        camera.position.x,
        camera.position.y,
        camera.position.z,
        command.surface_shader as u8 as f32,
    ];
    if let Some(shadow) = shadow {
        for (index, map) in shadow.iter().flatten().enumerate() {
            let base = NATIVE_MESH_SHADOW_BASE_SLOT + index * 5;
            write_matrix_columns(&mut slots, base, map.projection.view_projection);
            slots[base + 4] = [map.light_index as f32, map.bias, map.strength, map.softness];
        }
        slots[14] = [
            shadow.iter().flatten().count() as f32,
            0.0,
            0.0,
            command.receives_shadows as u8 as f32,
        ];
    }

    let light_count = lights.len().min(MAX_NATIVE_MESH_LIGHTS);
    slots[15][0] = light_count as f32;
    if let Some(joints) = skin_joints {
        slots[15][1] = 1.0;
        slots[15][2] = joints as f32;
    }
    for (index, light) in lights.iter().take(light_count).enumerate() {
        let base = NATIVE_MESH_LIGHT_BASE_SLOT + index * 4;
        let kind = match light.kind {
            crate::render3d::LightKind3D::Directional => 0.0,
            crate::render3d::LightKind3D::Point => 1.0,
            crate::render3d::LightKind3D::Spot => 2.0,
        };
        slots[base] = [light.position.x, light.position.y, light.position.z, kind];
        slots[base + 1] = [
            light.direction.x,
            light.direction.y,
            light.direction.z,
            light.intensity,
        ];
        slots[base + 2] = [
            light.color.r as f32 / 255.0,
            light.color.g as f32 / 255.0,
            light.color.b as f32 / 255.0,
            light.range,
        ];
        slots[base + 3] = [light.spot_angle_radians, crate::render3d::spot_inner_cosine(light),
            if light.falloff.is_finite() { light.falloff.clamp(0.1, 16.0) } else { 2.0 },
            if light.specular_strength.is_finite() { light.specular_strength.clamp(0.0, 4.0) } else { 1.0 }];
    }
    NativeMeshUniformBuffer { slots }
}

fn native_shadow_uniforms(
    view_projection: crate::render3d::Mat4,
    skin_joints: Option<usize>,
) -> NativeShadowUniformBuffer {
    let mut slots = [[0.0; 4]; NATIVE_SHADOW_UNIFORM_SLOTS];
    write_matrix_columns(&mut slots, 4, view_projection);
    if let Some(joints) = skin_joints {
        slots[15][1] = 1.0;
        slots[15][2] = joints as f32;
    }
    NativeShadowUniformBuffer { slots }
}

fn projected_mesh_depth(command: &crate::render3d::Mesh3DCommand, center: [f32; 3]) -> f32 {
    let clip = command.view_projection.mul(command.model).transform_vec4([center[0], center[1], center[2], 1.0]);
    clip[2] / clip[3]
}

/// The particles of one 3D system, before they are sorted into the scene.
struct ParticleRun {
    /// How many batches were made before it.
    after: usize,
    texture: TextureKey,
    filter: TextureFilter,
    /// `None` for those that are off screen.
    depths: Vec<Option<f32>>,
    /// The triangles of one particle, made once its place is known.
    quad: Box<dyn Fn(usize) -> [GpuVertex; 6]>,
}

/// Something to draw, by where it is: a batch, or one particle of a run.
#[derive(Clone, Copy)]
enum SceneItem {
    Batch(u32),
    Particle(u32, u32),
}

fn order_scene_batches(batches: Vec<RenderBatch>, particles: &[ParticleRun]) -> Vec<RenderBatch> {
    // The phase, the depth from far to near and the order of drawing, as one
    // number that sorts the same way.
    let key = |(phase, depth): (u8, f32), sequence: usize| {
        let bits = depth.to_bits();
        let ascending = if bits >> 31 == 1 { !bits } else { bits | 1 << 31 };
        let depth = if phase == 1 { !ascending } else { 0 };
        (u64::from(phase) << 62) | (u64::from(depth) << 30) | sequence as u64 & 0x3fff_ffff
    };
    let count = batches.len() + particles.iter().map(|run| run.depths.len()).sum::<usize>();
    let mut items = Vec::with_capacity(count);
    let mut runs = particles.iter().enumerate().peekable();
    for place in 0..=batches.len() {
        while let Some((index, run)) = runs.next_if(|(_, run)| run.after == place) {
            for (particle, depth) in run.depths.iter().enumerate() {
                if let Some(depth) = depth {
                    items.push((key((1, *depth), items.len()), SceneItem::Particle(index as u32, particle as u32)));
                }
            }
        }
        if let Some(batch) = batches.get(place) {
            items.push((key(render_batch_order(batch), items.len()), SceneItem::Batch(place as u32)));
        }
    }
    items.sort_unstable_by_key(|(key, _)| *key);

    // Once ordered, neighbours that draw the same way can share a draw without
    // changing how they blend.
    let mut batches: Vec<_> = batches.into_iter().map(Some).collect();
    let mut merged: Vec<RenderBatch> = Vec::with_capacity(batches.len() + particles.len());
    let mut index = 0;
    while index < items.len() {
        let previous = match merged.last_mut() {
            Some(RenderBatch::Transient(previous)) => Some(previous),
            _ => None,
        };
        match items[index].1 {
            SceneItem::Batch(place) => {
                index += 1;
                match (batches[place as usize].take(), previous) {
                    (Some(RenderBatch::Transient(mut next)), Some(previous))
                        if previous.texture == next.texture
                            && previous.filter == next.filter
                            && previous.shader == next.shader =>
                    {
                        previous.vertices.append(&mut next.vertices);
                        previous.surface.append(&mut next.surface);
                    }
                    (batch, _) => merged.extend(batch),
                }
            }
            SceneItem::Particle(run, _) => {
                let (texture, filter) = (particles[run as usize].texture, particles[run as usize].filter);
                let mut shader = BatchShaderState::default_pipeline();
                shader.depth = DepthMode::Transparent;
                // Every following particle with the same texture.
                let start = index;
                while let Some((_, SceneItem::Particle(run, _))) = items.get(index) {
                    let run = &particles[*run as usize];
                    if run.texture != texture || run.filter != filter {
                        break;
                    }
                    index += 1;
                }
                let vertices = match previous {
                    Some(previous)
                        if previous.texture == texture
                            && previous.filter == filter
                            && previous.shader == shader =>
                    {
                        &mut previous.vertices
                    }
                    _ => {
                        merged.push(RenderBatch::Transient(TextureBatch {
                            texture, filter, shader, vertices: spare_vertices(), surface: Vec::new(),
                        }));
                        match merged.last_mut() {
                            Some(RenderBatch::Transient(batch)) => &mut batch.vertices,
                            _ => unreachable!("a transient batch was just added"),
                        }
                    }
                };
                vertices.reserve((index - start) * 6);
                for (_, item) in &items[start..index] {
                    if let SceneItem::Particle(run, particle) = item {
                        vertices.extend_from_slice(&(particles[*run as usize].quad)(*particle as usize));
                    }
                }
            }
        }
    }
    merged
}

// Opaque geometry establishes depth, translucency blends back to front, and
// 2D commands preserve their relative order as an overlay on the 3D scene.
fn render_batch_order(batch: &RenderBatch) -> (u8, f32) {
    match batch {
        RenderBatch::Canvas(_) => (2,0.0),
        RenderBatch::NativeMesh(batch) => (u8::from(batch.transparent), batch.sort_depth),
        RenderBatch::Transient(batch) => match batch.shader.depth {
            DepthMode::Disabled => (2, 0.0),
            DepthMode::Opaque => (0, 0.0),
            DepthMode::Transparent => {
                let depth = batch.vertices.iter().map(|v| v.position[2] / v.position[3]).sum::<f32>()
                    / batch.vertices.len().max(1) as f32;
                (1, depth)
            }
        }
    }
}

/// A custom-shader mesh that can't show what is behind it: opaque tint and no
/// blended materials. Masked materials count as opaque here because the
/// custom shader decides the final colour.
fn custom_shader_mesh_is_opaque(command: &crate::render3d::Mesh3DCommand) -> bool {
    command.shader.is_some()
        && command.tint.a == 255
        && command.resolved_materials().is_ok_and(|materials| {
            materials.iter().flatten().all(|material| {
                !matches!(material.alpha_mode, crate::mesh::AlphaMode::Blend)
            })
        })
}

/// A clip rectangle in clip space: left, bottom, right, top.
fn clip_bounds(rect: Rect, width: u32, height: u32) -> [f32; 4] {
    let (width, height) = (width.max(1) as f32, height.max(1) as f32);
    let (left, top) = (rect.x.round(), rect.y.round());
    let (right, bottom) = ((rect.x + rect.w).round(), (rect.y + rect.h).round());
    [
        left / width * 2.0 - 1.0,
        1.0 - bottom / height * 2.0,
        right / width * 2.0 - 1.0,
        1.0 - top / height * 2.0,
    ]
}

/// Trims triangles to a clip rectangle. Doing it here rather than with a
/// scissor keeps clipped and unclipped geometry in the same batch.
fn clip_triangles(vertices: &[GpuVertex], bounds: [f32; 4]) -> Vec<GpuVertex> {
    // Each edge as: signed distance inside = sign * position[axis] + offset.
    let edges = [(0, 1.0, -bounds[0]), (1, 1.0, -bounds[1]), (0, -1.0, bounds[2]), (1, -1.0, bounds[3])];
    let mut result = Vec::with_capacity(vertices.len());
    for triangle in vertices.chunks_exact(3) {
        let inside = |vertex: &GpuVertex| {
            edges.iter().all(|&(axis, sign, offset)| sign * vertex.position[axis] + offset >= 0.0)
        };
        if triangle.iter().all(inside) {
            result.extend_from_slice(triangle);
            continue;
        }
        let mut polygon = triangle.to_vec();
        for (axis, sign, offset) in edges {
            let distance = |vertex: &GpuVertex| sign * vertex.position[axis] + offset;
            let mut kept = Vec::with_capacity(polygon.len() + 1);
            for index in 0..polygon.len() {
                let (from, to) = (polygon[index], polygon[(index + 1) % polygon.len()]);
                let (start, end) = (distance(&from), distance(&to));
                if start >= 0.0 {
                    kept.push(from);
                }
                if (start >= 0.0) != (end >= 0.0) {
                    kept.push(mix_vertices(from, to, start / (start - end)));
                }
            }
            polygon = kept;
        }
        for index in 2..polygon.len() {
            result.extend_from_slice(&[polygon[0], polygon[index - 1], polygon[index]]);
        }
    }
    result
}

fn mix_vertices(from: GpuVertex, to: GpuVertex, amount: f32) -> GpuVertex {
    let mix = |a: f32, b: f32| a + (b - a) * amount;
    GpuVertex {
        position: std::array::from_fn(|i| mix(from.position[i], to.position[i])),
        color: std::array::from_fn(|i| mix(from.color[i], to.color[i])),
        uv: std::array::from_fn(|i| mix(from.uv[i], to.uv[i])),
        texel_aa: from.texel_aa,
    }
}

fn push_vertices(
    list: &mut BatchList,
    texture: TextureKey,
    filter: TextureFilter,
    shader: BatchShaderState,
    vertices: impl AsRef<[GpuVertex]>,
) {
    // Most quads fit entirely within their clip. Append their stack arrays
    // straight into the active batch, allocating only at batch boundaries.
    if let Some(bounds) = list.clip {
        let inside = |v: &GpuVertex| {
            v.position[0] >= bounds[0] && v.position[0] <= bounds[2]
                && v.position[1] >= bounds[1] && v.position[1] <= bounds[3]
        };
        if !vertices.as_ref().iter().all(inside) {
            let clipped = clip_triangles(vertices.as_ref(), bounds);
            if !clipped.is_empty() {
                append_vertices(list, texture, filter, shader, clipped);
            }
            return;
        }
    }
    append_vertices(list, texture, filter, shader, vertices);
}

fn append_vertices(
    list: &mut BatchList,
    texture: TextureKey,
    filter: TextureFilter,
    shader: BatchShaderState,
    vertices: impl AsRef<[GpuVertex]>,
) {
    // Shapes without a texture can join a batch with any.
    let plain = |texture: TextureKey| texture == WHITE_TEXTURE && shader.custom.is_none();
    let joins = |batch: &TextureBatch| {
        batch.shader == shader
            && (batch.texture == texture && batch.filter == filter
                || plain(texture)
                || plain(batch.texture))
    };
    if !list.current.as_ref().is_some_and(joins) {
        list.close();
    }
    let batch = list.current.get_or_insert_with(|| TextureBatch {
        texture, filter, shader: shader.clone(), vertices: spare_vertices(), surface: Vec::new(),
    });
    if plain(batch.texture) {
        (batch.texture, batch.filter) = (texture, filter);
    }
    let start = batch.vertices.len();
    batch.vertices.extend_from_slice(vertices.as_ref());
    if plain(texture) {
        for vertex in &mut batch.vertices[start..] {
            if vertex.texel_aa == 0.0 {
                vertex.texel_aa = 4.0;
            }
        }
    }
}

fn rounded_rect_vertices(
    width: u32,
    height: u32,
    bounds: Rect,
    pivot: Vec2,
    rotation: f32,
    radius: f32,
    color: Color,
) -> Vec<GpuVertex> {
    let (sin, cos) = rotation.sin_cos();
    let vertex = |x: f32, y: f32| {
        let dx = x - pivot.x;
        let dy = y - pivot.y;
        let point = Vec2 { x: pivot.x + dx * cos - dy * sin, y: pivot.y + dx * sin + dy * cos };
        vertex_from_point(width, height, point, color, [0.0, 0.0])
    };
    let center = vertex(bounds.x + bounds.w * 0.5, bounds.y + bounds.h * 0.5);
    let corners = [
        (bounds.x + bounds.w - radius, bounds.y + bounds.h - radius),
        (bounds.x + radius, bounds.y + bounds.h - radius),
        (bounds.x + radius, bounds.y + radius),
        (bounds.x + bounds.w - radius, bounds.y + radius),
    ];
    let segments = ((radius.sqrt() * 2.0).ceil() as usize).clamp(4, 128);
    let mut rim = Vec::with_capacity(4 * (segments + 1));
    for (corner, (x, y)) in corners.into_iter().enumerate() {
        for segment in 0..=segments {
            let angle = (corner as f32 + segment as f32 / segments as f32)
                * std::f32::consts::FRAC_PI_2;
            let (sin, cos) = angle.sin_cos();
            rim.push(vertex(x + radius * cos, y + radius * sin));
        }
    }
    let mut vertices = Vec::with_capacity(rim.len() * 3);
    for index in 0..rim.len() {
        vertices.extend_from_slice(&[center, rim[index], rim[(index + 1) % rim.len()]]);
    }
    vertices
}

fn image_corners(dest: Rect, rotation: f32, pivot: Vec2) -> [Vec2; 4] {
    renderer::rotated_rect_corners(dest, pivot, rotation)
}

/// Nearest-filtered sprites rotated off the 90° grid crawl and stair-step.
/// Switch them to the linear sampler with the built-in shader's sharp
/// bilinear mode, which keeps texels crisp but anti-aliases their
/// boundaries. Custom fragment shaders keep the requested filter because
/// they do not read the flag.
fn sharp_rotated_filter(
    vertices: &mut [GpuVertex],
    filter: TextureFilter,
    rotation: f32,
    custom_shader: bool,
) -> TextureFilter {
    let off_grid = rotation.rem_euclid(std::f32::consts::FRAC_PI_2);
    let rotated = off_grid > 1e-3 && off_grid < std::f32::consts::FRAC_PI_2 - 1e-3;
    if filter != TextureFilter::Nearest || custom_shader || !rotated {
        return filter;
    }
    for vertex in vertices {
        vertex.texel_aa = 1.0;
    }
    TextureFilter::Linear
}

fn quad_vertices(
    width: u32,
    height: u32,
    corners: [Vec2; 4],
    uv: [[f32; 2]; 4],
    color: Color,
) -> [GpuVertex; 6] {
    let [a, b, c, d] = std::array::from_fn(|i| {
        vertex_from_point(width, height, corners[i], color, uv[i])
    });
    [a, b, c, a, c, d]
}

enum CircleVertices {
    Quad([GpuVertex; 6]),
    Fan(Vec<GpuVertex>),
}

impl AsRef<[GpuVertex]> for CircleVertices {
    fn as_ref(&self) -> &[GpuVertex] {
        match self {
            Self::Quad(vertices) => vertices,
            Self::Fan(vertices) => vertices,
        }
    }
}

/// A circle: one quad whose edge the built-in shader works out, or triangles
/// around the centre for a custom shader, which can't do that.
fn circle_vertices(
    width: u32,
    height: u32,
    center: Vec2,
    radius: f32,
    color: Color,
    custom_shader: bool,
    smooth: bool,
) -> CircleVertices {
    if !custom_shader {
        // Leave room for the pixels the edge only partly covers.
        let reach = radius + 1.0;
        let edge = reach / radius.max(f32::MIN_POSITIVE);
        let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(x, y)| Vec2 { x: center.x + x * reach, y: center.y + y * reach });
        let uv = [[-edge, -edge], [edge, -edge], [edge, edge], [-edge, edge]];
        let mut vertices = quad_vertices(width, height, corners, uv, color);
        for vertex in &mut vertices {
            vertex.texel_aa = if smooth { 2.0 } else { 3.0 };
        }
        return CircleVertices::Quad(vertices);
    }
    let segments = ((radius * std::f32::consts::TAU / 4.0).ceil() as usize).clamp(24, 128);
    let rim = |index: usize| {
        let angle = index as f32 / segments as f32 * std::f32::consts::TAU;
        Vec2 { x: center.x + angle.cos() * radius, y: center.y + angle.sin() * radius }
    };
    CircleVertices::Fan(
        (0..segments)
            .flat_map(|index| {
                [
                    vertex_from_point(width, height, center, color, [0.5, 0.5]),
                    vertex_from_point(width, height, rim(index), color, [1.0, 0.0]),
                    vertex_from_point(width, height, rim(index + 1), color, [0.0, 1.0]),
                ]
            })
            .collect(),
    )
}

fn vertex_from_point(
    width: u32,
    height: u32,
    point: Vec2,
    color: Color,
    uv: [f32; 2],
) -> GpuVertex {
    let width = width.max(1) as f32;
    let height = height.max(1) as f32;
    GpuVertex {
        position: [
            point.x / width * 2.0 - 1.0,
            1.0 - point.y / height * 2.0,
            0.0,
            1.0,
        ],
        color: [
            color.r as f32 / 255.0,
            color.g as f32 / 255.0,
            color.b as f32 / 255.0,
            color.a as f32 / 255.0,
        ],
        uv,
        texel_aa: 0.0,
    }
}

fn image_uvs((img_w, img_h): (u32, u32), source: Option<Rect>) -> [[f32; 2]; 4] {
    let source = source.unwrap_or(Rect {
        x: 0.0,
        y: 0.0,
        w: img_w as f32,
        h: img_h as f32,
    });
    let u0 = source.x / img_w.max(1) as f32;
    let v0 = source.y / img_h.max(1) as f32;
    let u1 = (source.x + source.w) / img_w.max(1) as f32;
    let v1 = (source.y + source.h) / img_h.max(1) as f32;
    [[u0, v0], [u1, v0], [u1, v1], [u0, v1]]
}

#[cfg(test)]
mod batch_tests {
    use super::*;

    fn push(list: &mut BatchList, texture: u64, filter: TextureFilter, x: f32) {
        let vertex = |x, y| GpuVertex { position: [x, y, 0.0, 1.0], ..Default::default() };
        let shader = BatchShaderState { depth: DepthMode::Disabled, custom: None };
        push_vertices(list, TextureKey(texture), filter, shader, [vertex(x, 0.0), vertex(x + 0.1, 0.0), vertex(x, 0.1)]);
    }

    fn drawn(list: BatchList) -> Vec<(u64, usize)> {
        let batches = list.finish().into_iter().map(|batch| match batch {
            RenderBatch::Transient(batch) => (batch.texture.0, batch.vertices.len()),
            _ => panic!("only shapes were pushed"),
        });
        batches.collect()
    }

    #[test]
    fn shapes_share_a_draw_until_the_texture_or_filter_changes() {
        let (nearest, smooth) = (TextureFilter::Nearest, TextureFilter::Smooth);
        let mut list = BatchList::default();
        push(&mut list, WHITE_TEXTURE.0, nearest, 0.0);
        push(&mut list, 7, smooth, 0.0);
        push(&mut list, WHITE_TEXTURE.0, nearest, 0.0);
        push(&mut list, 7, nearest, 0.0);
        push(&mut list, 8, nearest, 0.0);
        push(&mut list, 7, nearest, 0.0);
        // Draw order matters, so the last one can't join the earlier 7.
        assert_eq!(drawn(list), [(7, 9), (7, 3), (8, 3), (7, 3)]);
    }

    #[test]
    fn closing_a_batch_keeps_the_next_shape_apart() {
        let mut list = BatchList::default();
        list.close();
        push(&mut list, 7, TextureFilter::Linear, 0.0);
        list.close();
        push(&mut list, 7, TextureFilter::Linear, 0.0);
        assert_eq!(drawn(list), [(7, 3), (7, 3)]);
    }

    #[test]
    fn shapes_outside_the_clip_are_not_drawn() {
        let mut list = BatchList { clip: Some([-0.5, -0.5, 0.5, 0.5]), ..Default::default() };
        push(&mut list, 7, TextureFilter::Linear, 0.8);
        push(&mut list, 8, TextureFilter::Linear, 0.0);
        assert_eq!(drawn(list), [(8, 3)]);
    }
}

#[cfg(test)]
mod environment_shader_tests {
    use super::*;
    #[cfg(feature = "shader-compiler")]
    use naga::{
        front::glsl,
        valid::{Capabilities, ValidationFlags, Validator},
    };

    #[test]
    fn scene_passes_sort_translucency_and_preserve_overlay_order() {
        let batch = |depth_mode, depth, marker| {
            let mut shader = BatchShaderState::default_pipeline();
            shader.depth = depth_mode;
            RenderBatch::Transient(TextureBatch {
                texture: TextureKey(0), filter: TextureFilter::Nearest, shader,
                surface: Vec::new(), vertices: vec![GpuVertex { position: [0.0, 0.0, depth, 1.0],
                    color: [marker, 0.0, 0.0, 1.0], uv: [0.0; 2], texel_aa: 0.0 }; 3],
            })
        };
        let batches = order_scene_batches(vec![
            batch(DepthMode::Disabled, 0.0, 4.0),
            batch(DepthMode::Transparent, 0.2, 3.0),
            batch(DepthMode::Opaque, 0.9, 1.0),
            batch(DepthMode::Transparent, 0.7, 2.0),
            batch(DepthMode::Disabled, 0.0, 5.0),
        ], &[]);
        assert_eq!(batches.len(), 3, "compatible particles merge after sorting");
        let markers: Vec<_> = batches.iter().flat_map(|batch| match batch {
            RenderBatch::Transient(batch) => batch.vertices.chunks_exact(3).map(|v| v[0].color[0]).collect(),
            _ => Vec::new(),
        }).collect();
        assert_eq!(markers, vec![1.0, 2.0, 3.0, 4.0, 5.0]);
    }

    #[test]
    fn particles_sort_among_the_transparent_batches() {
        let vertex = |depth: f32, marker| GpuVertex {
            position: [0.0, 0.0, depth, 1.0], color: [marker, 0.0, 0.0, 1.0], uv: [0.0; 2], texel_aa: 0.0,
        };
        let batch = |texture, depth, marker| {
            let mut shader = BatchShaderState::default_pipeline();
            shader.depth = DepthMode::Transparent;
            RenderBatch::Transient(TextureBatch {
                texture: TextureKey(texture), filter: TextureFilter::Nearest, shader,
                surface: Vec::new(), vertices: vec![vertex(depth, marker); 3],
            })
        };
        let run = |after, texture, particles: &[(f32, f32)]| ParticleRun {
            after, texture: TextureKey(texture), filter: TextureFilter::Nearest,
            // The last one is off screen.
            depths: particles.iter().map(|(depth, _)| Some(*depth)).chain([None]).collect(),
            quad: {
                let quads: Vec<_> = particles.iter().map(|(depth, marker)| [vertex(*depth, *marker); 6]).collect();
                Box::new(move |index| quads[index])
            },
        };
        let merged = order_scene_batches(
            vec![batch(1, 0.5, 4.0), batch(0, 0.1, 7.0)],
            // Equal depths keep the order they were drawn in, also below zero.
            &[run(0, 0, &[(0.5, 3.0), (0.9, 1.0), (-0.5, 8.0)]), run(1, 0, &[(0.5, 5.0), (0.7, 2.0), (0.3, 6.0)])],
        );
        let draws: Vec<(u64, Vec<f32>)> = merged.iter().map(|batch| match batch {
            RenderBatch::Transient(batch) => {
                let mut markers: Vec<_> = batch.vertices.iter().map(|vertex| vertex.color[0]).collect();
                markers.dedup();
                (batch.texture.0 as u64, markers)
            }
            _ => panic!("only transient batches"),
        }).collect();
        assert_eq!(draws, [(0, vec![1.0, 2.0, 3.0]), (1, vec![4.0]), (0, vec![5.0, 6.0, 7.0, 8.0])]);
    }

    #[test]
    fn global_antialiasing_selects_supported_vulkan_msaa_samples() {
        let supported = SampleCounts::SAMPLE_1
            | SampleCounts::SAMPLE_2
            | SampleCounts::SAMPLE_4
            | SampleCounts::SAMPLE_8;
        assert_eq!(
            preferred_sample_count(Antialiasing::Off, supported),
            SampleCount::Sample1
        );
        assert_eq!(
            preferred_sample_count(Antialiasing::Standard, supported),
            SampleCount::Sample2
        );
        assert_eq!(
            preferred_sample_count(Antialiasing::High, supported),
            SampleCount::Sample4
        );
        assert_eq!(
            preferred_sample_count(Antialiasing::High, SampleCounts::SAMPLE_1),
            SampleCount::Sample1
        );
        assert_eq!(
            preferred_sample_count(Antialiasing::Ultra, supported),
            SampleCount::Sample8
        );
        assert_eq!(
            preferred_sample_count(
                Antialiasing::Ultra,
                SampleCounts::SAMPLE_1 | SampleCounts::SAMPLE_2 | SampleCounts::SAMPLE_4
            ),
            SampleCount::Sample4
        );
    }

    #[test]
    fn native_mesh_front_face_is_stable_when_double_sided_disables_culling() {
        let single_sided = native_mesh_rasterization_state(false);
        let double_sided = native_mesh_rasterization_state(true);

        assert_eq!(single_sided.cull_mode, CullMode::Back);
        assert_eq!(double_sided.cull_mode, CullMode::None);
        assert_eq!(single_sided.front_face, FrontFace::CounterClockwise);
        assert_eq!(double_sided.front_face, FrontFace::CounterClockwise);
    }

    #[cfg(feature = "shader-compiler")]
    #[test]
    fn environment_shaders_parse_and_validate() {
        for (name, source) in [
            (
                "equirectangular environment",
                EQUIRECTANGULAR_ENVIRONMENT_FRAGMENT_SHADER,
            ),
            ("cubemap environment", CUBEMAP_ENVIRONMENT_FRAGMENT_SHADER),
        ] {
            let mut frontend = glsl::Frontend::default();
            let module = frontend
                .parse(&glsl::Options::from(naga::ShaderStage::Fragment), source)
                .unwrap_or_else(|error| panic!("{name} shader should parse: {error}"));
            Validator::new(ValidationFlags::all(), Capabilities::all())
                .validate(&module)
                .unwrap_or_else(|error| panic!("{name} shader should validate: {error}"));
        }
    }

    #[cfg(feature = "shader-compiler")]
    #[test]
    fn linear_hdr_and_tonemap_shaders_parse_and_validate() {
        for (name, source) in [
            ("built-in linear fragment", BUILTIN_FRAGMENT_SHADER),
            ("light composite fragment", LIGHT_COMPOSITE_FRAGMENT_SHADER),
            ("tone-map fragment", TONEMAP_FRAGMENT_SHADER),
            ("bloom extract fragment", BLOOM_EXTRACT_FRAGMENT_SHADER),
            ("bloom blur fragment", BLOOM_BLUR_FRAGMENT_SHADER),
        ] {
            let mut frontend = glsl::Frontend::default();
            let module = frontend
                .parse(&glsl::Options::from(naga::ShaderStage::Fragment), source)
                .unwrap_or_else(|error| panic!("{name} should parse: {error}"));
            Validator::new(ValidationFlags::all(), Capabilities::all())
                .validate(&module)
                .unwrap_or_else(|error| panic!("{name} should validate: {error}"));
        }
        assert_eq!(HDR_SCENE_FORMAT, Format::R16G16B16A16_SFLOAT);
        assert!(!NATIVE_MESH_FRAGMENT_SHADER.contains("1.0 / 2.2"));
    }

    #[cfg(feature = "shader-compiler")]
    #[test]
    fn builtin_vertex_shader_parses_and_sharp_filter_only_applies_off_grid() {
        for source in [BUILTIN_VERTEX_SHADER, SPRITE_VERTEX_SHADER] {
            let mut frontend = glsl::Frontend::default();
            let module = frontend
                .parse(&glsl::Options::from(naga::ShaderStage::Vertex), source)
                .expect("built-in vertex shader should parse");
            Validator::new(ValidationFlags::all(), Capabilities::all())
                .validate(&module)
                .expect("built-in vertex shader should validate");
        }
        // Stage interfaces must match exactly under vulkano's validation.
        assert!(SPRITE_VERTEX_SHADER.contains("layout(location = 2) flat out float"));
        assert!(BUILTIN_FRAGMENT_SHADER.contains("layout(location = 2) flat in float"));
        assert!(!BUILTIN_VERTEX_SHADER.contains("location = 3"));

        let mut quad = [GpuVertex::default(); 6];
        let quarter = std::f32::consts::FRAC_PI_2;
        for (filter, rotation, custom, expected, flagged) in [
            (TextureFilter::Nearest, 0.0, false, TextureFilter::Nearest, false),
            (TextureFilter::Nearest, quarter, false, TextureFilter::Nearest, false),
            (TextureFilter::Nearest, 0.4, true, TextureFilter::Nearest, false),
            (TextureFilter::Linear, 0.4, false, TextureFilter::Linear, false),
            (TextureFilter::Nearest, 0.4, false, TextureFilter::Linear, true),
            (TextureFilter::Nearest, -2.0, false, TextureFilter::Linear, true),
        ] {
            quad.iter_mut().for_each(|vertex| vertex.texel_aa = 0.0);
            assert_eq!(sharp_rotated_filter(&mut quad, filter, rotation, custom), expected);
            assert_eq!(quad.iter().all(|vertex| vertex.texel_aa == 1.0), flagged);
        }
    }

    #[test]
    fn native_tonemap_uses_last_enabled_exposure_pass_and_sanitizes_values() {
        use crate::post_process::{
            Effect, EffectPass, ExposureTonemapConfig, PostProcessStack, TonemapOperator,
        };
        let mut stack = PostProcessStack::default();
        stack.effects = vec![
            EffectPass::new(Effect::ExposureTonemap(ExposureTonemapConfig {
                exposure: 1.0,
                operator: TonemapOperator::Reinhard,
                gamma: 2.0,
            })),
            EffectPass {
                enabled: false,
                effect: Effect::ExposureTonemap(ExposureTonemapConfig {
                    exposure: 8.0,
                    operator: TonemapOperator::None,
                    gamma: 1.0,
                }),
            },
            EffectPass::new(Effect::ExposureTonemap(ExposureTonemapConfig {
                exposure: f32::INFINITY,
                operator: TonemapOperator::Aces,
                gamma: 99.0,
            })),
        ];
        assert_eq!(
            native_tonemap_settings(&stack),
            NativeTonemapSettings {
                exposure: 0.0,
                operator: 2.0,
                gamma: 8.0,
            }
        );
        stack.enabled = false;
        assert_eq!(
            native_tonemap_settings(&stack),
            NativeTonemapSettings::default()
        );
    }

    #[test]
    fn shadow_and_occlusion_tints_use_the_slots_the_shader_reads() {
        // The shaders spell these slots as numbers.
        for (slot, text) in [
            (NATIVE_MESH_UNIFORM_SLOTS, "vec4 mesh_slots[N];"),
            (NATIVE_MESH_FOG_BASE_SLOT, "if (mesh_slots[N].w > 0.5)"),
            (NATIVE_MESH_AO_CONFIG_SLOT, "if (mesh_slots[N].x < 0.5)"),
            (NATIVE_MESH_REFLECTION_PROBE_SLOT, "vec4 probe = mesh_slots[N];"),
            (NATIVE_MESH_SHADOW_BASE_SLOT, "int base = N + map_index * 5;"),
            (NATIVE_MESH_AMBIENT_SLOT, "mesh_slots[N].rgb, hemisphere"),
            (NATIVE_MESH_TINT_SLOT, "mix(mesh_slots[N].rgb"),
            (NATIVE_MESH_TINT_SLOT, "vec3 scale = vec3(mesh_slots[N].w"),
            (NATIVE_MESH_TINT_SLOT + 1, "mix(mesh_slots[N].rgb"),
        ] {
            let text = text.replace('N', &slot.to_string());
            assert!(NATIVE_MESH_FRAGMENT_SHADER.contains(&text), "missing `{text}`");
        }
        assert!(NATIVE_MESH_VERTEX_SHADER.contains(&format!("mesh_slots[{NATIVE_MESH_UNIFORM_SLOTS}]")));
        for shader in [NATIVE_SHADOW_VERTEX_SHADER, NATIVE_SHADOW_FRAGMENT_SHADER] {
            assert!(shader.contains(&format!("mesh_slots[{NATIVE_SHADOW_UNIFORM_SLOTS}]")));
        }
    }

    #[test]
    fn occluder_data_points_buckets_at_their_indices() {
        let occluder = |index: usize, x: f32| crate::render3d::AmbientOccluder3D {
            source_index: index,
            min: crate::render3d::Vec3::new(x - 0.5, 0.0, -0.5),
            max: crate::render3d::Vec3::new(x + 0.5, 1.0, 0.5),
            center: crate::render3d::Vec3::new(x, 0.5, 0.0),
            yaw: 0.5,
            ..Default::default()
        };
        let grid = crate::render3d::occluder_grid::OccluderGrid3D::new(&[occluder(3, 0.0), occluder(8, 20.0)], 1.0);
        let (shapes, cells) = native_occluder_data(&grid);
        assert_eq!(shapes.len(), 6);
        assert_eq!(shapes[0], [-0.5, 0.0, -0.5, 0.0]);
        assert_eq!(shapes[1], [0.5, 1.0, 0.5, 3.0]);
        assert_eq!(shapes[2], [0.5f32.sin(), 0.5f32.cos(), 0.0, 0.0]);
        let buckets = cells[0] as usize + 1;
        assert_eq!(cells[1], 0, "neither is wide");
        let mut listed = 0;
        for bucket in cells[2..2 + buckets * 2].chunks(2) {
            for index in &cells[bucket[0] as usize..(bucket[0] + bucket[1]) as usize] {
                assert!(*index < 2);
                listed += 1;
            }
        }
        assert_eq!(listed, grid.indices.len());
    }

    #[test]
    fn occluder_shape_packs_roundness_and_sphericity_into_one_slot() {
        for (roundness, sphericity) in [(0.0, 0.0), (1.0, 1.0), (0.25, 0.6), (0.7, 0.0)] {
            let packed = pack_occluder_shape(roundness, sphericity);
            let r = (packed.floor() / 1023.0).clamp(0.0, 1.0);
            let s = if packed.fract() >= 0.999 { 1.0 } else { packed.fract() };
            assert!((r - roundness).abs() < 1.0e-3, "{roundness} -> {r}");
            assert!((s - sphericity).abs() < 1.0e-3, "{sphericity} -> {s}");
        }
    }

    #[test]
    fn screen_effects_follow_the_stack_for_the_present_shader() {
        use crate::post_process::{
            ChromaticAberrationConfig, Effect, EffectPass, GrayscaleConfig, InvertConfig,
            MotionBlurConfig, PixelateConfig, PostProcessStack,
        };
        let mut stack = PostProcessStack::default();
        assert!(native_screen_effects(&stack).is_empty());
        stack.effects = vec![
            EffectPass::new(Effect::Pixelate(PixelateConfig { block_size: 16 })),
            EffectPass::new(Effect::Grayscale(GrayscaleConfig { amount: 0.5 })),
            EffectPass::new(Effect::MotionBlur(MotionBlurConfig::default())),
            EffectPass {
                enabled: false,
                effect: Effect::Invert(InvertConfig::default()),
            },
            EffectPass::new(Effect::ChromaticAberration(ChromaticAberrationConfig {
                offset_pixels: 3.0,
                angle_degrees: 90.0,
            })),
            EffectPass::new(Effect::Invert(InvertConfig { amount: 2.0 })),
        ];
        let effects = native_screen_effects(&stack);
        assert_eq!(effects.pixelate, 16.0);
        assert_eq!(effects.chromatic, [0.0, 3.0]);
        assert!(effects.pixelate_first);
        assert_eq!(effects.count, 2, "grayscale and the enabled invert, in order");
        assert_eq!(effects.effects[0], [3.0, 0.5, 0.0, 0.0]);
        assert_eq!(effects.effects[1], [4.0, 1.0, 0.0, 0.0], "amount is clamped");
        let (info, uv, _) = effects.uniforms([640, 360]);
        assert_eq!(info, [640.0, 360.0, 2.0, 1.0]);
        assert_eq!(uv, [16.0, 0.0, 3.0, 0.0]);
        stack.enabled = false;
        assert!(native_screen_effects(&stack).is_empty());
        assert_eq!(native_screen_effects(&stack).uniforms([640, 360]).0, [0.0; 4]);
    }

    #[test]
    fn native_bloom_is_bounded_and_skips_disabled_or_zero_work() {
        use crate::post_process::{BloomConfig, Effect, EffectPass, PostProcessStack};
        let mut stack = PostProcessStack::default();
        stack.effects = vec![EffectPass::new(Effect::Bloom(BloomConfig {
            soft: false,
            threshold: -3.0,
            intensity: 1000.0,
            radius: 63,
        }))];
        assert_eq!(
            native_bloom_settings(&stack),
            Some(NativeBloomSettings {
                soft: false,
                threshold: 0.0,
                intensity: 64.0,
                radius: 32.0,
            })
        );
        stack.effects[0].enabled = false;
        assert_eq!(native_bloom_settings(&stack), None);
        stack.effects[0] = EffectPass::new(Effect::Bloom(BloomConfig {
            soft: false,
            threshold: 0.8,
            intensity: 1.0,
            radius: 0,
        }));
        assert_eq!(native_bloom_settings(&stack), None);
    }

    #[cfg(feature = "shader-compiler")]
    #[test]
    fn native_mesh_vertex_shader_parses_and_validates() {
        let mut frontend = glsl::Frontend::default();
        let module = frontend
            .parse(
                &glsl::Options::from(naga::ShaderStage::Vertex),
                NATIVE_MESH_VERTEX_SHADER,
            )
            .expect("native mesh vertex shader should parse");
        Validator::new(ValidationFlags::all(), Capabilities::all())
            .validate(&module)
            .expect("native mesh vertex shader should validate");
    }

    #[test]
    fn native_skin_palette_uses_bind_vertices_and_stable_geometry_revision() {
        let identity = [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ];
        let mut translated = identity;
        translated[12] = 2.5;
        let source = crate::mesh::primitive_mesh("cube", crate::mesh::PrimitiveOptions::default())
            .expect("cube mesh")
            .snapshot()
            .expect("cube snapshot");
        let mut mesh = source.mesh.as_ref().clone();
        mesh.armature = Some(crate::mesh::Armature {
            nodes: vec![crate::mesh::ArmatureNode {
                name: "joint".into(),
                parent: None,
                translation: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0; 3],
            }],
            joints: vec![0],
            inverse_bind_matrices: vec![identity],
            pose_palette: vec![translated],
            vertex_weights: vec![crate::mesh::SkinWeights::default(); mesh.vertices.len()],
            bind_vertices: mesh.vertices.clone(),
        });
        let first = crate::mesh::MeshSnapshot {
            revision: 12,
            geometry_revision: 0,
            geometry_identity: 41,
            mesh: Arc::new(mesh),
        };
        let second = crate::mesh::MeshSnapshot {
            revision: 13,
            geometry_revision: 0,
            geometry_identity: 41,
            mesh: first.mesh.clone(),
        };
        assert!(native_gpu_skinning(&first));
        assert_eq!(native_mesh_upload_revision(&first), 0);
        assert_eq!(native_mesh_upload_revision(&second), 0);
        let manually_edited = crate::mesh::MeshSnapshot {
            revision: 14,
            geometry_revision: 1,
            geometry_identity: 42,
            mesh: first.mesh.clone(),
        };
        assert!(!native_gpu_skinning(&manually_edited));
        assert_eq!(native_mesh_upload_revision(&manually_edited), 14);

        let influences = crate::mesh::SkinWeights {
            joints: [7, 5, 3, 1],
            weights: [0.4, 0.3, 0.2, 0.1],
        };
        let vertex = NativeMeshVertex::new(first.mesh.vertices[0], Some(influences));
        assert_eq!(vertex.joints, [7, 5, 3, 1]);
        assert_eq!(vertex.weights, influences.weights);
    }

    #[cfg(feature = "shader-compiler")]
    #[test]
    fn native_mesh_pbr_fragment_shader_parses_and_validates() {
        let mut frontend = glsl::Frontend::default();
        let module = frontend
            .parse(
                &glsl::Options::from(naga::ShaderStage::Fragment),
                NATIVE_MESH_FRAGMENT_SHADER,
            )
            .expect("native mesh PBR fragment shader should parse");
        let mut bindings = module
            .global_variables
            .iter()
            .filter_map(|(_, variable)| variable.binding.as_ref().map(|binding| binding.binding))
            .collect::<Vec<_>>();
        bindings.sort_unstable();
        // Includes reflection-probe texture/sampler bindings 15 and 16.
        assert_eq!(bindings, (0..=20).filter(|binding| *binding != 19).collect::<Vec<_>>());
        Validator::new(ValidationFlags::all(), Capabilities::all())
            .validate(&module)
            .expect("native mesh PBR fragment shader should validate");
    }

    #[cfg(feature = "shader-compiler")]
    #[test]
    fn native_shadow_shader_and_configuration_validate() {
        let mut frontend = glsl::Frontend::default();
        let module = frontend
            .parse(
                &glsl::Options::from(naga::ShaderStage::Vertex),
                NATIVE_SHADOW_VERTEX_SHADER,
            )
            .expect("native shadow vertex shader should parse");
        Validator::new(ValidationFlags::all(), Capabilities::all())
            .validate(&module)
            .expect("native shadow vertex shader should validate");

        let fragment = glsl::Frontend::default()
            .parse(
                &glsl::Options::from(naga::ShaderStage::Fragment),
                NATIVE_SHADOW_FRAGMENT_SHADER,
            )
            .expect("masked shadow fragment parses");
        Validator::new(ValidationFlags::all(), Capabilities::all())
            .validate(&fragment)
            .expect("masked shadow fragment validates");

        let mut point = crate::render3d::Light3D {
            kind: crate::render3d::LightKind3D::Point,
            position: crate::render3d::Vec3::new(0.0, 4.0, 0.0),
            direction: crate::render3d::Vec3::new(0.0, -1.0, 0.0),
            color: Color::WHITE,
            intensity: 1.0,
            range: 20.0,
            spot_angle_radians: 1.0,
            spot_softness: 0.1,
            spot_inner_angle: -1.0,
            shadow_near_clip: 0.0,
            falloff: 2.0,
            specular_strength: 1.0,
            casts_shadows: true,
            shadow_bias: 0.007,
            shadow_distance: 100.0,
            shadow_strength: 1.0,
            shadow_softness: 1.0,
        };
        assert!(
            native_shadow_config(&[point], crate::render3d::Camera3D::default(), 1.0)
                .unwrap()
                .iter()
                .flatten()
                .count()
                == 6
        );
        point.kind = crate::render3d::LightKind3D::Spot;
        let spot = native_shadow_config(&[point], crate::render3d::Camera3D::default(), 1.0)
            .expect("shadow-casting spot light");
        let spot = spot[0].unwrap();
        assert_eq!(spot.light_index, 0);
        assert_eq!(spot.bias, 0.007);
        assert!(
            spot.projection
                .view_projection
                .values
                .into_iter()
                .flatten()
                .all(f32::is_finite)
        );

        let mut disabled = point;
        disabled.casts_shadows = false;
        let directional = crate::render3d::Light3D {
            kind: crate::render3d::LightKind3D::Directional,
            direction: crate::render3d::Vec3::new(-0.5, -1.0, -0.25),
            casts_shadows: true,
            shadow_bias: 0.003,
            ..point
        };
        let selected = native_shadow_config(
            &[disabled, point, directional],
            crate::render3d::Camera3D::default(),
            16.0 / 9.0,
        )
        .expect("directional shadow light should be preferred");
        assert_eq!(selected[4].unwrap().light_index, 1);
        let selected = selected[0].unwrap();
        assert_eq!(selected.light_index, 2);
        assert_eq!(selected.bias, 0.003);
        assert!(
            selected
                .projection
                .view_projection
                .values
                .into_iter()
                .flatten()
                .all(f32::is_finite)
        );
    }

    #[test]
    fn native_mesh_uniforms_preserve_transforms_materials_and_light_limit() {
        let mesh = crate::mesh::primitive_mesh("cube", crate::mesh::PrimitiveOptions::default())
            .expect("cube mesh");
        let mut command = crate::render3d::Mesh3DCommand {
            mesh,
            model: crate::render3d::Mat4::trs(
                crate::render3d::Vec3::new(3.0, 4.0, 5.0),
                crate::render3d::Vec3::ZERO,
                crate::render3d::Vec3::new(2.0, 1.0, 0.5),
            ),
            view_projection: crate::render3d::Mat4::identity(),
            camera_position: crate::render3d::Vec3::new(0.0, 0.0, 5.0),
            tint: Color::rgba(128, 64, 32, 255),
            texture: None,
            materials: Vec::new(),
            surface_shader: Default::default(),
            shader: None,
            double_sided: false,
            casts_shadows: true,
            receives_shadows: true,
            filter: None,
        };
        let mut material = crate::mesh::MeshMaterial::named("test");
        material.base_color = [0.25, 0.5, 0.75, 0.8];
        material.emissive = [0.1, 0.2, 0.3];
        material.metallic = 0.7;
        material.roughness = 0.35;
        material.alpha_mode = crate::mesh::AlphaMode::Mask;
        material.alpha_cutoff = 0.42;
        let map = crate::assets::ImageHandle::from_rgba_image(RgbaImage::from_pixel(
            1,
            1,
            image::Rgba([128, 128, 255, 255]),
        ));
        material.normal_texture = Some(crate::mesh::TextureBinding {
            source: "normal.png".to_string(),
            tex_coord: 0,
            image: Some(map.clone()),
        });
        material.metallic_roughness_texture = Some(crate::mesh::TextureBinding {
            source: "metallic-roughness.png".to_string(),
            tex_coord: 0,
            image: Some(map.clone()),
        });
        material.emissive_texture = Some(crate::mesh::TextureBinding {
            source: "emissive.png".to_string(),
            tex_coord: 0,
            image: Some(map),
        });
        let lights = (0..MAX_NATIVE_MESH_LIGHTS + 7)
            .map(|index| crate::render3d::Light3D {
                kind: crate::render3d::LightKind3D::Point,
                position: crate::render3d::Vec3::new(index as f32, 2.0, 3.0),
                direction: crate::render3d::Vec3::new(0.0, -1.0, 0.0),
                color: Color::rgba(10, 20, 30, 255),
                intensity: 2.0,
                range: 12.0,
                spot_angle_radians: 0.7,
                spot_softness: 0.2,
                spot_inner_angle: -1.0,
                shadow_near_clip: 0.0,
                falloff: 2.0,
                specular_strength: 1.0,
                casts_shadows: false,
                shadow_bias: 0.005,
                shadow_distance: 100.0,
                shadow_strength: 1.0,
                shadow_softness: 1.0,
            })
            .collect::<Vec<_>>();
        let camera = crate::render3d::Camera3D {
            position: crate::render3d::Vec3::new(8.0, 9.0, 10.0),
            ..crate::render3d::Camera3D::default()
        };
        let uniforms = native_mesh_uniforms(
            &command,
            Some(&material),
            &lights,
            camera,
            None,
            None,
            None,
            None,
        );

        assert_eq!(uniforms.slots[3], [3.0, 4.0, 5.0, 1.0]);
        assert_eq!(
            native_material_values(Some(&material)),
            [material.base_color, [0.1, 0.2, 0.3, 0.7], [0.35, 0.42, 0.0, 0.0]],
        );
        assert_eq!(uniforms.slots[11], [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(uniforms.slots[12], [1.0, 1.0, 0.0, 0.0]);
        assert_eq!(uniforms.slots[13], [8.0, 9.0, 10.0, 1.0]);
        assert_eq!(uniforms.slots[15][0], MAX_NATIVE_MESH_LIGHTS as f32);
        assert_eq!(uniforms.slots[NATIVE_MESH_LIGHT_BASE_SLOT][0], 0.0);
        assert_eq!(
            uniforms.slots[NATIVE_MESH_LIGHT_BASE_SLOT + (MAX_NATIVE_MESH_LIGHTS - 1) * 4][0],
            (MAX_NATIVE_MESH_LIGHTS - 1) as f32
        );

        let environment_lit = native_mesh_uniforms(
            &command,
            Some(&material),
            &lights,
            camera,
            None,
            Some(NativeEnvironmentLighting {
                panorama_texture: TextureKey(99),
                cubemap_texture: CubemapTextureKey(77),
                mode: 1.0,
                intensity: 2.5,
                rotation_radians: 0.75,
                hdr_level: 0.0,
                fog: Some(crate::environment3d::Fog3D {
                    enabled: true,
                    mode: crate::environment3d::FogMode3D::ExponentialSquared,
                    color: Color::rgba(128, 64, 32, 255),
                    start_distance: 4.0,
                    end_distance: 80.0,
                    density: 0.03,
                    height: 2.0,
                    height_falloff: 0.5,
                }),
                ambient: Some([[0.2, 0.3, 0.4], [0.08, 0.06, 0.04]]),
                reflection_probe: Some(NativeReflectionProbeLighting {
                    cubemap_texture: CubemapTextureKey(88),
                    intensity: 1.8,
                    rotation_radians: 0.25,
                    blend_weight: 0.6,
                }),
                shadow_tint: [0.0; 3],
            }),
            None,
            Some(NativeAmbientOcclusion {
                settings: crate::environment3d::AmbientOcclusion3D {
                    enabled: true,
                    radius: 3.5,
                    intensity: 0.7,
                    bias: 0.04,
                    ..Default::default()
                },
                scale: [0.5, 0.125],
            }),
        );
        assert_eq!(environment_lit.slots[12][2..], [1.0, 2.5]);
        assert_eq!(environment_lit.slots[15][3], 0.75);
        assert_eq!(
            environment_lit.slots[NATIVE_MESH_FOG_BASE_SLOT + 1],
            [0.03, 80.0, 2.0, 0.5]
        );
        assert_eq!(environment_lit.slots[NATIVE_MESH_FOG_BASE_SLOT][3], 3.0);
        assert_eq!(
            environment_lit.slots[NATIVE_MESH_AO_CONFIG_SLOT],
            [1.0, 0.7, 3.5, 0.04]
        );
        assert_eq!(environment_lit.slots[NATIVE_MESH_TINT_SLOT][3], 0.5);
        assert_eq!(environment_lit.slots[NATIVE_MESH_TINT_SLOT + 1][3], 0.125);
        assert_eq!(
            environment_lit.slots[NATIVE_MESH_REFLECTION_PROBE_SLOT],
            [0.6, 1.8, 0.25, 1.0]
        );

        let skinned = native_mesh_uniforms(
            &command,
            Some(&material),
            &lights,
            camera,
            None,
            None,
            Some(2),
            None,
        );
        assert_eq!(skinned.slots[15][1], 1.0);
        assert_eq!(skinned.slots[15][2], 2.0);

        let shadow_matrix =
            crate::render3d::Mat4::translation(crate::render3d::Vec3::new(1.0, 2.0, 3.0));
        let shadowed = native_mesh_uniforms(
            &command,
            Some(&material),
            &lights,
            camera,
            Some(std::array::from_fn(|index| {
                (index == 0).then_some(crate::render3d::ShadowMap3D {
                    light_index: 3,
                    projection: crate::render3d::ShadowProjection3D {
                        view_projection: shadow_matrix,
                        corners: [crate::render3d::Vec3::ZERO; 8],
                    },
                    bias: 0.006,
                    strength: 0.7,
                    softness: 2.0,
                    point_face: false,
                })
            })),
            None,
            None,
            None,
        );
        assert_eq!(
            shadowed.slots[NATIVE_MESH_SHADOW_BASE_SLOT + 3],
            [1.0, 2.0, 3.0, 1.0]
        );
        assert_eq!(shadowed.slots[14], [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(
            shadowed.slots[NATIVE_MESH_SHADOW_BASE_SLOT + 4],
            [3.0, 0.006, 0.7, 2.0]
        );
        command.receives_shadows = false;
        let non_receiver = native_mesh_uniforms(
            &command,
            Some(&material),
            &lights,
            camera,
            Some(std::array::from_fn(|index| {
                (index == 0).then_some(crate::render3d::ShadowMap3D {
                    light_index: 3,
                    projection: crate::render3d::ShadowProjection3D {
                        view_projection: shadow_matrix,
                        corners: [crate::render3d::Vec3::ZERO; 8],
                    },
                    bias: 0.006,
                    strength: 0.7,
                    softness: 2.0,
                    point_face: false,
                })
            })),
            None,
            None,
            None,
        );
        assert_eq!(non_receiver.slots[14][3], 0.0);
    }

    #[test]
    #[ignore = "render performance diagnostic"]
    fn benchmark_quad_batches() {
        let vertices = quad_vertices(800, 600, [Vec2::default(); 4], [[0.0; 2]; 4], Color::WHITE);
        for clip in [None, Some([-1.0, -1.0, 1.0, 1.0])] {
            let mut list = BatchList { clip, ..Default::default() };
            let start = std::time::Instant::now();
            for _ in 0..50_000 {
                push_vertices(&mut list, TextureKey(1),
                    TextureFilter::Nearest, BatchShaderState::default_pipeline(),
                    std::hint::black_box(vertices));
            }
            eprintln!("50000 quads clip={clip:?}: {:?}", start.elapsed());
            assert!(list.batches.is_empty());
            assert_eq!(list.current.unwrap().vertices.len(), 300_000);
        }
    }

    #[test]
    fn clipped_quads_keep_their_texture_mapping() {
        let quad = |x: f32, w: f32| quad_vertices(
            100, 100,
            [Vec2 { x, y: 0.0 }, Vec2 { x: x + w, y: 0.0 }, Vec2 { x: x + w, y: 100.0 }, Vec2 { x, y: 100.0 }],
            [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            Color::WHITE,
        ).to_vec();
        let bounds = clip_bounds(Rect { x: 25.0, y: 0.0, w: 50.0, h: 100.0 }, 100, 100);
        let clipped = clip_triangles(&quad(0.0, 100.0), bounds);
        assert!(!clipped.is_empty() && clipped.len() % 3 == 0);
        let (mut low, mut high) = (1.0f32, 0.0f32);
        for vertex in &clipped {
            assert!(vertex.position[0] >= -0.5001 && vertex.position[0] <= 0.5001);
            assert!((vertex.uv[0] - (vertex.position[0] + 1.0) / 2.0).abs() < 1e-5);
            (low, high) = (low.min(vertex.uv[0]), high.max(vertex.uv[0]));
        }
        assert!((low - 0.25).abs() < 1e-5 && (high - 0.75).abs() < 1e-5);
        assert_eq!(clip_triangles(&quad(30.0, 20.0), bounds).len(), 6);
        assert!(clip_triangles(&quad(80.0, 20.0), bounds).is_empty());
    }

    #[test]
    fn two_d_post_process_selection_observes_stack_and_pass_switches() {
        use crate::post_process::{Effect, InvertConfig, PostProcessStack};
        let mut stack = PostProcessStack::new();
        assert!(!needs_2d_post_process(&[], &stack));
        stack.push(Effect::Invert(InvertConfig::default()));
        assert!(needs_2d_post_process(&[], &stack));
        stack.effects[0].enabled = false;
        assert!(!needs_2d_post_process(&[], &stack));
        stack.effects[0].enabled = true;
        stack.enabled = false;
        assert!(!needs_2d_post_process(&[], &stack));
    }
}
