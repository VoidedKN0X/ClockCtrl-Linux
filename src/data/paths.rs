// SPDX-License-Identifier: GPL-3.0-only
//! Where ClockCtrl keeps things. Alarms, timers, the stopwatch, world clock cities and the app
//! lock's state live in ~/.local/share/clockctrl (Android's device-protected storage, readable
//! only by you); settings live in ~/.config/clockctrl. The next wake-up time for the wake helper
//! is written to ~/.local/state/clockctrl/wake-at.

use std::path::{Path, PathBuf};

fn ensure(p: PathBuf) -> PathBuf {
    let _ = std::fs::create_dir_all(&p);
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o700));
    p
}

/// A test run with its own data (CLOCKCTRL_DATA): a separate instance that never touches the
/// real alarms or the wake helper.
pub fn test_dir() -> Option<PathBuf> {
    crate::test_env_os("CLOCKCTRL_DATA").filter(|d| !d.is_empty()).map(PathBuf::from)
}

/// Test runs that check the autostart entry (CLOCKCTRL_TEST_AUTOSTART=1, with a temporary
/// XDG_CONFIG_HOME): they may write and remove it.
pub fn test_autostart() -> bool {
    test_dir().is_some() && crate::test_env("CLOCKCTRL_TEST_AUTOSTART").is_ok_and(|v| v == "1")
}

/// Private app storage.
pub fn files_dir() -> PathBuf {
    if let Some(d) = test_dir() {
        return ensure(d);
    }
    ensure(gtk::glib::user_data_dir().join("clockctrl"))
}

pub fn config_dir() -> PathBuf {
    if let Some(d) = test_dir() {
        return ensure(d.join("config"));
    }
    ensure(gtk::glib::user_config_dir().join("clockctrl"))
}

/// The folder the wake helper watches (see data/clockctrl-wake).
pub fn state_dir() -> PathBuf {
    if let Some(d) = test_dir() {
        return ensure(d.join("state"));
    }
    let base = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).unwrap_or_else(|| gtk::glib::home_dir().join(".local/state"));
    ensure(base.join("clockctrl"))
}

/// Writes through a temporary file, a sync and a rename, so a crash never leaves half a file.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let tmp = path.with_file_name(format!("{}.tmp", path.file_name().and_then(|n| n.to_str()).unwrap_or("file")));
    {
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}
