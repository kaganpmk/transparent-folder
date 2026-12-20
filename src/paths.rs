use std::path::PathBuf;

fn local_app_data() -> PathBuf {
    match std::env::var("LOCALAPPDATA") {
        Ok(v) if !v.is_empty() => PathBuf::from(v),
        _ => PathBuf::from("."),
    }
}

pub fn data_root() -> PathBuf {
    let dir = local_app_data().join("TransparentFolder");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn state_file() -> PathBuf {
    data_root().join("folders.json")
}

pub fn vault_root() -> PathBuf {
    let dir = data_root().join("vault");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn icons_cache_dir() -> PathBuf {
    let dir = data_root().join("icons");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn custom_icons_dir() -> PathBuf {
    let dir = data_root().join("custom-icons");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn startup_log() -> PathBuf {
    data_root().join("startup-timing.log")
}
