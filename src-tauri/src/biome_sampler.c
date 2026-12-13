#include "generator.h"

static int quart_coordinate(int block)
{
    return block / 4 - (block % 4 < 0);
}

int locator_sample_biomes(uint64_t seed, int version, int x, int z,
                          int stride, int size, int *out)
{
    Generator generator;
    int mc;
    switch (version) {
        case 12101: mc = MC_1_21_1; break;
        case 12103: mc = MC_1_21_3; break;
        default: return -1;
    }

    setupGenerator(&generator, mc, 0);
    applySeed(&generator, DIM_OVERWORLD, seed);
    for (int row = 0; row < size; row++) {
        for (int col = 0; col < size; col++) {
            int qx = quart_coordinate(x + col * stride);
            int qz = quart_coordinate(z + row * stride);
            // Depth zero approximates the surface climate. Sampling at a fixed
            // block height can return a vertical cave biome under a mountain.
            int biome = sampleBiomeNoise(&generator.bn, NULL, qx, 0, qz, NULL, SAMPLE_NO_DEPTH);
            if (biome < 0) return -1;
            out[row * size + col] =
                (biome == dripstone_caves || biome == lush_caves || biome == deep_dark) ? 255 : biome;
        }
    }
    return 0;
}

int locator_sample_relief(uint64_t seed, int version, int x, int z,
                          int size, int stride, float *out)
{
    int mc = version == 12101 ? MC_1_21_1 : MC_1_21_3;
    Generator generator;
    setupGenerator(&generator, mc, 0);
    applySeed(&generator, DIM_OVERWORLD, seed);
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
int locator_landscape_rows(uint64_t seed, int version, int x, int z, int stride,
                           int width, int rows, int *ids, float *heights)
{
    Generator g;
    setupGenerator(&g, version == 12101 ? MC_1_21_1 : MC_1_21_3, 0);
    applySeed(&g, DIM_OVERWORLD, seed);
    for (int j = 0; j < rows; ++j) {
        for (int i = 0; i < width; ++i) {
            int64_t climate[6];
            sampleBiomeNoise(&g.bn, climate, quart_coordinate(x+i*stride), 0,
                             quart_coordinate(z+j*stride), NULL, SAMPLE_NO_BIOME);
            heights[j*width+i] = climate[NP_DEPTH] / 76.0;
            climate[NP_DEPTH] = 0;
            int id = climateToBiome(g.bn.mc, (const uint64_t*)climate, NULL);
            if (id < 0) return -1;
            ids[j*width+i] = (id == dripstone_caves || id == lush_caves || id == deep_dark) ? 255 : id;
        }
    }
    return 0;
}
