fn main() {
    println!("cargo:rustc-check-cfg=cfg(room_dev)");
    // A release with debug assertions enabled is still a release.
    if std::env::var("PROFILE").as_deref() == Ok("debug") {
        println!("cargo:rustc-cfg=room_dev");
    }
}
