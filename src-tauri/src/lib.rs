mod area_search;
mod camera_search;
mod camera_templates;
mod saved_searches;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(camera_search::quadrants::QuadrantJob::default())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            area_search::search_biomes,
            area_search::verified_finalists,
            area_search::cancel_area_search,
            area_search::read_biome_tile,
            camera_search::search_camera_anchors,
            camera_search::quadrants::search_camera_quadrants,
            camera_search::quadrants::cancel_camera_quadrants,
            camera_templates::read_camera_template,
            saved_searches::list_saved_searches,
            saved_searches::load_saved_search,
            saved_searches::save_search
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
