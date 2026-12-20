//! Zdjęcie profilowe konta: odczyt, zapis i czyszczenie.
//!
//! # Account avatar: load, save and clear
//!
//! Zdjęcie jest zapisywane przez AccountsService (`SetIconFile`). Dzięki temu
//! greeter i ekran blokady widzą ten sam obraz bez czytania katalogów domowych.
//! Gdy AccountsService nie działa (np. minimalna instalacja), zapisujemy kopię
//! w `~/.face`, a interfejs informuje, że to wariant „tylko dla użytkownika”.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use libluna_render::wallpaper::decode_png;
use libluna_render::ImageData;

const ACCOUNTS_SERVICE: &str = "org.freedesktop.Accounts";
const ACCOUNTS_PATH: &str = "/org/freedesktop/Accounts";
const ACCOUNTS_IFACE: &str = "org.freedesktop.Accounts";
const USER_IFACE: &str = "org.freedesktop.Accounts.User";
const ACCOUNTS_BASE: &str = "/var/lib/AccountsService";

/// Gdzie udało się zapisać zdjęcie.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Saved {
    /// AccountsService przyjął plik — zdjęcie zobaczy też ekran logowania.
    System,
    /// Tylko `~/.face` (brak AccountsService).
    UserOnly,
}

/// Ścieżka ikony konta z AccountsService (albo `None`, gdy plik nie istnieje).
pub fn accounts_icon_path(login: &str) -> Option<PathBuf> {
    let base = Path::new(ACCOUNTS_BASE);
    let configured = std::fs::read_to_string(base.join("users").join(login))
        .ok()
        .and_then(|text| configured_icon(&text));
    if let Some(path) = configured {
        let path = if path.is_absolute() {
            path
        } else {
            base.join(path)
        };
        if path.is_file() {
            return Some(path);
        }
    }
    let fallback = base.join("icons").join(login);
    fallback.is_file().then_some(fallback)
}

/// Wyciąga `Icon=...` z pliku użytkownika AccountsService.
fn configured_icon(text: &str) -> Option<PathBuf> {
    let mut in_user = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            in_user = line == "[User]";
            continue;
        }
        if let Some(value) = line.strip_prefix("Icon=").filter(|_| in_user) {
            let value = value.trim();
            if !value.is_empty() {
                return Some(PathBuf::from(value));
            }
        }
    }
    None
}

/// Bieżące zdjęcie profilowe: AccountsService → `~/.face` → `~/.config/luna/avatar.png`.
pub fn current_avatar(login: &str) -> Option<Arc<ImageData>> {
    for path in candidate_paths(login) {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if let Some(image) = decode_png(&bytes) {
            return Some(Arc::new(image));
        }
    }
    None
}

fn candidate_paths(login: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(path) = accounts_icon_path(login) {
        out.push(path);
    }
    if let Some(home) = home_dir() {
        out.push(home.join(".face"));
        out.push(home.join(".config").join("luna").join("avatar.png"));
        out.push(
            home.join(".local")
                .join("share")
                .join("luna")
                .join("avatar")
                .join("current.png"),
        );
    }
    out
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// Zapisuje gotowy PNG jako zdjęcie profilowe.
pub fn save(login: &str, png: &[u8]) -> Result<Saved, String> {
    if png.is_empty() {
        return Err("empty image".to_owned());
    }
    let temp = write_temp(png)?;
    let result = match set_icon_file(login, &temp) {
        Ok(()) => Ok(Saved::System),
        Err(system_err) if service_missing(&system_err) => match write_user_face(png) {
            Ok(()) => Ok(Saved::UserOnly),
            Err(user_err) => Err(format!("{system_err}; {user_err}")),
        },
        Err(system_err) => Err(system_err),
    };
    let _ = std::fs::remove_file(&temp);
    result
}

/// Usuwa zdjęcie profilowe (powrót do inicjałów).
pub fn clear(login: &str) -> Result<Saved, String> {
    match set_icon_file(login, Path::new("")) {
        Ok(()) => {
            remove_user_face();
            Ok(Saved::System)
        }
        Err(system_err) if service_missing(&system_err) => {
            let removed = remove_user_face();
            if removed {
                Ok(Saved::UserOnly)
            } else {
                Err(system_err)
            }
        }
        Err(system_err) => Err(system_err),
    }
}

/// Czy błąd oznacza brak usługi AccountsService (a nie odmowę uprawnień).
fn service_missing(error: &str) -> bool {
    error.contains("ServiceUnknown") || error.contains("was not provided by any .service files")
}

fn write_temp(png: &[u8]) -> Result<PathBuf, String> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = dir.join("luna");
    std::fs::create_dir_all(&dir).map_err(|err| format!("{}: {err}", dir.display()))?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let path = dir.join(format!("avatar-{}-{stamp}.png", std::process::id()));
    std::fs::write(&path, png).map_err(|err| format!("{}: {err}", path.display()))?;
    Ok(path)
}

fn write_user_face(png: &[u8]) -> Result<(), String> {
    let home = home_dir().ok_or_else(|| "brak katalogu domowego".to_owned())?;
    let config = home.join(".config").join("luna");
    std::fs::create_dir_all(&config).map_err(|err| format!("{}: {err}", config.display()))?;
    std::fs::write(config.join("avatar.png"), png)
        .map_err(|err| format!("{}: {err}", config.join("avatar.png").display()))?;
    std::fs::write(home.join(".face"), png)
        .map_err(|err| format!("{}: {err}", home.join(".face").display()))
}

fn remove_user_face() -> bool {
    let Some(home) = home_dir() else {
        return false;
    };
    let mut removed = false;
    for path in [
        home.join(".face"),
        home.join(".config/luna/avatar.png"),
        home.join(".local/share/luna/avatar/current.png"),
    ] {
        if std::fs::remove_file(path).is_ok() {
            removed = true;
        }
    }
    removed
}

/// `org.freedesktop.Accounts.User.SetIconFile(path)` dla bieżącego użytkownika.
///
/// Dla aktywnej sesji lokalnej polkit zwykle pozwala zmienić własne zdjęcie bez
/// hasła; jeśli usługa lub polityka na to nie pozwalają, zwracamy błąd i
/// wywołujący decyduje o zapisie awaryjnym.
fn set_icon_file(login: &str, path: &Path) -> Result<(), String> {
    let conn =
        zbus::blocking::Connection::system().map_err(|err| format!("AccountsService: {err}"))?;
    let user_path = user_object_path(&conn, login)?;
    conn.call_method(
        Some(ACCOUNTS_SERVICE),
        user_path.as_str(),
        Some(USER_IFACE),
        "SetIconFile",
        &(path.to_string_lossy().as_ref(),),
    )
    .map_err(|err| format!("AccountsService: {err}"))?;
    Ok(())
}

fn user_object_path(conn: &zbus::blocking::Connection, login: &str) -> Result<String, String> {
    let reply = conn
        .call_method(
            Some(ACCOUNTS_SERVICE),
            ACCOUNTS_PATH,
            Some(ACCOUNTS_IFACE),
            "FindUserByName",
            &(login,),
        )
        .map_err(|err| format!("AccountsService: {err}"))?;
    let path: zbus::zvariant::OwnedObjectPath = reply
        .body()
        .deserialize()
        .map_err(|err| format!("AccountsService: {err}"))?;
    Ok(path.to_string())
}

/// Inicjały do awatara zastępczego: pierwsze litery dwóch pierwszych słów.
pub fn initials(full_name: &str, login: &str) -> String {
    let mut letters = full_name
        .split_whitespace()
        .filter_map(|word| word.chars().next())
        .filter(|ch| ch.is_alphabetic())
        .take(2);
    let mut out = String::new();
    if let Some(first) = letters.next() {
        out.extend(first.to_uppercase());
        if let Some(second) = letters.next() {
            out.extend(second.to_uppercase());
        }
    }
    if out.is_empty() {
        if let Some(ch) = login.chars().find(|ch| ch.is_alphabetic()) {
            out.extend(ch.to_uppercase());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_from_full_name_and_login() {
        assert_eq!(initials("Patryk Szkudlarek", "patryk"), "PS");
        assert_eq!(initials("", "ala"), "A");
        assert_eq!(initials("  ", "7"), "");
    }

    #[test]
    fn configured_icon_reads_only_the_user_section() {
        let text = "[User]\nIcon=/tmp/a.png\n[Other]\nIcon=/tmp/b.png\n";
        assert_eq!(configured_icon(text), Some(PathBuf::from("/tmp/a.png")));
        assert_eq!(configured_icon("Icon=/tmp/b.png\n"), None);
    }

    #[test]
    fn detects_missing_accounts_service() {
        assert!(service_missing(
            "org.freedesktop.DBus.Error.ServiceUnknown: The name was not provided"
        ));
        assert!(service_missing(
            "The name org.freedesktop.Accounts was not provided by any .service files"
        ));
        assert!(!service_missing(
            "org.freedesktop.DBus.Error.AccessDenied: denied"
        ));
    }
}
