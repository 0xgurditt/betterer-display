fn main() {
    println!("cargo:rerun-if-changed=native/bridge.m");
    println!("cargo:rerun-if-changed=native/bridge.h");
    cc::Build::new()
        .file("native/bridge.m")
        .flag("-fobjc-arc")
        .flag("-fmodules")
        .flag("-mmacosx-version-min=14.0")
        .flag("-Wno-deprecated-declarations")
        .flag("-Wno-unused-parameter")
        .compile("bdbridge");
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
