//! Stands in for the software shader interpreter in builds without the shader
//! compiler. Its types have no values: a shader never gets this far there.
use super::NO_COMPILER;
use crate::assets::ImageHandle;
use crate::renderer::TextureFilter;

#[derive(Debug)]
pub(super) enum Program {}

impl Program {
    pub(super) fn compile(_source: &str) -> Result<Self, String> {
        Err(NO_COMPILER.to_string())
    }
}

#[allow(dead_code)]
pub(crate) struct FragmentInput {
    pub(crate) uv: [f32; 2],
    pub(crate) coord: [f32; 2],
    pub(crate) front_facing: bool,
    pub(crate) surface: Option<super::Surface>,
}

pub(crate) struct SoftwareShader<'a>(&'a Program);

impl<'a> SoftwareShader<'a> {
    pub(super) fn new<'images>(
        program: &'a Program,
        _registers: &'a mut Vec<u32>,
        _uniforms: &[[f32; 4]; super::MAX_SHADER_FLOAT_UNIFORMS],
        _base: Option<(&ImageHandle, TextureFilter)>,
        _extra: impl Iterator<Item = Option<&'images ImageHandle>>,
    ) -> Result<Self, String> {
        match *program {}
    }

    pub(crate) fn varies_across_primitive(&self) -> bool {
        match *self.0 {}
    }

    pub(crate) fn reads_surface(&self) -> bool {
        match *self.0 {}
    }

    pub(crate) fn set_color(&mut self, _color: [f32; 4]) {
        match *self.0 {}
    }

    pub(crate) fn run(&mut self, _input: FragmentInput) -> Result<Option<[f32; 4]>, &'static str> {
        match *self.0 {}
    }
}
