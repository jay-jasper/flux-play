fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=native/macos_privacy_vision.m");
        cc::Build::new()
            .file("native/macos_privacy_vision.m")
            .flag("-fobjc-arc")
            .compile("flux_macos_privacy_vision");
        for fw in ["AppKit", "AVFoundation", "CoreAudio", "CoreMedia", "CoreVideo", "Vision"] {
            println!("cargo:rustc-link-lib=framework={fw}");
        }
    }
}
