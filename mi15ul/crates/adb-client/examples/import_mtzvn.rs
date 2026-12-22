//! Import the standard theme without activating it or replacing the active theme.
use adb_client::hyperos::{deploy_mtz_via_adb, get_theme_guard_status, resolve_themes_dir};

fn main() -> Result<(), String> {
    let serial = std::env::args().nth(1).ok_or("Expected device serial")?;
    let dir = resolve_themes_dir();
    let guard = get_theme_guard_status(None, &serial);
    if guard.frozen || guard.locked {
        return Err("Theme Manager is locked".into());
    }
    let staged = deploy_mtz_via_adb(
        None,
        &serial,
        &dir.join("MTZOS4.mtz"),
        Some(&dir.join("metadata_template.json")),
        false,
        false,
        |msg| println!("{msg}"),
    )?;
    println!("{} {} modules, {} files", staged.theme_uuid, staged.module_count, staged.file_count);
    Ok(())
}
