#[test]
fn recovery_window_has_the_same_desktop_actions_as_main() {
    let mut context: tauri::Context<tauri::Wry> = tauri::generate_context!();
    let access = context.runtime_authority_mut();
    let mut failed = vec![];
    for cmd in [
        "plugin:dialog|open",
        "plugin:dialog|save",
        "plugin:opener|open_url",
        "plugin:event|listen",
        "plugin:updater|check",
        "plugin:window|minimize",
        "plugin:window|close",
        "plugin:app|version",
    ] {
        let allowed = |label: &str| {
            access
                .resolve_access(cmd, label, label, &tauri::ipc::Origin::Local)
                .is_some()
        };
        let normal = allowed("main");
        let retry = allowed("main-recovery-2");
        println!("{cmd}  main={normal}  main-recovery-2={retry}");
        assert!(normal, "invalid baseline command: {cmd}");
        if !retry {
            failed.push(cmd);
        }
    }
    assert!(failed.is_empty(), "missing recovery commands: {failed:?}");
}
