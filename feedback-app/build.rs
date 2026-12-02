fn main() {
    println!("cargo:rerun-if-changed=native/macos.m");
    println!("cargo:rerun-if-changed=native/macos.h");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        cc::Build::new()
            .file("native/macos.m")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .flag("-mmacosx-version-min=15.0")
            .compile("pulse_macos");
        for name in [
            "AppKit",
            "ScreenCaptureKit",
            "CoreGraphics",
            "CoreMedia",
            "Carbon",
            "AVFoundation",
        ] {
            println!("cargo:rustc-link-lib=framework={name}");
        }
    }
}
