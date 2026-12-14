Minecraft Locator

A local Tauri desktop app for tracking down coordinates in Minecraft Java using block texture rotations, biome clues, structures, and screenshots. Biome and structure search supports Java 1.20.4 through 1.21.11, with generator-identical releases grouped into visible Cubiomes generation bundles.

Running on Arch

From the project root, run:
bash
npm run tauri dev
Use code with caution.
Leave that terminal open while using the app.

Camera Finder (Texture Rotations)

To test it out quickly, open New search → Find camera coordinates → Continue, then hit Try sample → Find camera candidates. The built-in sample resolves to around X −527.60 · Y 73.10 · Z 572.65.

Using your own screenshot

1. Grab an uncropped, first-person vanilla Java screenshot showing a well-lit, flat patch of full block tops. Use your actual capture FOV and avoid zooming or sprinting when taking the shot.
2. Enter the block dimensions and click the four corners clockwise starting from the top-left. Turn on Snap corners to lock onto the grid, or use Refine corners to drag the handles manually. Pick Grass, Dirt, Sand, or Upright deepslate to pull textures from your local Minecraft install (or load a raw PNG manually if you're using a custom path/pack). The straightened grid will auto-suggest confident matches—verify them and leave blurry/unreadable cells blank.
3. Set an approximate search center, X/Z radius, floor Y range, and your Java version. If you know which way the top edge of the patch faces, select it to cut down search time; otherwise it checks all four rotations. This mode doesn't need the world seed.
4. Hit Find camera candidates to get estimated eye coordinates and texture match scores. Multiple matches can show up depending on pattern size. Note that camera searches aren't saved to disk yet.
The texture rotation math and test vectors were verified against CoordsFinder's Rust/Java implementations.

Searching whole quadrants

Select World quadrants during camera setup and check whichever quadrants you want to scan (from the axes all the way to the world border, with 0 counted in the positive half).
The scan expands outward from (0, 0) and streams candidates live. Clicking Stop search keeps everything found up to that point. A full quadrant is massive, so smaller patterns will repeat—knowing the floor Y or upper-edge direction helps narrow things down fast. If you're working with a patch that's at least 6×6, Use inner blocks lets you ignore messy outer edges during auto-detection.

World, Biome, and Structure Search

1. Click New search → Find general area → Continue.
2. Select an exact Java release from 1.20.4 through 1.21.11, enter the primary seed, and optionally add other seeds. The selector shows the active Cubiomes generation bundle. Select one or more dimensions for biome and structure searches.
3. Use biome clues, optional origin-centered minimum/maximum radius bands, and quadrant filters. Structure clues support required, preferred (weighted), and excluded rules with a block radius measured from each candidate or the search center.
4. Choose a world-scan preset or scan up to ±12,000,000 blocks (the world-border option reaches ±30,000,000). Tile/worker progress is live, scans can be paused or cancelled, and optional tile caching reuses up to eight sampled biome/height grids while refining clues.
5. Click Find areas. Results are grouped by seed and dimension, with combined Top 10 or debug Top 60 rankings. Copy a teleport command, bookmark a coordinate, or export JSON/CSV.

The vendored Cubiomes implementation evaluates structure placement and biome viability for the selected version/dimension. Releases 1.20.4–1.20.6 share one generator, 1.21–1.21.3 share one, and 1.21.4–1.21.11 share one; the exact selected version is retained in results and exports. The biome picker is searchable and grouped by category/dimension, with Pale Garden disabled before 1.21.4. Structure proximity is capped at 8,192 blocks to keep exact checks bounded. Nether and End biome/structure searches are supported; screenshot terrain/height verification is currently Overworld-only.
You can pan and zoom the biome map freely (World zooms out, Fit frames your search, Go to jumps to coordinates, and Search this area starts a new scan at the map center). Single-biome searches sort by distance from your center; multi-biome searches prioritize nearby matches.
Use Save search on the results screen to keep your settings and coordinates in the local library (Finish without saving discards it). Reopening a saved search restores your settings, though you'll need to re-attach screenshot files manually since only filenames are stored. Going back to edit inputs clears previous results.

Roadmap & Known Limitations

• Area predictions currently rely on estimated surface biomes rather than full 3D terrain renders.
• Full 3D terrain verification in Nether/End and faster full-quadrant scans remain future work.

Credits

Bundled Cubiomes C source (MIT licensed) lives under src-tauri/vendor/cubiomes. Once dependencies are built, everything runs completely offline.