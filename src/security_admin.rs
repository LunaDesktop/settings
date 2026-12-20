//! Włączanie/wyłączanie systemowego monitora `luna-security`.
//!
//! Flaga `/etc/luna/security.enabled` należy do roota, więc Ustawienia nie mogą
//! zapisać jej same. Najpierw `sudo -S -v` uwierzytelnia hasło administratora
//! (jedna linia stdin), a potem `sudo -n` uruchamia `luna-security set-enabled`,
//! który zapisuje flagę. Hasło nie trafia do `argv`.
//!
//! W podglądzie/testach `LUNA_SECURITY_FLAG` wskazuje zapisywalną ścieżkę —
//! wtedy zapis idzie bezpośrednio, bez `sudo`.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// Ustawia systemowy włącznik monitora, używając hasła administratora.
pub fn set_enabled_with_password(enabled: bool, admin_password: &str) -> Result<(), String> {
    // Tryb podglądu/testów: jawna ścieżka flagi, bez autoryzacji.
    if std::env::var_os("LUNA_SECURITY_FLAG").is_some() {
        return luna::security::set_system_enabled(enabled)
            .map_err(|err| format!("{}: {err}", luna::security::system_flag_path().display()));
    }

    let helper = helper_path().ok_or_else(|| {
        "luna-security not found — install the environment (scripts/install.sh)".to_owned()
    })?;
    authenticate(admin_password)?;

    let sudo = sudo_path()?;
    let child = Command::new(sudo)
        .args(["-n", "-p", ""])
        .env("PATH", libluna_services::trusted::SAFE_PATH)
        .arg("--")
        .arg(&helper)
        .arg("set-enabled")
        .arg(if enabled { "on" } else { "off" })
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| match err.kind() {
            std::io::ErrorKind::NotFound => {
                "sudo is not available — use the system authorization dialog".to_owned()
            }
            _ => format!("sudo: {err}"),
        })?;

    let output = child
        .wait_with_output()
        .map_err(|err| format!("sudo: {err}"))?;
    if output.status.success() {
        return Ok(());
    }
    Err(last_error(&output.stderr).unwrap_or_else(|| "sudo rejected the password".to_owned()))
}

/// Uwierzytelnia `sudo` osobno, żeby pomocnik nie dostał hasła na stdin.
fn authenticate(admin_password: &str) -> Result<(), String> {
    let sudo = sudo_path()?;
    let mut child = Command::new(sudo)
        .args(["-S", "-p", "", "-v"])
        .env("PATH", libluna_services::trusted::SAFE_PATH)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| match err.kind() {
            std::io::ErrorKind::NotFound => {
                "sudo is not available — use the system authorization dialog".to_owned()
            }
            _ => format!("sudo: {err}"),
        })?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(format!("{admin_password}\n").as_bytes());
    }
    let output = child
        .wait_with_output()
        .map_err(|err| format!("sudo: {err}"))?;
    if output.status.success() {
        return Ok(());
    }
    Err(last_error(&output.stderr).unwrap_or_else(|| "sudo rejected the password".to_owned()))
}

fn last_error(stderr: &[u8]) -> Option<String> {
    String::from_utf8_lossy(stderr)
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
}

/// Szuka `luna-security` wyłącznie w zaufanych katalogach systemowych.
///
/// Nie używamy `PATH`, `current_exe()` ani `LUNA_SECURITY_BIN`: pomocnik jest
/// uruchamiany jako root przez `sudo`, więc musi być root-owned i niepodmienialny.
pub fn helper_path() -> Option<PathBuf> {
    libluna_services::trusted::trusted_root_helper("luna-security")
}

/// Zaufana ścieżka `sudo` (setuid root, bez zapisu dla grupy/innych).
fn sudo_path() -> Result<PathBuf, String> {
    libluna_services::trusted::trusted_setuid_program("sudo")
        .ok_or_else(|| "sudo is not available — use the system authorization dialog".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helper_lookup_ignores_missing_paths() {
        if let Some(path) = helper_path() {
            assert!(path.is_absolute(), "pomocnik musi mieć ścieżkę bezwzględną");
            assert!(path.is_file());
        }
    }
}
