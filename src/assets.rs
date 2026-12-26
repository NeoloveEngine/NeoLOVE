use crate::mesh::{
    MaterialHandle, MeshData, MeshHandle, MeshMaterial, PrimitiveOptions, Submesh, TextureBinding,
    Vertex,
};
use crate::platform::Color;
use crate::platform::{SharedPlatformState, lock_platform_state};
use crate::renderer::{SharedRenderState, SoftwareRenderer, last_frame_commands};
use base64::Engine as _;
use image::{Rgba, RgbaImage};
use mlua::{AnyUserData, Lua, Table, UserData, UserDataMethods, Value, Variadic};
#[cfg(not(target_os = "emscripten"))]
use rodio::{Decoder as AudioDecoder, Source};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};

#[derive(Debug)]
struct ImageAsset {
    #[cfg_attr(
        not(any(target_os = "emscripten", feature = "vulkan")),
        allow(dead_code)
    )]
    id: usize,
    /// Empty until something needs it if there is an `hdr`.
    image: Arc<RgbaImage>,
    /// The image as light, until it is edited.
    hdr: Option<Arc<crate::hdri::HdrImage>>,
    unloaded: bool,
    revision: u64,
    export_root: Option<PathBuf>,
}

impl ImageAsset {
    fn new(image: RgbaImage, export_root: Option<PathBuf>) -> Self {
        Self {
            id: next_image_id(),
            image: Arc::new(image),
            hdr: None,
            unloaded: false,
            revision: 0,
            export_root,
        }
    }

    /// The image in display colours.
    fn pixels(&mut self) -> &mut Arc<RgbaImage> {
        if let Some(hdr) = &self.hdr
            && self.image.is_empty()
        {
            self.image = Arc::new(hdr.to_rgba8());
        }
        &mut self.image
    }

    /// The pixels to change. The image has only display colours from then on.
    fn edit(&mut self) -> &mut RgbaImage {
        self.pixels();
        self.hdr = None;
        self.revision = self.revision.wrapping_add(1);
        Arc::make_mut(&mut self.image)
    }

    fn size(&self) -> (u32, u32) {
        match &self.hdr {
            Some(hdr) => (hdr.width(), hdr.height()),
            None => self.image.dimensions(),
        }
    }
}

/// Decodes an image file of any kind into display colours.
#[cfg_attr(neolove_packaged, allow(dead_code))]
pub(crate) fn open_image(path: &Path) -> Result<RgbaImage, String> {
    if crate::hdri::is_hdr_file(path) {
        return Ok(crate::hdri::load(path)?.to_rgba8());
    }
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    image::load_from_memory(&bytes)
        .map(|image| image.to_rgba8())
        .map_err(|error| error.to_string())
}

#[derive(Clone, Debug)]
pub(crate) struct ImageHandle(Arc<Mutex<ImageAsset>>);

impl PartialEq for ImageHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for ImageHandle {}

/// Six square images in Vulkan/OpenGL cube-face order:
/// +X, -X, +Y, -Y, +Z, -Z. Faces remain live `ImageHandle`s, so editing any
/// image advances the aggregate snapshot key without replacing the cubemap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CubemapHandle {
    faces: [ImageHandle; 6],
}

#[derive(Clone, Debug)]
pub(crate) struct CubemapSnapshot {
    pub identities: [usize; 6],
    pub revisions: [u64; 6],
    pub faces: [Arc<RgbaImage>; 6],
    pub size: u32,
}

impl CubemapHandle {
    pub(crate) fn new(faces: [ImageHandle; 6]) -> mlua::Result<Self> {
        let handle = Self { faces };
        handle.snapshot()?;
        Ok(handle)
    }

    pub(crate) fn snapshot(&self) -> mlua::Result<CubemapSnapshot> {
        let mut identities = [0; 6];
        let mut revisions = [0; 6];
        let mut pixels = Vec::with_capacity(6);
        let mut size = None;
        for (index, face) in self.faces.iter().enumerate() {
            let (identity, revision, image) = face.snapshot()?.into_parts();
            let dimensions = image.dimensions();
            if dimensions.0 == 0 || dimensions.0 != dimensions.1 {
                return Err(mlua::Error::external(format!(
                    "cubemap face {} must be a non-empty square image, got {}x{}",
                    CUBEMAP_FACE_NAMES[index], dimensions.0, dimensions.1
                )));
            }
            if let Some(expected) = size {
                if dimensions.0 != expected {
                    return Err(mlua::Error::external(format!(
                        "cubemap faces must have one size; {} is {}x{}, expected {}x{}",
                        CUBEMAP_FACE_NAMES[index], dimensions.0, dimensions.1, expected, expected
                    )));
                }
            } else {
                size = Some(dimensions.0);
            }
            identities[index] = identity;
            revisions[index] = revision;
            pixels.push(image);
        }
        let faces: [Arc<RgbaImage>; 6] =
            pixels.try_into().expect("six cubemap faces were collected");
        Ok(CubemapSnapshot {
            identities,
            revisions,
            faces,
            size: size.unwrap_or(0),
        })
    }
}

pub(crate) const CUBEMAP_FACE_NAMES: [&str; 6] = [
    "positive_x",
    "negative_x",
    "positive_y",
    "negative_y",
    "positive_z",
    "negative_z",
];

const CUBEMAP_FACE_ALIASES: [[&str; 3]; 6] = [
    ["positive_x", "positiveX", "px"],
    ["negative_x", "negativeX", "nx"],
    ["positive_y", "positiveY", "py"],
    ["negative_y", "negativeY", "ny"],
    ["positive_z", "positiveZ", "pz"],
    ["negative_z", "negativeZ", "nz"],
];

fn cubemap_face_index(name: &str) -> Option<usize> {
    let normalized = name.trim().replace(['-', ' '], "_").to_ascii_lowercase();
    match normalized.as_str() {
        "positive_x" | "positivex" | "px" | "+x" | "right" => Some(0),
        "negative_x" | "negativex" | "nx" | "-x" | "left" => Some(1),
        "positive_y" | "positivey" | "py" | "+y" | "top" | "up" => Some(2),
        "negative_y" | "negativey" | "ny" | "-y" | "bottom" | "down" => Some(3),
        "positive_z" | "positivez" | "pz" | "+z" | "front" => Some(4),
        "negative_z" | "negativez" | "nz" | "-z" | "back" => Some(5),
        _ => None,
    }
}

fn cubemap_handles_from_table(table: &Table) -> mlua::Result<[ImageHandle; 6]> {
    let mut faces = Vec::with_capacity(6);
    for (index, aliases) in CUBEMAP_FACE_ALIASES.iter().enumerate() {
        let value = aliases
            .iter()
            .find_map(|name| {
                table
                    .get::<Value>(*name)
                    .ok()
                    .filter(|value| !value.is_nil())
            })
            .ok_or_else(|| {
                mlua::Error::external(format!(
                    "cubemap is missing {} (alias {})",
                    CUBEMAP_FACE_NAMES[index], aliases[2]
                ))
            })?;
        let Value::UserData(image) = value else {
            return Err(mlua::Error::external(format!(
                "cubemap {} must be an ImageHandle",
                CUBEMAP_FACE_NAMES[index]
            )));
        };
        faces.push(image.borrow::<ImageHandle>()?.clone());
    }
    Ok(faces
        .try_into()
        .expect("six cubemap handles were collected"))
}

fn cubemap_paths_from_table(table: &Table) -> mlua::Result<[String; 6]> {
    let mut paths = Vec::with_capacity(6);
    for (index, aliases) in CUBEMAP_FACE_ALIASES.iter().enumerate() {
        let path = aliases
            .iter()
            .find_map(|name| {
                table
                    .get::<Option<String>>(*name)
                    .ok()
                    .flatten()
                    .filter(|path| !path.trim().is_empty())
            })
            .ok_or_else(|| {
                mlua::Error::external(format!(
                    "cubemap is missing path {} (alias {})",
                    CUBEMAP_FACE_NAMES[index], aliases[2]
                ))
            })?;
        paths.push(path);
    }
    Ok(paths.try_into().expect("six cubemap paths were collected"))
}

/// Immutable pixels captured from a particular image revision.
///
/// Pixel edits use `Arc::make_mut`, so a renderer can keep this snapshot for
/// the duration of a draw without holding the asset mutex or observing a
/// partially-written texture. The next snapshot sees the edited revision.
#[derive(Clone, Debug)]
pub(crate) struct ImageSnapshot {
    identity: usize,
    revision: u64,
    pixels: Arc<RgbaImage>,
}

impl ImageSnapshot {
    pub(crate) fn into_parts(self) -> (usize, u64, Arc<RgbaImage>) {
        (self.identity, self.revision, self.pixels)
    }
}

fn next_image_id() -> usize {
    static NEXT_ID: AtomicUsize = AtomicUsize::new(1);
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

#[derive(Debug)]
struct SoundAsset {
    sample_rate: u32,
    channels: u16,
    samples: Vec<f32>,
    bytes: Vec<u8>,
    unloaded: bool,
    export_root: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub(crate) struct SoundHandle(Arc<Mutex<SoundAsset>>);

#[derive(Debug)]
pub(crate) struct AssetManager {
    resource_root: PathBuf,
    data_root: PathBuf,
    images: HashMap<PathBuf, Weak<Mutex<ImageAsset>>>,
    encoded_images: HashMap<String, Weak<Mutex<ImageAsset>>>,
    sounds: HashMap<PathBuf, Weak<Mutex<SoundAsset>>>,
    meshes: HashMap<PathBuf, MeshHandle>,
    materials: HashMap<PathBuf, MaterialHandle>,
    physics_materials: HashMap<PathBuf, PhysicsMaterial3DHandle>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub(crate) struct PhysicsMaterial3DFile {
    #[serde(default = "physics_material_file_version")]
    pub version: u32,
    #[serde(default = "physics_material_file_name")]
    pub name: String,
    #[serde(default = "physics_material_file_friction")]
    pub friction: f32,
    #[serde(default)]
    pub restitution: f32,
}

impl Default for PhysicsMaterial3DFile {
    fn default() -> Self {
        Self {
            version: physics_material_file_version(),
            name: physics_material_file_name(),
            friction: physics_material_file_friction(),
            restitution: 0.0,
        }
    }
}

fn physics_material_file_version() -> u32 {
    1
}

fn physics_material_file_name() -> String {
    "PhysicsMaterial3D".to_string()
}

fn physics_material_file_friction() -> f32 {
    0.5
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PhysicsMaterial3D {
    pub name: String,
    pub friction: f32,
    pub restitution: f32,
}

#[derive(Debug)]
struct VersionedPhysicsMaterial3D {
    revision: u64,
    material: PhysicsMaterial3D,
}

/// Shared live physics surface identity. Collider components retain this
/// handle and read its current factors during their normal runtime update, so
/// one edit is observed by every bound collider without replacing components.
#[derive(Clone, Debug)]
pub(crate) struct PhysicsMaterial3DHandle(Arc<Mutex<VersionedPhysicsMaterial3D>>);

impl PhysicsMaterial3DHandle {
    pub(crate) fn new(material: PhysicsMaterial3D) -> mlua::Result<Self> {
        validate_physics_material_3d(&material)?;
        Ok(Self(Arc::new(Mutex::new(VersionedPhysicsMaterial3D {
            revision: 0,
            material,
        }))))
    }

    pub(crate) fn identity(&self) -> usize {
        Arc::as_ptr(&self.0) as usize
    }

    pub(crate) fn snapshot(&self) -> mlua::Result<(u64, PhysicsMaterial3D)> {
        let asset = self
            .0
            .lock()
            .map_err(|_| mlua::Error::external("physics material lock poisoned"))?;
        Ok((asset.revision, asset.material.clone()))
    }

    fn mutate(&self, edit: impl FnOnce(&mut PhysicsMaterial3D)) -> mlua::Result<u64> {
        let mut asset = self
            .0
            .lock()
            .map_err(|_| mlua::Error::external("physics material lock poisoned"))?;
        let mut candidate = asset.material.clone();
        edit(&mut candidate);
        validate_physics_material_3d(&candidate)?;
        asset.material = candidate;
        asset.revision = asset.revision.wrapping_add(1);
        Ok(asset.revision)
    }
}

fn validate_physics_material_3d(material: &PhysicsMaterial3D) -> mlua::Result<()> {
    if material.name.trim().is_empty() {
        return Err(mlua::Error::external(
            "PhysicsMaterial3D name must not be empty",
        ));
    }
    if !material.friction.is_finite() || !(0.0..=1.0).contains(&material.friction) {
        return Err(mlua::Error::external(
            "PhysicsMaterial3D friction must be finite and between 0 and 1",
        ));
    }
    if !material.restitution.is_finite() || !(0.0..=1.0).contains(&material.restitution) {
        return Err(mlua::Error::external(
            "PhysicsMaterial3D restitution must be finite and between 0 and 1",
        ));
    }
    Ok(())
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub(crate) struct MaterialTextureFile {
    pub source: String,
    #[serde(default)]
    pub tex_coord: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Material3DFile {
    #[serde(default = "material_file_version")]
    pub version: u32,
    #[serde(default = "material_file_name")]
    pub name: String,
    #[serde(default = "material_file_white")]
    pub base_color: [f32; 4],
    #[serde(default)]
    pub metallic: f32,
    #[serde(default = "material_file_one")]
    pub roughness: f32,
    #[serde(default)]
    pub emissive: [f32; 3],
    #[serde(default = "material_file_opaque")]
    pub alpha_mode: String,
    #[serde(default = "material_file_half")]
    pub alpha_cutoff: f32,
    #[serde(default)]
    pub double_sided: bool,
    #[serde(default)]
    pub base_color_texture: Option<MaterialTextureFile>,
    #[serde(default)]
    pub normal_texture: Option<MaterialTextureFile>,
    #[serde(default)]
    pub metallic_roughness_texture: Option<MaterialTextureFile>,
    #[serde(default)]
    pub emissive_texture: Option<MaterialTextureFile>,
    /// Optional procedural world-space grid (see `MaterialGrid`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid: Option<crate::mesh::MaterialGrid>,
    /// Optional box projection of the textures (see `MaterialBoxMapping`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub box_mapping: Option<crate::mesh::MaterialBoxMapping>,
}

impl Default for Material3DFile {
    fn default() -> Self {
        Self {
            version: material_file_version(),
            name: material_file_name(),
            base_color: material_file_white(),
            metallic: 0.0,
            roughness: material_file_one(),
            emissive: [0.0; 3],
            alpha_mode: material_file_opaque(),
            alpha_cutoff: material_file_half(),
            double_sided: false,
            base_color_texture: None,
            normal_texture: None,
            metallic_roughness_texture: None,
            emissive_texture: None,
            grid: None,
            box_mapping: None,
        }
    }
}

fn material_file_version() -> u32 {
    1
}
fn material_file_name() -> String {
    "Material3D".to_string()
}
fn material_file_white() -> [f32; 4] {
    [1.0; 4]
}
fn material_file_one() -> f32 {
    1.0
}
fn material_file_half() -> f32 {
    0.5
}
fn material_file_opaque() -> String {
    "opaque".to_string()
}

const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

fn has_explicit_base64_prefix(value: &str) -> bool {
    let value = value.trim();
    value
        .get(.."data:image/png;base64,".len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("data:image/png;base64,"))
        || value
            .get(.."base64:".len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("base64:"))
}

/// Decode a raw base64 PNG or a `data:image/png;base64,...`/`base64:` value.
/// A non-base64-looking string returns `Ok(None)` so callers can treat it as a
/// normal path. Explicitly-prefixed malformed data returns a useful error.
pub(crate) fn decode_base64_png(value: &str) -> Result<Option<(String, Vec<u8>)>, String> {
    let value = value.trim();
    let explicit = has_explicit_base64_prefix(value);
    let payload = if value
        .get(.."data:image/png;base64,".len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("data:image/png;base64,"))
    {
        &value["data:image/png;base64,".len()..]
    } else if value
        .get(.."base64:".len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("base64:"))
    {
        &value["base64:".len()..]
    } else {
        value
    };
    let normalized: String = payload
        .chars()
        .filter(|character| !character.is_ascii_whitespace())
        .collect();
    let looks_encoded = normalized.len() >= 12
        && normalized.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'=' | b'-' | b'_')
        });
    if !explicit && !looks_encoded {
        return Ok(None);
    }

    let decoded = base64::engine::general_purpose::STANDARD
        .decode(&normalized)
        .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(&normalized))
        .or_else(|_| base64::engine::general_purpose::URL_SAFE.decode(&normalized))
        .or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(&normalized));
    let decoded = match decoded {
        Ok(decoded) => decoded,
        Err(error) if explicit => return Err(format!("invalid base64 PNG: {error}")),
        Err(_) => return Ok(None),
    };
    if !decoded.starts_with(PNG_SIGNATURE) {
        if explicit {
            return Err("base64 image data is not a PNG".to_string());
        }
        return Ok(None);
    }
    Ok(Some((normalized, decoded)))
}

fn lua_color4(lua: &Lua, color: Color) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set("r", color.r)?;
    table.set("g", color.g)?;
    table.set("b", color.b)?;
    table.set("a", color.a)?;
    Ok(table)
}

fn color4_table_to_color(table: Table) -> mlua::Result<Color> {
    let r: f32 = table.get("r")?;
    let g: f32 = table.get("g")?;
    let b: f32 = table.get("b")?;
    let a: f32 = table.get("a")?;
    Ok(Color::rgba(
        r.clamp(0.0, 255.0) as u8,
        g.clamp(0.0, 255.0) as u8,
        b.clamp(0.0, 255.0) as u8,
        a.clamp(0.0, 255.0) as u8,
    ))
}

fn mesh_number(table: &Table, name: &str, sequence_index: i64, default: f32) -> f32 {
    table
        .get::<f32>(name)
        .or_else(|_| table.get::<f32>(sequence_index))
        .ok()
        .filter(|value| value.is_finite())
        .unwrap_or(default)
}

fn mesh_vertex_from_table(table: &Table) -> mlua::Result<Vertex> {
    let position = table.get::<Option<Table>>("position")?;
    let normal = table.get::<Option<Table>>("normal")?;
    let uv = table.get::<Option<Table>>("uv")?;
    let tangent = table.get::<Option<Table>>("tangent")?;
    let position_table = position.as_ref().unwrap_or(table);
    let vertex = Vertex {
        position: [
            mesh_number(position_table, "x", 1, 0.0),
            mesh_number(position_table, "y", 2, 0.0),
            mesh_number(position_table, "z", 3, 0.0),
        ],
        normal: normal.as_ref().map_or([0.0; 3], |normal| {
            [
                mesh_number(normal, "x", 1, 0.0),
                mesh_number(normal, "y", 2, 0.0),
                mesh_number(normal, "z", 3, 0.0),
            ]
        }),
        uv: uv.as_ref().map_or(
            [
                mesh_number(table, "u", 7, 0.0),
                mesh_number(table, "v", 8, 0.0),
            ],
            |uv| {
                [
                    mesh_number(uv, "u", 1, mesh_number(uv, "x", 1, 0.0)),
                    mesh_number(uv, "v", 2, mesh_number(uv, "y", 2, 0.0)),
                ]
            },
        ),
        tangent: tangent.as_ref().map_or([1.0, 0.0, 0.0, 1.0], |tangent| {
            [
                mesh_number(tangent, "x", 1, 1.0),
                mesh_number(tangent, "y", 2, 0.0),
                mesh_number(tangent, "z", 3, 0.0),
                mesh_number(tangent, "w", 4, 1.0),
            ]
        }),
    };
    if vertex
        .position
        .iter()
        .chain(vertex.normal.iter())
        .chain(vertex.uv.iter())
        .chain(vertex.tangent.iter())
        .any(|value| !value.is_finite())
    {
        return Err(mlua::Error::external(
            "mesh vertex attributes must be finite numbers",
        ));
    }
    Ok(vertex)
}

fn mesh_vertices_from_table(table: Table) -> mlua::Result<Vec<Vertex>> {
    let capacity = table.raw_len();
    let mut vertices = Vec::with_capacity(capacity);
    for value in table.sequence_values::<Table>() {
        vertices.push(mesh_vertex_from_table(&value?)?);
    }
    Ok(vertices)
}

fn mesh_indices_from_table(table: Option<Table>, vertex_count: usize) -> mlua::Result<Vec<u32>> {
    let Some(table) = table else {
        if !vertex_count.is_multiple_of(3) {
            return Err(mlua::Error::external(
                "newMesh without indices requires a vertex count divisible by three",
            ));
        }
        return (0..vertex_count)
            .map(|index| {
                u32::try_from(index)
                    .map_err(|_| mlua::Error::external("mesh exceeds the u32 vertex limit"))
            })
            .collect();
    };
    let mut indices = Vec::with_capacity(table.raw_len());
    for value in table.sequence_values::<i64>() {
        let value = value?;
        if value <= 0 {
            return Err(mlua::Error::external(
                "mesh indices use Lua's one-based indexing and must be positive",
            ));
        }
        indices.push(
            u32::try_from(value - 1)
                .map_err(|_| mlua::Error::external("mesh index exceeds the u32 limit"))?,
        );
    }
    Ok(indices)
}

fn mesh_vertex_to_table(lua: &Lua, vertex: Vertex) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    for (name, value) in [
        ("x", vertex.position[0]),
        ("y", vertex.position[1]),
        ("z", vertex.position[2]),
        ("nx", vertex.normal[0]),
        ("ny", vertex.normal[1]),
        ("nz", vertex.normal[2]),
        ("u", vertex.uv[0]),
        ("v", vertex.uv[1]),
        ("tx", vertex.tangent[0]),
        ("ty", vertex.tangent[1]),
        ("tz", vertex.tangent[2]),
        ("tw", vertex.tangent[3]),
    ] {
        table.set(name, value)?;
    }
    Ok(table)
}

fn value_to_f32(value: &Value) -> Option<f32> {
    match value {
        Value::Integer(i) => Some(*i as f32),
        Value::Number(n) => Some(*n as f32),
        _ => None,
    }
}

fn parse_color_args(args: &[Value]) -> mlua::Result<Color> {
    match args {
        [Value::Table(t)] => color4_table_to_color(t.clone()),
        [r, g, b] => Ok(Color::rgba(
            value_to_f32(r)
                .ok_or_else(|| mlua::Error::external("invalid r"))?
                .clamp(0.0, 255.0) as u8,
            value_to_f32(g)
                .ok_or_else(|| mlua::Error::external("invalid g"))?
                .clamp(0.0, 255.0) as u8,
            value_to_f32(b)
                .ok_or_else(|| mlua::Error::external("invalid b"))?
                .clamp(0.0, 255.0) as u8,
            255,
        )),
        [r, g, b, a] => Ok(Color::rgba(
            value_to_f32(r)
                .ok_or_else(|| mlua::Error::external("invalid r"))?
                .clamp(0.0, 255.0) as u8,
            value_to_f32(g)
                .ok_or_else(|| mlua::Error::external("invalid g"))?
                .clamp(0.0, 255.0) as u8,
            value_to_f32(b)
                .ok_or_else(|| mlua::Error::external("invalid b"))?
                .clamp(0.0, 255.0) as u8,
            value_to_f32(a)
                .ok_or_else(|| mlua::Error::external("invalid a"))?
                .clamp(0.0, 255.0) as u8,
        )),
        _ => Err(mlua::Error::external(format!(
            "expected color4 table or r,g,b[,a], got {} args",
            args.len()
        ))),
    }
}

fn encode_wav_bytes(sample_rate: u32, channels: u16, samples: &[f32]) -> mlua::Result<Vec<u8>> {
    if channels == 0 {
        return Err(mlua::Error::external("channels must be >= 1"));
    }
    if !samples.len().is_multiple_of(channels as usize) {
        return Err(mlua::Error::external(
            "sample buffer length must be a multiple of channels",
        ));
    }

    let spec = hound::WavSpec {
        channels,
        sample_rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };

    let mut bytes = Vec::new();
    {
        let cursor = Cursor::new(&mut bytes);
        let mut writer = hound::WavWriter::new(cursor, spec).map_err(mlua::Error::external)?;
        for &sample in samples {
            let value = (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
            writer.write_sample(value).map_err(mlua::Error::external)?;
        }
        writer.finalize().map_err(mlua::Error::external)?;
    }
    Ok(bytes)
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            Component::Normal(part) => normalized.push(part),
            Component::RootDir | Component::Prefix(_) => normalized.push(component.as_os_str()),
        }
    }
    normalized
}

fn resolve_export_path(root: &Path, input: &str, extension: &str) -> mlua::Result<PathBuf> {
    let path = PathBuf::from(input);
    let candidate = if path.is_absolute() {
        path
    } else {
        root.join(path)
    };
    let mut resolved = normalize_path(&candidate);
    match resolved.extension().and_then(|value| value.to_str()) {
        Some(current) if current.eq_ignore_ascii_case(extension) => {}
        Some(_) => {
            return Err(mlua::Error::external(format!(
                "export path must use .{extension}: {input}"
            )));
        }
        None => {
            resolved.set_extension(extension);
        }
    }
    Ok(resolved)
}

fn ensure_parent_dir(path: &Path) -> mlua::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(mlua::Error::external)?;
    }
    Ok(())
}

fn asset_io_error(action: &str, path: &Path, error: impl std::fmt::Display) -> mlua::Error {
    mlua::Error::external(format!("failed to {action} '{}': {error}", path.display()))
}

fn asset_decode_error(kind: &str, path: &Path, error: impl std::fmt::Display) -> mlua::Error {
    let hint = if cfg!(all(neolove_packaged, not(feature = "everything"))) {
        " (exported games only have the decoders for the formats in the project; name others in [build] include in neolove.toml)"
    } else {
        ""
    };
    mlua::Error::external(format!(
        "failed to decode {kind} '{}': {error}{hint}",
        path.display()
    ))
}

impl ImageHandle {
    #[allow(dead_code)]
    pub(crate) fn from_rgba_image(image: RgbaImage) -> Self {
        Self(Arc::new(Mutex::new(ImageAsset::new(image, None))))
    }

    /// The image as light, if it was loaded from an HDR file and not edited.
    pub(crate) fn hdr(&self) -> Option<Arc<crate::hdri::HdrImage>> {
        self.0.lock().ok()?.hdr.clone()
    }

    /// Replace the pixels behind a live image without changing its asset ID.
    /// Dynamic producers (for example a camera stream) use this to keep the
    /// renderer's texture cache bounded while revisions still trigger upload.
    pub(crate) fn replace_rgba_image(&self, replacement: RgbaImage) -> mlua::Result<()> {
        let mut image = self
            .0
            .lock()
            .map_err(|_| mlua::Error::external("image lock poisoned"))?;
        image.image = Arc::new(replacement);
        image.hdr = None;
        image.unloaded = false;
        image.revision = image.revision.wrapping_add(1);
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn test_identity_revision(&self) -> (usize, u64) {
        let image = self.0.lock().expect("image lock");
        (image.id, image.revision)
    }

    pub(crate) fn id(&self) -> mlua::Result<usize> {
        let image = self
            .0
            .lock()
            .map_err(|_| mlua::Error::external("image lock poisoned"))?;
        Ok(image.id)
    }

    pub(crate) fn with_image<R>(&self, f: impl FnOnce(&RgbaImage) -> R) -> mlua::Result<R> {
        let mut image = self
            .0
            .lock()
            .map_err(|_| mlua::Error::external("image lock poisoned"))?;
        if image.unloaded {
            return Err(mlua::Error::external("image is unloaded"));
        }
        Ok(f(image.pixels()))
    }

    #[cfg(any(
        test,
        all(
            feature = "vulkan",
            feature = "shader-compiler",
            not(target_arch = "wasm32"),
            not(target_os = "android")
        )
    ))]
    fn with_image_mut<R>(&self, f: impl FnOnce(&mut RgbaImage) -> R) -> mlua::Result<R> {
        let mut image = self
            .0
            .lock()
            .map_err(|_| mlua::Error::external("image lock poisoned"))?;
        if image.unloaded {
            return Err(mlua::Error::external("image is unloaded"));
        }
        Ok(f(image.edit()))
    }

    pub(crate) fn dimensions(&self) -> mlua::Result<(u32, u32)> {
        let image = self
            .0
            .lock()
            .map_err(|_| mlua::Error::external("image lock poisoned"))?;
        if image.unloaded {
            return Err(mlua::Error::external("image is unloaded"));
        }
        Ok(image.size())
    }

    pub(crate) fn sample_rgba(&self, x: u32, y: u32) -> mlua::Result<[u8; 4]> {
        self.with_image(|image| {
            if x >= image.width() || y >= image.height() {
                None
            } else {
                Some(image.get_pixel(x, y).0)
            }
        })?
        .ok_or_else(|| mlua::Error::external("pixel out of bounds"))
    }

    pub(crate) fn unload(&self) {
        if let Ok(mut image) = self.0.lock() {
            image.image = Arc::new(RgbaImage::new(0, 0));
            image.hdr = None;
            image.unloaded = true;
            image.revision = image.revision.wrapping_add(1);
        }
    }

    pub(crate) fn ensure_uploaded(&self) -> mlua::Result<()> {
        self.dimensions().map(|_| ())
    }

    /// Replaces every pixel. `bytes` holds red, green, blue and alpha, row by row.
    #[cfg(all(
        feature = "vulkan",
        feature = "shader-compiler",
        not(target_arch = "wasm32"),
        not(target_os = "android")
    ))]
    pub(crate) fn set_rgba(&self, bytes: &[u8]) -> mlua::Result<()> {
        self.with_image_mut(|image| {
            let pixels: &mut [u8] = image;
            if pixels.len() != bytes.len() {
                return Err(mlua::Error::external(
                    "wrong number of pixels for this image",
                ));
            }
            pixels.copy_from_slice(bytes);
            Ok(())
        })?
    }

    pub(crate) fn revision(&self) -> mlua::Result<u64> {
        let image = self
            .0
            .lock()
            .map_err(|_| mlua::Error::external("image lock poisoned"))?;
        if image.unloaded {
            return Err(mlua::Error::external("image is unloaded"));
        }
        Ok(image.revision)
    }

    pub(crate) fn snapshot(&self) -> mlua::Result<ImageSnapshot> {
        let mut image = self
            .0
            .lock()
            .map_err(|_| mlua::Error::external("image lock poisoned"))?;
        if image.unloaded {
            return Err(mlua::Error::external("image is unloaded"));
        }
        Ok(ImageSnapshot {
            identity: image.id,
            revision: image.revision,
            pixels: Arc::clone(image.pixels()),
        })
    }

    #[cfg(all(not(target_os = "emscripten"), feature = "vulkan"))]
    pub(crate) fn clone_rgba_image(&self) -> mlua::Result<RgbaImage> {
        self.with_image(Clone::clone)
    }

    pub(crate) fn export_png(&self, user_path: &str) -> mlua::Result<()> {
        let (image, export_root) = {
            let mut image = self
                .0
                .lock()
                .map_err(|_| mlua::Error::external("image lock poisoned"))?;
            if image.unloaded {
                return Err(mlua::Error::external("image is unloaded"));
            }
            (Arc::clone(image.pixels()), image.export_root.clone())
        };
        let export_root = export_root
            .ok_or_else(|| mlua::Error::external("image export is unavailable for this handle"))?;
        let path = resolve_export_path(&export_root, user_path, "png")?;
        ensure_parent_dir(&path)
            .map_err(|error| asset_io_error("create export directory for image", &path, error))?;
        image::save_buffer_with_format(
            &path,
            image.as_raw(),
            image.width(),
            image.height(),
            image::ColorType::Rgba8,
            image::ImageFormat::Png,
        )
        .map_err(|error| asset_io_error("write png image", &path, error))
    }
}

impl SoundHandle {
    pub(crate) fn id(&self) -> usize {
        Arc::as_ptr(&self.0) as usize
    }

    pub(crate) fn sample_rate(&self) -> mlua::Result<u32> {
        let sound = self
            .0
            .lock()
            .map_err(|_| mlua::Error::external("sound lock poisoned"))?;
        if sound.unloaded {
            return Err(mlua::Error::external("sound is unloaded"));
        }
        Ok(sound.sample_rate)
    }

    pub(crate) fn channels(&self) -> mlua::Result<u16> {
        let sound = self
            .0
            .lock()
            .map_err(|_| mlua::Error::external("sound lock poisoned"))?;
        if sound.unloaded {
            return Err(mlua::Error::external("sound is unloaded"));
        }
        Ok(sound.channels)
    }

    pub(crate) fn bytes(&self) -> mlua::Result<Vec<u8>> {
        let sound = self
            .0
            .lock()
            .map_err(|_| mlua::Error::external("sound lock poisoned"))?;
        if sound.unloaded {
            return Err(mlua::Error::external("sound is unloaded"));
        }
        Ok(sound.bytes.clone())
    }

    #[allow(dead_code)]
    pub(crate) fn with_samples<R>(
        &self,
        f: impl FnOnce(u32, u16, &[f32]) -> mlua::Result<R>,
    ) -> mlua::Result<R> {
        let sound = self
            .0
            .lock()
            .map_err(|_| mlua::Error::external("sound lock poisoned"))?;
        if sound.unloaded {
            return Err(mlua::Error::external("sound is unloaded"));
        }
        f(sound.sample_rate, sound.channels, &sound.samples)
    }

    pub(crate) fn unload(&self) {
        if let Ok(mut sound) = self.0.lock() {
            sound.samples.clear();
            sound.bytes.clear();
            sound.unloaded = true;
        }
    }

    pub(crate) fn ensure_uploaded(&self) -> mlua::Result<()> {
        let sound = self
            .0
            .lock()
            .map_err(|_| mlua::Error::external("sound lock poisoned"))?;
        if sound.unloaded {
            return Err(mlua::Error::external("sound is unloaded"));
        }
        Ok(())
    }

    pub(crate) fn export_wav(&self, user_path: &str) -> mlua::Result<()> {
        let (bytes, export_root) = {
            let sound = self
                .0
                .lock()
                .map_err(|_| mlua::Error::external("sound lock poisoned"))?;
            if sound.unloaded {
                return Err(mlua::Error::external("sound is unloaded"));
            }
            let bytes = if sound.sample_rate > 0 && sound.channels > 0 && !sound.samples.is_empty()
            {
                encode_wav_bytes(sound.sample_rate, sound.channels, &sound.samples)?
            } else if sound.bytes.starts_with(b"RIFF") {
                sound.bytes.clone()
            } else {
                return Err(mlua::Error::external(
                    "decoded sample data is unavailable for WAV export on this target",
                ));
            };
            (bytes, sound.export_root.clone())
        };
        let export_root = export_root
            .ok_or_else(|| mlua::Error::external("sound export is unavailable for this handle"))?;
        let path = resolve_export_path(&export_root, user_path, "wav")?;
        ensure_parent_dir(&path)
            .map_err(|error| asset_io_error("create export directory for sound", &path, error))?;
        std::fs::write(&path, bytes).map_err(|error| asset_io_error("write wav file", &path, error))
    }
}

impl UserData for ImageHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("width", |_lua, this, ()| Ok(this.dimensions()?.0));
        methods.add_method("height", |_lua, this, ()| Ok(this.dimensions()?.1));
        methods.add_method("size", |_lua, this, ()| this.dimensions());
        methods.add_method("getPixel", |lua, this, (x, y): (u32, u32)| {
            let [r, g, b, a] = this.sample_rgba(x, y)?;
            lua_color4(lua, Color::rgba(r, g, b, a))
        });
        methods.add_method("setPixel", |_lua, this, args: Variadic<Value>| {
            if args.len() < 3 {
                return Err(mlua::Error::external(
                    "setPixel expects (x, y, color) or (x, y, r, g, b[, a])",
                ));
            }
            let x = value_to_f32(&args[0])
                .ok_or_else(|| mlua::Error::external("setPixel expects numeric x as arg1"))?;
            let y = value_to_f32(&args[1])
                .ok_or_else(|| mlua::Error::external("setPixel expects numeric y as arg2"))?;
            if x < 0.0 || y < 0.0 {
                return Err(mlua::Error::external("pixel out of bounds"));
            }
            let color = parse_color_args(&args[2..])?;
            let mut image = this
                .0
                .lock()
                .map_err(|_| mlua::Error::external("image lock poisoned"))?;
            if image.unloaded {
                return Err(mlua::Error::external("image is unloaded"));
            }
            let x = x as u32;
            let y = y as u32;
            let (width, height) = image.size();
            if x >= width || y >= height {
                return Err(mlua::Error::external("pixel out of bounds"));
            }
            image
                .edit()
                .put_pixel(x, y, Rgba([color.r, color.g, color.b, color.a]));
            Ok(())
        });
        methods.add_method("fill", |_lua, this, args: Variadic<Value>| {
            let color = parse_color_args(&args)?;
            let mut image = this
                .0
                .lock()
                .map_err(|_| mlua::Error::external("image lock poisoned"))?;
            if image.unloaded {
                return Err(mlua::Error::external("image is unloaded"));
            }
            for pixel in image.edit().pixels_mut() {
                *pixel = Rgba([color.r, color.g, color.b, color.a]);
            }
            Ok(())
        });
        methods.add_method("upload", |_lua, this, ()| this.ensure_uploaded());
        methods.add_method("export", |_lua, this, path: String| this.export_png(&path));
        methods.add_method("save", |_lua, this, path: String| this.export_png(&path));
        methods.add_method("unload", |_lua, this, ()| {
            this.unload();
            Ok(())
        });
        methods.add_method("isUnloaded", |_lua, this, ()| {
            let image = this
                .0
                .lock()
                .map_err(|_| mlua::Error::external("image lock poisoned"))?;
            Ok(image.unloaded)
        });
    }
}

impl UserData for CubemapHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("size", |_lua, this, ()| Ok(this.snapshot()?.size));
        methods.add_method("face", |_lua, this, name: String| {
            let index = cubemap_face_index(&name).ok_or_else(|| {
                mlua::Error::external(
                    "cubemap face must be positive_x/negative_x/positive_y/negative_y/positive_z/negative_z",
                )
            })?;
            Ok(this.faces[index].clone())
        });
        methods.add_method("getFace", |_lua, this, name: String| {
            let index = cubemap_face_index(&name).ok_or_else(|| {
                mlua::Error::external(
                    "cubemap face must be positive_x/negative_x/positive_y/negative_y/positive_z/negative_z",
                )
            })?;
            Ok(this.faces[index].clone())
        });
    }
}

impl UserData for SoundHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("sampleRate", |_lua, this, ()| this.sample_rate());
        methods.add_method("channels", |_lua, this, ()| this.channels());
        methods.add_method("len", |_lua, this, ()| {
            let sound = this
                .0
                .lock()
                .map_err(|_| mlua::Error::external("sound lock poisoned"))?;
            if sound.unloaded {
                return Err(mlua::Error::external("sound is unloaded"));
            }
            Ok(sound.samples.len() as u32)
        });
        methods.add_method("getSample", |_lua, this, index: i64| {
            if index < 0 {
                return Err(mlua::Error::external("sample index out of bounds"));
            }
            let sound = this
                .0
                .lock()
                .map_err(|_| mlua::Error::external("sound lock poisoned"))?;
            if sound.unloaded {
                return Err(mlua::Error::external("sound is unloaded"));
            }
            sound
                .samples
                .get(index as usize)
                .copied()
                .ok_or_else(|| mlua::Error::external("sample index out of bounds"))
        });
        methods.add_method("setSample", |_lua, this, (index, value): (i64, f32)| {
            if index < 0 {
                return Err(mlua::Error::external("sample index out of bounds"));
            }
            let mut sound = this
                .0
                .lock()
                .map_err(|_| mlua::Error::external("sound lock poisoned"))?;
            if sound.unloaded {
                return Err(mlua::Error::external("sound is unloaded"));
            }
            let index = index as usize;
            if index >= sound.samples.len() {
                return Err(mlua::Error::external("sample index out of bounds"));
            }
            sound.samples[index] = value.clamp(-1.0, 1.0);
            sound.bytes = encode_wav_bytes(sound.sample_rate, sound.channels, &sound.samples)?;
            Ok(())
        });
        methods.add_method("upload", |_lua, this, ()| this.ensure_uploaded());
        methods.add_method("export", |_lua, this, path: String| this.export_wav(&path));
        methods.add_method("save", |_lua, this, path: String| this.export_wav(&path));
        methods.add_method("unload", |_lua, this, ()| {
            this.unload();
            Ok(())
        });
        methods.add_method("isUnloaded", |_lua, this, ()| {
            let sound = this
                .0
                .lock()
                .map_err(|_| mlua::Error::external("sound lock poisoned"))?;
            Ok(sound.unloaded)
        });
    }
}

fn material_texture_binding(value: Value, tex_coord: u32) -> mlua::Result<Option<TextureBinding>> {
    match value {
        Value::Nil => Ok(None),
        Value::String(source) => Ok(Some(TextureBinding {
            source: source.to_string_lossy(),
            tex_coord,
            image: None,
        })),
        Value::UserData(image) => Ok(Some(TextureBinding {
            source: "<runtime image>".to_string(),
            tex_coord,
            image: Some(image.borrow::<ImageHandle>()?.clone()),
        })),
        other => Err(mlua::Error::external(format!(
            "material texture must be an ImageHandle, source string, or nil; got {}",
            other.type_name()
        ))),
    }
}

fn set_material_texture_slot(
    material: &mut MeshMaterial,
    slot: &str,
    binding: Option<TextureBinding>,
) -> crate::mesh::MeshResult<()> {
    match slot {
        "base" | "base_color" | "albedo" | "diffuse" => material.base_color_texture = binding,
        "normal" | "normal_map" => material.normal_texture = binding,
        "metallic_roughness" | "orm" => material.metallic_roughness_texture = binding,
        "emissive" | "emission" => material.emissive_texture = binding,
        _ => {
            return Err(crate::mesh::MeshError::InvalidData(format!(
                "unknown material texture slot '{slot}'"
            )));
        }
    }
    Ok(())
}

fn ensure_mesh_material(mesh: &mut MeshData, index: usize) -> &mut MeshMaterial {
    while mesh.materials.len() <= index {
        mesh.materials.push(MeshMaterial::default());
    }
    if index == 0 {
        for submesh in &mut mesh.submeshes {
            if submesh.material.is_none() {
                submesh.material = Some(0);
            }
        }
    }
    &mut mesh.materials[index]
}

fn material_to_table(lua: &Lua, material: &MeshMaterial) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set("name", material.name.clone())?;
    table.set("metallic", material.metallic)?;
    table.set("roughness", material.roughness)?;
    table.set("double_sided", material.double_sided)?;
    table.set("alpha_cutoff", material.alpha_cutoff)?;
    table.set(
        "alpha_mode",
        match material.alpha_mode {
            crate::mesh::AlphaMode::Opaque => "opaque",
            crate::mesh::AlphaMode::Mask => "mask",
            crate::mesh::AlphaMode::Blend => "blend",
        },
    )?;
    for (name, binding) in [
        ("base_color_texture", material.base_color_texture.as_ref()),
        ("normal_texture", material.normal_texture.as_ref()),
        (
            "metallic_roughness_texture",
            material.metallic_roughness_texture.as_ref(),
        ),
        ("emissive_texture", material.emissive_texture.as_ref()),
    ] {
        table.set(name, binding.map(|binding| binding.source.clone()))?;
    }
    for (name, binding) in [
        ("base_color_image", material.base_color_texture.as_ref()),
        ("normal_image", material.normal_texture.as_ref()),
        (
            "metallic_roughness_image",
            material.metallic_roughness_texture.as_ref(),
        ),
        ("emissive_image", material.emissive_texture.as_ref()),
    ] {
        match binding.and_then(|binding| binding.image.as_ref()) {
            Some(image) => table.set(name, lua.create_userdata(image.clone())?)?,
            None => table.set(name, Value::Nil)?,
        }
    }
    let color = lua.create_table()?;
    color.set("r", material.base_color[0] * 255.0)?;
    color.set("g", material.base_color[1] * 255.0)?;
    color.set("b", material.base_color[2] * 255.0)?;
    color.set("a", material.base_color[3] * 255.0)?;
    table.set("base_color", color)?;
    let emissive = lua.create_table()?;
    emissive.set("r", material.emissive[0] * 255.0)?;
    emissive.set("g", material.emissive[1] * 255.0)?;
    emissive.set("b", material.emissive[2] * 255.0)?;
    emissive.set("a", 255.0)?;
    table.set("emissive", emissive)?;
    Ok(table)
}

impl UserData for MaterialHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("revision", |_lua, this, ()| {
            this.revision().map_err(mlua::Error::external)
        });
        methods.add_method("identity", |_lua, this, ()| Ok(this.identity() as u64));
        methods.add_method("get", |lua, this, ()| {
            let snapshot = this.snapshot().map_err(mlua::Error::external)?;
            material_to_table(lua, snapshot.material.as_ref())
        });
        methods.add_method("setColor", |_lua, this, color: Table| {
            let color = color4_table_to_color(color)?;
            this.mutate(move |material| {
                material.base_color = [
                    color.r as f32 / 255.0,
                    color.g as f32 / 255.0,
                    color.b as f32 / 255.0,
                    color.a as f32 / 255.0,
                ];
                Ok(())
            })
            .map_err(mlua::Error::external)
        });
        methods.add_method("setPbr", |_lua, this, (metallic, roughness): (f32, f32)| {
            this.mutate(move |material| {
                material.metallic = metallic;
                material.roughness = roughness;
                Ok(())
            })
            .map_err(mlua::Error::external)
        });
        methods.add_method("setEmissive", |_lua, this, color: Table| {
            let color = color4_table_to_color(color)?;
            this.mutate(move |material| {
                material.emissive = [
                    color.r as f32 / 255.0,
                    color.g as f32 / 255.0,
                    color.b as f32 / 255.0,
                ];
                Ok(())
            })
            .map_err(mlua::Error::external)
        });
        methods.add_method(
            "setTexture",
            |_lua, this, (slot, source, tex_coord): (String, Value, Option<u32>)| {
                let slot = slot.trim().to_ascii_lowercase().replace(['-', ' '], "_");
                let binding = material_texture_binding(source, tex_coord.unwrap_or(0))?;
                this.mutate(move |material| set_material_texture_slot(material, &slot, binding))
                    .map_err(mlua::Error::external)
            },
        );
        methods.add_method(
            "setAlpha",
            |_lua, this, (mode, cutoff): (String, Option<f32>)| {
                let mode = match mode.trim().to_ascii_lowercase().as_str() {
                    "opaque" => crate::mesh::AlphaMode::Opaque,
                    "mask" | "cutout" => crate::mesh::AlphaMode::Mask,
                    "blend" | "transparent" => crate::mesh::AlphaMode::Blend,
                    _ => {
                        return Err(mlua::Error::external(
                            "material alpha mode must be opaque, mask, or blend",
                        ));
                    }
                };
                let cutoff = cutoff.unwrap_or(0.5);
                this.mutate(move |material| {
                    material.alpha_mode = mode;
                    material.alpha_cutoff = cutoff;
                    Ok(())
                })
                .map_err(mlua::Error::external)
            },
        );
        methods.add_method("setDoubleSided", |_lua, this, enabled: bool| {
            this.mutate(move |material| {
                material.double_sided = enabled;
                Ok(())
            })
            .map_err(mlua::Error::external)
        });
    }
}

impl UserData for PhysicsMaterial3DHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("revision", |_lua, this, ()| Ok(this.snapshot()?.0));
        methods.add_method("identity", |_lua, this, ()| Ok(this.identity() as u64));
        methods.add_method("get", |lua, this, ()| {
            let (_, material) = this.snapshot()?;
            let value = lua.create_table()?;
            value.set("name", material.name)?;
            value.set("friction", material.friction)?;
            value.set("restitution", material.restitution)?;
            Ok(value)
        });
        methods.add_method("setFriction", |_lua, this, friction: f32| {
            this.mutate(move |material| material.friction = friction)
        });
        methods.add_method("setRestitution", |_lua, this, restitution: f32| {
            this.mutate(move |material| material.restitution = restitution)
        });
        methods.add_method("set", |_lua, this, (friction, restitution): (f32, f32)| {
            this.mutate(move |material| {
                material.friction = friction;
                material.restitution = restitution;
            })
        });
    }
}

impl UserData for MeshHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("revision", |_lua, this, ()| {
            this.revision().map_err(mlua::Error::external)
        });
        methods.add_method("identity", |_lua, this, ()| Ok(this.identity() as u64));
        methods.add_method("vertexCount", |_lua, this, ()| {
            this.with_read(|mesh, _| mesh.vertices.len() as u64)
                .map_err(mlua::Error::external)
        });
        methods.add_method("indexCount", |_lua, this, ()| {
            this.with_read(|mesh, _| mesh.indices.len() as u64)
                .map_err(mlua::Error::external)
        });
        methods.add_method("triangleCount", |_lua, this, ()| {
            this.with_read(|mesh, _| (mesh.indices.len() / 3) as u64)
                .map_err(mlua::Error::external)
        });
        methods.add_method("bounds", |lua, this, ()| {
            let bounds = this
                .with_read(|mesh, _| mesh.bounds)
                .map_err(mlua::Error::external)?;
            let table = lua.create_table()?;
            for (name, value) in [
                ("min_x", bounds.min[0]),
                ("min_y", bounds.min[1]),
                ("min_z", bounds.min[2]),
                ("max_x", bounds.max[0]),
                ("max_y", bounds.max[1]),
                ("max_z", bounds.max[2]),
                ("center_x", bounds.center[0]),
                ("center_y", bounds.center[1]),
                ("center_z", bounds.center[2]),
                ("radius", bounds.radius),
            ] {
                table.set(name, value)?;
            }
            Ok(table)
        });
        methods.add_method("getVertex", |lua, this, index: i64| {
            if index <= 0 {
                return Err(mlua::Error::external(
                    "mesh vertices use Lua's one-based indexing",
                ));
            }
            let vertex = this
                .with_read(|mesh, _| mesh.vertices.get(index as usize - 1).copied())
                .map_err(mlua::Error::external)?
                .ok_or_else(|| mlua::Error::external("mesh vertex index out of bounds"))?;
            mesh_vertex_to_table(lua, vertex)
        });
        methods.add_method(
            "setVertex",
            |_lua, this, (index, value, normals): (i64, Table, Option<bool>)| {
                if index <= 0 {
                    return Err(mlua::Error::external(
                        "mesh vertices use Lua's one-based indexing",
                    ));
                }
                let vertex = mesh_vertex_from_table(&value)?;
                this.set_vertex(index as usize - 1, vertex, normals.unwrap_or(false))
                    .map_err(mlua::Error::external)
            },
        );
        methods.add_method(
            "setPosition",
            |_lua, this, (index, x, y, z, normals): (i64, f32, f32, f32, Option<bool>)| {
                if index <= 0 || ![x, y, z].iter().all(|value| value.is_finite()) {
                    return Err(mlua::Error::external(
                        "setPosition expects a positive index and finite coordinates",
                    ));
                }
                let existing = this
                    .with_read(|mesh, _| mesh.vertices.get(index as usize - 1).copied())
                    .map_err(mlua::Error::external)?
                    .ok_or_else(|| mlua::Error::external("mesh vertex index out of bounds"))?;
                this.set_vertex(
                    index as usize - 1,
                    Vertex {
                        position: [x, y, z],
                        ..existing
                    },
                    normals.unwrap_or(true),
                )
                .map_err(mlua::Error::external)
            },
        );
        methods.add_method("getIndex", |_lua, this, index: i64| {
            if index <= 0 {
                return Err(mlua::Error::external(
                    "mesh indices use Lua's one-based indexing",
                ));
            }
            this.with_read(|mesh, _| mesh.indices.get(index as usize - 1).copied())
                .map_err(mlua::Error::external)?
                .map(|value| value as u64 + 1)
                .ok_or_else(|| mlua::Error::external("mesh index out of bounds"))
        });
        methods.add_method("setIndex", |_lua, this, (index, vertex): (i64, i64)| {
            if index <= 0 || vertex <= 0 {
                return Err(mlua::Error::external(
                    "mesh indices use Lua's one-based indexing",
                ));
            }
            let destination = index as usize - 1;
            let vertex = u32::try_from(vertex - 1)
                .map_err(|_| mlua::Error::external("mesh vertex index exceeds u32"))?;
            this.mutate_recomputing_normals(move |mesh| {
                let index = mesh.indices.get_mut(destination).ok_or_else(|| {
                    crate::mesh::MeshError::InvalidData("mesh index is out of bounds".to_string())
                })?;
                *index = vertex;
                Ok(())
            })
            .map_err(mlua::Error::external)
        });
        methods.add_method(
            "replaceGeometry",
            |_lua, this, (vertices, indices): (Table, Option<Table>)| {
                let vertices = mesh_vertices_from_table(vertices)?;
                let indices = mesh_indices_from_table(indices, vertices.len())?;
                this.replace_geometry(vertices, indices)
                    .map_err(mlua::Error::external)
            },
        );
        methods.add_method("recomputeNormals", |_lua, this, ()| {
            this.recompute_normals().map_err(mlua::Error::external)
        });
        methods.add_method("materialCount", |_lua, this, ()| {
            this.with_read(|mesh, _| mesh.materials.len() as u64)
                .map_err(mlua::Error::external)
        });
        methods.add_method("getMaterial", |lua, this, index: i64| {
            if index <= 0 {
                return Err(mlua::Error::external(
                    "mesh materials use Lua's one-based indexing",
                ));
            }
            let material = this
                .with_read(|mesh, _| mesh.materials.get(index as usize - 1).cloned())
                .map_err(mlua::Error::external)?
                .ok_or_else(|| mlua::Error::external("mesh material index out of bounds"))?;
            material_to_table(lua, &material)
        });
        methods.add_method(
            "setMaterialTexture",
            |_lua, this, (index, slot, source, tex_coord): (i64, String, Value, Option<u32>)| {
                if index <= 0 {
                    return Err(mlua::Error::external(
                        "mesh materials use Lua's one-based indexing",
                    ));
                }
                let index = index as usize - 1;
                let slot = slot.trim().to_ascii_lowercase().replace(['-', ' '], "_");
                let binding = material_texture_binding(source, tex_coord.unwrap_or(0))?;
                this.mutate_metadata(move |mesh| {
                    let material = ensure_mesh_material(mesh, index);
                    set_material_texture_slot(material, &slot, binding)
                })
                .map_err(mlua::Error::external)
            },
        );
        methods.add_method(
            "setMaterialColor",
            |_lua, this, (index, color): (i64, Table)| {
                if index <= 0 {
                    return Err(mlua::Error::external(
                        "mesh materials use Lua's one-based indexing",
                    ));
                }
                let index = index as usize - 1;
                let color = color4_table_to_color(color)?;
                this.mutate_metadata(move |mesh| {
                    ensure_mesh_material(mesh, index).base_color = [
                        color.r as f32 / 255.0,
                        color.g as f32 / 255.0,
                        color.b as f32 / 255.0,
                        color.a as f32 / 255.0,
                    ];
                    Ok(())
                })
                .map_err(mlua::Error::external)
            },
        );
        methods.add_method(
            "setMaterialPbr",
            |_lua, this, (index, metallic, roughness): (i64, f32, f32)| {
                if index <= 0 {
                    return Err(mlua::Error::external(
                        "mesh materials use Lua's one-based indexing",
                    ));
                }
                if !metallic.is_finite()
                    || !roughness.is_finite()
                    || !(0.0..=1.0).contains(&metallic)
                    || !(0.0..=1.0).contains(&roughness)
                {
                    return Err(mlua::Error::external(
                        "setMaterialPbr expects metallic and roughness in 0..1",
                    ));
                }
                let index = index as usize - 1;
                this.mutate_metadata(move |mesh| {
                    let material = ensure_mesh_material(mesh, index);
                    material.metallic = metallic;
                    material.roughness = roughness;
                    Ok(())
                })
                .map_err(mlua::Error::external)
            },
        );
        methods.add_method(
            "setMaterialEmissive",
            |_lua, this, (index, color): (i64, Table)| {
                if index <= 0 {
                    return Err(mlua::Error::external(
                        "mesh materials use Lua's one-based indexing",
                    ));
                }
                let index = index as usize - 1;
                let color = color4_table_to_color(color)?;
                this.mutate_metadata(move |mesh| {
                    ensure_mesh_material(mesh, index).emissive = [
                        color.r as f32 / 255.0,
                        color.g as f32 / 255.0,
                        color.b as f32 / 255.0,
                    ];
                    Ok(())
                })
                .map_err(mlua::Error::external)
            },
        );
        methods.add_method(
            "setMaterialAlpha",
            |_lua, this, (index, mode, cutoff): (i64, String, Option<f32>)| {
                if index <= 0 {
                    return Err(mlua::Error::external(
                        "mesh materials use Lua's one-based indexing",
                    ));
                }
                let alpha_mode = match mode.trim().to_ascii_lowercase().as_str() {
                    "opaque" => crate::mesh::AlphaMode::Opaque,
                    "mask" | "cutout" => crate::mesh::AlphaMode::Mask,
                    "blend" | "transparent" => crate::mesh::AlphaMode::Blend,
                    _ => {
                        return Err(mlua::Error::external(
                            "material alpha mode must be opaque, mask, or blend",
                        ));
                    }
                };
                let cutoff = cutoff.unwrap_or(0.5);
                if !cutoff.is_finite() || !(0.0..=1.0).contains(&cutoff) {
                    return Err(mlua::Error::external(
                        "material alpha cutoff must be in 0..1",
                    ));
                }
                let index = index as usize - 1;
                this.mutate_metadata(move |mesh| {
                    let material = ensure_mesh_material(mesh, index);
                    material.alpha_mode = alpha_mode;
                    material.alpha_cutoff = cutoff;
                    Ok(())
                })
                .map_err(mlua::Error::external)
            },
        );
        methods.add_method(
            "setMaterialDoubleSided",
            |_lua, this, (index, enabled): (i64, bool)| {
                if index <= 0 {
                    return Err(mlua::Error::external(
                        "mesh materials use Lua's one-based indexing",
                    ));
                }
                let index = index as usize - 1;
                this.mutate_metadata(move |mesh| {
                    ensure_mesh_material(mesh, index).double_sided = enabled;
                    Ok(())
                })
                .map_err(mlua::Error::external)
            },
        );
        // mesh:displace(heightmap: Image | path | (u, v) -> number, strength, midlevel?)
        methods.add_method(
            "displace",
            |lua, this, (source, strength, midlevel): (Value, f32, Option<f32>)| {
                let midlevel = midlevel.unwrap_or(0.0);
                let revision = match height_source_from_value(lua, source)? {
                    ScriptHeightSource::Field(field) => {
                        this.displace(|_, u, v| field.sample(u, v), strength, midlevel)
                    }
                    ScriptHeightSource::Function(function) => {
                        // Sample before taking the mesh lock so the callback may
                        // freely read this mesh.
                        let uvs = this
                            .with_read(|mesh, _| {
                                mesh.vertices
                                    .iter()
                                    .map(|vertex| vertex.uv)
                                    .collect::<Vec<_>>()
                            })
                            .map_err(mlua::Error::external)?;
                        let samples = uvs
                            .into_iter()
                            .map(|[u, v]| function.call::<f32>((u, v)))
                            .collect::<mlua::Result<Vec<_>>>()?;
                        this.displace(
                            |index, _, _| samples.get(index).copied().unwrap_or(f32::NAN),
                            strength,
                            midlevel,
                        )
                    }
                };
                revision.map_err(mlua::Error::external)
            },
        );
        methods.add_method("cloneDetached", |lua, this, ()| {
            lua.create_userdata(this.detached_clone().map_err(mlua::Error::external)?)
        });
        methods.add_method("animationNames", |lua, this, ()| {
            let output = lua.create_table()?;
            for name in this.animation_names().map_err(mlua::Error::external)? {
                output.push(name)?;
            }
            Ok(output)
        });
        methods.add_method("animationDuration", |_lua, this, name: String| {
            this.animation_duration(&name)
                .map_err(mlua::Error::external)
        });
        methods.add_method(
            "sampleAnimation",
            |_lua, this, (name, time, looped): (String, f32, Option<bool>)| {
                this.sample_animation(&name, time, looped.unwrap_or(false))
                    .map_err(mlua::Error::external)
            },
        );
        methods.add_method(
            "playAnimation",
            |_lua, this, (name, looped, speed): (String, Option<bool>, Option<f32>)| {
                this.play_animation(&name, looped.unwrap_or(true), speed.unwrap_or(1.0))
                    .map_err(mlua::Error::external)
            },
        );
        methods.add_method(
            "crossFadeAnimation",
            |_lua,
             this,
             (name, duration, looped, speed): (String, f32, Option<bool>, Option<f32>)| {
                this.cross_fade_animation(
                    &name,
                    looped.unwrap_or(true),
                    speed.unwrap_or(1.0),
                    duration,
                )
                .map_err(mlua::Error::external)
            },
        );
        methods.add_method("animationBlendWeight", |_lua, this, ()| {
            this.animation_blend_weight().map_err(mlua::Error::external)
        });
        methods.add_method("updateAnimation", |_lua, this, delta: f32| {
            this.advance_animation(delta).map_err(mlua::Error::external)
        });
        methods.add_method("pauseAnimation", |_lua, this, paused: Option<bool>| {
            this.set_animation_paused(paused.unwrap_or(true))
                .map_err(mlua::Error::external)
        });
        methods.add_method("stopAnimation", |_lua, this, ()| {
            this.stop_animation().map_err(mlua::Error::external)
        });
        methods.add_method("jointCount", |_lua, this, ()| {
            this.with_read(|mesh, _| {
                mesh.armature
                    .as_ref()
                    .map(|armature| armature.joints.len() as u64)
                    .unwrap_or(0)
            })
            .map_err(mlua::Error::external)
        });
    }
}

enum ScriptHeightSource {
    Field(crate::mesh::HeightField),
    Function(mlua::Function),
}

/// Accept an Image handle, an image path, or a `(u, v) -> number` function.
fn height_source_from_value(lua: &Lua, value: Value) -> mlua::Result<ScriptHeightSource> {
    let image = match value {
        Value::Function(function) => return Ok(ScriptHeightSource::Function(function)),
        Value::UserData(userdata) => userdata.borrow::<ImageHandle>()?.clone(),
        Value::String(path) => {
            let assets: Table = lua.globals().get("assets")?;
            let userdata: AnyUserData = assets.get::<mlua::Function>("loadImage")?.call(path)?;
            userdata.borrow::<ImageHandle>()?.clone()
        }
        other => {
            return Err(mlua::Error::external(format!(
                "heightmap must be an Image, an image path, or a function(u, v), got {}",
                other.type_name()
            )));
        }
    };
    let field = image
        .with_image(crate::mesh::HeightField::from_rgba)?
        .map_err(mlua::Error::external)?;
    Ok(ScriptHeightSource::Field(field))
}

/// Options for `assets.terrainMesh`. Without a `heightmap`, heights come from
/// seeded fractal noise.
pub(crate) fn terrain_options_from_table(
    lua: &Lua,
    table: Option<Table>,
) -> mlua::Result<crate::mesh::TerrainOptions> {
    use crate::mesh::{TerrainNoise, TerrainOptions, TerrainSource};
    let table = match table {
        Some(table) => table,
        None => lua.create_table()?,
    };
    let size = table.get::<Option<f32>>("size")?.unwrap_or(64.0);
    let resolution = table.get::<Option<u32>>("resolution")?.unwrap_or(128);
    let defaults = TerrainNoise::default();
    let source = match table.get::<Value>("heightmap")? {
        Value::Nil => TerrainSource::Noise(TerrainNoise {
            seed: table.get::<Option<u32>>("seed")?.unwrap_or(defaults.seed),
            frequency: table
                .get::<Option<f32>>("frequency")?
                .unwrap_or(defaults.frequency),
            octaves: table
                .get::<Option<u32>>("octaves")?
                .unwrap_or(defaults.octaves),
            persistence: table
                .get::<Option<f32>>("persistence")?
                .unwrap_or(defaults.persistence),
            lacunarity: table
                .get::<Option<f32>>("lacunarity")?
                .unwrap_or(defaults.lacunarity),
        }),
        value => match height_source_from_value(lua, value)? {
            ScriptHeightSource::Field(field) => TerrainSource::Heightmap(field),
            ScriptHeightSource::Function(_) => {
                return Err(mlua::Error::external(
                    "terrainMesh heightmap must be an Image or path; use mesh:displace(function) for custom heights",
                ));
            }
        },
    };
    Ok(TerrainOptions {
        width: table
            .get::<Option<f32>>("width")?
            .or(table.get::<Option<f32>>("size_x")?)
            .unwrap_or(size),
        depth: table
            .get::<Option<f32>>("depth")?
            .or(table.get::<Option<f32>>("size_z")?)
            .unwrap_or(size),
        resolution_x: table
            .get::<Option<u32>>("resolution_x")?
            .unwrap_or(resolution),
        resolution_z: table
            .get::<Option<u32>>("resolution_z")?
            .unwrap_or(resolution),
        height: table.get::<Option<f32>>("height")?.unwrap_or(8.0),
        midlevel: table.get::<Option<f32>>("midlevel")?.unwrap_or(0.0),
        source,
    })
}

fn primitive_options_from_table(table: Option<Table>) -> mlua::Result<PrimitiveOptions> {
    let Some(table) = table else {
        return Ok(PrimitiveOptions::default());
    };
    let mut options = PrimitiveOptions::default();
    let uniform_size = table.get::<Option<f32>>("size")?;
    if let Some(size) = uniform_size {
        options.size = [size; 3];
    }
    options.size[0] = table
        .get::<Option<f32>>("width")?
        .or(table.get::<Option<f32>>("size_x")?)
        .unwrap_or(options.size[0]);
    options.size[1] = table
        .get::<Option<f32>>("height")?
        .or(table.get::<Option<f32>>("size_y")?)
        .unwrap_or(options.size[1]);
    options.size[2] = table
        .get::<Option<f32>>("depth")?
        .or(table.get::<Option<f32>>("length")?)
        .or(table.get::<Option<f32>>("size_z")?)
        .unwrap_or(options.size[2]);
    options.radius = table
        .get::<Option<f32>>("radius")?
        .unwrap_or(options.radius);
    options.height = table
        .get::<Option<f32>>("height")?
        .unwrap_or(options.height);
    options.segments = table
        .get::<Option<u32>>("segments")?
        .or(table.get::<Option<u32>>("segments_x")?)
        .unwrap_or(options.segments);
    options.rings = table
        .get::<Option<u32>>("rings")?
        .or(table.get::<Option<u32>>("segments_z")?)
        .unwrap_or(options.rings);
    Ok(options)
}

impl AssetManager {
    #[cfg(test)]
    pub(crate) fn new(env_root: PathBuf) -> Self {
        Self::with_data_root(env_root.clone(), env_root)
    }

    pub(crate) fn with_data_root(resource_root: PathBuf, data_root: PathBuf) -> Self {
        Self {
            resource_root,
            data_root,
            images: HashMap::new(),
            encoded_images: HashMap::new(),
            sounds: HashMap::new(),
            meshes: HashMap::new(),
            materials: HashMap::new(),
            physics_materials: HashMap::new(),
        }
    }

    fn resolve_path(&self, user_path: &str) -> PathBuf {
        let path = PathBuf::from(user_path);
        if path.is_absolute() {
            return normalize_path(&path);
        }

        // A bare path such as `sfx/jump.mp3` is looked up under `assets/` first,
        // then relative to the project root itself, so assets stored outside the
        // `assets/` directory (the editor records project-relative paths) still
        // resolve. Paths that are already explicitly project-relative skip the
        // `assets/` lookup.
        let project_relative = user_path.starts_with("./")
            || user_path.starts_with("../")
            || user_path.starts_with("assets/")
            || user_path.starts_with("assets\\");
        let mut candidates: Vec<PathBuf> = Vec::with_capacity(4);
        for root in [&self.data_root, &self.resource_root] {
            if project_relative {
                candidates.push(root.join(&path));
            } else {
                candidates.push(root.join("assets").join(&path));
                candidates.push(root.join(&path));
            }
        }

        for candidate in &candidates {
            if candidate.exists() {
                return normalize_path(candidate);
            }
        }

        // Nothing on disk: report the canonical `assets/` location under the
        // resource root so the error names where the asset was expected.
        let fallback = if project_relative {
            self.resource_root.join(&path)
        } else {
            self.resource_root.join("assets").join(&path)
        };
        normalize_path(&fallback)
    }

    fn canonical_for_cache(path: &Path) -> PathBuf {
        std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    }

    pub(crate) fn load_image(&mut self, user_path: &str) -> mlua::Result<ImageHandle> {
        if has_explicit_base64_prefix(user_path) {
            return self.load_base64_image(user_path);
        }
        let resolved = self.resolve_path(user_path);
        if !resolved.exists() {
            if let Some((cache_key, bytes)) =
                decode_base64_png(user_path).map_err(mlua::Error::external)?
            {
                return self.load_decoded_png(cache_key, bytes);
            }
        }
        let cache_key = Self::canonical_for_cache(&resolved);
        if let Some(existing) = self.images.get(&cache_key).and_then(Weak::upgrade) {
            let unloaded = existing
                .lock()
                .map_err(|_| mlua::Error::external("image lock poisoned"))?
                .unloaded;
            if !unloaded {
                return Ok(ImageHandle(existing));
            }
        }

        let mut asset = ImageAsset::new(RgbaImage::new(0, 0), Some(self.data_root.clone()));
        if crate::hdri::is_hdr_file(&resolved) {
            let hdr = crate::hdri::load(&resolved)
                .map_err(|error| asset_decode_error("image", &resolved, error))?;
            asset.hdr = Some(hdr);
        } else {
            let bytes = std::fs::read(&resolved)
                .map_err(|error| asset_io_error("read image", &resolved, error))?;
            let image = image::load_from_memory(&bytes)
                .map_err(|error| asset_decode_error("image", &resolved, error))?;
            asset.image = Arc::new(image.to_rgba8());
        }
        let handle = Arc::new(Mutex::new(asset));
        self.images.insert(cache_key, Arc::downgrade(&handle));
        Ok(ImageHandle(handle))
    }

    pub(crate) fn load_base64_image(&mut self, encoded: &str) -> mlua::Result<ImageHandle> {
        let explicitly_encoded;
        let encoded = if has_explicit_base64_prefix(encoded) {
            encoded
        } else {
            explicitly_encoded = format!("base64:{encoded}");
            &explicitly_encoded
        };
        let Some((cache_key, bytes)) = decode_base64_png(encoded).map_err(mlua::Error::external)?
        else {
            return Err(mlua::Error::external(
                "expected a base64-encoded PNG or data:image/png;base64 URI",
            ));
        };
        self.load_decoded_png(cache_key, bytes)
    }

    pub(crate) fn load_mesh(&mut self, user_path: &str) -> mlua::Result<MeshHandle> {
        let resolved = self.resolve_path(user_path);
        let cache_key = Self::canonical_for_cache(&resolved);
        if let Some(mesh) = self.meshes.get(&cache_key) {
            return Ok(mesh.clone());
        }
        let mesh = crate::mesh::import_from_path(&resolved).map_err(|error| {
            mlua::Error::external(format!(
                "failed to import mesh '{}' (resolved to '{}'): {error}",
                user_path,
                resolved.display()
            ))
        })?;
        self.meshes.insert(cache_key, mesh.clone());
        Ok(mesh)
    }

    fn texture_from_material_file(
        &mut self,
        texture: Option<MaterialTextureFile>,
        material_directory: &Path,
    ) -> mlua::Result<Option<TextureBinding>> {
        let Some(texture) = texture else {
            return Ok(None);
        };
        if texture.source.trim().is_empty() {
            return Err(mlua::Error::external(
                "material texture source must not be empty",
            ));
        }
        let load_path = if has_explicit_base64_prefix(&texture.source)
            || Path::new(&texture.source).is_absolute()
        {
            texture.source.clone()
        } else {
            material_directory
                .join(&texture.source)
                .to_string_lossy()
                .into_owned()
        };
        let image = self.load_image(&load_path)?;
        Ok(Some(TextureBinding {
            source: texture.source,
            tex_coord: texture.tex_coord,
            image: Some(image),
        }))
    }

    pub(crate) fn load_material(&mut self, user_path: &str) -> mlua::Result<MaterialHandle> {
        if user_path
            .trim()
            .eq_ignore_ascii_case(MeshMaterial::BUILTIN_GRID_PATH)
        {
            let key = PathBuf::from(MeshMaterial::BUILTIN_GRID_PATH);
            if let Some(material) = self.materials.get(&key) {
                return Ok(material.clone());
            }
            let handle =
                MaterialHandle::new(MeshMaterial::builtin_grid()).map_err(mlua::Error::external)?;
            self.materials.insert(key, handle.clone());
            return Ok(handle);
        }
        let resolved = self.resolve_path(user_path);
        let cache_key = Self::canonical_for_cache(&resolved);
        if let Some(material) = self.materials.get(&cache_key) {
            return Ok(material.clone());
        }
        let bytes = std::fs::read(&resolved)
            .map_err(|error| asset_io_error("read material", &resolved, error))?;
        let file: Material3DFile = serde_json::from_slice(&bytes).map_err(|error| {
            mlua::Error::external(format!(
                "failed to decode material '{}': {error}",
                resolved.display()
            ))
        })?;
        let handle = self.material_from_file(file, &resolved)?;
        self.materials.insert(cache_key, handle.clone());
        Ok(handle)
    }

    /// Build a reusable material through the exact runtime validation and
    /// texture-resolution path without requiring the source file to be saved.
    /// The editor material inspector uses this for an unsaved live preview.
    pub(crate) fn material_from_file(
        &mut self,
        file: Material3DFile,
        resolved_path: &Path,
    ) -> mlua::Result<MaterialHandle> {
        if file.version != 1 {
            return Err(mlua::Error::external(format!(
                "unsupported material version {}; expected 1",
                file.version
            )));
        }
        let alpha_mode = match file.alpha_mode.trim().to_ascii_lowercase().as_str() {
            "opaque" => crate::mesh::AlphaMode::Opaque,
            "mask" => crate::mesh::AlphaMode::Mask,
            "blend" => crate::mesh::AlphaMode::Blend,
            _ => {
                return Err(mlua::Error::external(
                    "material alpha_mode must be opaque, mask, or blend",
                ));
            }
        };
        let directory = resolved_path.parent().unwrap_or_else(|| Path::new("."));
        let material = MeshMaterial {
            name: file.name,
            base_color: file.base_color,
            metallic: file.metallic,
            roughness: file.roughness,
            emissive: file.emissive,
            base_color_texture: self
                .texture_from_material_file(file.base_color_texture, directory)?,
            normal_texture: self.texture_from_material_file(file.normal_texture, directory)?,
            metallic_roughness_texture: self
                .texture_from_material_file(file.metallic_roughness_texture, directory)?,
            emissive_texture: self.texture_from_material_file(file.emissive_texture, directory)?,
            alpha_mode,
            alpha_cutoff: file.alpha_cutoff,
            double_sided: file.double_sided,
            grid: file.grid,
            box_mapping: file.box_mapping,
        };
        MaterialHandle::new(material).map_err(mlua::Error::external)
    }

    pub(crate) fn save_material(
        &self,
        material: &MaterialHandle,
        user_path: &str,
    ) -> mlua::Result<PathBuf> {
        let snapshot = material.snapshot().map_err(mlua::Error::external)?;
        let texture = |binding: &Option<TextureBinding>| {
            binding.as_ref().map(|binding| MaterialTextureFile {
                source: binding.source.clone(),
                tex_coord: binding.tex_coord,
            })
        };
        for binding in [
            &snapshot.material.base_color_texture,
            &snapshot.material.normal_texture,
            &snapshot.material.metallic_roughness_texture,
            &snapshot.material.emissive_texture,
        ] {
            if binding
                .as_ref()
                .is_some_and(|binding| binding.source == "<runtime image>")
            {
                return Err(mlua::Error::external(
                    "export runtime images first, then bind their path before saving a material",
                ));
            }
        }
        let file = Material3DFile {
            version: 1,
            name: snapshot.material.name.clone(),
            base_color: snapshot.material.base_color,
            metallic: snapshot.material.metallic,
            roughness: snapshot.material.roughness,
            emissive: snapshot.material.emissive,
            alpha_mode: match snapshot.material.alpha_mode {
                crate::mesh::AlphaMode::Opaque => "opaque",
                crate::mesh::AlphaMode::Mask => "mask",
                crate::mesh::AlphaMode::Blend => "blend",
            }
            .to_string(),
            alpha_cutoff: snapshot.material.alpha_cutoff,
            double_sided: snapshot.material.double_sided,
            base_color_texture: texture(&snapshot.material.base_color_texture),
            normal_texture: texture(&snapshot.material.normal_texture),
            metallic_roughness_texture: texture(&snapshot.material.metallic_roughness_texture),
            emissive_texture: texture(&snapshot.material.emissive_texture),
            grid: snapshot.material.grid,
            box_mapping: snapshot.material.box_mapping,
        };
        let path = resolve_export_path(&self.data_root, user_path, "neomaterial")?;
        ensure_parent_dir(&path).map_err(|error| {
            asset_io_error("create export directory for material", &path, error)
        })?;
        let bytes = serde_json::to_vec_pretty(&file)
            .map_err(|error| mlua::Error::external(format!("encode material: {error}")))?;
        std::fs::write(&path, bytes)
            .map_err(|error| asset_io_error("write material", &path, error))?;
        Ok(path)
    }

    pub(crate) fn physics_material_from_file(
        &self,
        file: PhysicsMaterial3DFile,
    ) -> mlua::Result<PhysicsMaterial3DHandle> {
        if file.version != physics_material_file_version() {
            return Err(mlua::Error::external(format!(
                "unsupported PhysicsMaterial3D version {}; expected {}",
                file.version,
                physics_material_file_version()
            )));
        }
        PhysicsMaterial3DHandle::new(PhysicsMaterial3D {
            name: file.name,
            friction: file.friction,
            restitution: file.restitution,
        })
    }

    pub(crate) fn load_physics_material(
        &mut self,
        user_path: &str,
    ) -> mlua::Result<PhysicsMaterial3DHandle> {
        let resolved = self.resolve_path(user_path);
        let cache_key = Self::canonical_for_cache(&resolved);
        if let Some(material) = self.physics_materials.get(&cache_key) {
            return Ok(material.clone());
        }
        let bytes = std::fs::read(&resolved)
            .map_err(|error| asset_io_error("read physics material", &resolved, error))?;
        let file: PhysicsMaterial3DFile = serde_json::from_slice(&bytes).map_err(|error| {
            mlua::Error::external(format!(
                "failed to decode physics material '{}': {error}",
                resolved.display()
            ))
        })?;
        let handle = self.physics_material_from_file(file)?;
        self.physics_materials.insert(cache_key, handle.clone());
        Ok(handle)
    }

    pub(crate) fn save_physics_material(
        &self,
        material: &PhysicsMaterial3DHandle,
        user_path: &str,
    ) -> mlua::Result<PathBuf> {
        let (_, material) = material.snapshot()?;
        let file = PhysicsMaterial3DFile {
            version: physics_material_file_version(),
            name: material.name,
            friction: material.friction,
            restitution: material.restitution,
        };
        let path = resolve_export_path(&self.data_root, user_path, "neophysicsmaterial")?;
        ensure_parent_dir(&path).map_err(|error| {
            asset_io_error("create export directory for physics material", &path, error)
        })?;
        let bytes = serde_json::to_vec_pretty(&file)
            .map_err(|error| mlua::Error::external(format!("encode physics material: {error}")))?;
        std::fs::write(&path, bytes)
            .map_err(|error| asset_io_error("write physics material", &path, error))?;
        Ok(path)
    }

    pub(crate) fn new_mesh(
        &self,
        vertices: Vec<Vertex>,
        indices: Vec<u32>,
    ) -> mlua::Result<MeshHandle> {
        let index_count = u32::try_from(indices.len())
            .map_err(|_| mlua::Error::external("mesh exceeds the u32 index limit"))?;
        let submeshes = if indices.is_empty() {
            Vec::new()
        } else {
            vec![Submesh {
                name: "Mesh".to_string(),
                first_index: 0,
                index_count,
                material: None,
            }]
        };
        let mesh = MeshData::new(
            "Runtime Mesh",
            vertices,
            indices,
            submeshes,
            Vec::new(),
            true,
        )
        .map_err(mlua::Error::external)?;
        MeshHandle::new(mesh).map_err(mlua::Error::external)
    }

    fn load_decoded_png(&mut self, cache_key: String, bytes: Vec<u8>) -> mlua::Result<ImageHandle> {
        if let Some(existing) = self.encoded_images.get(&cache_key).and_then(Weak::upgrade) {
            let unloaded = existing
                .lock()
                .map_err(|_| mlua::Error::external("image lock poisoned"))?
                .unloaded;
            if !unloaded {
                return Ok(ImageHandle(existing));
            }
        }
        let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
            .map_err(|error| {
                mlua::Error::external(format!("failed to decode base64 PNG: {error}"))
            })?
            .to_rgba8();
        let handle = Arc::new(Mutex::new(ImageAsset::new(
            image,
            Some(self.data_root.clone()),
        )));
        self.encoded_images
            .insert(cache_key, Arc::downgrade(&handle));
        Ok(ImageHandle(handle))
    }

    pub(crate) fn new_image(&mut self, width: u16, height: u16, color: Color) -> ImageHandle {
        let pixel = Rgba([color.r, color.g, color.b, color.a]);
        let image = RgbaImage::from_pixel(width as u32, height as u32, pixel);
        ImageHandle(Arc::new(Mutex::new(ImageAsset::new(
            image,
            Some(self.data_root.clone()),
        ))))
    }

    fn image_from_rgba(&self, image: RgbaImage) -> ImageHandle {
        ImageHandle(Arc::new(Mutex::new(ImageAsset::new(
            image,
            Some(self.data_root.clone()),
        ))))
    }

    pub(crate) fn load_sound(&mut self, user_path: &str) -> mlua::Result<SoundHandle> {
        let resolved = self.resolve_path(user_path);
        let cache_key = Self::canonical_for_cache(&resolved);
        if let Some(existing) = self.sounds.get(&cache_key).and_then(Weak::upgrade) {
            let unloaded = existing
                .lock()
                .map_err(|_| mlua::Error::external("sound lock poisoned"))?
                .unloaded;
            if !unloaded {
                return Ok(SoundHandle(existing));
            }
        }

        let file_bytes = std::fs::read(&resolved)
            .map_err(|error| asset_io_error("read sound", &resolved, error))?;
        let extension = resolved
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        #[cfg(target_os = "emscripten")]
        let (sample_rate, channels, samples) = {
            if !matches!(
                extension.as_str(),
                "wav" | "mp3" | "ogg" | "oga" | "flac" | "aac" | "m4a" | "aiff" | "aif"
            ) {
                return Err(asset_decode_error(
                    "sound",
                    &resolved,
                    format!("unsupported browser audio format '.{extension}'"),
                ));
            }
            // The browser decodes encoded audio through WebAudio. Editable
            // sample data is intentionally absent in this target.
            (0, 0, Vec::new())
        };

        #[cfg(not(target_os = "emscripten"))]
        let (sample_rate, channels, samples) = {
            if !matches!(extension.as_str(), "wav" | "mp3" | "ogg" | "oga" | "flac") {
                return Err(asset_decode_error(
                    "sound",
                    &resolved,
                    format!(
                        "unsupported audio format '.{extension}'; supported formats are WAV, MP3, OGG/Vorbis, and FLAC"
                    ),
                ));
            }
            let decoder = AudioDecoder::new(Cursor::new(file_bytes.clone())).map_err(|error| {
                asset_decode_error(
                    if extension == "wav" {
                        "wav file"
                    } else {
                        "sound"
                    },
                    &resolved,
                    error,
                )
            })?;
            let sample_rate = decoder.sample_rate();
            let channels = decoder.channels();
            let samples = decoder.convert_samples::<f32>().collect();
            (sample_rate, channels, samples)
        };

        let handle = Arc::new(Mutex::new(SoundAsset {
            sample_rate,
            channels,
            samples,
            bytes: file_bytes,
            unloaded: false,
            export_root: Some(self.data_root.clone()),
        }));
        self.sounds.insert(cache_key, Arc::downgrade(&handle));
        Ok(SoundHandle(handle))
    }

    pub(crate) fn new_sound(
        &mut self,
        sample_rate: u32,
        channels: u16,
        samples: Vec<f32>,
    ) -> mlua::Result<SoundHandle> {
        let bytes = encode_wav_bytes(sample_rate, channels, &samples)?;
        Ok(SoundHandle(Arc::new(Mutex::new(SoundAsset {
            sample_rate,
            channels,
            samples,
            bytes,
            unloaded: false,
            export_root: Some(self.data_root.clone()),
        }))))
    }

    pub(crate) fn unload_image_path(&mut self, user_path: &str) -> bool {
        if let Ok(Some((cache_key, _))) = decode_base64_png(user_path) {
            if let Some(handle) = self
                .encoded_images
                .remove(&cache_key)
                .and_then(|weak| weak.upgrade())
            {
                ImageHandle(handle).unload();
                return true;
            }
        }
        let resolved = self.resolve_path(user_path);
        let Some(handle) = self
            .images
            .remove(&Self::canonical_for_cache(&resolved))
            .and_then(|weak| weak.upgrade())
        else {
            return false;
        };
        ImageHandle(handle).unload();
        true
    }

    pub(crate) fn unload_sound_path(&mut self, user_path: &str) -> bool {
        let resolved = self.resolve_path(user_path);
        let Some(handle) = self
            .sounds
            .remove(&Self::canonical_for_cache(&resolved))
            .and_then(|weak| weak.upgrade())
        else {
            return false;
        };
        SoundHandle(handle).unload();
        true
    }

    pub(crate) fn unload_mesh_path(&mut self, user_path: &str) -> bool {
        let resolved = self.resolve_path(user_path);
        let cache_key = Self::canonical_for_cache(&resolved);
        self.meshes.remove(&cache_key).is_some()
    }

    pub(crate) fn unload_material_path(&mut self, user_path: &str) -> bool {
        let resolved = self.resolve_path(user_path);
        self.materials
            .remove(&Self::canonical_for_cache(&resolved))
            .is_some()
    }

    pub(crate) fn unload_physics_material_path(&mut self, user_path: &str) -> bool {
        let resolved = self.resolve_path(user_path);
        self.physics_materials
            .remove(&Self::canonical_for_cache(&resolved))
            .is_some()
    }

    pub(crate) fn gc(&mut self) -> (usize, usize) {
        let before_images = self.images.len() + self.encoded_images.len();
        let before_sounds = self.sounds.len();
        self.images.retain(|_, weak| weak.strong_count() > 0);
        self.encoded_images
            .retain(|_, weak| weak.strong_count() > 0);
        self.sounds.retain(|_, weak| weak.strong_count() > 0);
        (
            before_images - self.images.len() - self.encoded_images.len(),
            before_sounds - self.sounds.len(),
        )
    }
}

pub(crate) fn add_assets_module_with_data_root(
    lua: &Lua,
    resource_root: PathBuf,
    data_root: PathBuf,
    platform: SharedPlatformState,
    render_state: SharedRenderState,
) -> mlua::Result<()> {
    let manager = Arc::new(Mutex::new(AssetManager::with_data_root(
        resource_root,
        data_root,
    )));
    let assets = lua.create_table()?;

    #[cfg(not(neolove_2d))]
    {
        let new_material = lua.create_function(|lua, options: Option<Table>| {
            let mut material = MeshMaterial::named("Material3D");
            // Runtime-authored materials default to a neutral dielectric. Imported
            // glTF materials retain the format's metallic=1 default independently.
            material.metallic = 0.0;
            if let Some(options) = options {
                material.name = options
                    .get::<Option<String>>("name")?
                    .unwrap_or_else(|| "Material3D".to_string());
                if let Some(color) = options.get::<Option<Table>>("color")? {
                    let color = color4_table_to_color(color)?;
                    material.base_color = [
                        color.r as f32 / 255.0,
                        color.g as f32 / 255.0,
                        color.b as f32 / 255.0,
                        color.a as f32 / 255.0,
                    ];
                }
                if let Some(emissive) = options.get::<Option<Table>>("emissive")? {
                    let emissive = color4_table_to_color(emissive)?;
                    material.emissive = [
                        emissive.r as f32 / 255.0,
                        emissive.g as f32 / 255.0,
                        emissive.b as f32 / 255.0,
                    ];
                }
                material.metallic = options
                    .get::<Option<f32>>("metallic")?
                    .unwrap_or(material.metallic);
                material.roughness = options
                    .get::<Option<f32>>("roughness")?
                    .unwrap_or(material.roughness);
                material.double_sided = options
                    .get::<Option<bool>>("double_sided")?
                    .unwrap_or(false);
                material.alpha_cutoff = options.get::<Option<f32>>("alpha_cutoff")?.unwrap_or(0.5);
                material.alpha_mode = match options
                    .get::<Option<String>>("alpha_mode")?
                    .unwrap_or_else(|| "opaque".to_string())
                    .trim()
                    .to_ascii_lowercase()
                    .as_str()
                {
                    "opaque" => crate::mesh::AlphaMode::Opaque,
                    "mask" | "cutout" => crate::mesh::AlphaMode::Mask,
                    "blend" | "transparent" => crate::mesh::AlphaMode::Blend,
                    _ => {
                        return Err(mlua::Error::external(
                            "Material3D alpha_mode must be opaque, mask, or blend",
                        ));
                    }
                };
                for (field, slot) in [
                    ("base_color_texture", "base_color"),
                    ("normal_texture", "normal"),
                    ("metallic_roughness_texture", "metallic_roughness"),
                    ("emissive_texture", "emissive"),
                ] {
                    let value = options.get::<Value>(field)?;
                    if !value.is_nil() {
                        let binding = material_texture_binding(value, 0)?;
                        set_material_texture_slot(&mut material, slot, binding)
                            .map_err(mlua::Error::external)?;
                    }
                }
            }
            lua.create_userdata(MaterialHandle::new(material).map_err(mlua::Error::external)?)
        })?;
        assets.set("newMaterial3D", new_material.clone())?;
        assets.set("newMaterial", new_material)?;

        let new_physics_material = lua.create_function(|lua, options: Option<Table>| {
            let options = options.unwrap_or(lua.create_table()?);
            let handle = PhysicsMaterial3DHandle::new(PhysicsMaterial3D {
                name: options
                    .get::<Option<String>>("name")?
                    .unwrap_or_else(physics_material_file_name),
                friction: options
                    .get::<Option<f32>>("friction")?
                    .unwrap_or_else(physics_material_file_friction),
                restitution: options.get::<Option<f32>>("restitution")?.unwrap_or(0.0),
            })?;
            lua.create_userdata(handle)
        })?;
        assets.set("newPhysicsMaterial3D", new_physics_material.clone())?;
        assets.set("newPhysicsMaterial", new_physics_material)?;

        {
            let manager = manager.clone();
            let load_material = lua.create_function(move |lua, path: String| {
                let handle = manager
                    .lock()
                    .map_err(|_| mlua::Error::external("asset manager lock poisoned"))?
                    .load_material(&path)?;
                lua.create_userdata(handle)
            })?;
            assets.set("loadMaterial3D", load_material.clone())?;
            assets.set("loadMaterial", load_material)?;
        }

        {
            let manager = manager.clone();
            let load_physics_material = lua.create_function(move |lua, path: String| {
                let handle = manager
                    .lock()
                    .map_err(|_| mlua::Error::external("asset manager lock poisoned"))?
                    .load_physics_material(&path)?;
                lua.create_userdata(handle)
            })?;
            assets.set("loadPhysicsMaterial3D", load_physics_material.clone())?;
            assets.set("loadPhysicsMaterial", load_physics_material)?;
        }

        {
            let manager = manager.clone();
            let save_material =
                lua.create_function(move |_lua, (material, path): (AnyUserData, String)| {
                    let material = material.borrow::<MaterialHandle>()?;
                    manager
                        .lock()
                        .map_err(|_| mlua::Error::external("asset manager lock poisoned"))?
                        .save_material(&material, &path)?;
                    Ok(())
                })?;
            assets.set("saveMaterial3D", save_material.clone())?;
            assets.set("saveMaterial", save_material)?;
        }

        {
            let manager = manager.clone();
            let save_physics_material =
                lua.create_function(move |_lua, (material, path): (AnyUserData, String)| {
                    let material = material.borrow::<PhysicsMaterial3DHandle>()?;
                    manager
                        .lock()
                        .map_err(|_| mlua::Error::external("asset manager lock poisoned"))?
                        .save_physics_material(&material, &path)?;
                    Ok(())
                })?;
            assets.set("savePhysicsMaterial3D", save_physics_material.clone())?;
            assets.set("savePhysicsMaterial", save_physics_material)?;
        }
    }

    {
        let manager = manager.clone();
        assets.set(
            "loadImage",
            lua.create_function(move |lua, path: String| {
                let handle = manager
                    .lock()
                    .map_err(|_| mlua::Error::external("asset manager lock poisoned"))?
                    .load_image(&path)?;
                lua.create_userdata(handle)
            })?,
        )?;
    }

    #[cfg(not(neolove_2d))]
    {
        let manager = manager.clone();
        let load_cubemap = lua.create_function(move |lua, paths: Table| {
            let paths = cubemap_paths_from_table(&paths)?;
            let mut manager = manager
                .lock()
                .map_err(|_| mlua::Error::external("asset manager lock poisoned"))?;
            let mut faces = Vec::with_capacity(6);
            for path in paths {
                faces.push(manager.load_image(&path)?);
            }
            drop(manager);
            let faces: [ImageHandle; 6] = faces.try_into().expect("six cubemap images were loaded");
            lua.create_userdata(CubemapHandle::new(faces)?)
        })?;
        assets.set("loadCubemap", load_cubemap.clone())?;
        assets.set("loadCubeMap", load_cubemap)?;
    }

    #[cfg(not(neolove_2d))]
    let new_cubemap = lua.create_function(|lua, faces: Table| {
        lua.create_userdata(CubemapHandle::new(cubemap_handles_from_table(&faces)?)?)
    })?;
    #[cfg(not(neolove_2d))]
    assets.set("newCubemap", new_cubemap.clone())?;
    #[cfg(not(neolove_2d))]
    assets.set("newCubeMap", new_cubemap)?;

    #[cfg(not(neolove_2d))]
    assets.set(
        "terrainMesh",
        lua.create_function(move |lua, options: Option<Table>| {
            let options = terrain_options_from_table(lua, options)?;
            let handle = crate::mesh::terrain_mesh(&options).map_err(mlua::Error::external)?;
            lua.create_userdata(handle)
        })?,
    )?;

    #[cfg(not(neolove_2d))]
    assets.set(
        "primitiveMesh",
        lua.create_function(move |lua, (kind, options): (String, Option<Table>)| {
            let options = primitive_options_from_table(options)?;
            let handle =
                crate::mesh::primitive_mesh(&kind, options).map_err(mlua::Error::external)?;
            lua.create_userdata(handle)
        })?,
    )?;

    #[cfg(not(neolove_2d))]
    assets.set(
        "booleanMesh",
        lua.create_function(
            |lua,
             (left, right, operation, options): (
                mlua::AnyUserData,
                mlua::AnyUserData,
                String,
                Option<Table>,
            )| {
                use crate::render3d::Vec3;
                let left = left.borrow::<MeshHandle>()?;
                let right = right.borrow::<MeshHandle>()?;
                let vector = |key: &str, fallback: Vec3| -> mlua::Result<Vec3> {
                    let Some(options) = &options else {
                        return Ok(fallback);
                    };
                    let Some(value) = options.get::<Option<Table>>(key)? else {
                        return Ok(fallback);
                    };
                    Ok(Vec3::new(value.get("x")?, value.get("y")?, value.get("z")?))
                };
                let operation = crate::mesh::csg::Operation::parse(&operation)
                    .map_err(mlua::Error::external)?;
                let mesh = crate::mesh::csg::boolean(
                    &left,
                    &right,
                    operation,
                    vector("position", Vec3::ZERO)?,
                    vector("rotation", Vec3::ZERO)?,
                    vector("scale", Vec3::new(1.0, 1.0, 1.0))?,
                )
                .map_err(mlua::Error::external)?;
                lua.create_userdata(mesh)
            },
        )?,
    )?;

    #[cfg(not(neolove_2d))]
    {
        let manager = manager.clone();
        assets.set(
            "loadMesh",
            lua.create_function(move |lua, path: String| {
                let handle = manager
                    .lock()
                    .map_err(|_| mlua::Error::external("asset manager lock poisoned"))?
                    .load_mesh(&path)?;
                lua.create_userdata(handle)
            })?,
        )?;
    }

    #[cfg(not(neolove_2d))]
    {
        let manager = manager.clone();
        assets.set(
            "newMesh",
            lua.create_function(move |lua, (vertices, indices): (Table, Option<Table>)| {
                let vertices = mesh_vertices_from_table(vertices)?;
                let indices = mesh_indices_from_table(indices, vertices.len())?;
                let handle = manager
                    .lock()
                    .map_err(|_| mlua::Error::external("asset manager lock poisoned"))?
                    .new_mesh(vertices, indices)?;
                lua.create_userdata(handle)
            })?,
        )?;
    }

    {
        let manager = manager.clone();
        assets.set(
            "snapPhoto",
            lua.create_function(move |lua, (x, y, x2, y2): (f32, f32, f32, f32)| {
                if ![x, y, x2, y2].iter().all(|value| value.is_finite()) {
                    return Err(mlua::Error::external(
                        "snapPhoto coordinates must be finite numbers",
                    ));
                }
                if x2 <= x || y2 <= y {
                    return Err(mlua::Error::external("snapPhoto expects x2 > x and y2 > y"));
                }

                let window = lock_platform_state(&platform).window();
                let screen_width = window.width.max(1.0).ceil() as u32;
                let screen_height = window.height.max(1.0).ceil() as u32;
                let left = x.floor().clamp(0.0, screen_width as f32) as u32;
                let top = y.floor().clamp(0.0, screen_height as f32) as u32;
                let right = x2.ceil().clamp(0.0, screen_width as f32) as u32;
                let bottom = y2.ceil().clamp(0.0, screen_height as f32) as u32;
                if right <= left || bottom <= top {
                    return Err(mlua::Error::external(
                        "snapPhoto rectangle is outside the window",
                    ));
                }

                let commands = last_frame_commands(&render_state)
                    .map_err(mlua::Error::external)?
                    .ok_or_else(|| {
                        mlua::Error::external(
                            "snapPhoto is unavailable before the first frame is rendered",
                        )
                    })?;
                let hud_start = render_state
                    .lock()
                    .map_err(|_| mlua::Error::external("render state lock poisoned"))?
                    .hud_start();
                let (scene, hud) =
                    crate::renderer::split_hud_commands(commands.as_ref(), hud_start);
                let mut renderer = SoftwareRenderer::new(screen_width, screen_height);
                renderer
                    .render_commands(&platform, scene)
                    .map_err(|error| {
                        mlua::Error::external(format!("snapPhoto failed to render frame: {error}"))
                    })?;
                // Reproduce the 2D lighting pass so captures match the screen.
                let (lighting_config, lights, occluders) =
                    crate::renderer::last_frame_lighting(&render_state)
                        .map_err(mlua::Error::external)?;
                renderer.apply_lighting_pass(&lighting_config, &lights, &occluders);
                renderer
                    .draw_2d_overlay(hud.iter())
                    .map_err(mlua::Error::external)?;

                let photo_width = right - left;
                let photo_height = bottom - top;
                let mut photo = RgbaImage::new(photo_width, photo_height);
                let source = renderer.pixels();
                let destination = photo.as_flat_samples_mut().samples;
                for row in 0..photo_height {
                    let source_start = (((top + row) * screen_width + left) * 4) as usize;
                    let source_end = source_start + photo_width as usize * 4;
                    let destination_start = (row * photo_width * 4) as usize;
                    destination[destination_start..destination_start + photo_width as usize * 4]
                        .copy_from_slice(&source[source_start..source_end]);
                }
                let handle = manager
                    .lock()
                    .map_err(|_| mlua::Error::external("asset manager lock poisoned"))?
                    .image_from_rgba(photo);
                lua.create_userdata(handle)
            })?,
        )?;
    }

    {
        let manager = manager.clone();
        assets.set(
            "loadImageBase64",
            lua.create_function(move |lua, encoded: String| {
                let handle = manager
                    .lock()
                    .map_err(|_| mlua::Error::external("asset manager lock poisoned"))?
                    .load_base64_image(&encoded)?;
                lua.create_userdata(handle)
            })?,
        )?;
    }

    {
        let manager = manager.clone();
        assets.set(
            "newImage",
            lua.create_function(move |lua, (w, h, color): (u32, u32, Option<Table>)| {
                let color = match color {
                    Some(table) => color4_table_to_color(table)?,
                    None => Color::WHITE,
                };
                let handle = manager
                    .lock()
                    .map_err(|_| mlua::Error::external("asset manager lock poisoned"))?
                    .new_image(
                        w.min(u16::MAX as u32) as u16,
                        h.min(u16::MAX as u32) as u16,
                        color,
                    );
                lua.create_userdata(handle)
            })?,
        )?;
    }

    {
        let manager = manager.clone();
        assets.set(
            "loadSound",
            lua.create_function(move |lua, path: String| {
                let handle = manager
                    .lock()
                    .map_err(|_| mlua::Error::external("asset manager lock poisoned"))?
                    .load_sound(&path)?;
                lua.create_userdata(handle)
            })?,
        )?;
    }

    {
        let manager = manager.clone();
        assets.set(
            "newSound",
            lua.create_function(
                move |lua, (sample_rate, channels, len, fill): (u32, u16, u32, Option<f32>)| {
                    let fill = fill.unwrap_or(0.0).clamp(-1.0, 1.0);
                    let mut samples = vec![fill; len as usize];
                    if channels > 0 && !samples.len().is_multiple_of(channels as usize) {
                        let remainder = samples.len() % channels as usize;
                        samples.extend(std::iter::repeat_n(fill, channels as usize - remainder));
                    }
                    let handle = manager
                        .lock()
                        .map_err(|_| mlua::Error::external("asset manager lock poisoned"))?
                        .new_sound(sample_rate, channels, samples)?;
                    lua.create_userdata(handle)
                },
            )?,
        )?;
    }

    {
        let manager = manager.clone();
        assets.set(
            "unloadImage",
            lua.create_function(move |_lua, value: Value| match value {
                Value::String(path) => {
                    let path = path.to_str()?.to_string();
                    let mut manager = manager
                        .lock()
                        .map_err(|_| mlua::Error::external("asset manager lock poisoned"))?;
                    Ok(manager.unload_image_path(path.as_str()))
                }
                Value::UserData(user_data) => {
                    if let Ok(handle) = user_data.borrow::<ImageHandle>() {
                        handle.unload();
                        Ok(true)
                    } else {
                        Ok(false)
                    }
                }
                _ => Ok(false),
            })?,
        )?;
    }

    {
        let manager = manager.clone();
        assets.set(
            "unloadSound",
            lua.create_function(move |_lua, value: Value| match value {
                Value::String(path) => {
                    let path = path.to_str()?.to_string();
                    let mut manager = manager
                        .lock()
                        .map_err(|_| mlua::Error::external("asset manager lock poisoned"))?;
                    Ok(manager.unload_sound_path(path.as_str()))
                }
                Value::UserData(user_data) => {
                    if let Ok(handle) = user_data.borrow::<SoundHandle>() {
                        handle.unload();
                        Ok(true)
                    } else {
                        Ok(false)
                    }
                }
                _ => Ok(false),
            })?,
        )?;
    }

    {
        let manager = manager.clone();
        assets.set(
            "unloadMesh",
            lua.create_function(move |_lua, path: String| {
                Ok(manager
                    .lock()
                    .map_err(|_| mlua::Error::external("asset manager lock poisoned"))?
                    .unload_mesh_path(&path))
            })?,
        )?;
    }

    {
        let manager = manager.clone();
        assets.set(
            "unloadMaterial3D",
            lua.create_function(move |_lua, path: String| {
                Ok(manager
                    .lock()
                    .map_err(|_| mlua::Error::external("asset manager lock poisoned"))?
                    .unload_material_path(&path))
            })?,
        )?;
    }

    {
        let manager = manager.clone();
        let unload_physics_material = lua.create_function(move |_lua, path: String| {
            Ok(manager
                .lock()
                .map_err(|_| mlua::Error::external("asset manager lock poisoned"))?
                .unload_physics_material_path(&path))
        })?;
        assets.set("unloadPhysicsMaterial3D", unload_physics_material.clone())?;
        assets.set("unloadPhysicsMaterial", unload_physics_material)?;
    }

    {
        let manager = manager.clone();
        assets.set(
            "gc",
            lua.create_function(move |_lua, ()| {
                let (images, sounds) = manager
                    .lock()
                    .map_err(|_| mlua::Error::external("asset manager lock poisoned"))?
                    .gc();
                Ok((images as u32, sounds as u32))
            })?,
        )?;
    }

    lua.globals().set("assets", assets)?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root(name: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!("neolove_{name}_{unique}"))
    }

    fn encoded_test_png() -> String {
        let mut image = RgbaImage::new(2, 1);
        image.put_pixel(0, 0, Rgba([255, 0, 0, 255]));
        image.put_pixel(1, 0, Rgba([0, 255, 0, 128]));
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut Cursor::new(&mut bytes), image::ImageOutputFormat::Png)
            .expect("encode test png");
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    #[test]
    fn image_snapshots_share_pixels_and_preserve_live_mutation_revisions() -> mlua::Result<()> {
        let handle =
            ImageHandle::from_rgba_image(RgbaImage::from_pixel(2, 1, Rgba([10, 20, 30, 255])));
        let (identity, revision, first_pixels) = handle.snapshot()?.into_parts();
        let (same_identity, same_revision, second_pixels) = handle.snapshot()?.into_parts();
        assert_eq!(same_identity, identity);
        assert_eq!(same_revision, revision);
        assert!(
            Arc::ptr_eq(&first_pixels, &second_pixels),
            "unchanged snapshots should share their pixel allocation"
        );

        handle.with_image_mut(|image| {
            image.put_pixel(0, 0, Rgba([200, 100, 50, 255]));
        })?;
        let (edited_identity, edited_revision, edited_pixels) = handle.snapshot()?.into_parts();
        assert_eq!(edited_identity, identity);
        assert_eq!(edited_revision, revision.wrapping_add(1));
        assert!(!Arc::ptr_eq(&first_pixels, &edited_pixels));
        assert_eq!(first_pixels.get_pixel(0, 0).0, [10, 20, 30, 255]);
        assert_eq!(edited_pixels.get_pixel(0, 0).0, [200, 100, 50, 255]);
        Ok(())
    }

    #[test]
    fn hdr_images_keep_their_light_until_edited() -> mlua::Result<()> {
        let root = std::env::temp_dir().join(format!("neolove-hdr-{}", std::process::id()));
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let sky = crate::hdri::tests::radiance(16, 8, |x, _| [x as f32, 0.25, 0.0]);
        std::fs::write(root.join("sky.hdr"), &sky).map_err(mlua::Error::external)?;
        std::fs::write(root.join("cut.hdr"), &sky[..200]).map_err(mlua::Error::external)?;
        let lua = Lua::new();
        add_assets_module_with_data_root(
            &lua,
            root.clone(),
            root.clone(),
            crate::platform::new_shared_platform_state(),
            crate::renderer::new_shared_render_state(),
        )?;
        let load = |code: &str| lua.load(code).eval::<AnyUserData>();
        let image = load(r#"return assets.loadImage("sky.hdr")"#)?;
        let image = image.borrow::<ImageHandle>()?;
        assert_eq!(image.dimensions()?, (16, 8));
        let hdr = image.hdr().expect("light");
        assert!(hdr.level(0).sample([0.9, 0.5])[0] > 10.0);
        // The same file is decoded once.
        let again = load(r#"return assets.loadImage("sky.hdr")"#)?;
        let again = again.borrow::<ImageHandle>()?.hdr().expect("light");
        assert!(Arc::ptr_eq(&hdr, &again));

        assert_eq!(image.sample_rgba(9, 3)?, [255, 136, 0, 255]);
        assert!(image.hdr().is_some(), "looking changes nothing");
        let revision = image.revision()?;
        lua.load(r#"assets.loadImage("sky.hdr"):setPixel(0, 0, 1, 2, 3)"#)
            .exec()?;
        assert!(
            image.hdr().is_none(),
            "an edited image has only display colours"
        );
        assert_eq!(image.revision()?, revision + 1);
        assert_eq!(image.sample_rgba(0, 0)?, [1, 2, 3, 255]);
        assert_eq!(image.sample_rgba(9, 3)?, [255, 136, 0, 255]);

        let error = load(r#"return assets.loadImage("cut.hdr")"#).expect_err("cut off");
        assert!(error.to_string().contains("ends too early"), "{error}");
        std::fs::remove_dir_all(&root).map_err(mlua::Error::external)?;
        Ok(())
    }

    /// An image with the light of a Radiance file, for tests of other modules.
    pub(crate) fn hdr_image(file: &[u8]) -> ImageHandle {
        let root = std::env::temp_dir().join(format!("neolove-hdr-image-{}", next_image_id()));
        std::fs::create_dir_all(&root).expect("folder");
        std::fs::write(root.join("sky.hdr"), file).expect("write");
        let image = AssetManager::new(root.clone()).load_image("sky.hdr");
        std::fs::remove_dir_all(&root).expect("clean up");
        image.expect("sky")
    }

    #[test]
    fn cubemap_validates_faces_and_tracks_live_image_revisions() -> mlua::Result<()> {
        let faces = std::array::from_fn(|index| {
            ImageHandle::from_rgba_image(RgbaImage::from_pixel(
                2,
                2,
                Rgba([index as u8 * 30, 10, 20, 255]),
            ))
        });
        let edited_face = faces[4].clone();
        let cubemap = CubemapHandle::new(faces)?;
        let first = cubemap.snapshot()?;
        assert_eq!(first.size, 2);
        assert_eq!(first.faces[4].get_pixel(0, 0).0, [120, 10, 20, 255]);
        edited_face.with_image_mut(|image| {
            image.put_pixel(0, 0, Rgba([255, 128, 64, 255]));
        })?;
        let second = cubemap.snapshot()?;
        assert_eq!(second.identities, first.identities);
        assert_eq!(second.revisions[4], first.revisions[4].wrapping_add(1));
        assert_eq!(second.faces[4].get_pixel(0, 0).0, [255, 128, 64, 255]);

        let mismatched = std::array::from_fn(|index| {
            ImageHandle::from_rgba_image(RgbaImage::new(if index == 5 { 4 } else { 2 }, 2))
        });
        let error = CubemapHandle::new(mismatched).expect_err("mismatched face must fail");
        assert!(error.to_string().contains("negative_z"));
        Ok(())
    }

    #[test]
    fn load_image_accepts_raw_and_data_uri_base64_png() -> mlua::Result<()> {
        let root = temp_root("asset_base64_png");
        let mut manager = AssetManager::new(root);
        let encoded = encoded_test_png();

        let raw = manager.load_image(&encoded)?;
        assert_eq!(raw.dimensions()?, (2, 1));
        assert_eq!(raw.sample_rgba(0, 0)?, [255, 0, 0, 255]);
        assert_eq!(raw.sample_rgba(1, 0)?, [0, 255, 0, 128]);

        let uri = manager.load_image(&format!("data:image/png;base64,{encoded}"))?;
        assert!(
            Arc::ptr_eq(&raw.0, &uri.0),
            "equivalent encodings should share the cache"
        );
        Ok(())
    }

    #[test]
    fn explicit_base64_image_rejects_non_png_data() {
        let root = temp_root("asset_base64_not_png");
        let mut manager = AssetManager::new(root);
        let encoded = base64::engine::general_purpose::STANDARD.encode(b"not a png");
        let error = manager
            .load_base64_image(&encoded)
            .expect_err("non-PNG data must fail")
            .to_string();
        assert!(error.contains("not a PNG"));
    }

    #[test]
    fn terrain_and_displacement_api_work_from_lua() -> mlua::Result<()> {
        let root = temp_root("terrain_api");
        fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        // 2x2 heightmap: black on the left, white on the right.
        image::RgbaImage::from_fn(2, 2, |x, _| {
            let value = if x == 0 { 0 } else { 255 };
            image::Rgba([value, value, value, 255])
        })
        .save(root.join("ramp.png"))
        .map_err(mlua::Error::external)?;
        let lua = Lua::new();
        add_assets_module_with_data_root(
            &lua,
            root.clone(),
            root.clone(),
            crate::platform::new_shared_platform_state(),
            crate::renderer::new_shared_render_state(),
        )?;
        lua.load(
            r#"
            local noise = assets.terrainMesh({ size = 20, resolution = 10, height = 4, seed = 3 })
            assert(noise:vertexCount() == 121, "10x10 cells should have 121 vertices")
            local b = noise:bounds()
            assert(b.min_y >= 0 and b.max_y <= 4 and b.max_y - b.min_y > 0.5, "noise relief")
            assert(math.abs(b.max_x - 10) < 1e-4 and math.abs(b.min_z + 10) < 1e-4, "centered size")

            local ramp = assets.terrainMesh({ heightmap = "ramp.png", width = 10, depth = 4,
                resolution = 4, height = 2 })
            local rb = ramp:bounds()
            assert(math.abs(rb.min_y) < 1e-4 and math.abs(rb.max_y - 2) < 1e-4, "heightmap range")
            local image = assets.loadImage("ramp.png")
            local fromImage = assets.terrainMesh({ heightmap = image, resolution = 4, height = 2 })
            assert(math.abs(fromImage:bounds().max_y - 2) < 1e-4, "Image handles work too")

            local plane = assets.primitiveMesh("plane"):cloneDetached()
            plane:displace(function(u, v) return 1 end, 0.25)
            assert(math.abs(plane:bounds().min_y - 0.25) < 1e-4, "function displacement")
            plane:displace(image, 1, 0.5)
            local pb = plane:bounds()
            assert(math.abs(pb.min_y + 0.25) < 1e-4 and math.abs(pb.max_y - 0.75) < 1e-4,
                "image displacement with midlevel")

            assert(not pcall(assets.terrainMesh, { resolution = 0 }), "resolution validated")
            assert(not pcall(assets.terrainMesh, { heightmap = 5 }), "heightmap type validated")
            assert(not pcall(function() plane:displace(function() return 0/0 end, 1) end),
                "non-finite samples rejected")
            "#,
        )
        .exec()?;
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn primitive_mesh_api_is_cached_and_detachable_from_lua() -> mlua::Result<()> {
        let root = temp_root("primitive_mesh_api");
        fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let lua = Lua::new();
        add_assets_module_with_data_root(
            &lua,
            root.clone(),
            root.clone(),
            crate::platform::new_shared_platform_state(),
            crate::renderer::new_shared_render_state(),
        )?;
        let result: Table = lua
            .load(
                r#"
                local cube = assets.primitiveMesh("cube")
                local cached = assets.primitiveMesh("box")
                local detached = cube:cloneDetached()
                local sphere = assets.primitiveMesh("sphere", {
                    radius = 2,
                    segments = 12,
                    rings = 6,
                })
                return {
                    cube_vertices = cube:vertexCount(),
                    cube_triangles = cube:triangleCount(),
                    cached = cube:identity() == cached:identity(),
                    detached = cube:identity() ~= detached:identity(),
                    sphere_triangles = sphere:triangleCount(),
                    animations = #cube:animationNames(),
                }
                "#,
            )
            .eval()?;
        assert_eq!(result.get::<u64>("cube_vertices")?, 24);
        assert_eq!(result.get::<u64>("cube_triangles")?, 12);
        assert!(result.get::<bool>("cached")?);
        assert!(result.get::<bool>("detached")?);
        assert_eq!(result.get::<u64>("sphere_triangles")?, 120);
        assert_eq!(result.get::<u64>("animations")?, 0);
        fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn mesh_material_api_accepts_live_pbr_maps_and_transactional_factors() -> mlua::Result<()> {
        let root = temp_root("mesh_material_pbr_api");
        fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let lua = Lua::new();
        add_assets_module_with_data_root(
            &lua,
            root.clone(),
            root.clone(),
            crate::platform::new_shared_platform_state(),
            crate::renderer::new_shared_render_state(),
        )?;
        lua.load(
            r#"
                local mesh = assets.primitiveMesh("cube"):cloneDetached()
                pbrTestMesh = mesh
                local normal = assets.newImage(2, 2, { r = 128, g = 128, b = 255, a = 255 })
                local orm = assets.newImage(2, 2, { r = 255, g = 90, b = 220, a = 255 })
                local emissive = assets.newImage(2, 2, { r = 255, g = 80, b = 20, a = 255 })
                local first_revision = mesh:revision()
                mesh:setMaterialTexture(1, "normal", normal)
                mesh:setMaterialTexture(1, "metallic_roughness", orm)
                mesh:setMaterialTexture(1, "emissive", emissive)
                mesh:setMaterialPbr(1, 0.7, 0.35)
                mesh:setMaterialEmissive(1, { r = 20, g = 40, b = 80, a = 255 })
                mesh:setMaterialAlpha(1, "mask", 0.42)
                mesh:setMaterialDoubleSided(1, true)

                local material = mesh:getMaterial(1)
                assert(material.normal_image:width() == 2)
                assert(material.metallic_roughness_image:height() == 2)
                assert(material.emissive_image:width() == 2)
                assert(math.abs(material.metallic - 0.7) < 0.0001)
                assert(math.abs(material.roughness - 0.35) < 0.0001)
                assert(material.alpha_mode == "mask")
                assert(math.abs(material.alpha_cutoff - 0.42) < 0.0001)
                assert(material.double_sided == true)
                assert(material.emissive.r == 20 and material.emissive.g == 40
                    and material.emissive.b == 80)
                assert(mesh:revision() == first_revision + 7)

                local revision = mesh:revision()
                local ok = pcall(function() mesh:setMaterialPbr(1, 2, 0.5) end)
                assert(not ok and mesh:revision() == revision,
                    "invalid material edits must not commit")
            "#,
        )
        .exec()?;
        let mesh = lua.globals().get::<mlua::AnyUserData>("pbrTestMesh")?;
        let mesh = mesh.borrow::<MeshHandle>()?;
        assert!(
            mesh.with_read(|mesh, _| mesh
                .submeshes
                .iter()
                .all(|submesh| submesh.material == Some(0)))
                .map_err(mlua::Error::external)?,
            "editing the first material should attach unassigned primitive submeshes"
        );
        fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn reusable_material_3d_lua_api_is_live_and_validated() -> mlua::Result<()> {
        let root = temp_root("reusable_material_3d_api");
        fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let lua = Lua::new();
        add_assets_module_with_data_root(
            &lua,
            root.clone(),
            root.clone(),
            crate::platform::new_shared_platform_state(),
            crate::renderer::new_shared_render_state(),
        )?;
        lua.load(
            r#"
                local normal = assets.newImage(1, 1, { r = 128, g = 128, b = 255, a = 255 })
                local material = assets.newMaterial3D({
                    name = "Shared steel",
                    color = { r = 120, g = 140, b = 170, a = 255 },
                    metallic = 0.85,
                    roughness = 0.3,
                    normal_texture = normal,
                })
                sharedMaterialTest = material
                local same = material
                assert(material:identity() == same:identity())
                assert(material:get().normal_image:width() == 1)
                local revision = material:revision()
                material:setPbr(0.6, 0.45)
                material:setAlpha("mask", 0.4)
                material:setDoubleSided(true)
                local state = same:get()
                assert(math.abs(state.metallic - 0.6) < 0.0001)
                assert(math.abs(state.roughness - 0.45) < 0.0001)
                assert(state.alpha_mode == "mask" and state.double_sided)
                assert(material:revision() == revision + 3)
                local before = material:revision()
                local ok = pcall(function() material:setPbr(-1, 0.5) end)
                assert(not ok and material:revision() == before)
            "#,
        )
        .exec()?;
        let material = lua
            .globals()
            .get::<mlua::AnyUserData>("sharedMaterialTest")?;
        let material = material.borrow::<MaterialHandle>()?;
        assert_eq!(material.revision().map_err(mlua::Error::external)?, 3);
        fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn physics_material_3d_assets_are_shared_live_validated_and_persistent() -> mlua::Result<()> {
        let root = temp_root("physics_material_3d_round_trip");
        fs::create_dir_all(root.join("assets/materials")).map_err(mlua::Error::external)?;
        let lua = Lua::new();
        add_assets_module_with_data_root(
            &lua,
            root.clone(),
            root.clone(),
            crate::platform::new_shared_platform_state(),
            crate::renderer::new_shared_render_state(),
        )?;
        lua.load(
            r#"
                local authored = assets.newPhysicsMaterial3D({
                    name = "Shared rubber",
                    friction = 0.85,
                    restitution = 0.2,
                })
                local alias = authored
                local revision = authored:revision()
                authored:set(0.7, 0.35)
                assert(alias:identity() == authored:identity())
                assert(alias:revision() == revision + 1)
                assert(math.abs(alias:get().friction - 0.7) < 0.0001)
                assert(math.abs(alias:get().restitution - 0.35) < 0.0001)

                local before = authored:revision()
                local ok = pcall(function() authored:setFriction(1.01) end)
                assert(not ok and authored:revision() == before,
                    "invalid edits must be transactional")

                assets.savePhysicsMaterial3D(authored, "assets/materials/rubber")
                local loaded = assets.loadPhysicsMaterial3D(
                    "assets/materials/rubber.neophysicsmaterial")
                local cached = assets.loadPhysicsMaterial(
                    "assets/materials/rubber.neophysicsmaterial")
                assert(loaded:identity() == cached:identity())
                assert(loaded:get().name == "Shared rubber")
                assert(math.abs(loaded:get().friction - 0.7) < 0.0001)
                assert(math.abs(loaded:get().restitution - 0.35) < 0.0001)
                assert(assets.unloadPhysicsMaterial3D(
                    "assets/materials/rubber.neophysicsmaterial"))
                local reloaded = assets.loadPhysicsMaterial3D(
                    "assets/materials/rubber.neophysicsmaterial")
                assert(reloaded:identity() ~= loaded:identity())
            "#,
        )
        .exec()?;
        let json = fs::read_to_string(root.join("assets/materials/rubber.neophysicsmaterial"))
            .map_err(mlua::Error::external)?;
        assert!(json.contains("\"version\": 1"));
        assert!(json.contains("\"friction\": 0.7"));
        assert!(json.contains("\"restitution\": 0.35"));
        fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn material_3d_assets_round_trip_and_resolve_relative_textures() -> mlua::Result<()> {
        let root = temp_root("material_3d_asset_round_trip");
        let material_dir = root.join("assets/materials");
        fs::create_dir_all(&material_dir).map_err(mlua::Error::external)?;
        image::save_buffer_with_format(
            material_dir.join("albedo.png"),
            &[25, 75, 225, 255],
            1,
            1,
            image::ColorType::Rgba8,
            image::ImageFormat::Png,
        )
        .map_err(mlua::Error::external)?;
        let lua = Lua::new();
        add_assets_module_with_data_root(
            &lua,
            root.clone(),
            root.clone(),
            crate::platform::new_shared_platform_state(),
            crate::renderer::new_shared_render_state(),
        )?;
        lua.load(
            r#"
                local authored = assets.newMaterial3D({
                    name = "Saved paint",
                    color = { r = 90, g = 110, b = 140, a = 230 },
                    metallic = 0.35,
                    roughness = 0.6,
                    alpha_mode = "mask",
                    alpha_cutoff = 0.3,
                    base_color_texture = "albedo.png",
                })
                assets.saveMaterial3D(authored, "assets/materials/paint")
                local loaded = assets.loadMaterial3D("assets/materials/paint.neomaterial")
                local cached = assets.loadMaterial("assets/materials/paint.neomaterial")
                assert(loaded:identity() == cached:identity())
                local state = loaded:get()
                assert(state.name == "Saved paint")
                assert(math.abs(state.metallic - 0.35) < 0.0001)
                assert(math.abs(state.roughness - 0.6) < 0.0001)
                assert(state.alpha_mode == "mask")
                assert(state.base_color_texture == "albedo.png")
                assert(state.base_color_image:width() == 1)
                assert(state.base_color_image:height() == 1)
                assert(assets.unloadMaterial3D("assets/materials/paint.neomaterial"))
                local reloaded = assets.loadMaterial3D("assets/materials/paint.neomaterial")
                assert(reloaded:identity() ~= loaded:identity())
            "#,
        )
        .exec()?;
        let json = fs::read_to_string(material_dir.join("paint.neomaterial"))
            .map_err(mlua::Error::external)?;
        assert!(json.contains("\"version\": 1"));
        assert!(json.contains("\"source\": \"albedo.png\""));
        fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn builtin_grid_material_loads_without_a_file_and_round_trips_its_grid() -> mlua::Result<()> {
        let root = temp_root("builtin_grid_material");
        fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let lua = Lua::new();
        add_assets_module_with_data_root(
            &lua,
            root.clone(),
            root.clone(),
            crate::platform::new_shared_platform_state(),
            crate::renderer::new_shared_render_state(),
        )?;
        let material: mlua::AnyUserData = lua
            .load(
                r#"
                    local grid = assets.loadMaterial3D("builtin:grid")
                    assert(grid:identity() == assets.loadMaterial3D("BUILTIN:GRID"):identity())
                    assets.saveMaterial3D(grid, "assets/materials/my_grid")
                    return assets.loadMaterial3D("assets/materials/my_grid.neomaterial")
                "#,
            )
            .eval()?;
        let snapshot = material
            .borrow::<MaterialHandle>()?
            .snapshot()
            .map_err(mlua::Error::external)?;
        assert_eq!(
            snapshot.material.grid,
            Some(crate::mesh::MaterialGrid::default()),
            "a saved copy of the grid keeps its grid"
        );
        fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn snap_photo_returns_clipped_region_as_image_handle() -> mlua::Result<()> {
        let root = temp_root("asset_snap_photo");
        fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let platform = crate::platform::new_shared_platform_state();
        {
            let mut state = lock_platform_state(&platform);
            state.set_window(crate::platform::WindowState {
                width: 4.0,
                height: 3.0,
            });
            state.set_clear_color(Color::rgba(10, 20, 30, 255));
        }
        let render_state = crate::renderer::new_shared_render_state();
        render_state
            .lock()
            .map_err(|_| mlua::Error::external("render state lock poisoned"))?
            .queue(crate::renderer::DrawCommand::Rect {
                x: 1.0,
                y: 1.0,
                w: 2.0,
                h: 1.0,
                rotation: 0.0,
                offset: crate::renderer::Vec2::default(),
                color: Color::rgba(200, 40, 50, 255),
                shader: None,
            });
        let mut renderer = SoftwareRenderer::new(4, 3);
        renderer
            .render(&platform, &render_state)
            .map_err(mlua::Error::external)?;

        let lua = Lua::new();
        add_assets_module_with_data_root(&lua, root.clone(), root.clone(), platform, render_state)?;
        let assets: Table = lua.globals().get("assets")?;
        let snap: mlua::Function = assets.get("snapPhoto")?;
        let userdata: mlua::AnyUserData = snap.call((-2.0, 0.0, 3.0, 2.0))?;
        let photo = userdata.borrow::<ImageHandle>()?;
        assert_eq!(photo.dimensions()?, (3, 2));
        assert_eq!(photo.sample_rgba(0, 0)?, [10, 20, 30, 255]);
        assert_eq!(photo.sample_rgba(1, 1)?, [200, 40, 50, 255]);

        fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn image_export_writes_png_and_appends_extension() -> mlua::Result<()> {
        let root = temp_root("asset_image_export");
        fs::create_dir_all(&root).map_err(mlua::Error::external)?;

        let mut manager = AssetManager::new(root.clone());
        let handle = manager.new_image(2, 1, Color::rgba(0, 0, 0, 0));
        handle.with_image_mut(|image| {
            image.put_pixel(0, 0, Rgba([255, 0, 0, 255]));
            image.put_pixel(1, 0, Rgba([0, 255, 0, 255]));
        })?;

        handle.export_png("exports/test_image")?;

        let exported = root.join("exports/test_image.png");
        assert!(exported.exists());
        let decoded = image::open(&exported)
            .map_err(mlua::Error::external)?
            .to_rgba8();
        assert_eq!(decoded.dimensions(), (2, 1));
        assert_eq!(decoded.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(decoded.get_pixel(1, 0).0, [0, 255, 0, 255]);

        fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn sound_export_writes_wav_and_appends_extension() -> mlua::Result<()> {
        let root = temp_root("asset_sound_export");
        fs::create_dir_all(&root).map_err(mlua::Error::external)?;

        let mut manager = AssetManager::new(root.clone());
        let handle = manager.new_sound(22_050, 1, vec![0.0, 0.5, -0.5, 0.25])?;
        handle.export_wav("exports/test_sound")?;

        let exported = root.join("exports/test_sound.wav");
        assert!(exported.exists());
        let mut reader = hound::WavReader::open(&exported).map_err(mlua::Error::external)?;
        let spec = reader.spec();
        assert_eq!(spec.sample_rate, 22_050);
        assert_eq!(spec.channels, 1);
        let samples: Vec<i16> = reader
            .samples::<i16>()
            .collect::<Result<Vec<_>, _>>()
            .map_err(mlua::Error::external)?;
        assert_eq!(samples.len(), 4);

        fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn resolve_path_falls_back_to_project_root_for_assets_outside_assets_dir() -> mlua::Result<()> {
        let root = temp_root("asset_resolve_fallback");
        fs::create_dir_all(root.join("assets/sfx")).map_err(mlua::Error::external)?;
        fs::create_dir_all(root.join("sfx")).map_err(mlua::Error::external)?;
        fs::write(root.join("assets/sfx/inside.wav"), b"inside").map_err(mlua::Error::external)?;
        fs::write(root.join("sfx/outside.wav"), b"outside").map_err(mlua::Error::external)?;

        let manager = AssetManager::new(root.clone());
        assert_eq!(
            manager.resolve_path("sfx/inside.wav"),
            normalize_path(&root.join("assets/sfx/inside.wav")),
            "bare paths still prefer the assets/ directory"
        );
        assert_eq!(
            manager.resolve_path("sfx/outside.wav"),
            normalize_path(&root.join("sfx/outside.wav")),
            "assets stored outside assets/ resolve against the project root"
        );
        assert_eq!(
            manager.resolve_path("assets/sfx/inside.wav"),
            normalize_path(&root.join("assets/sfx/inside.wav"))
        );
        assert_eq!(
            manager.resolve_path("sfx/missing.wav"),
            normalize_path(&root.join("assets/sfx/missing.wav")),
            "missing assets report the canonical assets/ location"
        );

        fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn separate_data_root_receives_exports_and_supports_reload() -> mlua::Result<()> {
        let root = temp_root("asset_data_root");
        let resource_root = root.join("project");
        let data_root = root.join("game_data");
        fs::create_dir_all(&resource_root).map_err(mlua::Error::external)?;
        fs::create_dir_all(&data_root).map_err(mlua::Error::external)?;

        let mut manager = AssetManager::with_data_root(resource_root, data_root.clone());
        let image = manager.new_image(2, 2, Color::rgba(10, 20, 30, 255));
        let sound = manager.new_sound(8_000, 1, vec![0.0, 0.25, -0.25])?;
        image.export_png("runtime/image")?;
        sound.export_wav("runtime/sound")?;

        assert!(data_root.join("runtime/image.png").is_file());
        assert!(data_root.join("runtime/sound.wav").is_file());
        assert_eq!(
            manager.load_image("./runtime/image.png")?.dimensions()?,
            (2, 2)
        );
        assert_eq!(
            manager.load_sound("./runtime/sound.wav")?.sample_rate()?,
            8_000
        );

        fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn export_allows_paths_outside_project_root() -> mlua::Result<()> {
        let root = temp_root("asset_export_escape");
        let outside = temp_root("asset_export_outside");
        fs::create_dir_all(&root).map_err(mlua::Error::external)?;

        let mut manager = AssetManager::new(root.clone());
        let image = manager.new_image(1, 1, Color::WHITE);
        let sound = manager.new_sound(8_000, 1, vec![0.0])?;

        image.export_png(outside.join("escape_image").to_string_lossy().as_ref())?;
        sound.export_wav(outside.join("escape_sound").to_string_lossy().as_ref())?;
        assert!(outside.join("escape_image.png").is_file());
        assert!(outside.join("escape_sound.wav").is_file());

        fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        fs::remove_dir_all(outside).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn load_image_error_mentions_resolved_path() -> mlua::Result<()> {
        let root = temp_root("asset_missing_image");
        fs::create_dir_all(root.join("assets")).map_err(mlua::Error::external)?;

        let mut manager = AssetManager::new(root.clone());
        let missing_path = root.join("assets").join("missing.png");
        let error = manager
            .load_image("missing.png")
            .expect_err("missing image should return an error")
            .to_string();

        assert!(error.contains("failed to read image"));
        assert!(error.contains(missing_path.to_string_lossy().as_ref()));

        fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn load_sound_error_mentions_resolved_path() -> mlua::Result<()> {
        let root = temp_root("asset_invalid_sound");
        let assets_dir = root.join("assets");
        fs::create_dir_all(&assets_dir).map_err(mlua::Error::external)?;

        let invalid_path = assets_dir.join("broken.wav");
        fs::write(&invalid_path, b"not a wav").map_err(mlua::Error::external)?;

        let mut manager = AssetManager::new(root.clone());
        let error = manager
            .load_sound("broken.wav")
            .expect_err("invalid wav should return an error")
            .to_string();

        assert!(error.contains("failed to decode wav file"));
        assert!(error.contains(invalid_path.to_string_lossy().as_ref()));

        fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn mesh_assets_cache_identity_and_share_live_edits() -> mlua::Result<()> {
        let root = temp_root("asset_mesh_cache");
        let assets_dir = root.join("assets");
        fs::create_dir_all(&assets_dir).map_err(mlua::Error::external)?;
        fs::write(
            assets_dir.join("triangle.obj"),
            b"v -1 -1 0\nv 1 -1 0\nv 0 1 0\nf 1 2 3\n",
        )
        .map_err(mlua::Error::external)?;

        let mut manager = AssetManager::new(root.clone());
        let first = manager.load_mesh("triangle.obj")?;
        let second = manager.load_mesh("triangle.obj")?;
        assert_eq!(first.identity(), second.identity());
        let revision = first
            .set_vertex(0, Vertex::from_position([-2.0, -1.0, 0.0]), true)
            .map_err(mlua::Error::external)?;
        assert_eq!(revision, 1);
        let position = second
            .with_read(|mesh, _| mesh.vertices[0].position)
            .map_err(mlua::Error::external)?;
        assert_eq!(position, [-2.0, -1.0, 0.0]);

        fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }
}
