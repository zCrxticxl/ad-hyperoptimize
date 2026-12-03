fn main() {
    tauri_build::build();

    // Tauri links its generated resource into binaries. Let the MSVC library
    // test harness link that same resource for the Common Controls v6 manifest.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!(
            "cargo:rustc-link-search=native={}",
            std::env::var("OUT_DIR").expect("Cargo provides OUT_DIR")
        );
    }
}
