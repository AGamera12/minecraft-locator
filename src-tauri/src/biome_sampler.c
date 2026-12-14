#include "generator.h"
#include "finders.h"
#include "biomenoise.h"
#include <limits.h>
#include <math.h>

static int quart_coordinate(int block)
{
    return block / 4 - (block % 4 < 0);
}

static int mc_version(int version)
{
    switch (version) {
    case 12006: return MC_1_20_6;
    case 12103: return MC_1_21_3;
    case 12111: return MC_1_21_WD;
    default: return MC_UNDEF;
    }
}

int locator_cubiomes_version(int version)
{
    return mc_version(version);
}

int locator_biome_exists(int version, int id)
{
    int mc = mc_version(version);
    return mc != MC_UNDEF && biomeExists(mc, id);
}

int locator_biome_generates(int version, int id)
{
    int mc = mc_version(version);
    if (mc == MC_UNDEF || !biomeExists(mc, id)) return 0;
    return getDimension(id) == DIM_OVERWORLD ? isOverworld(mc, id) : 1;
}

int locator_biome_dimension(int id)
{
    return getDimension(id);
}

int locator_sample_biomes(uint64_t seed, int version, int dimension, int x, int z,
                          int stride, int size, int *out)
{
    Generator generator;
    int mc = mc_version(version);
    if (mc == MC_UNDEF) return -1;
    if (dimension < DIM_NETHER || dimension > DIM_END) return -1;
    setupGenerator(&generator, mc, 0);
    applySeed(&generator, dimension, seed);
    for (int row = 0; row < size; row++) {
        for (int col = 0; col < size; col++) {
            int bx = x + col * stride;
            int bz = z + row * stride;
            int biome;
            if (dimension == DIM_OVERWORLD) {
                int qx = quart_coordinate(bx);
                int qz = quart_coordinate(bz);
                // Depth zero approximates the surface climate. Sampling at a fixed
                // block height can return a vertical cave biome under a mountain.
                biome = sampleBiomeNoise(&generator.bn, NULL, qx, 0, qz, NULL, SAMPLE_NO_DEPTH);
            } else if (dimension == DIM_NETHER) {
                biome = getBiomeAt(&generator, 4, quart_coordinate(bx), 0,
                                   quart_coordinate(bz));
            } else {
                biome = getBiomeAt(&generator, 16, bx >> 4, 0, bz >> 4);
            }
            if (biome < 0) return -1;
            out[row * size + col] = biome;
        }
    }
    return 0;
}

int locator_sample_relief(uint64_t seed, int version, int dimension, int x, int z,
                          int size, int stride, float *out)
{
    int mc = mc_version(version);
    if (mc == MC_UNDEF) return -1;
    Generator generator;
    setupGenerator(&generator, mc, 0);
    if (dimension != DIM_OVERWORLD) {
        for (int i = 0; i < size * size; i++) out[i] = 0.5f;
        return 0;
    }
    applySeed(&generator, dimension, seed);
    for (int row = 0; row < size; row++) {
        for (int col = 0; col < size; col++) {
            int qx = quart_coordinate(x) + (stride / 4) * (col - size / 2);
            int qz = quart_coordinate(z) + (stride / 4) * (row - size / 2);
            int64_t climate[6];
            sampleBiomeNoise(&generator.bn, climate, qx, 0, qz, NULL, SAMPLE_NO_BIOME);
            out[row * size + col] = climate[NP_DEPTH] / 76.0;
        }
    }
    return 0;
}

// A surface biome uses depth zero. Reuse the same climate sample for relief,
// preserving mapApproxHeight's quantization for Java 1.21.
int locator_landscape_rows(uint64_t seed, int version, int dimension, int x, int z, int stride,
                           int width, int rows, int *ids, float *heights)
{
    Generator g;
    int mc = mc_version(version);
    if (mc == MC_UNDEF) return -1;
    setupGenerator(&g, mc, 0);
    if (dimension < DIM_NETHER || dimension > DIM_END) return -1;
    applySeed(&g, dimension, seed);
    for (int j = 0; j < rows; ++j) {
        for (int i = 0; i < width; ++i) {
            int bx = x + i * stride;
            int bz = z + j * stride;
            int id;
            if (dimension == DIM_OVERWORLD) {
                int64_t climate[6];
                sampleBiomeNoise(&g.bn, climate, quart_coordinate(bx), 0,
                                 quart_coordinate(bz), NULL, SAMPLE_NO_BIOME);
                heights[j*width+i] = climate[NP_DEPTH] / 76.0;
                climate[NP_DEPTH] = 0;
                id = climateToBiome(g.bn.mc, (const uint64_t*)climate, NULL);
            } else {
                heights[j*width+i] = 0.5f;
                id = dimension == DIM_NETHER
                    ? getBiomeAt(&g, 4, quart_coordinate(bx), 0, quart_coordinate(bz))
                    : getBiomeAt(&g, 16, bx >> 4, 0, bz >> 4);
            }
            if (id < 0) return -1;
            ids[j*width+i] = id;
        }
    }
    return 0;
}

static int structure_type(int kind, int dimension)
{
    switch (kind) {
    case 0: return Village;
    case 1: return dimension == DIM_NETHER ? Ruined_Portal_N : Ruined_Portal;
    case 2: return Shipwreck;
    case 3: return Outpost;
    case 4: return Ancient_City;
    case 5: return Bastion;
    case 6: return Fortress;
    case 7: return -3;
    case 8: return Monument;
    case 9: return Mansion;
    case 10: return Desert_Pyramid;
    case 11: return Jungle_Temple;
    case 12: return Swamp_Hut;
    case 13: return End_City;
    default: return -1;
    }
}

static int64_t distance_squared(int x1, int z1, int x2, int z2)
{
    int64_t dx = (int64_t)x1 - x2;
    int64_t dz = (int64_t)z1 - z2;
    return dx * dx + dz * dz;
}

int locator_structure_distance(uint64_t seed, int version, int dimension, int kind,
                               int x, int z, int radius)
{
    int mc = mc_version(version);
    if (mc == MC_UNDEF || dimension < DIM_NETHER || dimension > DIM_END ||
        radius < 0 || radius > 8192)
        return -2;

    Generator generator;
    setupGenerator(&generator, mc, 0);
    applySeed(&generator, dimension, seed);
    int type = structure_type(kind, dimension);
    if (type < 0 && kind != 7) return -2;

    int64_t limit = (int64_t)radius * radius;
    int64_t best = INT64_MAX;
    if (type == Village && dimension != DIM_OVERWORLD) return -2;
    if (kind == 7) {
        if (dimension != DIM_OVERWORLD) return -2;
        StrongholdIter iterator;
        initFirstStronghold(&iterator, mc, seed);
        int remaining;
        do {
            remaining = nextStronghold(&iterator, &generator);
            if (remaining < 0) break;
            int64_t d2 = distance_squared(x, z, iterator.pos.x, iterator.pos.z);
            if (d2 < best) best = d2;
        } while (remaining > 0);
    } else {
        StructureConfig config;
        if (!getStructureConfig(type, mc, &config) || config.dim != dimension) return -2;
        int region_blocks = (int)config.regionSize << 4;
        if (region_blocks <= 0) return -2;
        SurfaceNoise end_noise;
        if (type == End_City) initSurfaceNoise(&end_noise, DIM_END, seed);
        int min_rx = (int)floor(((double)x - radius) / region_blocks);
        int max_rx = (int)floor(((double)x + radius) / region_blocks);
        int min_rz = (int)floor(((double)z - radius) / region_blocks);
        int max_rz = (int)floor(((double)z + radius) / region_blocks);
        for (int rz = min_rz; rz <= max_rz; rz++) {
            for (int rx = min_rx; rx <= max_rx; rx++) {
                Pos pos;
                if (!getStructurePos(type, mc, seed, rx, rz, &pos) ||
                    !isViableStructurePos(type, &generator, pos.x, pos.z, 0))
                    continue;
                if (type == End_City) {
                    if (!isViableEndCityTerrain(&generator, &end_noise, pos.x, pos.z)) continue;
                } else if (!isViableStructureTerrain(type, &generator, pos.x, pos.z)) {
                    continue;
                }
                int64_t d2 = distance_squared(x, z, pos.x, pos.z);
                if (d2 < best) best = d2;
            }
        }
    }
    if (best > limit) return -1;
    return (int)llround(sqrt((double)best));
}
