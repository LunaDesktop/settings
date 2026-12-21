//! Systemowy wybór pliku obrazu przez XDG Desktop Portal.
//!
//! `luna-settings` pyta frontend `xdg-desktop-portal` o `FileChooser.OpenFile`
//! (z filtrem PNG i katalogiem startowym np. `~/Pictures`). Okno portalu Luna
//! pokazuje podgląd wybranego obrazu, więc użytkownik widzi tapetę przed
//! zatwierdzeniem. Gdy portalu nie ma, wywołujący wraca do wbudowanego
//! wybieraka Ustawień.

use std::collections::HashMap;
use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type as MessageType;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::MatchRule;

static NEXT_TOKEN: AtomicU64 = AtomicU64::new(1);

fn owned(value: Value<'_>) -> Result<OwnedValue, String> {
    OwnedValue::try_from(value).map_err(|err| format!("Portal: {err}"))
}

fn path_bytes(path: &Path) -> Vec<u8> {
    let mut bytes = path.as_os_str().as_bytes().to_vec();
    bytes.push(0);
    bytes
}

/// Otwiera systemowe okno wyboru pliku (tylko PNG — tapeta pulpitu jest PNG).
///
/// `Ok(Some(path))` = użytkownik wybrał plik, `Ok(None)` = anulował,
/// `Err(_)` = portal jest niedostępny (wywołujący powinien mieć fallback).
pub fn choose_png(
    title: &str,
    start_dir: Option<&Path>,
    accept_label: Option<&str>,
) -> Result<Option<PathBuf>, String> {
    let connection = Connection::session().map_err(|err| format!("D-Bus: {err}"))?;
    let token = format!(
        "luna_settings_{}_{}",
        std::process::id(),
        NEXT_TOKEN.fetch_add(1, Ordering::Relaxed)
    );

    let mut options: HashMap<String, OwnedValue> = HashMap::new();
    options.insert("handle_token".to_owned(), owned(Value::from(token))?);
    let filters: Vec<(String, Vec<(u32, String)>)> =
        vec![("PNG images".to_owned(), vec![(0u32, "*.png".to_owned())])];
    options.insert("filters".to_owned(), owned(Value::from(filters))?);
    if let Some(dir) = start_dir.filter(|dir| dir.is_dir()) {
        options.insert(
            "current_folder".to_owned(),
            owned(Value::from(path_bytes(dir)))?,
        );
    }
    if let Some(label) = accept_label {
        options.insert("accept_label".to_owned(), owned(Value::from(label))?);
    }

    // Nasłuchujemy odpowiedzi *przed* wywołaniem OpenFile — portal może wysłać
    // sygnał bardzo szybko (np. gdy okno nie może się otworzyć).
    let rule = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .interface("org.freedesktop.portal.Request")
        .map_err(|err| format!("D-Bus: {err}"))?
        .member("Response")
        .map_err(|err| format!("D-Bus: {err}"))?
        .build();
    let mut signals = MessageIterator::for_match_rule(rule, &connection, Some(16))
        .map_err(|err| format!("D-Bus: {err}"))?;

    let reply = connection
        .call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.FileChooser"),
            "OpenFile",
            &("", title, options),
        )
        .map_err(|err| format!("Portal: {err}"))?;
    let handle: OwnedObjectPath = reply
        .body()
        .deserialize()
        .map_err(|err| format!("Portal: {err}"))?;

    for message in signals.by_ref() {
        let message = message.map_err(|err| format!("Portal: {err}"))?;
        let path = message.header().path().map(|path| path.as_str().to_owned());
        if path.as_deref() != Some(handle.as_str()) {
            continue;
        }
        let (response, results): (u32, HashMap<String, OwnedValue>) = message
            .body()
            .deserialize()
            .map_err(|err| format!("Portal: {err}"))?;
        if response != 0 {
            return Ok(None);
        }
        let Some(uris) = results.get("uris").cloned() else {
            return Ok(None);
        };
        let uris = Vec::<String>::try_from(uris).map_err(|err| format!("Portal: {err}"))?;
        let Some(uri) = uris.first() else {
            return Ok(None);
        };
        return Ok(uri_to_path(uri));
    }
    Ok(None)
}

/// Zamienia URI `file://` z portalu na ścieżkę lokalną (z dekodowaniem `%XX`).
pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    Some(PathBuf::from(OsString::from_vec(percent_decode(
        rest.as_bytes(),
    ))))
}

fn percent_decode(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut index = 0;
    while index < input.len() {
        if input[index] == b'%' && index + 2 < input.len() {
            let hi = (input[index + 1] as char).to_digit(16);
            let lo = (input[index + 2] as char).to_digit(16);
            if let (Some(hi), Some(lo)) = (hi, lo) {
                out.push((hi * 16 + lo) as u8);
                index += 3;
                continue;
            }
        }
        out.push(input[index]);
        index += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_file_uri_with_escapes() {
        assert_eq!(
            uri_to_path("file:///tmp/Moje%20tapety/t%C5%82o.png"),
            Some(PathBuf::from("/tmp/Moje tapety/tło.png"))
        );
        assert_eq!(
            uri_to_path("file://localhost/home/ala/a.png"),
            Some(PathBuf::from("/home/ala/a.png"))
        );
        assert_eq!(uri_to_path("https://example.org/a.png"), None);
        assert_eq!(uri_to_path("file://relative/a.png"), None);
    }

    #[test]
    fn path_bytes_are_null_terminated() {
        let bytes = path_bytes(Path::new("/home/ala"));
        assert_eq!(bytes, b"/home/ala\0");
    }

    #[test]
    fn options_have_the_signatures_expected_by_the_portal() {
        let bytes = owned(Value::from(path_bytes(Path::new("/tmp")))).unwrap();
        assert_eq!(bytes.value_signature().to_string(), "ay");
        let filters: Vec<(String, Vec<(u32, String)>)> =
            vec![("PNG images".to_owned(), vec![(0u32, "*.png".to_owned())])];
        let filters = owned(Value::from(filters)).unwrap();
        assert_eq!(filters.value_signature().to_string(), "a(sa(us))");
        let token = owned(Value::from("luna_settings_1")).unwrap();
        assert_eq!(token.value_signature().to_string(), "s");
    }
}
