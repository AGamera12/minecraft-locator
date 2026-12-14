import { versionBundleFor, versionBundles } from "./version-bundles.ts";

export type BiomeDimension = "overworld" | "nether" | "end";

export interface BiomeDefinition {
  id: number;
  key: string;
  label: string;
  dimension: BiomeDimension;
  category: string;
  color: string;
  minBundle?: string;
  generates?: boolean;
}

const paleGardenBundle = versionBundles[0].id;

export const biomeRegistry: readonly BiomeDefinition[] = [
  { id: 0, key: "ocean", label: "Ocean", dimension: "overworld", category: "Oceans", color: "#a9c5e1" },
  { id: 1, key: "plains", label: "Plains", dimension: "overworld", category: "Plains / Savanna", color: "#c5d6a5" },
  { id: 2, key: "desert", label: "Desert", dimension: "overworld", category: "Arid", color: "#ecdbad" },
  { id: 3, key: "windswept_hills", label: "Windswept hills", dimension: "overworld", category: "Mountains", color: "#b9c9be" },
  { id: 4, key: "forest", label: "Forest", dimension: "overworld", category: "Forests", color: "#98bc9b" },
  { id: 5, key: "taiga", label: "Taiga", dimension: "overworld", category: "Forests", color: "#85afaa" },
  { id: 6, key: "swamp", label: "Swamp", dimension: "overworld", category: "Swamps / Rivers", color: "#a2b198" },
  { id: 7, key: "river", label: "River", dimension: "overworld", category: "Swamps / Rivers", color: "#89b2e0" },
  { id: 8, key: "nether_wastes", label: "Nether wastes", dimension: "nether", category: "Nether", color: "#b7473d" },
  { id: 9, key: "the_end", label: "The End", dimension: "end", category: "End", color: "#c5bc9b" },
  { id: 10, key: "frozen_ocean", label: "Frozen ocean", dimension: "overworld", category: "Oceans", color: "#c6d6e5" },
  { id: 11, key: "frozen_river", label: "Frozen river", dimension: "overworld", category: "Swamps / Rivers", color: "#aacaeb" },
  { id: 12, key: "snowy_plains", label: "Snowy plains", dimension: "overworld", category: "Plains / Savanna", color: "#dde6ec" },
  { id: 14, key: "mushroom_fields", label: "Mushroom fields", dimension: "overworld", category: "Forests", color: "#c4a4b9" },
  { id: 16, key: "beach", label: "Beach", dimension: "overworld", category: "Oceans", color: "#e7dcb8" },
  { id: 21, key: "jungle", label: "Jungle", dimension: "overworld", category: "Forests", color: "#92ba83" },
  { id: 23, key: "sparse_jungle", label: "Sparse jungle", dimension: "overworld", category: "Forests", color: "#a4c391" },
  { id: 24, key: "deep_ocean", label: "Deep ocean", dimension: "overworld", category: "Oceans", color: "#93adce" },
  { id: 25, key: "stony_shore", label: "Stony shore", dimension: "overworld", category: "Oceans", color: "#c5c6bd" },
  { id: 26, key: "snowy_beach", label: "Snowy beach", dimension: "overworld", category: "Oceans", color: "#e5e3d5" },
  { id: 27, key: "birch_forest", label: "Birch forest", dimension: "overworld", category: "Forests", color: "#b0c9a0" },
  { id: 29, key: "dark_forest", label: "Dark forest", dimension: "overworld", category: "Forests", color: "#84a38a" },
  { id: 30, key: "snowy_taiga", label: "Snowy taiga", dimension: "overworld", category: "Forests", color: "#b6cfd0" },
  { id: 32, key: "old_growth_pine_taiga", label: "Old growth pine taiga", dimension: "overworld", category: "Forests", color: "#90a99c" },
  { id: 34, key: "windswept_forest", label: "Windswept forest", dimension: "overworld", category: "Mountains", color: "#a8b8ae" },
  { id: 35, key: "savanna", label: "Savanna", dimension: "overworld", category: "Plains / Savanna", color: "#d4d299" },
  { id: 36, key: "savanna_plateau", label: "Savanna plateau", dimension: "overworld", category: "Plains / Savanna", color: "#cbc68b" },
  { id: 37, key: "badlands", label: "Badlands", dimension: "overworld", category: "Arid", color: "#dfb597" },
  { id: 38, key: "wooded_badlands", label: "Wooded badlands", dimension: "overworld", category: "Arid", color: "#ceab8e" },
  { id: 40, key: "small_end_islands", label: "Small End islands", dimension: "end", category: "End", color: "#bbb19c" },
  { id: 41, key: "end_midlands", label: "End midlands", dimension: "end", category: "End", color: "#c8bea7" },
  { id: 42, key: "end_highlands", label: "End highlands", dimension: "end", category: "End", color: "#d0c4aa" },
  { id: 43, key: "end_barrens", label: "End barrens", dimension: "end", category: "End", color: "#d5c9ae" },
  { id: 44, key: "warm_ocean", label: "Warm ocean", dimension: "overworld", category: "Oceans", color: "#9dced8" },
  { id: 45, key: "lukewarm_ocean", label: "Lukewarm ocean", dimension: "overworld", category: "Oceans", color: "#a2c9dc" },
  { id: 46, key: "cold_ocean", label: "Cold ocean", dimension: "overworld", category: "Oceans", color: "#acc4dd" },
  { id: 47, key: "deep_warm_ocean", label: "Deep warm ocean", dimension: "overworld", category: "Oceans", color: "#a6c4d2", generates: false },
  { id: 48, key: "deep_lukewarm_ocean", label: "Deep lukewarm ocean", dimension: "overworld", category: "Oceans", color: "#9dbbd6" },
  { id: 49, key: "deep_cold_ocean", label: "Deep cold ocean", dimension: "overworld", category: "Oceans", color: "#95acc9" },
  { id: 50, key: "deep_frozen_ocean", label: "Deep frozen ocean", dimension: "overworld", category: "Oceans", color: "#adbecf" },
  { id: 129, key: "sunflower_plains", label: "Sunflower plains", dimension: "overworld", category: "Plains / Savanna", color: "#d2d69e" },
  { id: 131, key: "windswept_gravelly_hills", label: "Windswept gravelly hills", dimension: "overworld", category: "Mountains", color: "#aaafa7" },
  { id: 132, key: "flower_forest", label: "Flower forest", dimension: "overworld", category: "Forests", color: "#c2cca5" },
  { id: 140, key: "ice_spikes", label: "Ice spikes", dimension: "overworld", category: "Mountains", color: "#d1e6f4" },
  { id: 155, key: "old_growth_birch_forest", label: "Old growth birch forest", dimension: "overworld", category: "Forests", color: "#9ebc95" },
  { id: 160, key: "old_growth_spruce_taiga", label: "Old growth spruce taiga", dimension: "overworld", category: "Forests", color: "#8baea0" },
  { id: 163, key: "windswept_savanna", label: "Windswept savanna", dimension: "overworld", category: "Plains / Savanna", color: "#d4cda0" },
  { id: 165, key: "eroded_badlands", label: "Eroded badlands", dimension: "overworld", category: "Arid", color: "#d6a488" },
  { id: 168, key: "bamboo_jungle", label: "Bamboo jungle", dimension: "overworld", category: "Forests", color: "#a7bd85" },
  { id: 170, key: "soul_sand_valley", label: "Soul Sand Valley", dimension: "nether", category: "Nether", color: "#b08e8c" },
  { id: 171, key: "crimson_forest", label: "Crimson forest", dimension: "nether", category: "Nether", color: "#8c3f56" },
  { id: 172, key: "warped_forest", label: "Warped forest", dimension: "nether", category: "Nether", color: "#347d78" },
  { id: 173, key: "basalt_deltas", label: "Basalt deltas", dimension: "nether", category: "Nether", color: "#68656d" },
  { id: 174, key: "dripstone_caves", label: "Dripstone caves", dimension: "overworld", category: "Caves", color: "#aa8868" },
  { id: 175, key: "lush_caves", label: "Lush caves", dimension: "overworld", category: "Caves", color: "#72a67d" },
  { id: 177, key: "meadow", label: "Meadow", dimension: "overworld", category: "Plains / Savanna", color: "#bed3b0" },
  { id: 178, key: "grove", label: "Grove", dimension: "overworld", category: "Forests", color: "#c1d5ca" },
  { id: 179, key: "snowy_slopes", label: "Snowy slopes", dimension: "overworld", category: "Mountains", color: "#e2ebef" },
  { id: 180, key: "jagged_peaks", label: "Jagged peaks", dimension: "overworld", category: "Mountains", color: "#c7d4dd" },
  { id: 181, key: "frozen_peaks", label: "Frozen peaks", dimension: "overworld", category: "Mountains", color: "#d3dfee" },
  { id: 182, key: "stony_peaks", label: "Stony peaks", dimension: "overworld", category: "Mountains", color: "#bbbdc4" },
  { id: 183, key: "deep_dark", label: "Deep dark", dimension: "overworld", category: "Caves", color: "#55516c" },
  { id: 184, key: "mangrove_swamp", label: "Mangrove swamp", dimension: "overworld", category: "Swamps / Rivers", color: "#90bca8" },
  { id: 185, key: "cherry_grove", label: "Cherry grove", dimension: "overworld", category: "Forests", color: "#e3bbd1" },
  { id: 186, key: "pale_garden", label: "Pale Garden", dimension: "overworld", category: "Forests", color: "#b5bca9", minBundle: paleGardenBundle },
];

export function biomesForDimensions(dimensions: readonly BiomeDimension[]) {
  const selected = new Set(dimensions);
  return biomeRegistry.filter(biome => selected.has(biome.dimension));
}

export function biomeAvailableInVersion(biome: BiomeDefinition, version: string) {
  return biome.generates !== false
    && (biome.minBundle === undefined || biome.minBundle === versionBundleFor(version)?.id);
}

export function biomeUnavailableReason(biome: BiomeDefinition, version: string) {
  if (biome.generates === false) return "not generated in current Java versions";
  if (biome.minBundle && biome.minBundle !== versionBundleFor(version)?.id)
    return "requires 1.21.4+";
  return "";
}

export const biomePalette = Object.fromEntries(
  biomeRegistry.map(biome => [biome.id, [biome.label, biome.color] as const]),
) as Readonly<Record<number, readonly [string, string]>>;
