use crate::area_search::{SearchRequest, SearchResult};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};

const MAX_SNAPSHOT_BYTES: u64 = 512 * 1024;
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchSnapshot {
    mode: String,
    request: SearchRequest,
    result: SearchResult,
    screenshot_names: Vec<String>,
    #[serde(default)]
    screenshot_biomes: Vec<Option<i32>>,
    #[serde(default)]
    view_labels: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedSearch {
    id: String,
    name: String,
    saved_at: u64,
    snapshot: SearchSnapshot,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedSearchSummary {
    id: String,
    name: String,
    saved_at: u64,
}

fn library_path(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|path| path.join("saved-searches"))
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn list_saved_searches(app: AppHandle) -> Result<Vec<SavedSearchSummary>, String> {
    let path = library_path(&app)?;
    if !path.exists() {
        return Ok(Vec::new());
    }
    let mut list = Vec::new();
    for entry in fs::read_dir(path).map_err(|error| error.to_string())? {
        let path = entry.map_err(|error| error.to_string())?.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let file = File::open(path).map_err(|error| error.to_string())?;
        let saved: SavedSearch = read_snapshot(file)?;
        list.push(SavedSearchSummary {
            id: saved.id,
            name: saved.name,
            saved_at: saved.saved_at,
        });
    }
    list.sort_by(|a, b| b.saved_at.cmp(&a.saved_at).then_with(|| b.id.cmp(&a.id)));
    Ok(list)
}

#[tauri::command]
pub fn load_saved_search(app: AppHandle, id: String) -> Result<SavedSearch, String> {
    if id.is_empty() || id.len() > 80 || !id.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
        return Err("Invalid saved search ID.".into());
    }
    let file = File::open(library_path(&app)?.join(format!("{id}.json")))
        .map_err(|error| error.to_string())?;
    read_snapshot(file)
}

fn read_snapshot(file: File) -> Result<SavedSearch, String> {
    if file.metadata().map_err(|error| error.to_string())?.len() > MAX_SNAPSHOT_BYTES {
        return Err("Saved search is too large to open.".into());
    }
    serde_json::from_reader(BufReader::new(file)).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn save_search(
    app: AppHandle,
    name: String,
    snapshot: SearchSnapshot,
) -> Result<SavedSearchSummary, String> {
    let name = name.trim().to_owned();
    if name.is_empty() || name.chars().count() > 100 {
        return Err("Enter a search name between 1 and 100 characters.".into());
    }
    if !matches!(snapshot.mode.as_str(), "area" | "photos") {
        return Err("Only area and screenshot searches can be saved.".into());
    }

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?;
    let id = format!(
        "{}-{}-{}",
        now.as_nanos(),
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    );
    let saved = SavedSearch {
        id: id.clone(),
        name: name.clone(),
        saved_at: now.as_secs(),
        snapshot,
    };
    let bytes = serde_json::to_vec(&saved).map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_SNAPSHOT_BYTES {
        return Err("This search is too large to save.".into());
    }
    let path = library_path(&app)?;
    fs::create_dir_all(&path).map_err(|error| error.to_string())?;
    let temporary = path.join(format!("{id}.tmp"));
    let destination = path.join(format!("{id}.json"));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| error.to_string())?;
    let write_result = file.write_all(&bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(error) = write_result.and_then(|()| fs::rename(&temporary, &destination)) {
        let _ = fs::remove_file(temporary);
        return Err(error.to_string());
    }
    Ok(SavedSearchSummary {
        id,
        name,
        saved_at: saved.saved_at,
    })
}
