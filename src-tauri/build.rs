fn main() {
    // The LAN web binary embeds the built frontend from `../dist` at compile time.
    // Cargo-only workflows (e.g. `cargo test` on a fresh checkout) may not have built
    // it yet, so make sure the directory exists with a placeholder instead of failing.
    let dist = std::path::Path::new("../dist");
    if !dist.join("index.html").is_file() {
        let _ = std::fs::create_dir_all(dist);
        let _ = std::fs::write(
            dist.join("index.html"),
            "<!doctype html><meta charset=\"utf-8\"><title>Codex Locker</title><p>Frontend assets have not been built. Run <code>pnpm build</code>.</p>",
        );
    }
    println!("cargo:rerun-if-changed=../dist");

    tauri_build::build()
}
