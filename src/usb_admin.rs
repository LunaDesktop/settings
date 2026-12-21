//! Tworzenie klucza USB przez pomocnika roota `luna-usb-key`.
//!
//! Klucz instalacji leży wyłącznie w `/var/lib/luna` (root, `0600`), więc
//! zwykły użytkownik nie może samodzielnie zaszyfrować nowego klucza USB.
//! Ustawienia najpierw uwierzytelniają hasło administratora przez `sudo -S -v`,
//! a potem uruchamiają `sudo -n luna-usb-key create <login> <etykieta> <montowanie>`.
//! Standardowe wyjście pomocnika to jedna linia rejestru (`key = ...`) — bez
//! sekretu; wpis trafia do użytkownika `~/.config/luna/usb-keys.conf`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use luna::usb_key::Registry;

/// Tworzy klucz V3 na nośniku i rejestruje go dla `login`.
pub fn create_key_with_password(
    login: &str,
    label: &str,
    mount: &Path,
    admin_password: &str,
) -> Result<(), String> {
    if admin_password.is_empty() {
        return Err("Enter the administrator password".to_owned());
    }
    let helper = helper_path()
        .ok_or_else(|| "The luna-usb-key helper is missing — reinstall Luna".to_owned())?;
    authenticate(admin_password)?;

    let sudo = sudo_path()?;
    let output = Command::new(sudo)
        .args(["-n", "-p", ""])
        .env("PATH", libluna_services::trusted::SAFE_PATH)
        .arg("--")
        .arg(&helper)
        .arg("create")
        .arg(login)
        .arg(label)
        .arg(mount)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| match err.kind() {
            std::io::ErrorKind::NotFound => {
                "sudo is not available — use the system authorization dialog".to_owned()
            }
            _ => format!("sudo: {err}"),
        })?;
    if !output.status.success() {
        return Err(
            last_error(&output.stderr).unwrap_or_else(|| "sudo rejected the password".to_owned())
        );
    }
    let stdout = String::from_utf8(output.stdout)
        .map_err(|_| "luna-usb-key returned invalid output".to_owned())?;
    let registry = Registry::parse(&stdout);
    let record = registry
        .keys
        .into_iter()
        .find(|record| record.login == login)
        .ok_or_else(|| "luna-usb-key did not return a key record".to_owned())?;
    luna::usb_key::register_key_for(login, &record)
}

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

/// Pomocnik `luna-usb-key` wyłącznie z zaufanych katalogów systemowych.
pub fn helper_path() -> Option<PathBuf> {
    libluna_services::trusted::trusted_root_helper("luna-usb-key")
}

fn sudo_path() -> Result<PathBuf, String> {
    libluna_services::trusted::trusted_setuid_program("sudo")
        .ok_or_else(|| "sudo is not available — use the system authorization dialog".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helper_lookup_is_trusted_and_empty_password_is_rejected() {
        if let Some(path) = helper_path() {
            assert!(path.is_absolute());
        }
        let err = create_key_with_password("ala", "PEN", Path::new("/mnt/x"), "").unwrap_err();
        assert!(err.contains("administrator"), "{err}");
    }
}
