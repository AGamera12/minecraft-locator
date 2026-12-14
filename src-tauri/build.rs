fn main() {
    let source = "vendor/cubiomes";
    println!("cargo:rerun-if-changed={source}");
    println!("cargo:rerun-if-changed=src/biome_sampler.c");
    let mut build = cc::Build::new();
    build
        .include(source)
        .opt_level(2)
        .flag_if_supported("-fwrapv")
        .warnings(false);
    for file in [
        "biomenoise.c",
        "biomes.c",
        "finders.c",
        "generator.c",
        "layers.c",
        "noise.c",
        "quadbase.c",
        "util.c",
    ] {
        build.file(format!("{source}/{file}"));
    }
    build.file("src/biome_sampler.c").compile("locator_biomes");
    if std::env::var("CARGO_CFG_TARGET_FAMILY").as_deref() == Ok("unix") {
        println!("cargo:rustc-link-lib=m");
    }
    tauri_build::build()
}
