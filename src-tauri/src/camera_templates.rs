use std::fs::{File, read_dir};
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

const MAX_TEXTURE_BYTES: u64 = 256 * 1024;

#[tauri::command]
pub async fn read_camera_template(app: AppHandle, block: String) -> Result<Vec<u8>, String> {
    let entry = match block.as_str() {
        "grass" => "grass_block_top.png",
        "dirt" => "dirt.png",
        "sand" => "sand.png",
        "bedrock" => "bedrock.png",
        "deepslate" => "deepslate_top.png",
        _ => return Err("Unknown block template.".into()),
    };
    let roots = [app.path().home_dir(), app.path().data_dir()]
        .into_iter()
        .filter_map(Result::ok)
        .map(|dir| dir.join(".minecraft").join("versions"))
        .collect::<Vec<_>>();
    tauri::async_runtime::spawn_blocking(move || read_template(&roots, entry))
        .await
        .map_err(|error| error.to_string())?
}

fn release_version(name: &str) -> Option<Vec<u32>> {
    let parts: Vec<_> = name
        .split('.')
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    (parts.len() >= 2).then_some(parts)
}

fn read_template(roots: &[PathBuf], entry: &str) -> Result<Vec<u8>, String> {
    let mut installations = Vec::new();
    for root in roots {
        let Ok(entries) = read_dir(root) else {
            continue;
        };
        for directory in entries.flatten() {
            let name = directory.file_name();
            let Some(name) = name.to_str() else { continue };
            let Some(version) = release_version(name) else {
                continue;
            };
            installations.push((version, directory.path().join(format!("{name}.jar"))));
        }
    }
    installations.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in installations {
        if let Some(texture) = read_texture_file(&path, entry) {
            return Ok(texture);
        }
    }
    Err("No matching texture was found in the default Minecraft installation. You can load the raw PNG manually.".into())
}

fn read_texture_file(path: &Path, entry: &str) -> Option<Vec<u8>> {
    read_texture(File::open(path).ok()?, entry)
}

fn read_texture(source: impl Read + Seek, entry: &str) -> Option<Vec<u8>> {
    let mut jar = zip::ZipArchive::new(source).ok()?;
    let texture = jar
        .by_name(&format!("assets/minecraft/textures/block/{entry}"))
        .ok()?;
    if texture.size() > MAX_TEXTURE_BYTES {
        return None;
    }
    let mut contents = Vec::new();
    texture
        .take(MAX_TEXTURE_BYTES + 1)
        .read_to_end(&mut contents)
        .ok()?;
    (contents.len() as u64 <= MAX_TEXTURE_BYTES && contents.starts_with(b"\x89PNG\r\n\x1a\n"))
        .then_some(contents)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    #[test]
    fn reads_only_matching_png_entries_from_a_deflated_jar() {
        let header = b"\x89PNG\r\n\x1a\n";
        let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        archive
            .start_file(
                "assets/minecraft/textures/block/grass_block_top.png",
                options,
            )
            .unwrap();
        archive.write_all(header).unwrap();
        archive
            .start_file("assets/minecraft/textures/block/dirt.png", options)
            .unwrap();
        archive.write_all(b"invalid").unwrap();
        let jar = archive.finish().unwrap().into_inner();

        assert_eq!(
            read_texture(Cursor::new(&jar), "grass_block_top.png"),
            Some(header.to_vec())
        );
        assert_eq!(read_texture(Cursor::new(&jar), "dirt.png"), None);
        assert_eq!(read_texture(Cursor::new(&jar), "sand.png"), None);
    }

    #[test]
    fn release_versions_sort_numerically() {
        assert!(release_version("1.21.11") > release_version("1.21.4"));
        assert_eq!(release_version("26w02a"), None);
    }
}
