use std::path::PathBuf;

/// Template library and preferences.
/// macOS keeps the original Application Support location so an existing library loads.
pub fn data_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        home.join("Library/Application Support/NotificationLab")
    }
    #[cfg(not(target_os = "macos"))]
    {
        dirs::data_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("notification-lab")
    }
}

pub fn templates_path() -> PathBuf {
    data_dir().join("templates.json")
}

pub fn prefs_path() -> PathBuf {
    data_dir().join("prefs.json")
}

pub fn socket_path() -> PathBuf {
    if let Some(runtime) = dirs::runtime_dir() {
        return runtime.join("notification-lab.sock");
    }
    std::env::temp_dir().join(format!(
        "notification-lab-{}.sock",
        std::env::var("USER").unwrap_or_else(|_| "user".into())
    ))
}

pub fn ensure_data_dir() -> std::io::Result<PathBuf> {
    let dir = data_dir();
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}
