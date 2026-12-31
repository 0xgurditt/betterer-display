fn main() {
    println!("cargo:rerun-if-changed=native/bridge.m");
    println!("cargo:rerun-if-changed=native/bridge.h");
    println!("cargo:rerun-if-changed=native/updates.m");
    println!("cargo:rerun-if-env-changed=SPARKLE_DIR");

    let mut native = cc::Build::new();
    native
        .file("native/bridge.m")
        .file("native/updates.m")
        .flag("-fobjc-arc")
        .flag("-fmodules")
        .flag("-mmacosx-version-min=14.0")
        .flag("-Wno-deprecated-declarations")
        .flag("-Wno-unused-parameter");

    if let Some(sparkle) = std::env::var_os("SPARKLE_DIR") {
        let sparkle = std::path::PathBuf::from(sparkle);
        native.flag("-F").flag(&sparkle).define("BD_HAS_SPARKLE", "1");
        println!("cargo:rustc-link-search=framework={}", sparkle.display());
        println!("cargo:rustc-link-lib=framework=Sparkle");
        println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path/../Frameworks");
    }
    native.compile("bdbridge");
    for framework in [
        "Foundation",
        "AppKit",
        "ApplicationServices",
        "Carbon",
        "ColorSync",
        "CoreGraphics",
        "CoreMedia",
        "CoreVideo",
        "IOKit",
        "IOSurface",
        "QuartzCore",
        "ScreenCaptureKit",
        "ServiceManagement",
    ] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}
