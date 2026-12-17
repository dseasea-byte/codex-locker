# Credits

Codex Locker (号柜) is an independent fork released under the MIT License. It builds on the work of two open-source projects:

## Lampese/codex-switcher

- Repository: https://github.com/Lampese/codex-switcher
- License: MIT (Copyright (c) 2026 Lampese — see `LICENSE`)
- Used as the desktop application foundation (Tauri + React + Rust account manager).

## shx2005/codex-account-switcher

- Repository: https://github.com/shx2005/codex-account-switcher
- License: MIT (Copyright (c) 2026 Haoxiang Sun — see `src-tauri/resources/codex-account/LICENSE`)
- Version 0.3.0 is vendored in `src-tauri/resources/codex-account/` and exposed in the app through the **CLI Profiles** panel. The vendored copy carries small Windows portability shims (file locking, process detection, optional POSIX-only calls).

## Bundled third-party components

- Tauri, React, Tailwind CSS and the Rust crates listed in `src-tauri/Cargo.toml` remain under their respective licenses.
