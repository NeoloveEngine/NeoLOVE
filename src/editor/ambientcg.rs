//! ambientCG material browser support: search the public ambientCG catalogue
//! and import a material into the project as an ordinary `.neomaterial` with
//! its textures, so the result works in the editor, in scripts and in builds
//! with no network access at run time. ambientCG assets are CC0.

use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// Project folder that imported ambientCG materials go in.
pub(crate) const IMPORT_DIR: &str = "assets/materials/ambientcg";

const API: &str = "https://ambientcg.com/api/v2/full_json";

/// One catalogue entry, as the browser shows it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AmbientCgAsset {
    pub id: String,
    pub name: String,
    pub category: String,
    pub preview_url: Option<String>,
    pub download_url: Option<String>,
    pub download_size: u64,
    /// Real-world width covered by the texture, in metres, when known.
    pub width_m: Option<f32>,
    pub height_m: Option<f32>,
}

/// Percent-encode a search query for the URL.
fn encode_query(query: &str) -> String {
    let mut out = String::new();
    for byte in query.trim().bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The search URL for a query and page offset.
pub(crate) fn search_url(query: &str, offset: usize, limit: usize) -> String {
    let mut url = format!(
        "{API}?type=Material&include=downloadData,previewData,dimensionsData&sort=Popular&limit={limit}&offset={offset}"
    );
    if !query.trim().is_empty() {
        url.push_str("&q=");
        url.push_str(&encode_query(query));
    }
    url
}

/// Parse an API response into assets that have a 1K JPG download.
pub(crate) fn parse_search(body: &[u8]) -> Result<Vec<AmbientCgAsset>, String> {
    let json: Value = serde_json::from_slice(body)
        .map_err(|error| format!("unexpected ambientCG reply: {error}"))?;
    let assets = json
        .get("foundAssets")
        .and_then(Value::as_array)
        .ok_or("ambientCG reply has no asset list")?;
    let text = |value: &Value, key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let metres = |value: &Value, key: &str| {
        value
            .get(key)
            .and_then(|v| {
                v.as_f64()
                    .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
            })
            .filter(|cm| *cm > 0.0)
            .map(|cm| (cm / 100.0) as f32)
    };
    Ok(assets
        .iter()
        .filter_map(|asset| {
            let id = text(asset, "assetId");
            if id.is_empty() {
                return None;
            }
            let download = asset
                .pointer("/downloadFolders/default/downloadFiletypeCategories/zip/downloads")
                .and_then(Value::as_array)
                .and_then(|downloads| {
                    downloads.iter().find(|download| {
                        download.get("attribute").and_then(Value::as_str) == Some("1K-JPG")
                    })
                });
            let name = text(asset, "displayName");
            Some(AmbientCgAsset {
                name: if name.is_empty() { id.clone() } else { name },
                category: text(asset, "displayCategory"),
                preview_url: asset
                    .pointer("/previewImage/128-PNG")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                download_url: download
                    .and_then(|download| {
                        download
                            .get("fullDownloadPath")
                            .or(download.get("downloadLink"))
                    })
                    .and_then(Value::as_str)
                    .map(str::to_string),
                download_size: download
                    .and_then(|download| download.get("size"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                width_m: metres(asset, "dimensionX"),
                height_m: metres(asset, "dimensionY"),
                id,
            })
        })
        .collect())
}

/// Search the catalogue. Blocking; run it off the UI thread.
pub(crate) fn search(query: &str, offset: usize) -> Result<Vec<AmbientCgAsset>, String> {
    let (status, body) =
        crate::http::fetch_bytes_following_redirects(&search_url(query, offset, 30))?;
    if status != 200 {
        return Err(format!("ambientCG search failed (HTTP {status})"));
    }
    parse_search(&body)
}

/// Download a small preview image. Blocking.
pub(crate) fn fetch_preview(url: &str) -> Result<image::RgbaImage, String> {
    let (status, body) = crate::http::fetch_bytes_following_redirects(url)?;
    if status != 200 {
        return Err(format!("preview download failed (HTTP {status})"));
    }
    image::load_from_memory(&body)
        .map(|image| image.to_rgba8())
        .map_err(|error| format!("preview is not an image: {error}"))
}

/// Keep only characters that are safe in a folder name.
fn safe_name(id: &str) -> String {
    id.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .collect()
}

/// Where an asset is imported, relative to the project root.
pub(crate) fn material_relative_path(id: &str) -> String {
    let id = safe_name(id);
    format!("{IMPORT_DIR}/{id}/{id}.neomaterial")
}

/// Texture maps found in a downloaded archive.
#[derive(Default)]
struct Maps {
    color: Option<Vec<u8>>,
    normal: Option<Vec<u8>>,
    roughness: Option<Vec<u8>>,
    metalness: Option<Vec<u8>>,
    occlusion: Option<Vec<u8>>,
    opacity: Option<Vec<u8>>,
}

fn read_maps(zip_bytes: &[u8]) -> Result<Maps, String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes))
        .map_err(|error| format!("download is not a zip archive: {error}"))?;
    let mut maps = Maps::default();
    for index in 0..archive.len() {
        let mut file = archive
            .by_index(index)
            .map_err(|error| format!("unreadable archive entry: {error}"))?;
        let name = file.name().to_ascii_lowercase();
        if !(name.ends_with(".jpg") || name.ends_with(".png")) {
            continue;
        }
        let slot = if name.contains("_color.") {
            &mut maps.color
        } else if name.contains("_normalgl.") {
            &mut maps.normal
        } else if name.contains("_roughness.") {
            &mut maps.roughness
        } else if name.contains("_metalness.") {
            &mut maps.metalness
        } else if name.contains("_ambientocclusion.") {
            &mut maps.occlusion
        } else if name.contains("_opacity.") {
            &mut maps.opacity
        } else {
            continue;
        };
        if file.size() > 64 * 1024 * 1024 {
            return Err(format!("archive entry {name} is unexpectedly large"));
        }
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)
            .map_err(|error| format!("could not read {name}: {error}"))?;
        *slot = Some(bytes);
    }
    if maps.color.is_none() {
        return Err("the download has no colour map".to_string());
    }
    Ok(maps)
}

fn luma(bytes: &[u8]) -> Result<image::GrayImage, String> {
    image::load_from_memory(bytes)
        .map(|image| image.to_luma8())
        .map_err(|error| format!("texture decode failed: {error}"))
}

/// Pack occlusion, roughness and metalness into one glTF-style ORM image
/// (R occlusion, G roughness, B metalness).
fn pack_orm(maps: &Maps) -> Result<Option<image::RgbaImage>, String> {
    if maps.roughness.is_none() && maps.metalness.is_none() && maps.occlusion.is_none() {
        return Ok(None);
    }
    let roughness = maps.roughness.as_deref().map(luma).transpose()?;
    let metalness = maps.metalness.as_deref().map(luma).transpose()?;
    let occlusion = maps.occlusion.as_deref().map(luma).transpose()?;
    let (width, height) = [&roughness, &metalness, &occlusion]
        .into_iter()
        .flatten()
        .map(|image| image.dimensions())
        .next()
        .unwrap_or((1, 1));
    let sample = |image: &Option<image::GrayImage>, x: u32, y: u32, fallback: u8| {
        image.as_ref().map_or(fallback, |image| {
            if image.dimensions() == (width, height) {
                image.get_pixel(x, y).0[0]
            } else {
                let sx = (x as u64 * image.width() as u64 / width as u64) as u32;
                let sy = (y as u64 * image.height() as u64 / height as u64) as u32;
                image
                    .get_pixel(sx.min(image.width() - 1), sy.min(image.height() - 1))
                    .0[0]
            }
        })
    };
    Ok(Some(image::RgbaImage::from_fn(width, height, |x, y| {
        image::Rgba([
            sample(&occlusion, x, y, 255),
            sample(&roughness, x, y, 255),
            sample(&metalness, x, y, 255),
            255,
        ])
    })))
}

/// Write an imported material into the project and return the path of its
/// `.neomaterial`, relative to the project root.
pub(crate) fn install_from_zip(
    project_root: &Path,
    asset: &AmbientCgAsset,
    zip_bytes: &[u8],
) -> Result<String, String> {
    let id = safe_name(&asset.id);
    if id.is_empty() {
        return Err("ambientCG asset has no usable id".to_string());
    }
    let maps = read_maps(zip_bytes)?;
    let folder = project_root.join(IMPORT_DIR).join(&id);
    std::fs::create_dir_all(&folder)
        .map_err(|error| format!("could not create {}: {error}", folder.display()))?;
    let write = |name: String, bytes: &[u8]| -> Result<String, String> {
        std::fs::write(folder.join(&name), bytes)
            .map_err(|error| format!("could not write {name}: {error}"))?;
        Ok(name)
    };
    let color = write(
        format!("{id}_color.jpg"),
        maps.color.as_deref().unwrap_or_default(),
    )?;
    let normal = maps
        .normal
        .as_deref()
        .map(|bytes| write(format!("{id}_normal.jpg"), bytes))
        .transpose()?;
    let orm = match pack_orm(&maps)? {
        Some(image) => {
            let name = format!("{id}_orm.png");
            image
                .save(folder.join(&name))
                .map_err(|error| format!("could not write {name}: {error}"))?;
            Some(name)
        }
        None => None,
    };
    // Cutout foliage and similar assets carry an opacity map. Merge it into
    // the colour alpha so the material can use alpha masking.
    let (color, alpha_mode) = if let Some(opacity) = maps.opacity.as_deref() {
        let mut image = image::load_from_memory(maps.color.as_deref().unwrap_or_default())
            .map_err(|error| format!("texture decode failed: {error}"))?
            .to_rgba8();
        let mask = luma(opacity)?;
        let (width, height) = image.dimensions();
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            let sx = (x as u64 * mask.width() as u64 / width as u64) as u32;
            let sy = (y as u64 * mask.height() as u64 / height as u64) as u32;
            pixel.0[3] = mask
                .get_pixel(sx.min(mask.width() - 1), sy.min(mask.height() - 1))
                .0[0];
        }
        let name = format!("{id}_color.png");
        image
            .save(folder.join(&name))
            .map_err(|error| format!("could not write {name}: {error}"))?;
        let _ = std::fs::remove_file(folder.join(&color));
        (name, "mask")
    } else {
        (color, "opaque")
    };
    let tile_w = asset.width_m.unwrap_or(2.0).clamp(0.05, 1000.0);
    let tile_h = asset.height_m.unwrap_or(tile_w).clamp(0.05, 1000.0);
    let texture = |source: String| serde_json::json!({ "source": source, "tex_coord": 0 });
    let mut material = serde_json::json!({
        "version": 1,
        "name": asset.name,
        "base_color": [1.0, 1.0, 1.0, 1.0],
        "metallic": if maps.metalness.is_some() { 1.0 } else { 0.0 },
        "roughness": 1.0,
        "emissive": [0.0, 0.0, 0.0],
        "alpha_mode": alpha_mode,
        "alpha_cutoff": 0.5,
        "double_sided": alpha_mode == "mask",
        "base_color_texture": texture(color),
        "box_mapping": { "tile": [tile_w, tile_h] },
    });
    if let Some(normal) = normal {
        material["normal_texture"] = texture(normal);
    }
    if let Some(orm) = orm {
        material["metallic_roughness_texture"] = texture(orm);
    }
    let material_name = format!("{id}.neomaterial");
    let bytes = serde_json::to_vec_pretty(&material)
        .map_err(|error| format!("could not encode the material: {error}"))?;
    write(material_name, &bytes)?;
    write(
        "SOURCE.txt".to_string(),
        format!(
            "{} ({})\nhttps://ambientcg.com/a/{}\nLicense: CC0 1.0 Universal (public domain). Credit is appreciated, not required.\n",
            asset.name, asset.id, asset.id
        )
        .as_bytes(),
    )?;
    Ok(material_relative_path(&id))
}

/// Download and install an asset. Blocking; run it off the UI thread.
pub(crate) fn download_and_install(
    project_root: &Path,
    asset: &AmbientCgAsset,
) -> Result<String, String> {
    let url = asset
        .download_url
        .as_deref()
        .ok_or_else(|| format!("{} has no 1K download", asset.name))?;
    let (status, body) = crate::http::fetch_bytes_following_redirects(url)?;
    if status != 200 {
        return Err(format!("download failed (HTTP {status})"));
    }
    install_from_zip(project_root, asset, &body)
}

/// Whether an asset is already imported into the project.
pub(crate) fn is_installed(project_root: &Path, id: &str) -> bool {
    project_root.join(material_relative_path(id)).is_file()
}

/// Root-relative path helper for callers holding a `PathBuf` root.
#[allow(dead_code)]
pub(crate) fn absolute_material_path(project_root: &Path, id: &str) -> PathBuf {
    project_root.join(material_relative_path(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn jpeg(width: u32, height: u32, value: u8) -> Vec<u8> {
        let image = image::RgbImage::from_pixel(width, height, image::Rgb([value, value / 2, 40]));
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image)
            .write_to(&mut out, image::ImageOutputFormat::Jpeg(90))
            .expect("encode");
        out.into_inner()
    }

    #[test]
    fn search_replies_parse_into_assets_with_1k_downloads() {
        let reply = br#"{"foundAssets":[{"assetId":"Bricks105","displayName":"Bricks 105",
            "displayCategory":"Bricks","dimensionX":200,"dimensionY":"100",
            "previewImage":{"128-PNG":"https://example.invalid/b.png"},
            "downloadFolders":{"default":{"downloadFiletypeCategories":{"zip":{"downloads":[
              {"attribute":"2K-JPG","fullDownloadPath":"https://x/2k.zip","size":2},
              {"attribute":"1K-JPG","fullDownloadPath":"https://x/1k.zip","size":1}]}}}}}]}"#;
        let assets = parse_search(reply).expect("parse");
        assert_eq!(assets.len(), 1);
        let asset = &assets[0];
        assert_eq!(asset.id, "Bricks105");
        assert_eq!(asset.download_url.as_deref(), Some("https://x/1k.zip"));
        assert_eq!(asset.width_m, Some(2.0));
        assert_eq!(asset.height_m, Some(1.0));
        assert!(search_url("red brick", 30, 30).contains("q=red+brick"));
        assert!(search_url("red brick", 30, 30).contains("offset=30"));
    }

    #[test]
    fn archives_install_as_box_mapped_materials_the_runtime_loads() {
        let root = std::env::temp_dir().join(format!("neolove-acg-{}", uuid::Uuid::new_v4()));
        let mut zip_bytes = std::io::Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut zip_bytes);
            let options = zip::write::SimpleFileOptions::default();
            for (name, bytes) in [
                ("Test001_1K-JPG_Color.jpg", jpeg(16, 16, 200)),
                ("Test001_1K-JPG_NormalGL.jpg", jpeg(16, 16, 128)),
                ("Test001_1K-JPG_Roughness.jpg", jpeg(16, 16, 180)),
                ("Test001_1K-JPG.blend", vec![1, 2, 3]),
            ] {
                writer.start_file(name, options).expect("entry");
                writer.write_all(&bytes).expect("write");
            }
            writer.finish().expect("finish");
        }
        let asset = AmbientCgAsset {
            id: "Test001".into(),
            name: "Test 001".into(),
            category: String::new(),
            preview_url: None,
            download_url: None,
            download_size: 0,
            width_m: Some(2.0),
            height_m: None,
        };
        let path = install_from_zip(&root, &asset, zip_bytes.get_ref()).expect("install");
        assert_eq!(
            path,
            "assets/materials/ambientcg/Test001/Test001.neomaterial"
        );
        assert!(is_installed(&root, "Test001"));
        let folder = root.join(IMPORT_DIR).join("Test001");
        assert!(folder.join("Test001_orm.png").is_file());
        assert!(!folder.join("Test001_1K-JPG.blend").exists());
        let file: crate::assets::Material3DFile =
            serde_json::from_slice(&std::fs::read(root.join(&path)).unwrap())
                .expect("material json");
        assert_eq!(
            file.box_mapping.map(|mapping| mapping.tile),
            Some([2.0, 2.0])
        );
        assert!(file.normal_texture.is_some() && file.metallic_roughness_texture.is_some());
        let _ = std::fs::remove_dir_all(root);
    }
}
