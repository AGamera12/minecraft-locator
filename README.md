Minecraft Locator

A local Tauri desktop app for tracking down coordinates in a vanilla Minecraft Java Overworld using block texture rotations, biome clues, and screenshots. Currently supports Java 1.21.1 and 1.21.3.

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

General Area & Biome Search

1. Click New search → Find general area → Continue.
2. Pick 1.21.1, enter seed 0, and skip or attach reference screenshots.
3. Set River as your main biome, add Plains as a Nearby biome within 256 blocks, and set a 512-block radius around X 0, Z 0.
4. Click Find areas. The map plots the sampled biomes and ranks matching locations below.
You can pan and zoom the biome map freely (World zooms out, Fit frames your search, Go to jumps to coordinates, and Search this area starts a new scan at the map center). Searches go up to an 8,192-block radius (sampling more coarsely as the radius grows). Single-biome searches sort by distance from your center; multi-biome searches prioritize how close the matching biomes are to each other.
Use Save search on the results screen to keep your settings and coordinates in the local library (Finish without saving discards it). Reopening a saved search restores your settings, though you'll need to re-attach screenshot files manually since only filenames are stored. Going back to edit inputs clears previous results.

Roadmap & Known Limitations

• Area predictions currently rely on estimated surface biomes rather than full 3D terrain renders.
• Automated landscape matching (skyline/shoreline alignment across multiple screenshots), sub-5-minute full-quadrant biome sweeps, saved waypoints, and custom world map imports are actively in progress.

Credits

Bundled Cubiomes C source (MIT licensed) lives under src-tauri/vendor/cubiomes. Once dependencies are built, everything runs completely offline.