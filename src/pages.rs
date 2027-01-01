//! Strony centrum ustawień: model wierszy, akcje i odczyt danych systemowych.
//!
//! Rysowanie nie zna typów kontrolek — [`ui`](crate::ui) dostaje gotowe grupy i
//! wiersze, a kliknięcia rozwiązuje przez [`Action`]. Dzięki temu strony można
//! testować bez okna.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use libluna_core::{
    Accent, DecorationsPreference, GreeterSettings, IconTheme, LockWallpaper, OutputMode,
    PanelLook, PanelPosition, ThemePreference, TrayStyle,
};
use libluna_i18n::LunaI18n;
use libluna_plugins::{
    load_plugin_default_style, load_plugin_locale, Manifest, Placement as PluginPlacement,
    SettingValue, WidgetStyle,
};
use libluna_render::ImageData;
use libluna_widgets::IconName;
use luna::equalizer::{Preset, BANDS, MAX_GAIN_DB};
use luna::network::Security;
use luna::notifications::Placement;

use crate::app::SettingsApp;

/// Strona centrum ustawień.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    Appearance,
    #[default]
    General,
    Storage,
    Updates,
    Login,
    LockScreen,
    Notifications,
    Security,
    Language,
    Workspaces,
    Users,
    Accessibility,
    DefaultApps,
    Network,
    Bluetooth,
    Input,
    Shortcuts,
    Displays,
    Sound,
    Power,
    Printers,
    Plugins,
    System,
    About,
}

impl Page {
    pub const ALL: [Page; 24] = [
        Page::Appearance,
        Page::General,
        Page::Storage,
        Page::Updates,
        Page::Login,
        Page::LockScreen,
        Page::Notifications,
        Page::Security,
        Page::Language,
        Page::Workspaces,
        Page::Users,
        Page::Accessibility,
        Page::DefaultApps,
        Page::Network,
        Page::Bluetooth,
        Page::Input,
        Page::Shortcuts,
        Page::Displays,
        Page::Sound,
        Page::Power,
        Page::Printers,
        Page::Plugins,
        Page::System,
        Page::About,
    ];

    /// Nazwa strony dla wiersza poleceń (`luna-settings --page network`).
    pub fn slug(self) -> &'static str {
        match self {
            Page::Appearance => "appearance",
            Page::General => "general",
            Page::Storage => "storage",
            Page::Updates => "updates",
            Page::Login => "login",
            Page::LockScreen => "lock-screen",
            Page::Notifications => "notifications",
            Page::Security => "security",
            Page::Language => "language",
            Page::Workspaces => "workspaces",
            Page::Users => "users",
            Page::Accessibility => "accessibility",
            Page::DefaultApps => "default-apps",
            Page::Network => "network",
            Page::Bluetooth => "bluetooth",
            Page::Input => "input",
            Page::Shortcuts => "shortcuts",
            Page::Displays => "displays",
            Page::Sound => "sound",
            Page::Power => "power",
            Page::Printers => "printers",
            Page::Plugins => "plugins",
            Page::System => "system",
            Page::About => "about",
        }
    }

    /// Znajduje stronę po nazwie (np. z argumentu `--page`).
    pub fn by_name(name: &str) -> Option<Self> {
        let name = name.trim().to_lowercase();
        let name = match name.as_str() {
            "desktop-panel" | "desktop" | "pulpit" => "general",
            "displays" | "screen" => "displays",
            _ => name.as_str(),
        };
        Self::ALL.into_iter().find(|page| page.slug() == name)
    }

    /// Klucz tłumaczenia tytułu.
    pub fn title_key(self) -> &'static str {
        match self {
            Page::Appearance => "Appearance and Icons",
            Page::General => "Desktop and Panel",
            Page::Storage => "Storage",
            Page::Updates => "Updates",
            Page::Login => "Login Screen",
            Page::LockScreen => "Lock Screen",
            Page::Notifications => "Notifications",
            Page::Security => "Privacy and Security",
            Page::Language => "Language and Region",
            Page::Workspaces => "Workspaces",
            Page::Users => "Users",
            Page::Accessibility => "Accessibility",
            Page::DefaultApps => "Default Applications",
            Page::Network => "Network",
            Page::Bluetooth => "Bluetooth",
            Page::Input => "Input Devices",
            Page::Shortcuts => "Keyboard Shortcuts",
            Page::Displays => "Displays",
            Page::Sound => "Sound",
            Page::Power => "Power",
            Page::Printers => "Printers",
            Page::Plugins => "Plugins",
            Page::System => "System",
            Page::About => "About",
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            Page::Appearance => IconName::Palette,
            Page::General => IconName::Desktop,
            Page::Storage => IconName::Memory,
            Page::Updates => IconName::Refresh,
            Page::Login => IconName::User,
            Page::LockScreen => IconName::Lock,
            Page::Notifications => IconName::Bell,
            Page::Security => IconName::Shield,
            Page::Language => IconName::Globe,
            Page::Workspaces => IconName::Grid,
            Page::Users => IconName::Users,
            Page::Accessibility => IconName::User,
            Page::DefaultApps => IconName::App,
            Page::Network => IconName::Wifi,
            Page::Bluetooth => IconName::Bluetooth,
            Page::Input => IconName::Keyboard,
            Page::Shortcuts => IconName::Edit,
            Page::Displays => IconName::Monitor,
            Page::Sound => IconName::Volume,
            Page::Power => IconName::Power,
            Page::Printers => IconName::Printer,
            Page::Plugins => IconName::Component,
            Page::System => IconName::Settings,
            Page::About => IconName::Moon,
        }
    }
}

/// Akcja wywoływana przez kontrolkę.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    None,
    SetPreference(ThemePreference),
    SetAccent(Accent),
    SetStyle(usize),
    SetLanguage(usize),
    /// Otwiera wyszukiwany wybór (język, locale, strefa, ikony).
    OpenPicker(PickerKind),
    SetIconTheme(IconTheme),
    /// Zewnętrzny zestaw ikon freedesktop (`None` = tylko wektorowe).
    SetExternalIconSet(Option<String>),
    /// Motyw kursora XCursor (`None` = motyw pakietu/systemowy).
    SetCursorTheme(Option<String>),
    /// Rozmiar kursora w pikselach logicznych.
    SetCursorSize(u32),

    SetVolume(u8),
    ToggleMute,
    /// Wybiera domyślne wyjście audio (`wpctl set-default`).
    SetSink(u32),
    /// Wybiera domyślne wejście audio.
    SetSource(u32),
    // — Bezczynność: wygaszanie, blokada, usypianie —
    /// Ekran gaśnie po `n` sekundach bezczynności (0 = nigdy).
    SetIdleScreenOff(u32),
    /// Sesja blokuje się po `n` sekundach bezczynności (0 = nigdy).
    SetIdleLock(u32),
    /// Komputer usypia po `n` sekundach bezczynności (0 = nigdy).
    SetIdleSuspend(u32),
    /// Czy wygaszenie ekranu od razu blokuje sesję.
    ToggleLockOnBlank,
    // — Konta —
    /// Otwiera formularz dodawania konta.
    OpenAddAccount,
    /// Otwiera edycję pełnej nazwy bieżącego konta.
    EditAccount,
    /// Tworzy klucz USB na wskazanym nośniku (ścieżka punktu montowania).
    CreateUsbKey(String),
    /// Usuwa zarejestrowany klucz USB o podanym identyfikatorze.
    RemoveUsbKey(String),
    /// Otwiera formularz zmiany hasła wskazanego konta.
    OpenPasswordChange(String),
    /// Otwiera wybór pliku na zdjęcie profilowe.
    OpenAvatarPicker,
    /// Zapisuje kadr z otwartego edytora zdjęcia profilowego.
    SaveAvatar,
    /// Zamyka edytor zdjęcia profilowego bez zapisu.
    CloseAvatarEditor,
    /// Usuwa zdjęcie profilowe (powrót do inicjałów).
    RemoveAvatar,
    // — Korektor (PipeWire + LADSPA) —
    ToggleEqualizer,
    SetEqPreset(Preset),
    SetEqPreamp(i8),
    SetEqBand(usize, i8),
    /// Otwiera edytor nazwy własnego presetu (zapisuje bieżącą krzywą).
    SaveEqPreset,
    /// Stosuje własny preset użytkownika.
    ApplyEqPreset(String),
    /// Usuwa własny preset użytkownika.
    DeleteEqPreset(String),
    SetBrightness(u8),
    TogglePowerSaver,
    ToggleDnd,
    /// Tapeta ekranu logowania (indeks w [`SettingsApp::wallpapers`]).
    SetGreeterWallpaper(usize),
    /// Ekran logowania bez tapety — gradient akcentu.
    ClearGreeterWallpaper,
    SetGreeterTheme(ThemePreference),
    SetGreeterAccent(Accent),
    ToggleGreeterClock,
    /// Zapisuje szkic ekranu logowania (formularz hasła administratora).
    ApplyGreeter,
    /// Użyj tapety pulpitu (jeśli jest ustawiona).
    UseDesktopWallpaper,
    // — Ekran blokady (per użytkownik, bez roota) —
    SetLockTheme(ThemePreference),
    SetLockAccent(Accent),
    ToggleLockClock,
    SetLockWallpaper(LockWallpaper),
    // — Powiadomienia / przestrzenie —
    SetNotificationPlacement(Placement),
    /// Wysyła testowe powiadomienie do daemona `luna-shell`.
    TestNotification,
    /// Odświeża listę aktywności i politykę `luna-security`.
    RefreshSecurity,
    /// Decyzja dla oczekującej prośby `luna-security`.
    SecurityDecision {
        id: String,
        allow: bool,
    },
    /// Usuwa zapisaną decyzję dla aplikacji.
    ClearSecurityPolicy(String),
    /// Włącza/wyłącza systemowy monitor `luna-security` (wymaga hasła administratora).
    SetSecurityEnabled(bool),
    SetWorkspaceCount(usize),
    EditWorkspaceName(usize),
    /// Włącza/wyłącza przełączanie przestrzeni przez dolne rogi ekranu.
    ToggleWorkspaceCorner,
    /// Włącza/wyłącza podgląd (Super+Tab) w lewym górnym rogu.
    ToggleOverviewCorner,
    /// Otwiera wybór tapety ekranu logowania z dysku (własny piksel).
    OpenWallpaperPicker,
    /// Otwiera systemowy wybór pliku (XDG portal) dla tapety pulpitu.
    BrowseDesktopWallpaper,
    /// Otwiera systemowy wybór pliku (XDG portal) dla tapety ekranu logowania.
    BrowseGreeterWallpaper,
    /// Ustawia tapetę pulpitu z konkretnej ścieżki.
    SetDesktopWallpaperPath(PathBuf),
    /// Przywraca wbudowaną tapetę pulpitu.
    ClearDesktopWallpaper,
    /// Ustawia tapetę ekranu logowania z konkretnej ścieżki (wybór z dysku).
    SetGreeterWallpaperPath(PathBuf),
    // — Pulpit —
    /// Otwiera pole ścieżki nowego katalogu pokazywanego na pulpicie.
    AddDesktopFolder,
    /// Usuwa katalog z pulpitu (indeks w `DesktopSettings::folders`).
    RemoveDesktopFolder(usize),
    /// Włącza/wyłącza etykiety pod ikonami pulpitu.
    SetDesktopLabels(bool),
    /// Bok ikony pulpitu (48/64/80/96 px).
    SetDesktopIconSize(u32),
    // — Panel —
    /// Krawędź ekranu, do której przyklejony jest panel (góra/dół/lewa/prawa).
    SetPanelPosition(libluna_core::PanelPosition),
    /// Wygląd panelu (klasyczny Luna, pływający albo rozdzielony pasek + dock).
    SetPanelLook(libluna_core::PanelLook),
    /// Globalne menu aktywnej aplikacji na górnym pasku.
    SetGlobalMenu(bool),
    /// Wygląd paska tytułu rysowanego przez kompozytor (SSD).
    SetDecorationsPreference(DecorationsPreference),
    /// Sposób pokazywania tray’a: same ikony albo ikona + nazwa.
    SetTrayStyle(libluna_core::TrayStyle),
    /// Ustawia strefę systemową przez `pkexec timedatectl` (wymaga autoryzacji).
    ApplySystemTimezone,
    /// Włącza/wyłącza synchronizację czasu (NTP) w systemie.
    ToggleNtp,
    // — Sieć (NetworkManager przez D-Bus) —
    ToggleWifi,
    RefreshWifi,
    /// Połącz z siecią Wi-Fi na wskazanym urządzeniu.
    /// `known` = istnieje zapisany profil (sekrety są już w NetworkManagerze).
    ConnectWifi {
        device: String,
        ssid: String,
        security: Security,
        hidden: bool,
        known: bool,
    },
    ConnectEthernet(String),
    DisconnectDevice(String),
    ForgetWifi(String),
    /// Usuwa dowolny zapisany profil (także sieć poza zasięgiem).
    ForgetProfile(String),
    /// Włącza/wyłącza automatyczne łączenie z zapisanym profilem.
    SetAutoconnect {
        profile: String,
        enabled: bool,
    },
    /// Otwiera formularz IPv4 dla urządzenia przewodowego.
    OpenWiredEditor(String),
    /// Otwiera formularz nazwy sieci ukrytej.
    OpenHiddenNetwork,
    // — Ekrany —
    /// Wybiera monitor, którego dotyczą ustawienia poniżej.
    SelectMonitor(usize),
    /// Ustawia wybrany monitor jako główny (panel, launcher, nowe okna).
    SetPrimaryMonitor(usize),
    /// Ustawia siłę ciepłej korekty (night light) 0–100.
    SetNightLight(u8),
    /// Układa monitory poziomo i zapisuje pozycje.
    AutoArrangeMonitors,
    /// Przywraca domyślne ustawienia ekranów (natywny tryb, auto-układ, bez night lightu).
    ResetDisplays,
    // — Wejście (klawiatura i mysz) —
    SetRepeatDelay(u32),
    SetRepeatRate(u32),
    ToggleNaturalScroll,
    // — Bluetooth (BlueZ przez D-Bus) —
    SetBluetoothPowered {
        adapter: String,
        powered: bool,
    },
    SetBluetoothDiscovery {
        adapter: String,
        on: bool,
    },
    BluetoothPair(String),
    BluetoothConnect(String),
    BluetoothDisconnect(String),
    BluetoothRemove {
        adapter: String,
        device: String,
    },
    RefreshBluetooth,
    // — Profile zasilania (power-profiles-daemon) —
    SetPowerProfile(String),
    // — VPN (NetworkManager) —
    VpnConnect(String),
    VpnDisconnect(String),
    VpnRemove(String),
    OpenVpnImport,
    // — Drukarki (CUPS) —
    PrinterDefault(String),
    PrinterEnabled {
        name: String,
        enabled: bool,
    },
    PrinterRemove(String),
    OpenPrinterAdd,
    // — Sesje (logind) —
    SwitchSession(String),
    // — Kalibracja kolorów (colord) —
    OpenColorPicker(String),
    OpenColorImport,
    SetColorProfile(String),
    // — Dostępność —
    SetTextScale(u8),
    ToggleHighContrast,
    ToggleReduceMotion,
    // — Domyślne aplikacje (xdg-mime) —
    OpenDefaultAppPicker(usize),
    SetDefaultApp(String),
    // — Skróty klawiszowe —
    RecordShortcut(libluna_core::ShortcutAction),
    ResetShortcuts,
    /// Klik w numer wersji na stronie „O Lunie” (easter egg).
    AboutVersionClick,
    /// Przechodzi do wskazanej strony (skróty z podsumowania „Ogólne”).
    GoToPage(Page),
    /// Wraca do strony nadrzędnej (z podstrony otwartej linkiem).
    Back,
    /// Otwiera stronę z wyniku globalnego wyszukiwania (czyści frazę).
    /// `info` = trafienie z technicznej grupy — otwórz też panel Info.
    SearchResult {
        page: Page,
        info: bool,
    },
    /// Włącza/wyłącza podgląd w sekcji „Wygląd”.
    ToggleAppearancePreview,
    /// Otwiera techniczny panel informacji bieżącej strony.
    OpenInfo,
    /// Sprawdza aktualizacje w tle (`luna-store-update` / wspólny cache).
    CheckUpdates,
    /// Otwiera Sklep na stronie aktualizacji.
    OpenStoreUpdates,
    /// Otwiera podstronę ustawień wybranej wtyczki.
    OpenPluginSettings {
        plugin_id: String,
    },
    /// Zapisuje ustawienie wtyczki (`value` jako tekst: bool/number/select/text).
    SetPluginSetting {
        plugin_id: String,
        key: String,
        value: String,
    },
    /// Otwiera edytor tekstowy/liczbowy ustawienia wtyczki.
    OpenPluginSettingEditor {
        plugin_id: String,
        key: String,
    },
    /// Otwiera wybór wartości dla ustawienia typu `select`.
    OpenPluginSettingPicker {
        plugin_id: String,
        key: String,
    },
    /// Włącza/wyłącza całą wtyczkę.
    SetPluginEnabled {
        plugin_id: String,
        enabled: bool,
    },
    /// Włącza/wyłącza wyświetlanie wtyczki w danym miejscu.
    SetPluginPlacement {
        plugin_id: String,
        placement: String,
        enabled: bool,
    },
    /// Włącza/wyłącza pseudo-aplikację wtyczki w launcherze.
    SetPluginPseudoApp {
        plugin_id: String,
        enabled: bool,
    },
    /// Przełącza opcję stylu widgetu (`compact`, `show_title`, …).
    SetPluginStyleOption {
        plugin_id: String,
        option: String,
        value: bool,
    },
    /// Otwiera edycję nadpisanego koloru akcentu widgetu.
    OpenPluginAccentEditor {
        plugin_id: String,
    },
}

/// Wartość ustawienia wtyczki wczytana z konfiguracji.
#[derive(Debug, Clone, PartialEq)]
pub enum PluginSettingValue {
    Bool(bool),
    Number(f64),
    Text(String),
    Select(String),
}

/// Jedno ustawienie wtyczki wyrenderowane na stronie „Wtyczki”.
#[derive(Debug, Clone)]
pub struct PluginSettingField {
    pub key: String,
    pub kind: String,
    pub label: String,
    pub description: Option<String>,
    pub value: PluginSettingValue,
    pub options: Vec<(String, String)>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub unit: Option<String>,
}

/// Zainstalowana wtyczka (odczytana z `~/.local/share/luna/plugins`).
#[derive(Debug, Clone)]
pub struct InstalledPlugin {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub license: Option<String>,
    /// Placements declared in `plugin.json` (user can toggle each).
    pub placements: Vec<PluginPlacement>,
    /// Whether `plugin.json` asks for a launcher pseudo-app by default.
    pub pseudo_app: bool,
    /// Default widget style from `plugin.json` (`style`).
    pub style: WidgetStyle,
    pub settings: Vec<PluginSettingField>,
}

fn default_to_json(value: &SettingValue) -> serde_json::Value {
    match value {
        SettingValue::Bool(flag) => serde_json::Value::Bool(*flag),
        SettingValue::Number(number) => serde_json::Number::from_f64(*number)
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null),
        SettingValue::Text(text) => serde_json::Value::String(text.clone()),
    }
}

/// Wczytuje zainstalowane wtyczki i ich bieżącą konfigurację.
pub fn load_installed_plugins(locale: &str) -> Vec<InstalledPlugin> {
    let plugins_dir = libluna_plugins::default_plugins_dir();
    let config_dir = libluna_plugins::default_config_dir();
    let Ok(entries) = std::fs::read_dir(&plugins_dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_dir())
        .collect();
    paths.sort();
    let mut plugins = Vec::new();
    for dir in paths {
        if dir
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with('.'))
        {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(dir.join("plugin.json")) else {
            continue;
        };
        let Ok(manifest) = Manifest::from_json(&text) else {
            continue;
        };
        let config: serde_json::Value =
            std::fs::read_to_string(config_dir.join(format!("{}.json", manifest.id)))
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or_else(|| serde_json::json!({}));
        let translations = load_plugin_locale(&dir, locale);
        let mut settings = Vec::new();
        for spec in &manifest.settings {
            let label = spec
                .label_key
                .as_deref()
                .and_then(|key| translations.get(key))
                .cloned()
                .unwrap_or_else(|| {
                    if spec.label.trim().is_empty() {
                        spec.key.clone()
                    } else {
                        spec.label.clone()
                    }
                });
            let description = spec
                .description_key
                .as_deref()
                .and_then(|key| translations.get(key))
                .cloned()
                .or_else(|| spec.description.clone());
            let raw = config
                .get(&spec.key)
                .cloned()
                .or_else(|| spec.default.as_ref().map(default_to_json));
            let value = match spec.kind_str() {
                "bool" => PluginSettingValue::Bool(
                    raw.as_ref()
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false),
                ),
                "number" => {
                    let number = raw.as_ref().and_then(|value| match value {
                        serde_json::Value::Number(number) => number.as_f64(),
                        serde_json::Value::String(text) => text.trim().parse::<f64>().ok(),
                        _ => None,
                    });
                    PluginSettingValue::Number(number.unwrap_or(0.0))
                }
                "select" => {
                    let current = raw
                        .as_ref()
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned)
                        .or_else(|| spec.options.first().map(|o| o.value().to_owned()))
                        .unwrap_or_default();
                    PluginSettingValue::Select(current)
                }
                _ => PluginSettingValue::Text(
                    raw.as_ref()
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned)
                        .unwrap_or_default(),
                ),
            };
            let options = spec
                .options
                .iter()
                .map(|option| (option.value().to_owned(), option.label().to_owned()))
                .collect();
            settings.push(PluginSettingField {
                key: spec.key.clone(),
                kind: spec.kind_str().to_owned(),
                label,
                description,
                value,
                options,
                min: spec.min,
                max: spec.max,
                unit: spec.unit.clone(),
            });
        }
        plugins.push(InstalledPlugin {
            id: manifest.id.clone(),
            name: manifest.display_name(locale),
            version: manifest.version.clone(),
            author: manifest.author.clone(),
            description: manifest.display_description(locale),
            license: manifest.license.clone(),
            placements: manifest.placements.clone(),
            pseudo_app: manifest.pseudo_app,
            style: load_plugin_default_style(&dir, &manifest),
            settings,
        });
    }
    plugins.sort_by_cached_key(|plugin| plugin.name.to_lowercase());
    plugins
}

/// Format liczby w polu ustawienia (bez zbędnych zer).
pub fn format_plugin_number(value: f64) -> String {
    format!("{value}")
}

/// Rodzaj wyszukiwanego wyboru.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerKind {
    Language,
    Locale,
    Timezone,
    IconSet,
    /// Rozdzielczość wybranego monitora.
    Resolution,
    /// Odświeżanie dla wybranej rozdzielczości.
    Refresh,
    /// Skala interfejsu monitora (100–200%).
    Scale,
    /// Profil kolorów dla wybranego urządzenia colord (`SettingsApp::color_target`).
    ColorProfile,
    /// Domyślna aplikacja dla kategorii (`SettingsApp::default_app_target`).
    DefaultApp,
    /// Styl wyglądu z katalogów `luna/themes` (`SettingsApp::styles`).
    Style,
    /// Czcionka interfejsu (`SettingsApp::font_families`).
    Font,
    /// Czcionka monospace (kod, terminal).
    MonoFont,
    /// Przeglądarka plików z fontami — instalacja z dysku.
    FontFile,
    /// Motyw kursora XCursor (`SettingsApp::cursor_themes`).
    CursorTheme,
    /// Rozmiar kursora (`libluna_core::cursor::CURSOR_SIZES`).
    CursorSize,
    /// Wygląd przycisków okna (domyślne / z motywu / kolorowe).
    Decorations,
    /// Wybór wartości ustawienia wtyczki (`SettingsApp::plugin_select_target`).
    PluginSetting,
}

/// Do czego należy wybrany akcent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccentTarget {
    /// Akcent całego środowiska (zapis w `theme.conf` użytkownika).
    Desktop,
    /// Akcent ekranu logowania (`/etc/luna/greeter.conf`).
    Greeter,
    /// Akcent ekranu blokady (`~/.config/luna/lock.conf`).
    Lock,
}

/// Który suwak przeciągamy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliderKind {
    Volume,
    Brightness,
    NightLight,
    /// Przedwzmacniacz korektora (0–100 % → −12…+12 dB).
    EqPreamp,
    /// Pasmo korektora o wskazanym indeksie.
    EqBand(usize),
}

impl SliderKind {
    /// Suwak 0–100 % → wzmocnienie w dB (zakres ±[`MAX_GAIN_DB`]).
    pub fn eq_db(percent: u8) -> i8 {
        let db = (percent as f32 / 100.0) * 2.0 * MAX_GAIN_DB - MAX_GAIN_DB;
        db.round() as i8
    }

    /// dB → pozycja suwaka 0–1.
    pub fn eq_position(db: f32) -> f64 {
        ((db + MAX_GAIN_DB) / (2.0 * MAX_GAIN_DB)).clamp(0.0, 1.0) as f64
    }
}

/// Kontrolka w wierszu ustawień.
#[derive(Debug, Clone)]
pub enum Control {
    /// Tylko tytuł/podtytuł (wiersz informacyjny).
    None,
    /// Wartość po prawej stronie.
    Value(String),
    Switch(bool),
    Slider {
        kind: SliderKind,
        value: f64,
    },
    /// Segmentowy przełącznik; `actions[i]` odpowiada opcji `i`.
    Segmented {
        options: Vec<String>,
        selected: usize,
        actions: Vec<Action>,
    },
    /// Paleta akcentów (indeks w [`Accent::ALL`]).
    Accents {
        selected: usize,
        target: AccentTarget,
    },
    /// Pojedynczy wybór („ptaszek”) — np. wybór tapety ekranu logowania.
    Check(bool),
    /// Pole wyboru otwierające wyszukiwany picker (splitbutton z chevronem).
    Select {
        value: String,
    },
    /// Pasek podglądu ikon (styl ikon).
    IconStrip(Vec<IconName>),
    /// Trzy karty wyboru wyglądu: Jasny / Ciemny / Automatyczny.
    ThemeCards {
        options: Vec<String>,
        selected: usize,
        actions: Vec<Action>,
    },
    /// Podgląd motywu (mini-okno) ze przełącznikiem podglądu.
    ThemePreview {
        accent: Accent,
        icons: Vec<IconName>,
        on: bool,
    },
    /// Wiersz z chevronem po prawej (podstrona / szczegóły).
    Chevron,
    /// Mały przycisk z samą ikoną po prawej stronie wiersza.
    IconButton(IconName),
    /// Miniatura tapety z zaznaczeniem.
    Wallpaper {
        path: PathBuf,
        selected: bool,
    },
    /// Pozioma galeria tapet (szybki wybór).
    WallpaperGallery {
        tiles: Vec<WallpaperTile>,
    },
    /// Graficzny wybór krawędzi panelu (góra/dół/lewo/prawo).
    PanelPosition {
        options: Vec<String>,
        selected: usize,
        actions: Vec<Action>,
    },
    /// Graficzny wybór wyglądu panelu (klasyczny / pływający).
    PanelLook {
        options: Vec<String>,
        selected: usize,
        actions: Vec<Action>,
    },
    /// Okrągłe zdjęcie profilowe (albo inicjały, gdy nie ma pliku).
    Avatar {
        image: Option<Arc<ImageData>>,
        initials: String,
    },
    Button {
        label: String,
        suggested: bool,
    },
    /// Kilka przycisków w jednym wierszu (np. akcje urządzenia).
    Buttons {
        labels: Vec<String>,
        actions: Vec<Action>,
        /// Indeks przycisku sugerowanego (`usize::MAX` = żaden).
        suggested: usize,
    },
    /// Graficzny korektor: pionowe paski pasm (jak na konsoli mikserskiej).
    Equalizer {
        bands: [f32; BANDS],
        /// Aktywnie przeciągane pasmo (podświetlenie).
        active: Option<usize>,
    },
}

/// Kafel tapety w galerii szybkiego wyboru (`path: None` = wbudowana grafika).
#[derive(Debug, Clone)]
pub struct WallpaperTile {
    pub path: Option<PathBuf>,
    pub label: String,
    pub selected: bool,
    pub action: Action,
}

/// Monitor na grafice układu (współrzędne logiczne z Selene).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorTile {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub x: i32,
    pub y: i32,
    pub enabled: bool,
    pub selected: bool,
    /// Główny monitor (panel, launcher, nowe okna).
    pub primary: bool,
}

/// Wiersz ustawień.
#[derive(Debug, Clone)]
pub struct Row {
    pub title: String,
    pub subtitle: Option<String>,
    pub control: Control,
    pub action: Action,
    /// Opcjonalny element wiodący po lewej (kafelek ikony albo krótki glif).
    pub leading: Option<RowLeading>,
}

/// Element wiodący wiersza (np. ikona stylu, „Aa”, „{}”).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowLeading {
    Icon(IconName),
    Text(String),
}

/// Grupa ustawień.
#[derive(Debug, Clone)]
pub struct Group {
    pub title: String,
    pub rows: Vec<Row>,
    /// Grupa techniczna („Configuration”/„Information”) — pokazywana w panelu Info,
    /// a nie w głównej treści strony.
    pub info: bool,
}

fn row(title: impl Into<String>, control: Control, action: Action) -> Row {
    Row {
        title: title.into(),
        subtitle: None,
        control,
        action,
        leading: None,
    }
}

fn row_sub(
    title: impl Into<String>,
    subtitle: impl Into<String>,
    control: Control,
    action: Action,
) -> Row {
    Row {
        title: title.into(),
        subtitle: Some(subtitle.into()),
        control,
        action,
        leading: None,
    }
}

fn value_row(title: impl Into<String>, value: impl Into<String>) -> Row {
    row(title, Control::Value(value.into()), Action::None)
}

fn info_row(title: impl Into<String>, subtitle: impl Into<String>) -> Row {
    row_sub(title, subtitle, Control::None, Action::None)
}

fn group(title: impl Into<String>, rows: Vec<Row>) -> Group {
    Group {
        title: title.into(),
        rows,
        info: false,
    }
}

fn info_group(title: impl Into<String>, rows: Vec<Row>) -> Group {
    Group {
        title: title.into(),
        rows,
        info: true,
    }
}

/// Wiersz z kilkoma przyciskami (akcje urządzenia, drukarki).
fn row_buttons(
    title: impl Into<String>,
    subtitle: impl Into<String>,
    labels: Vec<String>,
    actions: Vec<Action>,
) -> Row {
    row_sub(
        title,
        subtitle,
        Control::Buttons {
            labels,
            actions,
            suggested: usize::MAX,
        },
        Action::None,
    )
}

/// Wiersz otwierający podstronę (chevron po prawej, klik w cały wiersz).
fn subpage_row(title: impl Into<String>, target: Page) -> Row {
    row(title, Control::Chevron, Action::GoToPage(target))
}

/// Grupa linków do podstron (np. „Więcej ustawień”).
fn subpages(title: impl Into<String>, pages: &[Page], i18n: &LunaI18n) -> Group {
    group(
        title,
        pages
            .iter()
            .map(|page| subpage_row(i18n.tr(page.title_key()), *page))
            .collect(),
    )
}

/// Buduje grupy i wiersze dla aktywnej strony.
pub fn groups(app: &SettingsApp) -> Vec<Group> {
    groups_for(app, app.page)
}

/// Grupy i wiersze dla dowolnej strony (bez zmieniania `app.page`).
pub fn groups_for(app: &SettingsApp, page: Page) -> Vec<Group> {
    match page {
        Page::Appearance => appearance(app),
        Page::General => general(app),
        Page::Storage => storage(app),
        Page::Updates => updates(app),
        Page::Notifications => notifications(app),
        Page::Security => security(app),
        Page::Language => language(app),
        Page::Login => login(app),
        Page::LockScreen => lock_screen(app),
        Page::Workspaces => workspaces(app),
        Page::Users => users(app),
        Page::Accessibility => accessibility(app),
        Page::DefaultApps => default_apps(app),
        Page::Network => network(app),
        Page::Bluetooth => bluetooth(app),
        Page::Input => input(app),
        Page::Shortcuts => shortcuts(app),
        Page::Displays => displays(app),
        Page::Sound => sound(app),
        Page::Power => power(app),
        Page::Printers => printers(app),
        Page::Plugins => match &app.plugin_detail {
            Some(plugin_id) => plugin_settings_page(app, plugin_id),
            None => plugins_page(app),
        },
        Page::System => system(app),
        Page::About => about(app),
    }
}

/// Grupy widoczne w głównej treści strony (bez technicznych szczegółów).
pub fn content_groups(app: &SettingsApp) -> Vec<Group> {
    groups(app)
        .into_iter()
        .filter(|group| !group.info)
        .collect()
}

/// Grupy techniczne dla panelu Info (konfiguracja, ścieżki, backendy).
pub fn info_groups(app: &SettingsApp) -> Vec<Group> {
    groups(app).into_iter().filter(|group| group.info).collect()
}

/// Pojedynczy wynik wyszukiwania ustawień (wiersz z dowolnej strony).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub page: Page,
    /// Nazwa grupy, w której znajduje się wiersz.
    pub group: String,
    pub title: String,
    pub subtitle: Option<String>,
    /// Grupa techniczna (widoczna w panelu Info, nie w treści).
    pub info: bool,
}

/// Grupy wyświetlane w treści: strona albo wyniki wyszukiwania.
pub fn display_groups(app: &SettingsApp) -> Vec<Group> {
    if app.nav_query.text().trim().is_empty() {
        content_groups(app)
    } else if app.search_results.is_empty() {
        // Zabezpieczenie: tekst ustawiony bez `rebuild_nav` (np. testy).
        search_groups(app)
    } else {
        app.search_results.clone()
    }
}

/// Wyszukuje frazę we wszystkich stronach, grupach i wierszach.
pub fn search_hits(app: &SettingsApp, query: &str) -> Vec<SearchHit> {
    let needle = fold(query.trim());
    if needle.is_empty() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for page in Page::ALL {
        let page_matches = fold(&app.tr(page.title_key())).contains(&needle);
        for group in groups_for(app, page) {
            let group_matches = fold(&group.title).contains(&needle);
            for row in &group.rows {
                let row_matches = fold(&row.title).contains(&needle)
                    || row
                        .subtitle
                        .as_deref()
                        .is_some_and(|subtitle| fold(subtitle).contains(&needle));
                if page_matches || group_matches || row_matches {
                    hits.push(SearchHit {
                        page,
                        group: group.title.clone(),
                        title: row.title.clone(),
                        subtitle: row.subtitle.clone(),
                        info: group.info,
                    });
                }
            }
        }
    }
    hits
}

/// Buduje karty wyników dla bieżącej frazy (grupowane po stronie).
pub fn search_groups(app: &SettingsApp) -> Vec<Group> {
    let hits = search_hits(app, app.nav_query.text());
    if hits.is_empty() {
        return vec![group(
            app.tr("No results"),
            vec![info_row(
                app.tr("No matching settings"),
                app.tr("Try a different word"),
            )],
        )];
    }
    let mut groups = Vec::new();
    for page in Page::ALL {
        let mut rows = Vec::new();
        for hit in hits.iter().filter(|hit| hit.page == page) {
            let subtitle = match hit.subtitle.as_deref() {
                Some(subtitle) if !subtitle.is_empty() => {
                    format!("{} · {subtitle}", hit.group)
                }
                _ => hit.group.clone(),
            };
            rows.push(row_sub(
                hit.title.clone(),
                subtitle,
                Control::Value("›".to_owned()),
                Action::SearchResult {
                    page,
                    info: hit.info,
                },
            ));
        }
        if !rows.is_empty() {
            groups.push(group(app.tr(page.title_key()), rows));
        }
    }
    groups
}

/// Składa tekst do porównań: małe litery i bez polskich znaków diakrytycznych.
fn fold(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|ch| match ch {
            'ą' => 'a',
            'ć' => 'c',
            'ę' => 'e',
            'ł' => 'l',
            'ń' => 'n',
            'ó' => 'o',
            'ś' => 's',
            'ź' | 'ż' => 'z',
            'ä' => 'a',
            'ö' => 'o',
            'ü' => 'u',
            'ß' => 's',
            other => other,
        })
        .collect()
}

fn appearance(app: &SettingsApp) -> Vec<Group> {
    let current_style = app
        .style
        .as_deref()
        .and_then(|id| app.styles.iter().find(|style| style.id == id));
    let mode = vec![app.tr("Light"), app.tr("Dark"), app.tr("Auto")];
    let mode_actions = vec![
        Action::SetPreference(ThemePreference::Light),
        Action::SetPreference(ThemePreference::Dark),
        Action::SetPreference(ThemePreference::System),
    ];
    let mode_selected = match app.theme_pref {
        ThemePreference::Light => 0,
        ThemePreference::Dark => 1,
        ThemePreference::System => 2,
    };

    let theme_rows = vec![
        row_sub(
            app.tr("System theme"),
            app.tr("Choose the color mode of the system and applications"),
            Control::ThemeCards {
                options: mode,
                selected: mode_selected,
                actions: mode_actions,
            },
            Action::None,
        ),
        row_sub(
            app.tr("Accent color"),
            app.tr("Used in the interface, highlights and active elements"),
            Control::Accents {
                selected: Accent::ALL
                    .iter()
                    .position(|a| *a == app.accent)
                    .unwrap_or(0),
                target: AccentTarget::Desktop,
            },
            Action::None,
        ),
    ];

    let mut style_rows = Vec::new();
    if !app.styles.is_empty() {
        // Trzy motywy: Domyślny (wbudowany) + Pastel + Aurora. Każdy z nich
        // reaguje na „Tryb motywu” (jasny / ciemny / auto) powyżej.
        let current = current_style
            .map(|style| style.name.clone())
            .unwrap_or_else(|| app.tr("Default"));
        style_rows.push(
            row_sub(
                app.tr("Interface style"),
                app.tr("Choose the visual style of components"),
                Control::Select { value: current },
                Action::OpenPicker(PickerKind::Style),
            )
            .icon(IconName::Layers),
        );
    }
    style_rows.push(
        row_sub(
            app.tr("Preview"),
            app.tr("Quick preview of the selected style and accent"),
            Control::ThemePreview {
                accent: app.accent,
                icons: vec![
                    IconName::Files,
                    IconName::Terminal,
                    IconName::Settings,
                    IconName::Globe,
                    IconName::Music,
                    IconName::Image,
                ],
                on: app.appearance_preview,
            },
            Action::ToggleAppearancePreview,
        )
        .icon(IconName::Layers),
    );

    let selected = IconTheme::ALL
        .iter()
        .position(|theme| *theme == app.icons.theme)
        .unwrap_or(0);
    let options = vec![app.tr("Luna (pastel)"), app.tr("Monochrome")];
    let actions = IconTheme::ALL
        .iter()
        .map(|theme| Action::SetIconTheme(*theme))
        .collect();
    let preview = vec![
        IconName::Files,
        IconName::Terminal,
        IconName::Settings,
        IconName::Globe,
        IconName::Music,
        IconName::Image,
        IconName::Wifi,
        IconName::Moon,
    ];
    let external = app
        .external_icon_label
        .clone()
        .unwrap_or_else(|| app.tr("Vector icons (Luna)"));
    let theme_assets = current_style.map(|style| &style.assets);
    let mut supplied_assets = Vec::new();
    if let Some(assets) = theme_assets {
        if assets.icon_theme.is_some() {
            supplied_assets.push(app.tr("icons"));
        }
        if assets.cursor_theme.is_some() {
            supplied_assets.push(app.tr("cursor"));
        }
        if assets.font_regular.is_some() {
            supplied_assets.push(app.tr("interface font"));
        }
        if assets.font_mono.is_some() {
            supplied_assets.push(app.tr("monospace font"));
        }
    }
    let asset_summary = if supplied_assets.is_empty() {
        app.tr("Uses your separately selected icons and fonts; no bundled cursor")
    } else {
        format!(
            "{}: {}",
            app.tr("Provided by this theme"),
            supplied_assets.join(", ")
        )
    };
    style_rows.push(
        row_sub(
            app.tr("Theme components"),
            asset_summary,
            Control::Chevron,
            Action::OpenInfo,
        )
        .icon(IconName::Component),
    );

    let dirs = app
        .icon_dirs
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(" · ");

    let font_name = if app.font_name.is_empty() {
        app.tr("System default")
    } else {
        app.font_name.clone()
    };
    let mono_name = if app.mono_font_name.is_empty() {
        app.tr("System default")
    } else {
        app.mono_font_name.clone()
    };
    let font_rows = vec![
        row_sub(
            app.tr("Interface font"),
            app.tr("Used by the panel, windows and applications"),
            Control::Select { value: font_name },
            Action::OpenPicker(PickerKind::Font),
        )
        .glyph("Aa"),
        row_sub(
            app.tr("Monospace font"),
            app.tr("Used by the code editor, terminal and logs"),
            Control::Select { value: mono_name },
            Action::OpenPicker(PickerKind::MonoFont),
        )
        .glyph("{}"),
        row_sub(
            app.tr("Install from disk"),
            app.tr("Add a .ttf or .otf file and use it right away"),
            Control::Button {
                label: app.tr("Browse…"),
                suggested: false,
            },
            Action::OpenPicker(PickerKind::FontFile),
        )
        .icon(IconName::Download),
    ];

    let cursor_assets = current_style.and_then(|style| style.assets.cursor_theme.as_ref());
    let cursor_theme_value = match &app.cursor.theme {
        Some(name) => app
            .cursor_themes
            .iter()
            .find(|theme| &theme.name == name)
            .and_then(|theme| theme.title.clone())
            .unwrap_or_else(|| name.clone()),
        None if cursor_assets.is_some() => {
            format!("{} ({})", app.tr("Theme default"), app.tr("from theme"))
        }
        None => app.tr("System default"),
    };
    let cursor_size = app.cursor.size.unwrap_or(24);
    let cursor_sizes = [16u32, 20, 24, 32, 40, 48];
    let cursor_rows = vec![
        row_sub(
            app.tr("Cursor theme"),
            app.tr("XCursor theme used by the session and applications"),
            Control::Select {
                value: cursor_theme_value,
            },
            Action::OpenPicker(PickerKind::CursorTheme),
        ),
        row_sub(
            app.tr("Cursor size"),
            app.tr("Size in logical pixels"),
            Control::Segmented {
                options: cursor_sizes
                    .iter()
                    .map(|size| format!("{size} px"))
                    .collect(),
                selected: cursor_sizes
                    .iter()
                    .position(|size| *size == cursor_size)
                    .unwrap_or(2),
                actions: cursor_sizes
                    .iter()
                    .map(|size| Action::SetCursorSize(*size))
                    .collect(),
            },
            Action::None,
        ),
    ];

    let decorations_label = match app.window_settings.decorations {
        DecorationsPreference::Default => app.tr("Default decorations"),
        DecorationsPreference::Theme => app.tr("Theme decorations"),
        DecorationsPreference::Colorful => app.tr("Colored buttons"),
    };
    let windows_rows = vec![row_sub(
        app.tr("Window decorations"),
        app.tr("Defaults, the active theme, or forced colored buttons"),
        Control::Select {
            value: decorations_label,
        },
        Action::OpenPicker(PickerKind::Decorations),
    )
    .icon(IconName::Desktop)];

    vec![
        group(String::new(), theme_rows),
        group(String::new(), style_rows),
        group(app.tr("Fonts"), font_rows),
        group(
            app.tr("Icons"),
            vec![
                row_sub(
                    app.tr("Icon style"),
                    app.tr("Pastel illustrations or monochrome icons"),
                    Control::Segmented {
                        options,
                        selected,
                        actions,
                    },
                    Action::None,
                )
                .icon(IconName::Palette),
                row_sub(
                    app.tr("External icon set"),
                    app.tr("Global for the whole environment; installed in the icon directories below"),
                    Control::Select { value: external },
                    Action::OpenPicker(PickerKind::IconSet),
                )
                .icon(IconName::Globe),
                row(app.tr("Preview"), Control::IconStrip(preview), Action::None),
            ],
        ),
        group(app.tr("Cursor"), cursor_rows),
        group(app.tr("Windows"), windows_rows),
        info_group(
            app.tr("Information"),
            vec![
                info_row(
                    app.tr("Icons are vector-based"),
                    app.tr("The style changes colors; an external set replaces application and place icons"),
                ),
                value_row(app.tr("Installed icon sets"), app.icon_sets.len().to_string()),
                info_row(app.tr("Icon directories"), dirs),
            ],
        ),
    ]
}

/// Zużycie dysku i pamięci RAM (odczytywane poza pętlą klatki).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StorageInfo {
    pub total: u64,
    pub used: u64,
    pub avail: u64,
    pub ram_total: u64,
    pub ram_available: u64,
}

/// Odczytuje zajętość dysku `/` (`df`) oraz pamięci RAM (`/proc/meminfo`).
pub fn storage_usage() -> Option<StorageInfo> {
    let (total, used, avail) = disk_usage("/")?;
    let (ram_total, ram_available) = memory_usage().unwrap_or((0, 0));
    Some(StorageInfo {
        total,
        used,
        avail,
        ram_total,
        ram_available,
    })
}

fn disk_usage(path: &str) -> Option<(u64, u64, u64)> {
    let output = std::process::Command::new("df")
        .args(["-B1", "--output=size,used,avail"])
        .arg(path)
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let line = text.lines().nth(1)?;
    let mut fields = line.split_whitespace();
    let total = fields.next()?.parse().ok()?;
    let used = fields.next()?.parse().ok()?;
    let avail = fields.next()?.parse().ok()?;
    Some((total, used, avail))
}

fn memory_usage() -> Option<(u64, u64)> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let mut total = 0u64;
    let mut available = 0u64;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total = rest.split_whitespace().next()?.parse::<u64>().ok()? * 1024;
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            available = rest.split_whitespace().next()?.parse::<u64>().ok()? * 1024;
        }
    }
    (total > 0).then_some((total, available))
}

/// Formatuje bajty w jednostkach dziesiętnych (KB, MB, GB, TB).
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit + 1 < UNITS.len() {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Strona „Ogólne”: pulpit, tapeta i panel (z podglądem na żywo).
fn general(app: &SettingsApp) -> Vec<Group> {
    let current_wallpaper = app.desktop_wallpaper.clone();

    // Szybki wybór: wbudowana grafika + aktualna tapeta + propozycje z systemu.
    let mut tiles = vec![WallpaperTile {
        path: None,
        label: app.tr("Built-in wallpaper"),
        selected: current_wallpaper.is_none(),
        action: Action::ClearDesktopWallpaper,
    }];
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(current) = &current_wallpaper {
        candidates.push(current.clone());
    }
    for path in app.wallpapers.iter() {
        if !candidates.contains(path) {
            candidates.push(path.clone());
        }
    }
    for path in candidates.into_iter().take(3) {
        let selected = current_wallpaper.as_deref() == Some(path.as_path());
        let label = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| wallpaper_label(&path));
        tiles.push(WallpaperTile {
            label,
            path: Some(path.clone()),
            selected,
            action: Action::SetDesktopWallpaperPath(path),
        });
    }

    let wallpaper_rows = vec![
        row_sub(
            app.tr("Desktop wallpaper"),
            current_wallpaper
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| app.tr("Built-in graphic")),
            Control::Button {
                label: app.tr("Browse…"),
                suggested: true,
            },
            Action::BrowseDesktopWallpaper,
        )
        .icon(IconName::Image),
        row_sub(
            app.tr("Quick pick"),
            app.tr("Pick a wallpaper from your pictures and system collections"),
            Control::WallpaperGallery { tiles },
            Action::None,
        ),
    ];

    let mut desktop_rows = Vec::new();
    for (index, folder) in app.desktop.folders.iter().enumerate() {
        let label = folder
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| folder.display().to_string());
        desktop_rows.push(
            row_sub(
                label,
                folder.display().to_string(),
                Control::Button {
                    label: app.tr("Remove"),
                    suggested: false,
                },
                Action::RemoveDesktopFolder(index),
            )
            .icon(IconName::Folder),
        );
    }
    desktop_rows.push(
        row_sub(
            app.tr("Desktop folders"),
            app.tr("Folders whose contents are shown on the desktop"),
            Control::Button {
                label: app.tr("Add folder…"),
                suggested: false,
            },
            Action::AddDesktopFolder,
        )
        .icon(IconName::Folder),
    );
    desktop_rows.push(
        row_sub(
            app.tr("Show icon labels"),
            app.tr("File names under the icons"),
            Control::Switch(app.desktop.labels),
            Action::SetDesktopLabels(!app.desktop.labels),
        )
        .icon(IconName::Desktop),
    );
    let sizes = [48u32, 64, 80, 96];
    desktop_rows.push(
        row_sub(
            app.tr("Desktop icon size"),
            app.tr("Size of files, folders and shortcuts"),
            Control::Segmented {
                options: sizes.iter().map(|size| format!("{size} px")).collect(),
                selected: sizes
                    .iter()
                    .position(|size| (*size as f32 - app.desktop.icon_size).abs() < 1.0)
                    .unwrap_or(1),
                actions: sizes
                    .iter()
                    .map(|size| Action::SetDesktopIconSize(*size))
                    .collect(),
            },
            Action::None,
        )
        .icon(IconName::Grid),
    );

    let panel_rows = vec![
        row_sub(
            app.tr("Position"),
            app.tr("Where the panel sits on the screen"),
            Control::PanelPosition {
                options: vec![
                    app.tr("Top"),
                    app.tr("Bottom"),
                    app.tr("Left"),
                    app.tr("Right"),
                ],
                selected: PanelPosition::ALL
                    .iter()
                    .position(|position| *position == app.panel.position)
                    .unwrap_or(0),
                actions: PanelPosition::ALL
                    .iter()
                    .map(|position| Action::SetPanelPosition(*position))
                    .collect(),
            },
            Action::None,
        )
        .icon(IconName::Monitor),
        row_sub(
            app.tr("Panel look"),
            app.tr("A full-width bar, floating bar, or split top bar and dock"),
            Control::PanelLook {
                options: vec![app.tr("Luna"), app.tr("Floating"), app.tr("Split")],
                selected: match app.panel.look {
                    PanelLook::Luna => 0,
                    PanelLook::Floating => 1,
                    PanelLook::Split => 2,
                },
                actions: vec![
                    Action::SetPanelLook(PanelLook::Luna),
                    Action::SetPanelLook(PanelLook::Floating),
                    Action::SetPanelLook(PanelLook::Split),
                ],
            },
            Action::None,
        )
        .icon(IconName::Desktop),
        row_sub(
            app.tr("Global menu"),
            app.tr("Show the active application menu in the top bar"),
            Control::Switch(app.panel.global_menu),
            Action::SetGlobalMenu(!app.panel.global_menu),
        )
        .icon(IconName::Menu),
        row_sub(
            app.tr("Tray"),
            app.tr("Show only icons or icon with the application name"),
            Control::Segmented {
                options: vec![app.tr("Icons"), app.tr("Icon and name")],
                selected: match app.panel.tray {
                    TrayStyle::Icons => 0,
                    TrayStyle::IconsAndLabels => 1,
                },
                actions: vec![
                    Action::SetTrayStyle(TrayStyle::Icons),
                    Action::SetTrayStyle(TrayStyle::IconsAndLabels),
                ],
            },
            Action::None,
        )
        .icon(IconName::Grid),
    ];

    vec![
        group(app.tr("Wallpaper"), wallpaper_rows),
        group(app.tr("Panel"), panel_rows),
        group(app.tr("Desktop"), desktop_rows),
        subpages(
            app.tr("More settings"),
            &[
                Page::Workspaces,
                Page::Login,
                Page::LockScreen,
                Page::DefaultApps,
            ],
            &app.i18n().borrow(),
        ),
    ]
}

/// Strona „Pamięć”: zajętość dysku i pamięci RAM.
fn storage(app: &SettingsApp) -> Vec<Group> {
    let Some(info) = app.storage else {
        return vec![group(
            app.tr("Storage"),
            vec![info_row(
                app.tr("Storage information unavailable"),
                app.tr("Could not read disk usage"),
            )],
        )];
    };
    let percent = |part: u64, whole: u64| {
        if whole == 0 {
            "—".to_owned()
        } else {
            format!("{:.0} %", part as f64 / whole as f64 * 100.0)
        }
    };

    vec![
        group(
            app.tr("Disk"),
            vec![
                value_row(app.tr("Total"), format_bytes(info.total)),
                value_row(
                    app.tr("Used"),
                    format!(
                        "{} ({})",
                        format_bytes(info.used),
                        percent(info.used, info.total)
                    ),
                ),
                value_row(app.tr("Available"), format_bytes(info.avail)),
            ],
        ),
        group(
            app.tr("RAM"),
            vec![
                value_row(app.tr("Total"), format_bytes(info.ram_total)),
                value_row(
                    app.tr("Available"),
                    format!(
                        "{} ({})",
                        format_bytes(info.ram_available),
                        percent(info.ram_available, info.ram_total)
                    ),
                ),
            ],
        ),
        info_group(
            app.tr("Information"),
            vec![info_row(app.tr("Sources"), "/proc/meminfo · df")],
        ),
    ]
}

fn notifications(app: &SettingsApp) -> Vec<Group> {
    let placements = vec![
        "↖".to_owned(),
        "↗".to_owned(),
        "↙".to_owned(),
        "↘".to_owned(),
    ];
    let placement_actions = Placement::ALL
        .iter()
        .map(|p| Action::SetNotificationPlacement(*p))
        .collect();
    let placement_selected = Placement::ALL
        .iter()
        .position(|p| *p == app.notification_placement)
        .unwrap_or(0);

    vec![
        group(
            app.tr("Notifications"),
            vec![
                row_sub(
                    app.tr("Notification position"),
                    format!(
                        "{}  ↖ ↗ ↙ ↘",
                        app.tr("Corner of the screen where toasts appear")
                    ),
                    Control::Segmented {
                        options: placements,
                        selected: placement_selected,
                        actions: placement_actions,
                    },
                    Action::None,
                ),
                row_sub(
                    app.tr("Do Not Disturb"),
                    app.tr("Hide toasts, keep them in the notification center"),
                    Control::Switch(app.dnd),
                    Action::ToggleDnd,
                ),
                info_row(
                    app.tr("History"),
                    app.tr("Click the clock on the panel to open the notification center"),
                ),
                row_sub(
                    app.tr("Test notification"),
                    app.tr("Sends a sample notification through the running daemon"),
                    Control::Button {
                        label: app.tr("Send test"),
                        suggested: false,
                    },
                    Action::TestNotification,
                ),
                value_row(
                    app.tr("Notification daemon"),
                    if app.notification_daemon.is_empty() {
                        app.tr("Checking…")
                    } else {
                        app.notification_daemon.clone()
                    },
                ),
                info_row(
                    app.tr("Supported features"),
                    app.tr("Actions, replaces_id, CloseNotification, markup, icons, persistent notifications"),
                ),
            ],
        ),
        info_group(
            app.tr("Information"),
            vec![
                info_row(
                    app.tr("Provided by luna-shell over D-Bus"),
                    "org.freedesktop.Notifications",
                ),
                info_row(
                    app.tr("Status is checked live"),
                    app.tr("If no daemon owns the name, restart luna-shell — it retries every 5 seconds"),
                ),
            ],
        ),
    ]
}

fn security(app: &SettingsApp) -> Vec<Group> {
    let status_label = |status: luna::security::Status| match status {
        luna::security::Status::Allowed => app.tr("Allowed"),
        luna::security::Status::Ask => app.tr("Asking"),
        luna::security::Status::Denied => app.tr("Blocked"),
    };
    let caps = |caps: &std::collections::BTreeSet<luna::security::Capability>| {
        caps.iter()
            .map(|cap| app.tr(cap.label()))
            .collect::<Vec<_>>()
            .join(", ")
    };

    let mut active = Vec::new();
    for activity in &app.security.activities {
        let mut subtitle = caps(&activity.caps);
        if let Some(remote) = &activity.remote {
            subtitle.push_str(" · ");
            subtitle.push_str(remote);
        }
        active.push(row_sub(
            activity.name.clone(),
            subtitle,
            Control::Value(status_label(activity.status)),
            Action::None,
        ));
    }
    if active.is_empty() {
        active.push(info_row(
            app.tr("No active permissions"),
            app.tr("Nothing is using the microphone, camera or network right now"),
        ));
    }
    active.push(row(
        app.tr("Refresh"),
        Control::Button {
            label: app.tr("Refresh"),
            suggested: false,
        },
        Action::RefreshSecurity,
    ));

    let mut pending = Vec::new();
    for prompt in &app.security.prompts {
        let mut subtitle = app.tr(prompt.capability.label());
        if let Some(remote) = &prompt.remote {
            subtitle.push_str(" · ");
            subtitle.push_str(remote);
        }
        pending.push(row_sub(
            prompt.name.clone(),
            subtitle,
            Control::Buttons {
                labels: vec![app.tr("Allow").to_owned(), app.tr("Block").to_owned()],
                actions: vec![
                    Action::SecurityDecision {
                        id: prompt.id.clone(),
                        allow: true,
                    },
                    Action::SecurityDecision {
                        id: prompt.id.clone(),
                        allow: false,
                    },
                ],
                suggested: 0,
            },
            Action::None,
        ));
    }
    if pending.is_empty() {
        pending.push(info_row(
            app.tr("No pending requests"),
            app.tr("No application is waiting for a decision"),
        ));
    }

    let mut decisions = Vec::new();
    for (allow, app_name, capabilities) in app.security_policy.entries() {
        let decision = if allow {
            app.tr("Allowed")
        } else {
            app.tr("Blocked")
        };
        decisions.push(row_sub(
            app_name.clone(),
            format!("{decision}: {}", caps(&capabilities)),
            Control::Button {
                label: app.tr("Remove"),
                suggested: false,
            },
            Action::ClearSecurityPolicy(app_name),
        ));
    }
    if decisions.is_empty() {
        decisions.push(info_row(
            app.tr("No saved decisions"),
            app.tr("The microphone, camera and network are decided per application"),
        ));
    }

    let mut log_rows = Vec::new();
    for line in app.security_log.iter().rev().take(20) {
        log_rows.push(row(line.clone(), Control::None, Action::None));
    }
    if log_rows.is_empty() {
        log_rows.push(info_row(
            app.tr("No entries"),
            app.tr("The security log is empty"),
        ));
    }

    vec![
        group(
            app.tr("System protection"),
            vec![row_sub(
                app.tr("Privacy monitor"),
                app.tr("Monitor and enforce app access to microphone, camera and network"),
                Control::Switch(app.security_enabled),
                Action::SetSecurityEnabled(!app.security_enabled),
            )],
        ),
        group(app.tr("Active permissions"), active),
        group(app.tr("Pending requests"), pending),
        group(app.tr("Saved decisions"), decisions),
        group(app.tr("Activity log"), log_rows),
        info_group(
            app.tr("Information"),
            vec![
                info_row(
                    app.tr("Panel indicator"),
                    app.tr("Icons next to the clock show active microphone, camera and network; click them for details"),
                ),
                info_row(
                    app.tr("Command line"),
                    app.tr("luna-security status, log, allow and deny manage the same data"),
                ),
                value_row(
                    app.tr("Decision file"),
                    luna::security::Policy::path()
                        .map(|path| path.display().to_string())
                        .unwrap_or_default(),
                ),
                value_row(
                    app.tr("Log file"),
                    luna::security::log_path()
                        .map(|path| path.display().to_string())
                        .unwrap_or_default(),
                ),
            ],
        ),
    ]
}

fn language(app: &SettingsApp) -> Vec<Group> {
    let language_name = app
        .languages
        .iter()
        .find(|(code, _)| *code == app.language)
        .map(|(code, name)| format!("{name} ({code})"))
        .unwrap_or_else(|| app.language.clone());

    let locale = app.region.effective_locale();
    let locale_value = if app.region.locale.is_some() {
        locale
    } else {
        format!("{}: {locale}", app.tr("System"))
    };
    let timezone = app.region.effective_timezone();
    let timezone_value = if app.region.timezone.is_some() {
        timezone.clone()
    } else {
        format!("{}: {timezone}", app.tr("System"))
    };

    vec![
        group(
            app.tr("Language and Region"),
            vec![
                row_sub(
                    app.tr("Interface language"),
                    app.tr("Applies immediately to all Luna apps"),
                    Control::Select {
                        value: language_name,
                    },
                    Action::OpenPicker(PickerKind::Language),
                ),
                row_sub(
                    app.tr("Region and formats"),
                    app.tr("Date, time and number formats"),
                    Control::Select { value: locale_value },
                    Action::OpenPicker(PickerKind::Locale),
                ),
                row_sub(
                    app.tr("Time zone"),
                    app.tr("Used by the Luna clock (per session)"),
                    Control::Select {
                        value: timezone_value,
                    },
                    Action::OpenPicker(PickerKind::Timezone),
                ),
                row_sub(
                    app.tr("Automatic time"),
                    app.tr("Synchronize the clock over the network (NTP)"),
                    Control::Switch(app.ntp.unwrap_or(false)),
                    Action::ToggleNtp,
                ),
                row_sub(
                    app.tr("Apply time zone to the system"),
                    app.tr("Requires administrator approval (polkit)"),
                    Control::Button {
                        label: app.tr("Apply"),
                        suggested: false,
                    },
                    Action::ApplySystemTimezone,
                ),
            ],
        ),
        info_group(
            app.tr("Configuration"),
            vec![
                value_row(
                    app.tr("Saved to ~/.config/luna/locale.conf"),
                    libluna_i18n::locale_config_path()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "—".to_owned()),
                ),
                value_row(
                    app.tr("Region configuration"),
                    libluna_core::RegionSettings::config_path()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "—".to_owned()),
                ),
                info_row(
                    app.tr("Lists are detected from the system"),
                    app.tr("Interface language uses Luna catalogs; locale and time zone come from the OS"),
                ),
                info_row(
                    app.tr("Other applications"),
                    app.tr("Luna apps switch immediately; other programs pick up the language after restart"),
                ),
            ],
        ),
    ]
}

fn lock_screen(app: &SettingsApp) -> Vec<Group> {
    let mode = vec![app.tr("Light"), app.tr("Dark"), app.tr("Auto")];
    let mode_actions = vec![
        Action::SetLockTheme(ThemePreference::Light),
        Action::SetLockTheme(ThemePreference::Dark),
        Action::SetLockTheme(ThemePreference::System),
    ];
    let mode_selected = match app.lock.theme {
        ThemePreference::Light => 0,
        ThemePreference::Dark => 1,
        ThemePreference::System => 2,
    };
    let accent = app.lock.accent.unwrap_or(Accent::Blue);
    let accent_selected = Accent::ALL
        .iter()
        .position(|candidate| *candidate == accent)
        .unwrap_or(0);

    vec![
        group(
            app.tr("Appearance"),
            vec![
                row_sub(
                    app.tr("Theme mode"),
                    app.tr("Colors of the lock screen card and background"),
                    Control::Segmented {
                        options: mode,
                        selected: mode_selected,
                        actions: mode_actions,
                    },
                    Action::None,
                )
                .icon(IconName::Brightness),
                row(
                    app.tr("Accent color"),
                    Control::Accents {
                        selected: accent_selected,
                        target: AccentTarget::Lock,
                    },
                    Action::None,
                )
                .icon(IconName::Palette),
                row(
                    app.tr("Show clock"),
                    Control::Switch(app.lock.show_clock),
                    Action::ToggleLockClock,
                )
                .icon(IconName::Clock),
            ],
        ),
        group(
            app.tr("Background"),
            vec![
                row_sub(
                    app.tr("Desktop wallpaper"),
                    app.tr("The same wallpaper as the desktop, dimmed"),
                    Control::Check(app.lock.wallpaper == LockWallpaper::Desktop),
                    Action::SetLockWallpaper(LockWallpaper::Desktop),
                )
                .icon(IconName::Image),
                row_sub(
                    app.tr("Solid color"),
                    app.tr("No image — a quiet, dark background"),
                    Control::Check(app.lock.wallpaper == LockWallpaper::None),
                    Action::SetLockWallpaper(LockWallpaper::None),
                )
                .icon(IconName::Moon),
            ],
        ),
        group(
            app.tr("Automatic lock"),
            vec![idle_row(
                app.tr("Lock after inactivity"),
                app.tr("The lock screen appears when there is no keyboard or mouse input"),
                app.idle.lock_secs,
                Action::SetIdleLock,
            )
            .icon(IconName::Lock)],
        ),
        info_group(
            app.tr("Configuration"),
            vec![
                value_row(
                    app.tr("Lock screen configuration"),
                    libluna_core::LockSettings::config_path()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "—".to_owned()),
                ),
                info_row(
                    app.tr("No administrator approval required"),
                    app.tr("The lock screen runs in your session and uses your user settings"),
                ),
            ],
        ),
    ]
}

fn workspaces(app: &SettingsApp) -> Vec<Group> {
    let options: Vec<String> = (1..=libluna_core::MAX_WORKSPACES)
        .map(|n| n.to_string())
        .collect();
    let actions: Vec<Action> = (1..=libluna_core::MAX_WORKSPACES)
        .map(Action::SetWorkspaceCount)
        .collect();
    let selected = app
        .workspace_layout
        .count()
        .saturating_sub(1)
        .min(options.len() - 1);

    let mut name_rows = Vec::new();
    for index in 0..app.workspace_layout.count() {
        name_rows.push(
            row(
                app.tr_args("Workspace {n}", &[("n", &(index + 1).to_string())]),
                Control::Value(app.workspace_layout.name(index)),
                Action::EditWorkspaceName(index),
            )
            .icon(IconName::Desktop),
        );
    }

    vec![
        group(
            app.tr("Workspaces"),
            vec![
                row_sub(
                    app.tr("Number of workspaces"),
                    app.tr("The panel and Super+Tab update immediately"),
                    Control::Segmented {
                        options,
                        selected,
                        actions,
                    },
                    Action::None,
                )
                .icon(IconName::Grid),
                row_sub(
                    app.tr("Switch at screen corners"),
                    app.tr("Bottom corners change the current workspace"),
                    Control::Switch(app.workspace_layout.corner_switch()),
                    Action::ToggleWorkspaceCorner,
                )
                .icon(IconName::Monitor),
                row_sub(
                    app.tr("Overview at the top-left corner"),
                    app.tr("Shows the same view as Super+Tab"),
                    Control::Switch(app.workspace_layout.overview_corner()),
                    Action::ToggleOverviewCorner,
                )
                .icon(IconName::Layers),
            ],
        ),
        group(app.tr("Names"), name_rows),
        info_group(
            app.tr("Information"),
            vec![info_row(
                app.tr("Names and count update immediately"),
                app.tr("Click a workspace to rename it; the panel refreshes through luna-control"),
            )],
        ),
    ]
}

fn login(app: &SettingsApp) -> Vec<Group> {
    let mode = vec![app.tr("Light"), app.tr("Dark"), app.tr("Auto")];
    let mode_actions = vec![
        Action::SetGreeterTheme(ThemePreference::Light),
        Action::SetGreeterTheme(ThemePreference::Dark),
        Action::SetGreeterTheme(ThemePreference::System),
    ];
    let mode_selected = match app.greeter.theme {
        ThemePreference::Light => 0,
        ThemePreference::Dark => 1,
        ThemePreference::System => 2,
    };
    let accent = app.greeter.accent.unwrap_or(Accent::Blue);
    let accent_selected = Accent::ALL
        .iter()
        .position(|candidate| *candidate == accent)
        .unwrap_or(0);

    let appearance = vec![
        row_sub(
            app.tr("Theme mode"),
            app.tr("Colors of the sign-in screen"),
            Control::Segmented {
                options: mode,
                selected: mode_selected,
                actions: mode_actions,
            },
            Action::None,
        )
        .icon(IconName::Brightness),
        row(
            app.tr("Accent color"),
            Control::Accents {
                selected: accent_selected,
                target: AccentTarget::Greeter,
            },
            Action::None,
        )
        .icon(IconName::Palette),
        row(
            app.tr("Show clock"),
            Control::Switch(app.greeter.show_clock),
            Action::ToggleGreeterClock,
        )
        .icon(IconName::Clock),
    ];

    // Tapety: gradient + wykryte pliki PNG. Greeter dekoduje wyłącznie PNG.
    let mut wallpaper_rows = vec![row_sub(
        app.tr("Gradient"),
        app.tr("No image — a subtle accent glow"),
        Control::Check(app.greeter.wallpaper.is_none()),
        Action::ClearGreeterWallpaper,
    )
    .icon(IconName::Moon)];

    if let Some(desktop) = app.desktop_wallpaper.clone() {
        wallpaper_rows.push(
            row_sub(
                app.tr("Desktop wallpaper"),
                desktop.display().to_string(),
                Control::Button {
                    label: app.tr("Use"),
                    suggested: false,
                },
                Action::UseDesktopWallpaper,
            )
            .icon(IconName::Image),
        );
    }

    wallpaper_rows.push(
        row_sub(
            app.tr("Choose from disk"),
            app.tr("Pick any PNG image from your computer"),
            Control::Button {
                label: app.tr("Browse…"),
                suggested: false,
            },
            Action::BrowseGreeterWallpaper,
        )
        .icon(IconName::Folder),
    );

    if app.wallpapers.is_empty() {
        wallpaper_rows.push(info_row(
            app.tr("No wallpapers found"),
            "/usr/share/wallpapers · ~/.local/share/backgrounds",
        ));
    } else {
        for (index, path) in app.wallpapers.iter().enumerate() {
            let selected = app.greeter.wallpaper.as_deref() == Some(path.as_path());
            wallpaper_rows.push(
                row_sub(
                    wallpaper_label(path),
                    path.parent()
                        .map(|parent| parent.display().to_string())
                        .unwrap_or_default(),
                    Control::Wallpaper {
                        path: path.clone(),
                        selected,
                    },
                    Action::SetGreeterWallpaper(index),
                )
                .icon(IconName::Image),
            );
        }
    }

    if let Some(current) = &app.greeter.wallpaper {
        if !app.wallpapers.iter().any(|path| path == current) {
            wallpaper_rows.push(value_row(
                app.tr("Current wallpaper"),
                current.display().to_string(),
            ));
        }
    }

    let apply = vec![
        row_sub(
            app.tr("Apply login screen changes"),
            if app.greeter_dirty {
                app.tr("You have unsaved changes — administrator approval is required")
            } else {
                app.tr("Saves the current selection with administrator approval")
            },
            Control::Button {
                label: app.tr("Apply changes"),
                suggested: true,
            },
            Action::ApplyGreeter,
        )
        .icon(IconName::Save),
        info_row(
            app.tr("Changes require administrator approval"),
            app.tr("The sign-in screen runs as a separate user"),
        ),
    ];

    vec![
        group(app.tr("Appearance"), appearance),
        group(app.tr("Apply changes"), apply),
        group(app.tr("Wallpaper"), wallpaper_rows),
        info_group(
            app.tr("Configuration"),
            vec![value_row(
                app.tr("Configuration file"),
                GreeterSettings::config_path().display().to_string(),
            )],
        ),
    ]
}

/// Czytelna nazwa tapety: `katalog/plik.png`.
pub(crate) fn wallpaper_label(path: &Path) -> String {
    let file = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("wallpaper.png");
    match path
        .parent()
        .and_then(|parent| parent.file_name())
        .and_then(|name| name.to_str())
    {
        Some(dir) => format!("{dir}/{file}"),
        None => file.to_owned(),
    }
}

/// Maksymalna liczba proponowanych tapet (żeby strona pozostała użyteczna).
const MAX_WALLPAPERS: usize = 40;

/// Tapety systemowe i użytkownika w formacie PNG (tylko taki greeter dekoduje).
pub fn wallpapers() -> Vec<PathBuf> {
    let mut roots = vec![
        PathBuf::from("/usr/share/wallpapers"),
        PathBuf::from("/usr/share/backgrounds"),
        PathBuf::from("/usr/local/share/wallpapers"),
        PathBuf::from("/var/lib/luna/wallpapers"),
    ];
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    if let Some(data) = data_home {
        roots.push(data.join("backgrounds"));
        roots.push(data.join("wallpapers"));
    }

    let mut found = Vec::new();
    for root in roots {
        scan_png(&root, 0, &mut found);
    }
    found.sort();
    found.dedup();
    found.truncate(MAX_WALLPAPERS);
    found
}

fn scan_png(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 3 || out.len() >= MAX_WALLPAPERS {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        if out.len() >= MAX_WALLPAPERS {
            return;
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            scan_png(&path, depth + 1, out);
        } else if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
        {
            out.push(path);
        }
    }
}

fn network(app: &SettingsApp) -> Vec<Group> {
    let snapshot = &app.network;
    let mut status_rows = vec![
        value_row(
            app.tr("Backend"),
            if snapshot.available {
                "NetworkManager (D-Bus)".to_owned()
            } else {
                app.tr("Unavailable")
            },
        )
        .icon(IconName::Globe),
        value_row(
            app.tr("Connectivity"),
            app.tr(snapshot.connectivity.label()),
        )
        .icon(IconName::Wifi),
    ];
    if let Some(error) = &snapshot.error {
        status_rows.push(info_row(app.tr("Network error"), error.clone()).icon(IconName::Info));
    }

    let mut wired_rows = Vec::new();
    for device in snapshot.ethernet() {
        let state = app.tr(device.state.label());
        let subtitle = match &device.ip4 {
            Some(ip) => format!("{} · {} · {ip}", device.interface, state),
            None => format!("{} · {}", device.interface, state),
        };
        let title = if device.driver.is_empty() {
            device.interface.clone()
        } else {
            format!("{} ({})", device.interface, device.driver)
        };
        let connected = device.state.is_connected();
        wired_rows.push(
            row_sub(
                title,
                subtitle,
                Control::Button {
                    label: if connected {
                        app.tr("Disconnect")
                    } else {
                        app.tr("Connect")
                    },
                    suggested: false,
                },
                if connected {
                    Action::DisconnectDevice(device.path.clone())
                } else {
                    Action::ConnectEthernet(device.path.clone())
                },
            )
            .icon(if connected {
                IconName::Star
            } else {
                IconName::Globe
            }),
        );
        let wired = device.wired.clone().unwrap_or_default();
        let summary = if wired.is_dhcp() {
            app.tr("Automatic (DHCP)")
        } else if wired.address.is_empty() {
            app.tr("Manual")
        } else {
            wired.address.clone()
        };
        wired_rows.push(
            row_sub(
                app.tr("IPv4 configuration"),
                summary,
                Control::Button {
                    label: app.tr("Edit…"),
                    suggested: false,
                },
                Action::OpenWiredEditor(device.path.clone()),
            )
            .icon(IconName::Sliders),
        );
        if !wired.is_dhcp() {
            if !wired.gateway.is_empty() {
                wired_rows.push(value_row(app.tr("Gateway"), wired.gateway.clone()));
            }
            if !wired.dns.is_empty() {
                wired_rows.push(value_row(app.tr("DNS"), wired.dns.join(", ")));
            }
        }
        if device.metered {
            wired_rows.push(info_row(
                app.tr("Metered connection"),
                app.tr("The provider may limit the amount of transferred data"),
            ));
        }
    }
    if wired_rows.is_empty() {
        wired_rows.push(info_row(
            app.tr("No wired device"),
            app.tr("Ethernet adapter not detected"),
        ));
    }

    let mut wifi_rows = vec![row_sub(
        app.tr("Wi-Fi"),
        app.tr("Wireless networks are managed by NetworkManager"),
        Control::Switch(snapshot.wifi_enabled),
        Action::ToggleWifi,
    )
    .icon(IconName::Wifi)];
    if snapshot.wifi_enabled {
        if snapshot.wifi.is_empty() {
            wifi_rows.push(info_row(
                app.tr("No networks found"),
                app.tr("Use Refresh to scan again"),
            ));
        } else {
            for net in &snapshot.wifi {
                let mut subtitle = format!(
                    "{}% · {} · {}",
                    net.signal,
                    app.tr(net.security.label()),
                    net.device_name
                );
                if net.known {
                    subtitle.push_str(" · ");
                    subtitle.push_str(&app.tr("Saved"));
                }
                let supported = net.security.is_supported();
                let control = if supported {
                    Control::Button {
                        label: if net.active {
                            app.tr("Disconnect")
                        } else {
                            app.tr("Connect")
                        },
                        suggested: false,
                    }
                } else {
                    Control::Value(app.tr("Unsupported"))
                };
                let action = if !supported {
                    Action::None
                } else if net.active {
                    Action::DisconnectDevice(net.device.clone())
                } else {
                    Action::ConnectWifi {
                        device: net.device.clone(),
                        ssid: net.ssid.clone(),
                        security: net.security,
                        hidden: false,
                        known: net.known,
                    }
                };
                wifi_rows.push(row_sub(net.ssid.clone(), subtitle, control, action).icon(
                    if net.active {
                        IconName::Star
                    } else {
                        IconName::Wifi
                    },
                ));
            }
        }
        if let Some(active) = snapshot.active_wifi() {
            if let Some(known) = snapshot
                .known_wifi
                .iter()
                .find(|known| known.ssid == active.ssid)
            {
                wifi_rows.push(
                    row_sub(
                        app.tr("Connect automatically"),
                        active.ssid.clone(),
                        Control::Switch(known.autoconnect),
                        Action::SetAutoconnect {
                            profile: known.profile.clone(),
                            enabled: !known.autoconnect,
                        },
                    )
                    .icon(IconName::Wifi),
                );
            }
            wifi_rows.push(
                row_sub(
                    app.tr("Forget this network"),
                    active.ssid.clone(),
                    Control::Button {
                        label: app.tr("Forget"),
                        suggested: false,
                    },
                    Action::ForgetWifi(active.ssid.clone()),
                )
                .icon(IconName::Trash),
            );
        }
        wifi_rows.push(
            row_sub(
                app.tr("Hidden network"),
                app.tr("Join a network that does not broadcast its name"),
                Control::Button {
                    label: app.tr("Join…"),
                    suggested: false,
                },
                Action::OpenHiddenNetwork,
            )
            .icon(IconName::Plus),
        );
        wifi_rows.push(
            row(
                app.tr("Scan again"),
                Control::Button {
                    label: app.tr("Refresh"),
                    suggested: false,
                },
                Action::RefreshWifi,
            )
            .icon(IconName::Refresh),
        );
    } else {
        wifi_rows.push(info_row(
            app.tr("Wi-Fi is off"),
            app.tr("Turn on the switch above to scan for networks"),
        ));
    }

    let active_ssid = snapshot.active_wifi().map(|net| net.ssid.as_str());
    let saved_rows: Vec<Row> = snapshot
        .known_wifi
        .iter()
        .filter(|known| Some(known.ssid.as_str()) != active_ssid)
        .map(|known| {
            row_sub(
                known.ssid.clone(),
                if known.autoconnect {
                    app.tr("Saved · connects automatically")
                } else {
                    app.tr("Saved")
                },
                Control::Button {
                    label: app.tr("Forget"),
                    suggested: false,
                },
                Action::ForgetProfile(known.profile.clone()),
            )
            .icon(IconName::Wifi)
        })
        .collect();

    let mut groups = vec![
        group(app.tr("Status"), status_rows),
        group(app.tr("Wired"), wired_rows),
        group(app.tr("Wi-Fi"), wifi_rows),
    ];
    if !saved_rows.is_empty() {
        groups.push(group(app.tr("Saved networks"), saved_rows));
    }
    groups.push(vpn_group(app));
    groups.push(info_group(
        app.tr("Configuration"),
        vec![
            value_row(app.tr("Backend"), "NetworkManager (D-Bus)"),
            info_row(
                app.tr("Passwords are sent to NetworkManager only"),
                app.tr("Luna Settings does not store Wi-Fi passwords"),
            ),
            info_row(
                app.tr("Editing saved connections"),
                app.tr("Changing a saved profile may require administrator authorization"),
            ),
            info_row(
                app.tr("Not supported yet"),
                app.tr("WEP and 802.1X (enterprise) networks"),
            ),
        ],
    ));
    groups
}

/// Grupa VPN: istniejące profile NetworkManagera + import pliku.
fn vpn_group(app: &SettingsApp) -> Group {
    let mut rows = Vec::new();
    if !app.vpn.available && app.vpn.profiles.is_empty() {
        rows.push(info_row(
            app.tr("No VPN profiles"),
            app.vpn
                .error
                .clone()
                .unwrap_or_else(|| app.tr("NetworkManager did not report any VPN support")),
        ));
        return group(app.tr("VPN"), rows);
    }
    for profile in &app.vpn.profiles {
        let state = if profile.active {
            app.tr("Connected")
        } else {
            app.tr("Not connected")
        };
        let subtitle = format!("{} · {state}", vpn_kind_label(&profile.kind));
        let (labels, actions) = if profile.active {
            (
                vec![app.tr("Disconnect").to_owned(), app.tr("Remove").to_owned()],
                vec![
                    Action::VpnDisconnect(profile.uuid.clone()),
                    Action::VpnRemove(profile.uuid.clone()),
                ],
            )
        } else {
            (
                vec![app.tr("Connect").to_owned(), app.tr("Remove").to_owned()],
                vec![
                    Action::VpnConnect(profile.uuid.clone()),
                    Action::VpnRemove(profile.uuid.clone()),
                ],
            )
        };
        rows.push(
            row_buttons(profile.name.clone(), subtitle, labels, actions).icon(if profile.active {
                IconName::Star
            } else {
                IconName::Lock
            }),
        );
    }
    rows.push(
        row_sub(
            app.tr("Import VPN profile"),
            app.tr("OpenVPN (.ovpn) or WireGuard (.conf) — imported by NetworkManager"),
            Control::Button {
                label: app.tr("Import…"),
                suggested: false,
            },
            Action::OpenVpnImport,
        )
        .icon(IconName::Plus),
    );
    group(app.tr("VPN"), rows)
}

fn vpn_kind_label(kind: &str) -> String {
    match kind {
        "wireguard" => "WireGuard".to_owned(),
        "vpn" => "OpenVPN / VPN".to_owned(),
        other => other.to_owned(),
    }
}

fn input(app: &SettingsApp) -> Vec<Group> {
    let delays = [200_u32, 400, 600, 800, 1000];
    let delay_labels: Vec<String> = delays.iter().map(|delay| format!("{delay} ms")).collect();
    let delay_selected = delays
        .iter()
        .enumerate()
        .min_by_key(|(_, delay)| delay.abs_diff(app.input.repeat_delay()))
        .map(|(index, _)| index)
        .unwrap_or(2);
    let rates = [15_u32, 25, 35, 50];
    let rate_labels: Vec<String> = rates.iter().map(|rate| format!("{rate}/s")).collect();
    let rate_selected = rates
        .iter()
        .enumerate()
        .min_by_key(|(_, rate)| rate.abs_diff(app.input.repeat_rate()))
        .map(|(index, _)| index)
        .unwrap_or(1);

    vec![
        group(
            app.tr("Keyboard"),
            vec![
                row_sub(
                    app.tr("Key repeat delay"),
                    app.tr("How long a key must be held before it repeats"),
                    Control::Segmented {
                        options: delay_labels,
                        selected: delay_selected,
                        actions: delays.iter().copied().map(Action::SetRepeatDelay).collect(),
                    },
                    Action::None,
                )
                .icon(IconName::Keyboard),
                row_sub(
                    app.tr("Key repeat speed"),
                    app.tr("Repeats per second while a key is held"),
                    Control::Segmented {
                        options: rate_labels,
                        selected: rate_selected,
                        actions: rates.iter().copied().map(Action::SetRepeatRate).collect(),
                    },
                    Action::None,
                )
                .icon(IconName::Keyboard),
            ],
        ),
        group(
            app.tr("Mouse and touchpad"),
            vec![row_sub(
                app.tr("Natural scrolling"),
                app.tr("Move content in the direction of your fingers"),
                Control::Switch(app.input.natural_scroll()),
                Action::ToggleNaturalScroll,
            )
            .icon(IconName::Sliders)],
        ),
        group(
            app.tr("In development"),
            vec![
                info_row(
                    app.tr("Tap to click"),
                    app.tr("Tap-to-click and touchpad gestures are planned after the beta"),
                )
                .icon(IconName::Info),
                info_row(
                    app.tr("Pointer speed"),
                    app.tr("Pointer acceleration is not configurable yet"),
                )
                .icon(IconName::Info),
            ],
        ),
        info_group(
            app.tr("Configuration"),
            vec![
                value_row(
                    app.tr("Input configuration"),
                    libluna_core::InputSettings::config_path()
                        .map(|path| path.display().to_string())
                        .unwrap_or_else(|| "—".to_owned()),
                ),
                info_row(
                    app.tr("Changes apply immediately"),
                    app.tr("Selene receives repeat and scrolling settings through luna-control"),
                ),
            ],
        ),
    ]
}

fn displays(app: &SettingsApp) -> Vec<Group> {
    if app.monitors.is_empty() {
        return vec![group(
            app.tr("Monitor"),
            vec![
                info_row(
                    app.tr("No displays detected"),
                    app.tr(
                        "Selene did not report any output (nested mode shows one synthetic screen)",
                    ),
                ),
                info_row(app.tr("Diagnostics"), "$XDG_RUNTIME_DIR/luna-monitors"),
            ],
        )];
    }

    let selected = app.selected_monitor.min(app.monitors.len() - 1);
    let primary = app.primary_monitor_index();
    let mut monitor_rows = app
        .monitors
        .iter()
        .enumerate()
        .map(|(index, monitor)| {
            let is_primary = primary == Some(index);
            row_sub(
                monitor.name.clone(),
                monitor_subtitle(monitor, &app.i18n().borrow(), is_primary),
                Control::Check(index == selected),
                Action::SelectMonitor(index),
            )
            .icon(if is_primary {
                IconName::Star
            } else {
                IconName::Monitor
            })
        })
        .collect::<Vec<_>>();

    let selected_is_primary = primary == Some(selected);
    let primary_name = primary
        .and_then(|index| app.monitors.get(index))
        .map(|monitor| monitor.name.clone())
        .unwrap_or_else(|| app.tr("Not selected"));
    monitor_rows.push(
        row_sub(
            app.tr("Primary monitor"),
            format!(
                "{} — {}",
                primary_name,
                app.tr("Panel, launcher and new windows open on this screen")
            ),
            if selected_is_primary {
                Control::Value(app.tr("Primary"))
            } else {
                Control::Button {
                    label: app.tr("Set as primary"),
                    suggested: true,
                }
            },
            if selected_is_primary {
                Action::None
            } else {
                Action::SetPrimaryMonitor(selected)
            },
        )
        .icon(IconName::Star),
    );
    monitor_rows.push(row(
        app.tr("Auto arrange"),
        Control::Button {
            label: app.tr("Arrange"),
            suggested: false,
        },
        Action::AutoArrangeMonitors,
    ));

    let monitor = &app.monitors[selected];
    let saved = app.displays.mode_for(&monitor.name);
    let chosen = saved.or_else(|| monitor.current_mode());
    let resolution = chosen
        .map(|mode| format!("{} × {}", mode.width, mode.height))
        .unwrap_or_else(|| app.tr("Auto (native)"));
    let refresh = chosen
        .map(|mode| {
            if mode.refresh > 0 {
                format!("{} Hz", mode.refresh)
            } else {
                "—".to_owned()
            }
        })
        .unwrap_or_else(|| app.tr("Auto"));
    let scale_percent = app.displays.scale_percent_for(&monitor.name).unwrap_or(100);
    let mode_rows = vec![
        row_sub(
            app.tr("Resolution"),
            if saved.is_some() {
                app.tr("Applies immediately and is remembered after logout")
            } else {
                app.tr("Automatic mode from the monitor")
            },
            Control::Select { value: resolution },
            Action::OpenPicker(PickerKind::Resolution),
        ),
        row(
            app.tr("Refresh rate"),
            Control::Select { value: refresh },
            Action::OpenPicker(PickerKind::Refresh),
        ),
        row_sub(
            app.tr("Scale"),
            app.tr("Applies immediately and is remembered after logout"),
            Control::Select {
                value: format!("{scale_percent}%"),
            },
            Action::OpenPicker(PickerKind::Scale),
        ),
    ];

    let color_rows = vec![row_sub(
        app.tr("Screen color"),
        app.tr("Night light — warmer tones in the evening"),
        Control::Slider {
            kind: SliderKind::NightLight,
            value: app.displays.night_light as f64 / 100.0,
        },
        Action::SetNightLight(0),
    )];

    let brightness = match app.brightness {
        Some(v) => row(
            app.tr("Screen brightness"),
            Control::Slider {
                kind: SliderKind::Brightness,
                value: v as f64 / 100.0,
            },
            Action::SetBrightness(0),
        ),
        None => value_row(app.tr("Brightness"), app.tr("Unavailable")),
    };

    vec![
        group(app.tr("Monitors"), monitor_rows),
        group(app.tr("Mode"), mode_rows),
        group(app.tr("Color"), color_rows),
        color_profiles_group(app),
        group(app.tr("Brightness"), vec![brightness]),
        group(
            app.tr("Defaults"),
            vec![row_sub(
                app.tr("Restore defaults"),
                app.tr("Native resolution, automatic layout and no night light"),
                Control::Button {
                    label: app.tr("Restore"),
                    suggested: false,
                },
                Action::ResetDisplays,
            )],
        ),
        info_group(
            app.tr("Configuration"),
            vec![
                info_row(
                    app.tr("Resolution and refresh rate"),
                    app.tr("Selene switches the mode live and remembers it in ~/.config/luna/displays.conf"),
                ),
                info_row(
                    app.tr("Night light"),
                    app.tr("Uses the gamma table of the graphics card; applies immediately"),
                ),
                info_row(
                    app.tr("Monitor arrangement"),
                    app.tr("Saved in ~/.config/luna/displays.conf; Selene applies it live"),
                ),
                info_row(
                    app.tr("Color profiles"),
                    app.tr("ICC profiles are managed by colord; assigning one may require administrator authorization"),
                ),
            ],
        ),
    ]
}

/// Kalibracja kolorów: urządzenia i profile colord.
fn color_profiles_group(app: &SettingsApp) -> Group {
    let displays: Vec<_> = app
        .colors
        .devices
        .iter()
        .filter(|device| device.kind == "display")
        .collect();
    if displays.is_empty() {
        let subtitle = app
            .colors
            .error
            .clone()
            .unwrap_or_else(|| app.tr("colord did not report any display"));
        return group(
            app.tr("Color profiles"),
            vec![info_row(app.tr("Color profiles unavailable"), subtitle)],
        );
    }
    let mut rows = Vec::new();
    for device in displays {
        let current = app
            .colors
            .profiles
            .iter()
            .find(|profile| device.profiles.contains(&profile.id))
            .map(|profile| profile.title.clone())
            .unwrap_or_else(|| app.tr("None"));
        rows.push(row_sub(
            device.model.clone(),
            app.tr("Calibration profile for this display"),
            Control::Select { value: current },
            Action::OpenColorPicker(device.id.clone()),
        ));
    }
    rows.push(row_sub(
        app.tr("Import color profile"),
        app.tr("ICC/ICM file — imported into colord"),
        Control::Button {
            label: app.tr("Import…"),
            suggested: false,
        },
        Action::OpenColorImport,
    ));
    group(app.tr("Color profiles"), rows)
}

/// Krótki opis monitora do listy (rozmiar, Hz, liczba trybów, pozycja).
fn monitor_subtitle(monitor: &Monitor, i18n: &LunaI18n, primary: bool) -> String {
    let mut parts = Vec::new();
    if primary {
        parts.push(i18n.tr("Primary").to_owned());
    }
    if monitor.width > 0 && monitor.height > 0 {
        parts.push(format!("{} × {}", monitor.width, monitor.height));
    }
    if monitor.refresh > 0 {
        parts.push(format!("{} Hz", monitor.refresh));
    }
    if !monitor.enabled {
        parts.push(i18n.tr("Disabled").to_owned());
    }
    if monitor.modes.len() > 1 {
        parts.push(format!("{} {}", monitor.modes.len(), i18n.tr("modes")));
    }
    if monitor.x != 0 || monitor.y != 0 {
        parts.push(format!("{},{}", monitor.x, monitor.y));
    }
    parts.join(" · ")
}

/// Etykieta progu bezczynności („Nigdy”, „5 min”, „1 h”).
/// Krótkie etykiety mieszczą się w jednym wierszu (7 progów obok siebie).
fn idle_label(secs: u32) -> String {
    match secs {
        0 => "—".to_owned(),
        3600 => "1h".to_owned(),
        secs if secs % 60 == 0 => format!("{}m", secs / 60),
        secs => format!("{secs}s"),
    }
}

/// Wiersz z wyborem progu bezczynności; `action` buduje akcję dla sekund.
fn idle_row(
    title: impl Into<String>,
    subtitle: impl Into<String>,
    current: u32,
    action: impl Fn(u32) -> Action,
) -> Row {
    let options: Vec<String> = libluna_core::idle::CHOICES
        .iter()
        .map(|secs| idle_label(*secs))
        .collect();
    let selected = libluna_core::idle::CHOICES
        .iter()
        .position(|secs| *secs == current)
        .unwrap_or(0);
    let actions = libluna_core::idle::CHOICES
        .iter()
        .map(|secs| action(*secs))
        .collect();
    row_sub(
        title,
        subtitle,
        Control::Segmented {
            options,
            selected,
            actions,
        },
        Action::None,
    )
}

fn sound(app: &SettingsApp) -> Vec<Group> {
    let (volume, muted) = app.volume.unwrap_or((0, false));
    let sink = app
        .audio_sink
        .clone()
        .unwrap_or_else(|| app.tr("Unavailable"));
    let volume_row = if app.volume.is_some() {
        row_sub(
            app.tr("Volume"),
            sink,
            Control::Slider {
                kind: SliderKind::Volume,
                value: volume as f64 / 100.0,
            },
            Action::SetVolume(0),
        )
        .icon(IconName::Volume)
    } else {
        row_sub(
            app.tr("Volume"),
            sink,
            Control::Value(app.tr("Unavailable")),
            Action::None,
        )
        .icon(IconName::Volume)
    };

    // ── Wyjście: lista sprzętowych urządzeń ──
    let mut output_rows = vec![
        volume_row,
        row(app.tr("Mute"), Control::Switch(muted), Action::ToggleMute).icon(IconName::Volume),
    ];
    if app.audio.sinks.is_empty() {
        output_rows.push(value_row(
            app.tr("Output device"),
            app.tr("No audio device detected"),
        ));
    } else {
        for device in app.audio.hardware_sinks() {
            // Gdy gra korektor, domyślnym wyjściem PipeWire jest jego węzeł —
            // „aktywne” jest wtedy sprzętowe wyjście zapamiętane przez korektor.
            let active = if app.eq.enabled {
                app.eq_output_id == Some(device.id)
            } else {
                device.is_default
            };
            output_rows.push(
                row(
                    device.description.clone(),
                    Control::Check(active),
                    Action::SetSink(device.id),
                )
                .icon(if active {
                    IconName::Star
                } else {
                    IconName::Volume
                }),
            );
        }
    }

    // ── Wejście: mikrofony i inne źródła ──
    let source_rows = if app.audio.sources.is_empty() {
        vec![value_row(
            app.tr("Input device"),
            app.tr("No audio device detected"),
        )]
    } else {
        app.audio
            .sources
            .iter()
            .map(|device| {
                row(
                    device.description.clone(),
                    Control::Check(device.is_default),
                    Action::SetSource(device.id),
                )
                .icon(if device.is_default {
                    IconName::Star
                } else {
                    IconName::Microphone
                })
            })
            .collect()
    };

    // ── Korektor ──
    let mut eq_rows = vec![row_sub(
        app.tr("Equalizer"),
        if !app.eq_available {
            app.tr("The luna-eq plugin is not installed")
        } else if app.eq.enabled {
            app.tr("Output goes through the equalizer")
        } else {
            app.tr("Adds a 10-band equalizer to the output")
        },
        Control::Switch(app.eq.enabled),
        Action::ToggleEqualizer,
    )
    .icon(IconName::Sliders)];
    if app.eq.enabled && app.eq_available {
        let detected = app.eq.detected_preset();
        let mut options: Vec<String> = Preset::ALL
            .iter()
            .map(|preset| match preset {
                Preset::Flat => app.tr("Flat"),
                Preset::Bass => app.tr("Bass"),
                Preset::Treble => app.tr("Treble"),
                Preset::Vocal => app.tr("Vocal"),
                Preset::Rock => app.tr("Rock"),
                Preset::Custom => app.tr("Custom"),
            })
            .collect();
        let mut actions: Vec<Action> = Preset::ALL
            .iter()
            .map(|preset| Action::SetEqPreset(*preset))
            .collect();
        let selected = match Preset::ALL.iter().position(|p| *p == detected) {
            Some(index) => index,
            None => {
                options.push(app.tr("Custom"));
                actions.push(Action::SetEqPreset(Preset::Custom));
                options.len() - 1
            }
        };
        eq_rows.push(
            row(
                app.tr("Preset"),
                Control::Segmented {
                    options,
                    selected,
                    actions,
                },
                Action::None,
            )
            .icon(IconName::Music),
        );
        eq_rows.push(
            row_sub(
                app.tr("Save as preset…"),
                app.tr("Store the current curve under your own name"),
                Control::Button {
                    label: app.tr("Save"),
                    suggested: false,
                },
                Action::SaveEqPreset,
            )
            .icon(IconName::Save),
        );
        let matching = app
            .eq
            .matching_custom_preset()
            .map(|preset| preset.name.clone());
        for preset in &app.eq.custom_presets {
            let is_current = matching.as_deref() == Some(preset.name.as_str());
            eq_rows.push(
                row_sub(
                    preset.name.clone(),
                    if is_current {
                        app.tr("Current curve")
                    } else {
                        app.tr("Saved preset")
                    },
                    Control::Buttons {
                        labels: vec![app.tr("Use"), app.tr("Remove")],
                        actions: vec![
                            Action::ApplyEqPreset(preset.name.clone()),
                            Action::DeleteEqPreset(preset.name.clone()),
                        ],
                        suggested: if is_current { 0 } else { usize::MAX },
                    },
                    Action::None,
                )
                .icon(IconName::Star),
            );
        }
        eq_rows.push(row_sub(
            app.tr("Preamp"),
            format!("{:+.1} dB", app.eq.preamp),
            Control::Slider {
                kind: SliderKind::EqPreamp,
                value: SliderKind::eq_position(app.eq.preamp),
            },
            Action::None,
        ));
        eq_rows.push(
            row_sub(
                app.tr("Bands"),
                app.tr("Drag a band up or down to change its gain"),
                Control::Equalizer {
                    bands: app.eq.bands,
                    active: app.eq_drag.map(|(index, _)| index),
                },
                Action::None,
            )
            .icon(IconName::Sliders),
        );
        if app.eq.max_boost() > 0.0 && app.eq.preamp >= 0.0 {
            eq_rows.push(row_sub(
                app.tr("Clipping protection"),
                app.tr("Set the preamp a few dB below the highest boost"),
                Control::None,
                Action::None,
            ));
        }
        if let Some(err) = &app.eq_error {
            eq_rows.push(info_row(app.tr("Equalizer problem"), err.clone()));
        }
    }

    vec![
        group(app.tr("Sound"), output_rows),
        group(app.tr("Input"), source_rows),
        group(app.tr("Equalizer"), eq_rows),
    ]
}

fn users(app: &SettingsApp) -> Vec<Group> {
    let mut rows = Vec::new();
    if app.accounts.is_empty() {
        rows.push(value_row(
            app.tr("Accounts"),
            app.tr("No local accounts were found"),
        ));
    }
    for account in &app.accounts {
        let role = if account.is_admin() {
            app.tr("Administrator")
        } else {
            app.tr("Standard user")
        };
        let mut subtitle = role;
        if account.current {
            subtitle.push_str(" · ");
            subtitle.push_str(&app.tr("Current account"));
        }
        rows.push(
            row_sub(
                account.display_name().to_owned(),
                subtitle,
                Control::Button {
                    label: app.tr("Change password"),
                    suggested: false,
                },
                Action::OpenPasswordChange(account.login.clone()),
            )
            .icon(if account.current {
                IconName::Star
            } else {
                IconName::User
            }),
        );
    }

    let current = app.accounts.iter().find(|account| account.current);
    let details = match current {
        Some(account) => vec![
            value_row(app.tr("Login"), account.login.clone()),
            value_row(app.tr("Full name"), account.display_name().to_owned()),
            value_row(
                app.tr("Account type"),
                if account.is_admin() {
                    app.tr("Administrator")
                } else {
                    app.tr("Standard user")
                },
            ),
            value_row(app.tr("Home folder"), account.home.clone()),
            value_row(app.tr("Shell"), account.shell.clone()),
        ],
        None => vec![value_row(app.tr("Current account"), app.tr("Unavailable"))],
    };

    let helper_ready = crate::accounts_admin::helper_path().is_some();
    let initials = current
        .map(|account| crate::avatar::initials(account.display_name(), &account.login))
        .unwrap_or_else(|| crate::avatar::initials("", &app.user));
    let mut profile = vec![row_sub(
        app.tr("Profile picture"),
        if app.avatar.is_some() {
            app.tr("Shown on the sign-in screen and in the users list")
        } else {
            app.tr("Initials are shown until you pick a picture")
        },
        Control::Avatar {
            image: app.avatar.clone(),
            initials,
        },
        Action::OpenAvatarPicker,
    )
    .icon(IconName::Image)];
    if app.avatar.is_some() {
        profile.push(
            row_sub(
                app.tr("Remove picture"),
                app.tr("Return to the initials of your name"),
                Control::Button {
                    label: app.tr("Remove"),
                    suggested: false,
                },
                Action::RemoveAvatar,
            )
            .icon(IconName::Trash),
        );
    }

    // Klucze USB odblokowujące ekran blokady. W treści zostają tylko nośniki,
    // klucze i akcje — opis działania, szyfrowania i zgody administratora jest
    // w panelu Info (przycisk „i”), żeby sekcja nie zajmowała tyle miejsca.
    let mut usb_rows: Vec<Row> = Vec::new();
    for drive in &app.usb_drives {
        let name = drive
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("USB")
            .to_owned();
        usb_rows.push(
            row_sub(
                app.tr_args("Create key on {name}", &[("name", &name)]),
                drive.display().to_string(),
                Control::Button {
                    label: app.tr("Create key"),
                    suggested: false,
                },
                Action::CreateUsbKey(drive.display().to_string()),
            )
            .icon(IconName::Save),
        );
    }
    if app.usb_drives.is_empty() {
        usb_rows.push(
            info_row(
                app.tr("No USB drive detected"),
                app.tr("Connect and mount a USB drive to create an unlock key"),
            )
            .icon(IconName::Info),
        );
    }
    for key in &app.usb_keys {
        let subtitle = if key.is_active() {
            format!("{}: {}", app.tr("Key ID"), key.id)
        } else {
            format!(
                "{} · {}",
                app.tr("Legacy format — recreate the key"),
                key.id
            )
        };
        usb_rows.push(
            row_sub(
                key.label.clone(),
                subtitle,
                Control::Button {
                    label: app.tr("Remove"),
                    suggested: false,
                },
                Action::RemoveUsbKey(key.id.clone()),
            )
            .icon(if key.is_active() {
                IconName::Lock
            } else {
                IconName::Info
            }),
        );
    }
    if app.usb_keys.is_empty() {
        usb_rows.push(
            info_row(
                app.tr("No USB unlock keys yet"),
                app.tr("Keys are stored on a USB drive; only their hashes are saved here"),
            )
            .icon(IconName::Info),
        );
    }

    vec![
        group(app.tr("Profile picture"), profile),
        group(app.tr("Accounts"), rows),
        sessions_group(app),
        group(
            app.tr("Manage accounts"),
            vec![row_sub(
                app.tr("Add account"),
                if helper_ready {
                    app.tr("Creates a home folder and asks for the administrator password")
                } else {
                    app.tr("The luna-accounts helper is missing — reinstall Luna")
                },
                Control::Button {
                    label: app.tr("Add account"),
                    suggested: true,
                },
                Action::OpenAddAccount,
            )
            .icon(IconName::Plus)],
        ),
        group(app.tr("USB unlock key"), usb_rows),
        group(app.tr("Current account"), details),

        info_group(
            app.tr("USB unlock key"),
            vec![
                info_row(
                    app.tr("USB unlock key"),
                    app.tr(
                        "Create a key on a USB drive; insert it to unlock the lock screen without a password",
                    ),
                ),
                info_row(
                    app.tr("Encrypted key"),
                    app.tr("The key file on the USB drive is encrypted and tied to this computer; copying it does not reveal the secret"),
                ),
                info_row(
                    app.tr("Administrator approval"),
                    app.tr("Creating a USB unlock key requires administrator approval"),
                ),
            ],
        ),
        info_group(
            app.tr("Account management"),
            vec![
                info_row(
                    app.tr("How changes are applied"),
                    app.tr("Passwords are sent to the luna-accounts helper through sudo (never as arguments)"),
                ),
                info_row(
                    app.tr("Administrator rights"),
                    app.tr("Membership in the wheel, sudo or admin group"),
                ),
            ],
        ),
    ]
}

/// Inne sesje zalogowanych użytkowników (przełączanie przez logind).
fn sessions_group(app: &SettingsApp) -> Group {
    let mut rows = Vec::new();
    if !app.sessions.available && app.sessions.sessions.is_empty() {
        rows.push(info_row(
            app.tr("Sessions unavailable"),
            app.sessions
                .error
                .clone()
                .unwrap_or_else(|| app.tr("logind did not report any sessions")),
        ));
    }
    for session in &app.sessions.sessions {
        let kind = match session.kind.as_str() {
            "wayland" => "Wayland",
            "x11" => "X11",
            "tty" => "TTY",
            other => other,
        };
        let subtitle = format!(
            "{kind} · {}",
            seat_label(&session.seat, &app.i18n().borrow())
        );
        if session.current {
            rows.push(row_sub(
                session.user.clone(),
                format!("{} · {}", subtitle, app.tr("Current session")),
                Control::Value(app.tr("This session").to_owned()),
                Action::None,
            ));
        } else {
            rows.push(row_buttons(
                session.user.clone(),
                subtitle,
                vec![app.tr("Switch").to_owned()],
                vec![Action::SwitchSession(session.id.clone())],
            ));
        }
    }
    if rows.is_empty() {
        rows.push(info_row(
            app.tr("Other sessions"),
            app.tr("Only your session is active"),
        ));
    }
    group(app.tr("Sessions"), rows)
}

fn seat_label(seat: &str, i18n: &LunaI18n) -> String {
    if seat.is_empty() {
        i18n.tr("None").to_owned()
    } else {
        seat.to_owned()
    }
}

fn bluetooth(app: &SettingsApp) -> Vec<Group> {
    let snapshot = &app.bluetooth;
    let mut groups = Vec::new();
    if snapshot.adapters.is_empty() {
        groups.push(group(
            app.tr("Bluetooth"),
            vec![info_row(
                app.tr("No Bluetooth adapter found"),
                snapshot
                    .error
                    .clone()
                    .unwrap_or_else(|| app.tr("Make sure the bluetooth service is running")),
            )],
        ));
    } else {
        let adapter_rows: Vec<Row> = snapshot
            .adapters
            .iter()
            .map(|adapter| {
                row_sub(
                    adapter.name.clone(),
                    adapter.address.clone(),
                    Control::Switch(adapter.powered),
                    Action::SetBluetoothPowered {
                        adapter: adapter.path.clone(),
                        powered: !adapter.powered,
                    },
                )
                .icon(IconName::Bluetooth)
            })
            .collect();
        groups.push(group(app.tr("Adapter"), adapter_rows));

        let adapter = &snapshot.adapters[0];
        groups.push(group(
            app.tr("Discovery"),
            vec![row_sub(
                app.tr("Scan for devices"),
                if !adapter.powered {
                    app.tr("Turn on the adapter to scan")
                } else if adapter.discovering {
                    app.tr("Scanning…")
                } else {
                    app.tr("Start a scan to find nearby devices")
                },
                Control::Switch(adapter.discovering),
                Action::SetBluetoothDiscovery {
                    adapter: adapter.path.clone(),
                    on: !adapter.discovering,
                },
            )
            .icon(IconName::Search)],
        ));
    }

    let mut device_rows = Vec::new();
    for device in &snapshot.devices {
        let state = if device.connected {
            app.tr("Connected")
        } else if device.paired {
            app.tr("Paired")
        } else {
            app.tr("Available")
        };
        let mut subtitle = device.address.clone();
        if let Some(rssi) = device.rssi {
            subtitle.push_str(&format!(" · {rssi} dBm"));
        }
        subtitle.push_str(" · ");
        subtitle.push_str(&state);

        let (labels, actions) = if device.connected {
            (
                vec![app.tr("Disconnect").to_owned()],
                vec![Action::BluetoothDisconnect(device.path.clone())],
            )
        } else if device.paired {
            (
                vec![app.tr("Connect").to_owned(), app.tr("Remove").to_owned()],
                vec![
                    Action::BluetoothConnect(device.path.clone()),
                    Action::BluetoothRemove {
                        adapter: device.adapter.clone(),
                        device: device.path.clone(),
                    },
                ],
            )
        } else {
            (
                vec![app.tr("Pair").to_owned()],
                vec![Action::BluetoothPair(device.path.clone())],
            )
        };
        device_rows.push(
            row_buttons(device.name.clone(), subtitle, labels, actions).icon(if device.connected {
                IconName::Star
            } else {
                IconName::Bluetooth
            }),
        );
    }
    if device_rows.is_empty() {
        device_rows.push(info_row(
            app.tr("Devices"),
            app.tr("No devices yet — start scanning"),
        ));
    }
    groups.push(group(app.tr("Devices"), device_rows));
    groups.push(info_group(
        app.tr("Bluetooth"),
        vec![
            value_row(app.tr("Backend"), "BlueZ (D-Bus)"),
            info_row(
                app.tr("Pairing"),
                app.tr("Devices that require a PIN or passkey are not supported yet"),
            ),
        ],
    ));
    groups
}

fn printers(app: &SettingsApp) -> Vec<Group> {
    let snapshot = &app.printers;
    let mut rows = Vec::new();
    for printer in &snapshot.printers {
        let mut subtitle = printer_state(printer, &app.i18n().borrow());
        if let Some(uri) = &printer.uri {
            subtitle.push_str(" · ");
            subtitle.push_str(uri);
        }
        let mut labels = Vec::new();
        let mut actions = Vec::new();
        if !printer.is_default {
            labels.push(app.tr("Set default").to_owned());
            actions.push(Action::PrinterDefault(printer.name.clone()));
        }
        labels.push(if printer.enabled {
            app.tr("Disable").to_owned()
        } else {
            app.tr("Enable").to_owned()
        });
        actions.push(Action::PrinterEnabled {
            name: printer.name.clone(),
            enabled: !printer.enabled,
        });
        labels.push(app.tr("Remove").to_owned());
        actions.push(Action::PrinterRemove(printer.name.clone()));
        rows.push(row_buttons(printer.name.clone(), subtitle, labels, actions));
    }
    if rows.is_empty() {
        rows.push(info_row(
            app.tr("No printers found"),
            snapshot
                .error
                .clone()
                .unwrap_or_else(|| app.tr("Make sure CUPS is running")),
        ));
    }
    vec![
        group(app.tr("Printers"), rows),
        group(
            app.tr("Add printer"),
            vec![row_sub(
                app.tr("Network printer (driverless)"),
                app.tr("IPP address, e.g. ipp://printer.local:631/ipp/print"),
                Control::Button {
                    label: app.tr("Add printer…"),
                    suggested: true,
                },
                Action::OpenPrinterAdd,
            )],
        ),
        info_group(
            app.tr("Printing"),
            vec![
                value_row(app.tr("Backend"), "CUPS (lpstat / lpadmin)"),
                info_row(
                    app.tr("Administrator authorization"),
                    app.tr("Adding, removing and changing printers asks polkit for permission"),
                ),
            ],
        ),
    ]
}

/// Stan drukarki z `lpstat` sprowadzony do krótkiej etykiety.
fn printer_state(printer: &luna::printers::Printer, i18n: &LunaI18n) -> String {
    let info = printer.info.to_ascii_lowercase();
    if !printer.enabled || info.contains("disabled") {
        i18n.tr("Disabled").to_owned()
    } else if info.contains("now printing") {
        i18n.tr("Printing").to_owned()
    } else if info.contains("is idle") {
        i18n.tr("Idle").to_owned()
    } else {
        printer.info.clone()
    }
}

fn accessibility(app: &SettingsApp) -> Vec<Group> {
    let options: Vec<String> = libluna_core::TEXT_SCALE_CHOICES
        .iter()
        .map(|percent| format!("{percent} %"))
        .collect();
    let actions: Vec<Action> = libluna_core::TEXT_SCALE_CHOICES
        .iter()
        .map(|percent| Action::SetTextScale(*percent))
        .collect();
    let selected = libluna_core::TEXT_SCALE_CHOICES
        .iter()
        .position(|percent| *percent == app.accessibility.text_scale)
        .unwrap_or(0);
    vec![
        group(
            app.tr("Text size"),
            vec![row_sub(
                app.tr("Text size"),
                app.tr("Applies to all Luna applications and the shell"),
                Control::Segmented {
                    options,
                    selected,
                    actions,
                },
                Action::None,
            )],
        ),
        group(
            app.tr("Contrast"),
            vec![row_sub(
                app.tr("High contrast"),
                app.tr("Stronger borders and black-and-white text"),
                Control::Switch(app.accessibility.high_contrast),
                Action::ToggleHighContrast,
            )],
        ),
        group(
            app.tr("Motion"),
            vec![row_sub(
                app.tr("Reduce motion"),
                app.tr("Disables toast and transition animations"),
                Control::Switch(app.accessibility.reduce_motion),
                Action::ToggleReduceMotion,
            )],
        ),
        info_group(
            app.tr("Accessibility"),
            vec![
                info_row(app.tr("Configuration"), "~/.config/luna/accessibility.conf"),
                info_row(
                    app.tr("Magnifier and on-screen keyboard"),
                    app.tr("Planned — not part of the beta yet"),
                ),
            ],
        ),
    ]
}

/// Ikona kategorii domyślnych aplikacji (spójna z hero).
pub fn category_icon(index: usize) -> IconName {
    match index {
        0 => IconName::Globe,
        1 => IconName::Mail,
        2 => IconName::Folder,
        3 => IconName::Image,
        4 => IconName::Video,
        5 => IconName::Music,
        6 => IconName::Document,
        7 => IconName::Edit,
        _ => IconName::App,
    }
}

/// Ikona wiersza skrótu klawiszowego.
pub fn shortcut_action_icon(action: libluna_core::ShortcutAction) -> IconName {
    use libluna_core::ShortcutAction;
    match action {
        ShortcutAction::Terminal => IconName::Terminal,
        ShortcutAction::Launcher => IconName::Grid,
        ShortcutAction::CloseWindow => IconName::Close,
        ShortcutAction::Minimize => IconName::Minimize,
        ShortcutAction::Maximize => IconName::Maximize,
        ShortcutAction::RestoreWindow => IconName::Refresh,
        ShortcutAction::Fullscreen => IconName::Maximize,
        ShortcutAction::SnapLeft => IconName::ChevronLeft,
        ShortcutAction::SnapRight => IconName::ChevronRight,
        ShortcutAction::Overview | ShortcutAction::OverviewBackward => IconName::Layers,
        ShortcutAction::CycleWindows | ShortcutAction::PreviousWindow => IconName::Carousel,
        ShortcutAction::Workspace(_) => IconName::Desktop,
        ShortcutAction::LockScreen => IconName::Lock,
        ShortcutAction::Screenshot => IconName::Screenshot,
        ShortcutAction::Logout => IconName::Power,
    }
}

fn default_apps(app: &SettingsApp) -> Vec<Group> {
    let mut rows = Vec::new();
    if !app.defaults.available && app.defaults.apps.is_empty() {
        rows.push(info_row(
            app.tr("Default applications unavailable"),
            app.defaults
                .error
                .clone()
                .unwrap_or_else(|| app.tr("xdg-mime is not available")),
        ));
    } else {
        for (index, category) in luna::default_apps::CATEGORIES.iter().enumerate() {
            let value = app
                .defaults
                .current_name(index)
                .map(str::to_owned)
                .unwrap_or_else(|| app.tr("Not set"));
            rows.push(
                row_sub(
                    app.tr(category.key),
                    app.tr("Application used for this kind of file or link"),
                    Control::Select { value },
                    Action::OpenDefaultAppPicker(index),
                )
                .icon(category_icon(index)),
            );
        }
    }
    vec![
        group(app.tr("Default applications"), rows),
        info_group(
            app.tr("Default applications"),
            vec![
                info_row(
                    app.tr("How it works"),
                    app.tr("Changes are written to mimeapps.list with xdg-mime"),
                ),
                info_row(app.tr("Configuration"), "~/.config/mimeapps.list"),
            ],
        ),
    ]
}

fn shortcuts(app: &SettingsApp) -> Vec<Group> {
    use libluna_core::ShortcutAction;
    let mut windows = Vec::new();
    let mut workspace_rows = Vec::new();
    let mut system_rows = Vec::new();
    for action in ShortcutAction::ALL {
        let label = shortcut_action_label(action, &app.i18n().borrow());
        let value = app
            .shortcuts
            .binding(action)
            .map(|binding| binding.format())
            .unwrap_or_else(|| app.tr("Not set"));
        let subtitle = match action {
            ShortcutAction::Workspace(_) => app.tr("Hold Shift while pressing to move the window"),
            ShortcutAction::Overview => app.tr("Same preview as the top-left corner"),
            _ => app.tr("Click to record a new combination"),
        };
        let row = row_sub(
            label,
            subtitle,
            Control::Button {
                label: value,
                suggested: false,
            },
            Action::RecordShortcut(action),
        )
        .icon(shortcut_action_icon(action));
        match action {
            ShortcutAction::Workspace(_) => workspace_rows.push(row),
            ShortcutAction::Terminal
            | ShortcutAction::Launcher
            | ShortcutAction::LockScreen
            | ShortcutAction::Screenshot
            | ShortcutAction::Logout => system_rows.push(row),
            _ => windows.push(row),
        }
    }
    system_rows.push(info_row(
        "PrintScreen",
        app.tr(
            "Takes a screenshot immediately, without the menu, in addition to the shortcut above",
        ),
    ));
    vec![
        group(app.tr("Windows"), windows),
        group(app.tr("Workspaces"), workspace_rows),
        group(app.tr("System"), system_rows),
        group(
            app.tr("Reset"),
            vec![row_sub(
                app.tr("Restore defaults"),
                app.tr("All shortcuts return to the built-in values"),
                Control::Button {
                    label: app.tr("Reset to defaults"),
                    suggested: false,
                },
                Action::ResetShortcuts,
            )
            .icon(IconName::Undo)],
        ),
        info_group(
            app.tr("Shortcuts"),
            vec![
                info_row(app.tr("Configuration"), "~/.config/luna/shortcuts.conf"),
                info_row(
                    app.tr("Fixed shortcuts"),
                    app.tr("Alt+Tab, Alt+F4 and media keys are always handled by the compositor"),
                ),
            ],
        ),
    ]
}

/// Nazwa akcji skrótu (z numerem przestrzeni).
pub fn shortcut_action_label(action: libluna_core::ShortcutAction, i18n: &LunaI18n) -> String {
    match action {
        libluna_core::ShortcutAction::Workspace(index) => {
            i18n.tr_args("Workspace {n}", &[("n", &(index + 1).to_string())])
        }
        other => i18n.tr(other.label_key()).to_owned(),
    }
}

fn power(app: &SettingsApp) -> Vec<Group> {
    let battery_rows = match app.battery {
        Some(b) => {
            let mut rows = vec![
                value_row(app.tr("Level"), format!("{}%", b.percent)),
                value_row(
                    app.tr("Status"),
                    if b.charging {
                        app.tr("Charging")
                    } else {
                        app.tr("Discharging")
                    },
                ),
            ];
            if b.charging {
                rows.push(value_row(
                    app.tr("Time to full"),
                    match b.minutes_to_full {
                        Some(m) if m > 0 => format!("{} h {} min", m / 60, m % 60),
                        _ => "—".to_owned(),
                    },
                ));
            } else {
                rows.push(value_row(
                    app.tr("Remaining time"),
                    match b.minutes {
                        Some(m) if m > 0 => format!("{} h {} min", m / 60, m % 60),
                        _ => "—".to_owned(),
                    },
                ));
            }
            if let Some(health) = b.health {
                rows.push(value_row(app.tr("Health"), format!("{health}%")));
            }
            if let Some(cycles) = b.cycles {
                rows.push(value_row(app.tr("Charge cycles"), cycles.to_string()));
            }
            if let Some(watts) = b.power_watts {
                rows.push(value_row(app.tr("Power draw"), format!("{watts:.1} W")));
            }
            if let Some(temp) = b.temperature_c {
                rows.push(value_row(app.tr("Temperature"), format!("{temp:.1} °C")));
            }
            rows
        }
        None => vec![value_row(app.tr("Battery"), app.tr("No battery (desktop)"))],
    };

    let mut groups = vec![group(app.tr("Battery status"), battery_rows)];
    if app.power_profiles.available {
        groups.push(power_profile_group(app));
    } else {
        let reason =
            app.tr("Install power-profiles-daemon to choose Power saver, Balanced or Performance");
        groups.push(group(
            app.tr("Power profile"),
            vec![
                info_row(app.tr("Power profiles are unavailable"), reason),
                row(
                    app.tr("Use the power-saver profile"),
                    Control::Switch(app.power_saver),
                    Action::TogglePowerSaver,
                )
                .with_subtitle(
                    app.tr("Without the daemon this only limits the compositor frame rate"),
                ),
            ],
        ));
    }
    groups.push(group(
        app.tr("Screen and sleep"),
        vec![
            idle_row(
                app.tr("Turn off screen after"),
                app.tr("The screen goes dark until you move the mouse or press a key"),
                app.idle.screen_off_secs,
                Action::SetIdleScreenOff,
            ),
            row_sub(
                app.tr("Lock when the screen turns off"),
                app.tr("Requires the lock screen (works with luna-lock)"),
                Control::Switch(app.idle.lock_on_blank),
                Action::ToggleLockOnBlank,
            ),
            idle_row(
                app.tr("Sleep after"),
                app.tr("Suspends the computer using logind"),
                app.idle.suspend_secs,
                Action::SetIdleSuspend,
            ),
        ],
    ));
    groups
}

fn power_profile_group(app: &SettingsApp) -> Group {
    let profiles = &app.power_profiles;
    let options: Vec<String> = profiles
        .choices
        .iter()
        .map(|name| power_profile_label(name, &app.i18n().borrow()))
        .collect();
    let actions: Vec<Action> = profiles
        .choices
        .iter()
        .map(|name| Action::SetPowerProfile(name.clone()))
        .collect();
    let selected = profiles
        .choices
        .iter()
        .position(|name| name == &profiles.active)
        .unwrap_or(0);
    group(
        app.tr("Power profile"),
        vec![row_sub(
            app.tr("Profile"),
            app.tr("Managed by power-profiles-daemon; applies immediately"),
            Control::Segmented {
                options,
                selected,
                actions,
            },
            Action::None,
        )],
    )
}

fn power_profile_label(name: &str, i18n: &LunaI18n) -> String {
    match name {
        "power-saver" => i18n.tr("Power saver").to_owned(),
        "balanced" => i18n.tr("Balanced").to_owned(),
        "performance" => i18n.tr("Performance").to_owned(),
        other => other.to_owned(),
    }
}

fn system(app: &SettingsApp) -> Vec<Group> {
    vec![
        group(
            app.tr("Device"),
            vec![
                value_row(app.tr("Hostname"), hostname(&app.i18n().borrow())),
                value_row(app.tr("Operating system"), os_pretty_name()),
                value_row(app.tr("Kernel"), kernel_release(&app.i18n().borrow())),
                value_row(app.tr("Architecture"), std::env::consts::ARCH),
            ],
        ),
        group(
            app.tr("Environment"),
            vec![
                value_row(app.tr("User"), user_name()),
                value_row(app.tr("Compositor"), "Selene"),
                value_row(app.tr("Shell"), "luna-shell"),
                value_row(app.tr("Toolkit"), "libLuna"),
                value_row(app.tr("Luna version"), libluna_core::VERSION),
            ],
        ),
        subpages(
            app.tr("More settings"),
            &[Page::Printers, Page::DefaultApps, Page::About],
            &app.i18n().borrow(),
        ),
    ]
}

fn updates(app: &SettingsApp) -> Vec<Group> {
    let checking = app
        .action_tasks
        .iter()
        .any(|(kind, _)| *kind == crate::app::PendingKind::Updates);
    let mut status = Vec::new();
    match &app.updates {
        None => status.push(info_row(
            app.tr("No update information yet"),
            app.tr("Check for updates to see available packages"),
        )),
        Some(state) => {
            let value = if state.total == 0 {
                app.tr("The system is up to date")
            } else {
                app.tr_args(
                    "{count} updates available",
                    &[("count", &state.total.to_string())],
                )
            };
            status.push(row(
                app.tr("Available updates"),
                Control::Value(value),
                Action::None,
            ));
            status.push(value_row(
                app.tr("Last checked"),
                update_age_label(state.checked_at, app),
            ));
            if !state.errors.is_empty() {
                status.push(info_row(
                    app.tr("Some sources could not be checked"),
                    state.errors.join("\n"),
                ));
            }
        }
    }
    status.push(row_sub(
        app.tr("Check for updates now"),
        app.tr("Uses the same update check as Luna Store"),
        Control::Button {
            label: if checking {
                app.tr("Checking…")
            } else {
                app.tr("Check now")
            },
            suggested: true,
        },
        Action::CheckUpdates,
    ));
    status.push(row_sub(
        app.tr("Luna Store"),
        app.tr("Open the store to install updates"),
        Control::Button {
            label: app.tr("Open Store"),
            suggested: false,
        },
        Action::OpenStoreUpdates,
    ));
    let mut groups = vec![group(app.tr("Update status"), status)];

    let Some(state) = &app.updates else {
        return groups;
    };
    if !state.sources.is_empty() {
        let rows = state
            .sources
            .iter()
            .map(|source| {
                let name = if source.name.is_empty() {
                    source.id.clone()
                } else {
                    source.name.clone()
                };
                let detail = if let Some(err) = &source.error {
                    format!("{}: {err}", app.tr("Error"))
                } else if let Some(warning) = &source.warning {
                    warning.clone()
                } else if source.updates.is_empty() {
                    app.tr("No updates")
                } else {
                    app.tr_args(
                        "{count} updates",
                        &[("count", &source.updates.len().to_string())],
                    )
                };
                info_row(name, detail)
            })
            .collect();
        groups.push(group(app.tr("Sources"), rows));
    }

    let package_count: usize = state
        .sources
        .iter()
        .filter(|source| source.error.is_none())
        .map(|source| source.updates.len())
        .sum();
    if package_count > 0 {
        const LIMIT: usize = 80;
        let mut rows = Vec::new();
        for (name, version) in state
            .sources
            .iter()
            .filter(|source| source.error.is_none())
            .flat_map(|source| source.updates.iter())
            .take(LIMIT)
        {
            rows.push(value_row(name.clone(), version.clone()));
        }
        if package_count > LIMIT {
            rows.push(info_row(
                app.tr_args(
                    "and {count} more updates",
                    &[("count", &(package_count - LIMIT).to_string())],
                ),
                app.tr("Open Luna Store to see the full list"),
            ));
        }
        groups.push(group(app.tr("Available packages"), rows));
    }
    groups
}

fn update_age_label(checked_at: u64, app: &SettingsApp) -> String {
    if checked_at == 0 {
        return app.tr("Never");
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let age = now.saturating_sub(checked_at);
    match age {
        0..=59 => app.tr("Just now"),
        60..=3599 => app.tr_args("{count} min ago", &[("count", &(age / 60).to_string())]),
        3600..=86399 => app.tr_args("{count} h ago", &[("count", &(age / 3600).to_string())]),
        _ => app.tr_args(
            "{count} days ago",
            &[("count", &(age / 86_400).to_string())],
        ),
    }
}

fn row_with_optional_subtitle(
    title: impl Into<String>,
    subtitle: Option<String>,
    control: Control,
    action: Action,
) -> Row {
    let mut built = row(title, control, action);
    built.subtitle = subtitle.filter(|text| !text.trim().is_empty());
    built
}

fn placement_label(app: &SettingsApp, placement: PluginPlacement) -> String {
    let key = match placement {
        PluginPlacement::Desktop => "Desktop",
        PluginPlacement::Panel => "Panel",
        PluginPlacement::PopupCalendar => "Calendar popup",
        PluginPlacement::PopupSettings => "Settings popup",
        PluginPlacement::PopupNotifications => "Notifications popup",
    };
    app.tr(key)
}

fn plugins_page(app: &SettingsApp) -> Vec<Group> {
    if app.plugins.is_empty() {
        return vec![group(
            app.tr("Plugins"),
            vec![info_row(
                app.tr("No plugins installed"),
                app.tr("Install plugins with luna-plugin or Luna Store"),
            )],
        )];
    }
    let rows = app
        .plugins
        .iter()
        .map(|plugin| {
            let mut subtitle = format!("v{}", plugin.version);
            if !plugin.author.trim().is_empty() {
                subtitle.push_str(" · ");
                subtitle.push_str(plugin.author.trim());
            }
            if !plugin.description.trim().is_empty() {
                subtitle.push_str(" · ");
                subtitle.push_str(plugin.description.trim());
            }
            let mut row = row_sub(
                plugin.name.clone(),
                subtitle,
                Control::IconButton(IconName::Settings),
                Action::OpenPluginSettings {
                    plugin_id: plugin.id.clone(),
                },
            );
            row.leading = Some(RowLeading::Icon(IconName::Component));
            row
        })
        .collect();
    vec![group(app.tr("Plugins"), rows)]
}

fn plugin_settings_page(app: &SettingsApp, plugin_id: &str) -> Vec<Group> {
    let Some(plugin) = app.plugins.iter().find(|plugin| plugin.id == plugin_id) else {
        return plugins_page(app);
    };
    let pref = app.plugin_prefs.preference(&plugin.id);
    let effective = pref.style_for(
        &WidgetStyle::system_default(PluginPlacement::Desktop),
        &plugin.style,
    );
    let mut rows = Vec::new();
    let heading = format!("{} · v{}", plugin.name, plugin.version);
    if !plugin.description.trim().is_empty() {
        rows.push(info_row(heading, plugin.description.clone()));
    } else {
        rows.push(value_row(app.tr("Version"), plugin.version.clone()));
    }
    if !plugin.author.trim().is_empty() {
        rows.push(value_row(app.tr("Author"), plugin.author.clone()));
    }
    if let Some(license) = &plugin.license {
        rows.push(value_row(app.tr("License"), license.clone()));
    }
    rows.push(row_with_optional_subtitle(
        app.tr("Show plugin"),
        None,
        Control::Switch(pref.enabled),
        Action::SetPluginEnabled {
            plugin_id: plugin.id.clone(),
            enabled: !pref.enabled,
        },
    ));
    let pseudo_on = pref.pseudo_app_enabled(plugin.pseudo_app);
    rows.push(row_with_optional_subtitle(
        app.tr("Launcher app"),
        Some(app.tr("Adds an icon to the launcher that opens the plugin's full window")),
        Control::Switch(pseudo_on),
        Action::SetPluginPseudoApp {
            plugin_id: plugin.id.clone(),
            enabled: !pseudo_on,
        },
    ));
    for placement in &plugin.placements {
        let on = pref.placement_enabled(*placement, &plugin.placements);
        rows.push(row_with_optional_subtitle(
            placement_label(app, *placement),
            Some(app.tr("Show in this placement")),
            Control::Switch(on),
            Action::SetPluginPlacement {
                plugin_id: plugin.id.clone(),
                placement: placement.as_str().to_owned(),
                enabled: !on,
            },
        ));
    }
    if plugin.settings.is_empty() {
        rows.push(info_row(
            app.tr("This plugin has no configurable settings"),
            app.tr("Settings are declared in plugin.json"),
        ));
    } else {
        for setting in &plugin.settings {
            let mut subtitle = setting.description.clone();
            if let (Some(min), Some(max)) = (setting.min, setting.max) {
                let range = format!(
                    "{}–{}",
                    format_plugin_number(min),
                    format_plugin_number(max)
                );
                subtitle = Some(match subtitle {
                    Some(text) if !text.trim().is_empty() => format!("{text} ({range})"),
                    _ => range,
                });
            }
            let plugin_id = plugin.id.clone();
            let key = setting.key.clone();
            let built = match &setting.value {
                PluginSettingValue::Bool(on) => row_with_optional_subtitle(
                    setting.label.clone(),
                    subtitle,
                    Control::Switch(*on),
                    Action::SetPluginSetting {
                        plugin_id,
                        key,
                        value: (!*on).to_string(),
                    },
                ),
                PluginSettingValue::Number(number) => {
                    let mut text = format_plugin_number(*number);
                    if let Some(unit) = &setting.unit {
                        if !unit.trim().is_empty() {
                            text.push(' ');
                            text.push_str(unit);
                        }
                    }
                    row_with_optional_subtitle(
                        setting.label.clone(),
                        subtitle,
                        Control::Value(text),
                        Action::OpenPluginSettingEditor { plugin_id, key },
                    )
                }
                PluginSettingValue::Text(text) => row_with_optional_subtitle(
                    setting.label.clone(),
                    subtitle,
                    Control::Value(if text.trim().is_empty() {
                        "—".to_owned()
                    } else {
                        text.clone()
                    }),
                    Action::OpenPluginSettingEditor { plugin_id, key },
                ),
                PluginSettingValue::Select(current) => {
                    let options: Vec<String> = setting
                        .options
                        .iter()
                        .map(|(_, label)| label.clone())
                        .collect();
                    if !options.is_empty() && options.len() <= 3 {
                        let selected = setting
                            .options
                            .iter()
                            .position(|(value, _)| value == current)
                            .unwrap_or(0);
                        let actions: Vec<Action> = setting
                            .options
                            .iter()
                            .map(|(value, _)| Action::SetPluginSetting {
                                plugin_id: plugin_id.clone(),
                                key: key.clone(),
                                value: value.clone(),
                            })
                            .collect();
                        row_with_optional_subtitle(
                            setting.label.clone(),
                            subtitle,
                            Control::Segmented {
                                options,
                                selected,
                                actions,
                            },
                            Action::None,
                        )
                    } else {
                        let label = setting
                            .options
                            .iter()
                            .find(|(value, _)| value == current)
                            .map(|(_, label)| label.clone())
                            .unwrap_or_else(|| current.clone());
                        row_with_optional_subtitle(
                            setting.label.clone(),
                            subtitle,
                            Control::Select { value: label },
                            Action::OpenPluginSettingPicker { plugin_id, key },
                        )
                    }
                }
            };
            rows.push(built);
        }
    }
    let mut groups = vec![group(plugin.name.clone(), rows)];

    let mut style_rows = Vec::new();
    let accent_value = effective
        .accent_override()
        .map(str::to_owned)
        .unwrap_or_else(|| app.tr("Theme default"));
    style_rows.push(row_with_optional_subtitle(
        app.tr("Accent colour override"),
        Some(app.tr("Leave empty to use the plugin or theme colour")),
        Control::Value(accent_value),
        Action::OpenPluginAccentEditor {
            plugin_id: plugin.id.clone(),
        },
    ));
    for (label_key, option, on) in [
        ("Compact card", "compact", effective.compact),
        ("Show title", "show_title", effective.show_title),
        ("Show subtitle", "show_subtitle", effective.show_subtitle),
        ("Show body", "show_body", effective.show_body),
        ("Show items", "show_items", effective.show_items),
        ("Show progress", "show_progress", effective.show_progress),
    ] {
        let action = Action::SetPluginStyleOption {
            plugin_id: plugin.id.clone(),
            option: option.to_owned(),
            value: !on,
        };
        if option == "show_progress" {
            style_rows.push(row_with_optional_subtitle(
                app.tr(label_key),
                Some(app.tr(
                    "Optional 0–1 bar at the bottom of the widget (e.g. humidity or air quality)",
                )),
                Control::Switch(on),
                action,
            ));
        } else {
            style_rows.push(row(app.tr(label_key), Control::Switch(on), action));
        }
    }
    groups.push(group(
        format!("{} · {}", plugin.name, app.tr("Widget style")),
        style_rows,
    ));
    groups
}

fn about(app: &SettingsApp) -> Vec<Group> {
    let mut groups = vec![
        group(
            app.tr("About Luna"),
            vec![
                row(
                    app.tr("Version"),
                    Control::Value(libluna_core::VERSION.to_owned()),
                    Action::AboutVersionClick,
                ),
                value_row(app.tr("Desktop environment"), "Luna"),
                value_row(app.tr("Compositor"), "Selene"),
                value_row(app.tr("Toolkit"), "libLuna"),
                value_row(app.tr("License"), "GPL-3.0-or-later"),
            ],
        ),
        info_group(
            app.tr("Information"),
            vec![
                info_row(
                    app.tr("Luna is a lightweight desktop environment written in Rust."),
                    "Wayland · libLuna",
                ),
                info_row(
                    app.tr("Built with libLuna — no GTK, no Qt."),
                    "github.com/LunaDesktop/libLuna",
                ),
            ],
        ),
    ];
    if app.easter_egg {
        groups.insert(
            1,
            group(
                app.tr("Secret"),
                vec![
                    info_row(
                        app.tr("Moon egg"),
                        app.tr("Mokosz watches over your desktop. Five clicks well spent."),
                    ),
                    value_row(app.tr("Secret code"), libluna_core::egg::CODE),
                    value_row(
                        app.tr("Where"),
                        app.tr(
                            "Files — rename something to it · Terminal — type it and press Enter",
                        ),
                    ),
                ],
            ),
        );
    }
    groups
}

impl Row {
    fn with_subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// Kafelek ikony po lewej stronie wiersza.
    fn icon(mut self, icon: IconName) -> Self {
        self.leading = Some(RowLeading::Icon(icon));
        self
    }

    /// Krótki glif tekstowy po lewej (np. „Aa”, „{}”).
    fn glyph(mut self, text: impl Into<String>) -> Self {
        self.leading = Some(RowLeading::Text(text.into()));
        self
    }
}

/// Monitor wykryty przez Selene (migawka `luna-monitors`) albo w `/sys/class/drm`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Monitor {
    pub name: String,
    pub connected: bool,
    pub enabled: bool,
    pub width: u32,
    pub height: u32,
    pub refresh: u32,
    /// Pozycja logiczna w układzie (od Selene; 0 przy odczycie z `/sys`).
    pub x: i32,
    pub y: i32,
    /// Tryby zgłoszone przez modeset (puste = brak danych o odświeżaniu).
    pub modes: Vec<OutputMode>,
}

impl Monitor {
    pub fn current_mode(&self) -> Option<OutputMode> {
        (self.width > 0 && self.height > 0).then(|| {
            OutputMode::new(
                self.width.min(u16::MAX as u32) as u16,
                self.height.min(u16::MAX as u32) as u16,
                self.refresh.min(u16::MAX as u32) as u16,
            )
        })
    }

    /// Rozdzielczości bez powtórzeń, malejąco (największa pierwsza).
    pub fn resolutions(&self) -> Vec<(u16, u16)> {
        let mut out: Vec<(u16, u16)> = self
            .modes
            .iter()
            .map(|mode| mode.resolution())
            .chain(self.current_mode().map(|mode| mode.resolution()))
            .collect();
        out.sort_by(|a, b| {
            (u32::from(b.0) * u32::from(b.1))
                .cmp(&(u32::from(a.0) * u32::from(a.1)))
                .then_with(|| a.0.cmp(&b.0))
        });
        out.dedup();
        out
    }

    /// Odświeżania dostępne dla rozdzielczości, malejąco.
    pub fn refresh_rates(&self, resolution: (u16, u16)) -> Vec<u16> {
        let mut out: Vec<u16> = self
            .modes
            .iter()
            .filter(|mode| mode.resolution() == resolution)
            .map(|mode| mode.refresh)
            .filter(|refresh| *refresh > 0)
            .collect();
        if let Some(current) = self.current_mode() {
            if current.resolution() == resolution && current.refresh > 0 {
                out.push(current.refresh);
            }
        }
        out.sort_unstable_by(|a, b| b.cmp(a));
        out.dedup();
        out
    }
}

/// Lista monitorów: migawka działającej Selene jest rozstrzygająca, `/sys/class/drm`
/// to tylko zapas (gdy kompozytor nie działa albo pisze w trybie nested).
///
/// Wcześniej obie listy były scalane — a gdy nazwy złączy się różniły (np. przez
/// błąd w mapowaniu typów DRM) Ustawienia pokazywały „duchowy” trzeci monitor.
pub fn monitors() -> Vec<Monitor> {
    let mut out = choose_monitors(runtime_monitors(), sysfs_monitors);
    // Bez migawki Selene nie znamy pozycji — układamy poziomo, żeby prostokąty
    // na grafice nie leżały jeden na drugim.
    if out.len() > 1 && out.iter().all(|monitor| monitor.x == 0 && monitor.y == 0) {
        let mut x = 0;
        for monitor in &mut out {
            monitor.x = x;
            monitor.y = 0;
            x += monitor.width.max(1) as i32;
        }
    }
    out.sort_by(|a, b| a.x.cmp(&b.x).then_with(|| a.name.cmp(&b.name)));
    out
}

fn choose_monitors(runtime: Vec<Monitor>, sysfs: impl FnOnce() -> Vec<Monitor>) -> Vec<Monitor> {
    if runtime.is_empty() {
        sysfs()
    } else {
        runtime
    }
}

/// Czyta migawkę Selene z prywatnego katalogu sesji.
///
/// Kolejność: `SELENE_MARKER_DIR` (Selene w trybie nested/testowym), potem
/// `XDG_RUNTIME_DIR`, a na końcu `/run/user/<uid>` — tak samo jak robi to
/// kompozytor, więc Ustawienia znajdą migawkę także wtedy, gdy zmienna
/// środowiskowa nie została przekazana do procesu.
fn runtime_monitor_dirs() -> Vec<PathBuf> {
    let uid = std::fs::metadata("/proc/self").ok().map(|meta| {
        use std::os::unix::fs::MetadataExt;
        meta.uid()
    });
    runtime_monitor_dirs_from(
        std::env::var_os("SELENE_MARKER_DIR"),
        std::env::var_os("XDG_RUNTIME_DIR"),
        uid,
    )
}

fn runtime_monitor_dirs_from(
    selene_marker: Option<std::ffi::OsString>,
    xdg_runtime: Option<std::ffi::OsString>,
    uid: Option<u32>,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut push = |dir: PathBuf| {
        if !dir.as_os_str().is_empty() && !dirs.contains(&dir) {
            dirs.push(dir);
        }
    };
    if let Some(dir) = selene_marker.filter(|value| !value.is_empty()) {
        push(PathBuf::from(dir));
    }
    if let Some(dir) = xdg_runtime.filter(|value| !value.is_empty()) {
        push(PathBuf::from(dir));
    }
    if let Some(uid) = uid {
        push(PathBuf::from(format!("/run/user/{uid}")));
    }
    dirs
}

fn runtime_monitors() -> Vec<Monitor> {
    for dir in runtime_monitor_dirs() {
        let path = dir.join("luna-monitors");
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        let parsed = parse_runtime_outputs(&text);
        if !parsed.is_empty() {
            return parsed;
        }
    }
    Vec::new()
}

/// Format: `nazwa|szer|wys|hz|x|y|skala|tryby`, tryby rozdzielone przecinkami.
pub(crate) fn parse_runtime_outputs(text: &str) -> Vec<Monitor> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('|').collect();
        if fields.len() < 8 {
            continue;
        }
        let name = fields[0].trim();
        if name.is_empty() {
            continue;
        }
        let width = fields[1].trim().parse().unwrap_or(0);
        let height = fields[2].trim().parse().unwrap_or(0);
        let refresh = fields[3].trim().parse().unwrap_or(0);
        // Starsze Selene zapisywało mHz (`74973`); normalizujemy do Hz.
        //
        // Older Selene snapshots used millihertz; normalise to Hz.
        let refresh: u32 = if refresh > 1000 {
            (f64::from(refresh) / 1000.0).round() as u32
        } else {
            refresh
        };
        let x = fields[4].trim().parse().unwrap_or(0);
        let y = fields[5].trim().parse().unwrap_or(0);
        let mut modes: Vec<OutputMode> = fields[7]
            .split(',')
            .filter_map(|mode| OutputMode::parse(mode.trim()))
            .collect();
        modes.sort_by(|a, b| {
            (u32::from(b.width) * u32::from(b.height))
                .cmp(&(u32::from(a.width) * u32::from(a.height)))
                .then_with(|| b.refresh.cmp(&a.refresh))
        });
        modes.dedup();
        out.push(Monitor {
            name: name.to_owned(),
            connected: true,
            enabled: true,
            width,
            height,
            refresh,
            x,
            y,
            modes,
        });
    }
    out
}

/// Złącza z `/sys/class/drm` (działa też bez działającej Selene).
fn sysfs_monitors() -> Vec<Monitor> {
    let Ok(entries) = std::fs::read_dir("/sys/class/drm") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let dir_name = entry.file_name().to_string_lossy().into_owned();
        // Złącza mają postać `card0-HDMI-A-1`; pomijamy `card0`, `renderD128` itd.
        let Some((_, connector)) = dir_name.split_once('-') else {
            continue;
        };
        if connector.is_empty() {
            continue;
        }
        let path = entry.path();
        let status = read_trim(path.join("status")).unwrap_or_default();
        let connected = status == "connected";
        if !connected {
            continue;
        }
        let enabled = read_trim(path.join("enabled")).as_deref() == Some("enabled");
        let mut modes: Vec<OutputMode> = std::fs::read_to_string(path.join("modes"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| OutputMode::parse(line.trim()))
            .collect();
        modes.sort_by(|a, b| {
            (u32::from(b.width) * u32::from(b.height))
                .cmp(&(u32::from(a.width) * u32::from(a.height)))
                .then_with(|| b.refresh.cmp(&a.refresh))
        });
        modes.dedup();
        if modes.is_empty() {
            // Podłączone, ale bez EDID/trybów (np. martwy port w docku) — to nie monitor.
            continue;
        }
        // Nawet gdy kompozytor nie ma trybu ustawionego, znamy geometrię z EDID —
        // grafika układu ma wtedy sensowne proporcje.
        let current = modes.first().copied();
        out.push(Monitor {
            name: connector.to_owned(),
            connected,
            enabled,
            width: current.map(|mode| u32::from(mode.width)).unwrap_or(0),
            height: current.map(|mode| u32::from(mode.height)).unwrap_or(0),
            refresh: current.map(|mode| u32::from(mode.refresh)).unwrap_or(0),
            x: 0,
            y: 0,
            modes,
        });
    }
    out
}

fn read_trim(path: std::path::PathBuf) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn os_pretty_name() -> String {
    std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|text| {
            text.lines().find_map(|line| {
                let (key, value) = line.split_once('=')?;
                (key.trim() == "PRETTY_NAME")
                    .then(|| value.trim().trim_matches('"').trim_matches('\'').to_owned())
            })
        })
        .unwrap_or_else(|| "Linux".to_owned())
}

fn kernel_release(i18n: &LunaI18n) -> String {
    read_trim("/proc/sys/kernel/osrelease".into())
        .unwrap_or_else(|| i18n.tr("Not detected").to_owned())
}

fn hostname(i18n: &LunaI18n) -> String {
    read_trim("/etc/hostname".into())
        .or_else(|| std::env::var("HOSTNAME").ok().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| i18n.tr("Not detected").to_owned())
}

fn user_name() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .unwrap_or_else(|_| "?".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tr(key: &str) -> String {
        crate::i18n::new("en").tr(key).to_owned()
    }

    #[test]
    fn all_pages_have_titles_and_icons() {
        for page in Page::ALL {
            assert!(!page.title_key().is_empty());
        }
    }

    #[test]
    fn page_slugs_round_trip() {
        for page in Page::ALL {
            assert_eq!(Page::by_name(page.slug()), Some(page));
        }
        assert_eq!(Page::by_name(" Network "), Some(Page::Network));
        assert_eq!(Page::by_name("nope"), None);
    }

    fn app_with(page: Page) -> SettingsApp {
        let mut app = SettingsApp::new(&libluna_core::ThemeSettings::load());
        app.demo = true;
        app.page = page;
        app
    }

    fn row_titles(groups: &[Group]) -> Vec<String> {
        groups
            .iter()
            .flat_map(|group| group.rows.iter().map(|row| row.title.clone()))
            .collect()
    }

    #[test]
    fn bluetooth_page_lists_devices_with_contextual_actions() {
        use luna::bluetooth::{Adapter, Device, Snapshot};

        let mut app = app_with(Page::Bluetooth);
        app.bluetooth = Snapshot {
            available: true,
            adapters: vec![Adapter {
                path: "/org/bluez/hci0".to_owned(),
                name: "hci0".to_owned(),
                address: "AA:BB".to_owned(),
                powered: true,
                discovering: true,
            }],
            devices: vec![
                Device {
                    path: "/org/bluez/hci0/dev_1".to_owned(),
                    adapter: "/org/bluez/hci0".to_owned(),
                    address: "11:22".to_owned(),
                    name: "Słuchawki".to_owned(),
                    paired: true,
                    connected: true,
                    trusted: true,
                    rssi: Some(-40),
                    icon: None,
                },
                Device {
                    path: "/org/bluez/hci0/dev_2".to_owned(),
                    adapter: "/org/bluez/hci0".to_owned(),
                    address: "33:44".to_owned(),
                    name: "Telefon".to_owned(),
                    paired: false,
                    connected: false,
                    trusted: false,
                    rssi: None,
                    icon: None,
                },
            ],
            error: None,
        };
        let groups = groups(&app);
        let titles = row_titles(&groups);
        assert!(titles.contains(&"Słuchawki".to_owned()));
        assert!(titles.contains(&"Telefon".to_owned()));

        let connected = groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .find(|row| row.title == "Słuchawki")
            .unwrap();
        match &connected.control {
            Control::Buttons { labels, .. } => {
                assert_eq!(labels, &vec![tr("Disconnect")])
            }
            other => panic!("oczekiwano przycisków, jest {other:?}"),
        }
        let unpaired = groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .find(|row| row.title == "Telefon")
            .unwrap();
        match &unpaired.control {
            Control::Buttons { actions, .. } => {
                assert_eq!(
                    actions,
                    &vec![Action::BluetoothPair("/org/bluez/hci0/dev_2".to_owned())]
                )
            }
            other => panic!("oczekiwano przycisków, jest {other:?}"),
        }
    }

    #[test]
    fn power_page_shows_profiles_when_daemon_is_available() {
        let mut app = app_with(Page::Power);
        app.power_profiles = luna::power_profile::Profiles {
            available: true,
            active: "performance".to_owned(),
            choices: vec![
                "power-saver".to_owned(),
                "balanced".to_owned(),
                "performance".to_owned(),
            ],
            error: None,
        };
        let groups = groups(&app);
        let row = groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .find(|row| row.title == tr("Profile"))
            .expect("wiersz profilu");
        match &row.control {
            Control::Segmented {
                selected, actions, ..
            } => {
                assert_eq!(*selected, 2);
                assert_eq!(
                    actions[2],
                    Action::SetPowerProfile("performance".to_owned())
                );
            }
            other => panic!("oczekiwano Segmented, jest {other:?}"),
        }
    }

    #[test]
    fn network_page_lists_vpn_profiles() {
        let mut app = app_with(Page::Network);
        app.vpn = luna::vpn::Snapshot {
            available: true,
            profiles: vec![luna::vpn::VpnProfile {
                name: "Biuro".to_owned(),
                uuid: "u-1".to_owned(),
                path: "/settings/1".to_owned(),
                kind: "wireguard".to_owned(),
                active: true,
            }],
            error: None,
        };
        let groups = groups(&app);
        let row = groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .find(|row| row.title == "Biuro")
            .expect("profil VPN");
        match &row.control {
            Control::Buttons { actions, .. } => {
                assert_eq!(actions[0], Action::VpnDisconnect("u-1".to_owned()));
            }
            other => panic!("oczekiwano przycisków, jest {other:?}"),
        }
    }

    #[test]
    fn printers_page_offers_default_enable_and_remove() {
        let mut app = app_with(Page::Printers);
        app.printers = luna::printers::Snapshot {
            available: true,
            printers: vec![luna::printers::Printer {
                name: "biuro".to_owned(),
                info: "is idle.".to_owned(),
                is_default: false,
                enabled: true,
                uri: Some("ipp://biuro/ipp/print".to_owned()),
            }],
            default: None,
            error: None,
        };
        let groups = groups(&app);
        let row = groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .find(|row| row.title == "biuro")
            .expect("drukarka");
        match &row.control {
            Control::Buttons {
                labels, actions, ..
            } => {
                assert_eq!(labels.len(), 3);
                assert!(actions.contains(&Action::PrinterDefault("biuro".to_owned())));
                assert!(actions.contains(&Action::PrinterRemove("biuro".to_owned())));
            }
            other => panic!("oczekiwano przycisków, jest {other:?}"),
        }
    }

    #[test]
    fn displays_page_offers_interface_scale() {
        let mut app = app_with(Page::Displays);
        app.monitors = vec![Monitor {
            name: "DP-1".into(),
            connected: true,
            enabled: true,
            width: 1920,
            height: 1080,
            refresh: 60,
            x: 0,
            y: 0,
            modes: vec![OutputMode::new(1920, 1080, 60)],
        }];
        app.selected_monitor = 0;
        app.displays.set_scale_percent("DP-1", Some(125));

        let groups = groups(&app);
        let row = groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .find(|row| row.title == tr("Scale"))
            .expect("wiersz skali interfejsu");
        assert!(
            matches!(&row.control, Control::Select { value } if value == "125%"),
            "oczekiwano 125%, jest {:?}",
            row.control
        );
        assert_eq!(row.action, Action::OpenPicker(PickerKind::Scale));
    }

    #[test]
    fn accessibility_page_uses_text_scale_choices() {
        let mut app = app_with(Page::Accessibility);
        app.accessibility.text_scale = 125;
        let groups = groups(&app);
        let row = groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .find(|row| row.title == tr("Text size"))
            .expect("wiersz skali");
        match &row.control {
            Control::Segmented {
                options,
                selected,
                actions,
            } => {
                assert_eq!(options.len(), libluna_core::TEXT_SCALE_CHOICES.len());
                assert_eq!(*selected, 1);
                assert_eq!(actions[1], Action::SetTextScale(125));
            }
            other => panic!("oczekiwano Segmented, jest {other:?}"),
        }
    }

    #[test]
    fn users_page_lists_other_sessions() {
        let mut app = app_with(Page::Users);
        app.sessions = luna::sessions::Snapshot {
            available: true,
            sessions: vec![luna::sessions::Session {
                id: "4".to_owned(),
                user: "gosc".to_owned(),
                uid: 1001,
                seat: "seat0".to_owned(),
                kind: "wayland".to_owned(),
                active: false,
                current: false,
            }],
            error: None,
        };
        let groups = groups(&app);
        let row = groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .find(|row| row.title == "gosc")
            .expect("sesja innego użytkownika");
        match &row.control {
            Control::Buttons { actions, .. } => {
                assert_eq!(actions[0], Action::SwitchSession("4".to_owned()))
            }
            other => panic!("oczekiwano przycisków, jest {other:?}"),
        }
    }

    #[test]
    fn default_apps_page_shows_current_programs() {
        let mut app = app_with(Page::DefaultApps);
        app.defaults = luna::default_apps::Defaults {
            available: true,
            apps: vec![luna::default_apps::DesktopApp {
                desktop_id: "firefox.desktop".to_owned(),
                name: "Firefox".to_owned(),
                exec: "firefox %u".to_owned(),
                categories: vec!["WebBrowser".to_owned()],
                mime_types: vec!["text/html".to_owned()],
            }],
            current: vec![Some("firefox.desktop".to_owned())],
            error: None,
        };
        let groups = groups(&app);
        let row = groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .find(|row| row.title == tr("Web browser"))
            .expect("wiersz przeglądarki");
        match &row.control {
            Control::Select { value } => assert_eq!(value, "Firefox"),
            other => panic!("oczekiwano Select, jest {other:?}"),
        }
        assert_eq!(row.action, Action::OpenDefaultAppPicker(0));
    }

    #[test]
    fn default_app_picker_filters_apps_by_role() {
        let mut app = app_with(Page::DefaultApps);
        app.defaults = luna::default_apps::Defaults {
            available: true,
            apps: vec![
                luna::default_apps::DesktopApp {
                    desktop_id: "firefox.desktop".to_owned(),
                    name: "Firefox".to_owned(),
                    exec: "firefox".to_owned(),
                    categories: vec!["WebBrowser".to_owned()],
                    mime_types: vec!["text/html".to_owned()],
                },
                luna::default_apps::DesktopApp {
                    desktop_id: "gimp.desktop".to_owned(),
                    name: "GIMP".to_owned(),
                    exec: "gimp".to_owned(),
                    categories: vec!["Graphics".to_owned()],
                    mime_types: vec!["image/png".to_owned()],
                },
            ],
            current: vec![None; luna::default_apps::CATEGORIES.len()],
            error: None,
        };
        app.default_app_target = Some(0);
        let items = app.picker_items(PickerKind::DefaultApp);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].label, "Firefox");

        app.default_app_target = Some(3);
        let items = app.picker_items(PickerKind::DefaultApp);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].label, "GIMP");
    }

    #[test]
    fn shortcuts_page_lists_every_action_with_its_binding() {
        let mut app = app_with(Page::Shortcuts);
        app.shortcuts = libluna_core::ShortcutSettings::default();
        let groups = groups(&app);
        let recorded: Vec<libluna_core::ShortcutAction> = groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .filter_map(|row| match row.action {
                Action::RecordShortcut(action) => Some(action),
                _ => None,
            })
            .collect();
        assert_eq!(recorded.len(), libluna_core::ShortcutAction::ALL.len());
        let close = groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .find(|row| {
                row.action == Action::RecordShortcut(libluna_core::ShortcutAction::CloseWindow)
            })
            .expect("skrót zamykania");
        match &close.control {
            Control::Button { label, .. } => assert_eq!(label, "Super+Q"),
            other => panic!("oczekiwano przycisku, jest {other:?}"),
        }
    }

    #[test]
    fn displays_page_lists_color_profiles() {
        let mut app = app_with(Page::Displays);
        app.colors = luna::colors::Snapshot {
            available: true,
            devices: vec![luna::colors::ColorDevice {
                id: "xrandr-HDMI-A-1".to_owned(),
                model: "HDMI-A-1".to_owned(),
                kind: "display".to_owned(),
                profiles: vec!["icc-srgb".to_owned()],
                enabled: true,
            }],
            profiles: vec![luna::colors::ColorProfile {
                id: "icc-srgb".to_owned(),
                title: "sRGB".to_owned(),
                filename: None,
                kind: Some("display".to_owned()),
            }],
            error: None,
        };
        let groups = groups(&app);
        let color_group = groups
            .iter()
            .find(|group| group.title == tr("Color profiles"))
            .expect("grupa profili kolorów");
        let row = color_group
            .rows
            .iter()
            .find(|row| row.title == "HDMI-A-1")
            .expect("urządzenie colord");
        match &row.control {
            Control::Select { value } => assert_eq!(value, "sRGB"),
            other => panic!("oczekiwano Select, jest {other:?}"),
        }
        assert_eq!(
            row.action,
            Action::OpenColorPicker("xrandr-HDMI-A-1".to_owned())
        );
    }

    #[test]
    fn about_page_reveals_the_secret_after_the_easter_egg() {
        let mut app = app_with(Page::About);
        app.easter_egg = true;
        let groups = groups(&app);
        assert!(
            groups.iter().any(|group| group.title == tr("Secret")),
            "sekretna grupa po odkryciu"
        );
        let version = groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .find(|row| row.title == tr("Version"))
            .expect("wiersz wersji");
        match &version.control {
            Control::Value(value) => assert!(!value.is_empty()),
            other => panic!("oczekiwano Value, jest {other:?}"),
        }
        assert_eq!(version.action, Action::AboutVersionClick);
    }

    #[test]
    fn idle_row_offers_never_and_common_intervals() {
        let row = idle_row("Test", "opis", 300, Action::SetIdleLock);
        match &row.control {
            Control::Segmented {
                options,
                selected,
                actions,
            } => {
                assert_eq!(options.len(), libluna_core::idle::CHOICES.len());
                assert_eq!(*selected, 2, "300 s = 5 min");
                assert_eq!(actions[0], Action::SetIdleLock(0));
                assert_eq!(actions[2], Action::SetIdleLock(300));
            }
            other => panic!("oczekiwano Segmented, jest {other:?}"),
        }
    }

    #[test]
    fn users_page_lists_accounts_and_current_profile() {
        use libluna_core::accounts::UserAccount;

        let mut app = SettingsApp::new(&libluna_core::ThemeSettings::load());
        app.page = Page::Users;
        app.accounts = vec![
            UserAccount {
                login: "ala".to_owned(),
                full_name: "Ala Kowalska".to_owned(),
                uid: 1000,
                gid: 1000,
                home: "/home/ala".to_owned(),
                shell: "/bin/bash".to_owned(),
                admin: true,
                current: true,
            },
            UserAccount {
                login: "bob".to_owned(),
                full_name: String::new(),
                uid: 1001,
                gid: 1001,
                home: "/home/bob".to_owned(),
                shell: "/bin/sh".to_owned(),
                admin: false,
                current: false,
            },
        ];
        let groups = groups(&app);
        let accounts = groups
            .iter()
            .find(|group| group.title == tr("Accounts"))
            .expect("grupa Accounts");
        assert_eq!(accounts.rows.len(), 2);
        assert!(accounts.rows[0].title.contains("Ala"));
        assert!(accounts.rows[0]
            .subtitle
            .as_deref()
            .is_some_and(|s| s.contains(&tr("Current account"))));
        assert_eq!(
            accounts.rows[0].action,
            Action::OpenPasswordChange("ala".to_owned())
        );
        assert_eq!(
            accounts.rows[1].action,
            Action::OpenPasswordChange("bob".to_owned())
        );
        assert!(matches!(
            accounts.rows[0].control,
            Control::Button {
                suggested: false,
                ..
            }
        ));
        let manage = groups
            .iter()
            .find(|group| group.title == tr("Manage accounts"))
            .expect("grupa zarządzania");
        assert_eq!(manage.rows[0].action, Action::OpenAddAccount);
        let details = groups
            .iter()
            .find(|group| group.title == tr("Current account"))
            .expect("grupa szczegółów");
        assert!(details.rows.iter().any(|row| row.title == tr("Login")));
    }

    #[test]
    fn users_page_shows_usb_unlock_keys_and_drives() {
        let mut app = app_with(Page::Users);
        app.user = "ala".to_owned();
        app.usb_drives = vec![PathBuf::from("/run/media/ala/PEN DRIVE")];
        app.usb_keys = vec![
            luna::usb_key::RegisteredKey {
                login: "ala".to_owned(),
                id: "0123456789abcdef".to_owned(),
                hash: "a".repeat(64),
                label: "PEN DRIVE".to_owned(),
                format: 3,
            },
            luna::usb_key::RegisteredKey {
                login: "ala".to_owned(),
                id: "fedcba9876543210".to_owned(),
                hash: "b".repeat(64),
                label: "STARY".to_owned(),
                format: 0,
            },
        ];
        let groups = groups(&app);
        let usb = groups
            .iter()
            .find(|group| group.title == tr("USB unlock key"))
            .expect("grupa klucza USB");
        assert!(usb
            .rows
            .iter()
            .any(|row| row.action == Action::CreateUsbKey("/run/media/ala/PEN DRIVE".to_owned())));
        assert!(usb
            .rows
            .iter()
            .any(|row| row.action == Action::RemoveUsbKey("0123456789abcdef".to_owned())));
        let legacy = usb
            .rows
            .iter()
            .find(|row| row.title == "STARY")
            .expect("wiersz starego klucza");
        assert!(legacy
            .subtitle
            .as_deref()
            .is_some_and(|subtitle| subtitle.contains(&tr("Legacy format — recreate the key"))));
        // Opis szyfrowania i zgody administratora należy do panelu Info, nie treści.
        assert!(usb.rows.iter().all(
            |row| row.title != tr("Encrypted key") && row.title != tr("Administrator approval")
        ));
        let info = info_groups(&app);
        let usb_info = info
            .iter()
            .find(|group| group.title == tr("USB unlock key"))
            .expect("informacje o kluczu USB");
        assert!(usb_info
            .rows
            .iter()
            .any(|row| row.title == tr("Encrypted key")));
        assert!(usb_info
            .rows
            .iter()
            .any(|row| row.title == tr("Administrator approval")));
    }

    #[test]
    fn users_page_offers_profile_picture() {
        use libluna_core::accounts::UserAccount;

        let mut app = SettingsApp::new(&libluna_core::ThemeSettings::load());
        app.page = Page::Users;
        app.user = "ala".to_owned();
        app.avatar = None;
        app.accounts = vec![UserAccount {
            login: "ala".to_owned(),
            full_name: "Ala Kowalska".to_owned(),
            uid: 1000,
            gid: 1000,
            home: "/home/ala".to_owned(),
            shell: "/bin/bash".to_owned(),
            admin: false,
            current: true,
        }];
        let page_groups = groups(&app);
        let profile = page_groups
            .iter()
            .find(|group| group.title == tr("Profile picture"))
            .expect("grupa zdjęcia profilowego");
        assert_eq!(profile.rows[0].action, Action::OpenAvatarPicker);
        assert!(matches!(
            &profile.rows[0].control,
            Control::Avatar {
                image: None,
                initials,
            } if initials == "AK"
        ));
        assert!(!profile
            .rows
            .iter()
            .any(|row| row.action == Action::RemoveAvatar));

        app.avatar = Some(Arc::new(ImageData::new(2, 2, vec![200; 2 * 2 * 4])));
        let page_groups = groups(&app);
        let profile = page_groups
            .iter()
            .find(|group| group.title == tr("Profile picture"))
            .expect("grupa zdjęcia profilowego");
        assert!(matches!(
            &profile.rows[0].control,
            Control::Avatar { image: Some(_), .. }
        ));
        assert!(profile
            .rows
            .iter()
            .any(|row| row.action == Action::RemoveAvatar));
    }

    #[test]
    fn appearance_page_offers_window_decoration_style() {
        let app = app_with(Page::Appearance);
        let page_groups = groups(&app);
        let windows = page_groups
            .iter()
            .find(|group| group.title == tr("Windows"))
            .expect("grupa Windows");
        match &windows.rows[0].control {
            Control::Select { .. } => {
                assert_eq!(
                    windows.rows[0].action,
                    Action::OpenPicker(PickerKind::Decorations)
                );
            }
            other => panic!("oczekiwano wyboru, jest {other:?}"),
        }
    }

    #[test]
    fn equalizer_sliders_map_decibels() {
        assert_eq!(SliderKind::eq_db(0), -12);
        assert_eq!(SliderKind::eq_db(50), 0);
        assert_eq!(SliderKind::eq_db(100), 12);
        for db in [-12.0f32, -6.0, 0.0, 5.0, 12.0] {
            let pos = SliderKind::eq_position(db);
            assert!((pos - ((db + 12.0) / 24.0) as f64).abs() < 1e-9);
        }
    }

    #[test]
    fn sound_page_lists_devices_and_equalizer() {
        use luna::equalizer::{AudioStatus, Device};

        let mut app = SettingsApp::new(&libluna_core::ThemeSettings::load());
        app.page = Page::Sound;
        app.audio = AudioStatus {
            sinks: vec![
                Device {
                    id: 46,
                    description: "Głośniki".to_owned(),
                    is_default: false,
                },
                Device {
                    id: 57,
                    description: "HDMI".to_owned(),
                    is_default: false,
                },
            ],
            sources: vec![Device {
                id: 35,
                description: "Mikrofon".to_owned(),
                is_default: true,
            }],
            eq_id: Some(73),
        };
        app.eq_available = true;
        app.eq = luna::equalizer::Equalizer::default();
        app.eq.enabled = true;
        app.eq.set_preset(Preset::Bass);
        app.eq_output_id = Some(46);

        let groups = groups(&app);
        let sound = groups
            .iter()
            .find(|group| group.title == tr("Sound"))
            .expect("grupa Sound");
        // Dwa sprzętowe wyjścia + suwak głośności + wyciszenie.
        assert_eq!(
            sound
                .rows
                .iter()
                .filter(|row| matches!(row.action, Action::SetSink(_)))
                .count(),
            2
        );
        // Aktywne jest wyjście, na które trafia dźwięk po korekcji (nie „domyślne” PipeWire).
        let marked: Vec<u32> = sound
            .rows
            .iter()
            .filter_map(|row| match (&row.control, &row.action) {
                (Control::Check(true), Action::SetSink(id)) => Some(*id),
                _ => None,
            })
            .collect();
        assert_eq!(marked, vec![46]);

        let eq = groups
            .iter()
            .find(|group| group.title == tr("Equalizer"))
            .expect("grupa Equalizer");
        assert!(eq
            .rows
            .iter()
            .any(|row| matches!(row.action, Action::ToggleEqualizer)));
        assert!(
            eq.rows.iter().any(|row| matches!(
                row.control,
                Control::Equalizer { bands, .. } if bands.len() == 10
            )),
            "korektor ma panel z 10 pasmami"
        );
        assert!(eq.rows.iter().any(|row| matches!(
            row.control,
            Control::Slider {
                kind: SliderKind::EqPreamp,
                ..
            }
        )));
        assert!(eq
            .rows
            .iter()
            .any(|row| matches!(row.control, Control::Segmented { ref options, .. } if options.iter().any(|o| *o == tr("Bass")))));
        assert!(eq.rows.iter().any(|row| row.action == Action::SaveEqPreset));
    }

    #[test]
    fn input_page_has_no_duplicate_shortcuts_link() {
        // Skróty klawiszowe mają jedno wejście — przycisk w hero strony.
        let app = app_with(Page::Input);
        let groups = groups(&app);
        assert!(!groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .any(|row| row.action == Action::GoToPage(Page::Shortcuts)));
    }

    #[test]
    fn sound_page_lists_saved_custom_presets() {
        let mut app = app_with(Page::Sound);
        app.eq_available = true;
        app.eq = luna::equalizer::Equalizer::default();
        app.eq.enabled = true;
        app.eq.set_band(0, 5.0);
        assert!(app.eq.save_custom_preset("Mój bas"));
        let groups = groups(&app);
        let eq = groups
            .iter()
            .find(|group| group.title == tr("Equalizer"))
            .expect("grupa Equalizer");
        let row = eq
            .rows
            .iter()
            .find(|row| row.title == "Mój bas")
            .expect("wiersz presetu");
        assert!(matches!(
            &row.control,
            Control::Buttons { actions, .. }
                if actions == &vec![
                    Action::ApplyEqPreset("Mój bas".to_owned()),
                    Action::DeleteEqPreset("Mój bas".to_owned()),
                ]
        ));
    }

    #[test]
    fn wallpaper_labels_keep_directory_context() {
        assert_eq!(
            wallpaper_label(Path::new("/usr/share/wallpapers/paganlinux/tlo.png")),
            "paganlinux/tlo.png"
        );
        assert_eq!(wallpaper_label(Path::new("tlo.png")), "tlo.png");
    }

    #[test]
    fn monitors_parse_card_prefix() {
        // Funkcja czyta prawdziwe /sys; testujemy tylko, że nie panikuje i zwraca
        // listę posortowaną po pozycji, bez duplikatów (na maszynie bez DRM pusta).
        let list = monitors();
        let mut names: Vec<_> = list.iter().map(|m| m.name.clone()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), list.len(), "zduplikowane złącza");
        assert!(list
            .windows(2)
            .all(|pair| (pair[0].x, &pair[0].name) <= (pair[1].x, &pair[1].name)));
        assert!(list
            .iter()
            .all(|monitor| monitor.connected && !monitor.name.is_empty()));
    }

    #[test]
    fn runtime_snapshot_wins_over_sysfs() {
        fn monitor(name: &str) -> Monitor {
            Monitor {
                name: name.to_owned(),
                connected: true,
                enabled: true,
                width: 1920,
                height: 1080,
                refresh: 60,
                x: 0,
                y: 0,
                modes: vec![OutputMode::new(1920, 1080, 60)],
            }
        }

        let mut sysfs_called = false;
        let merged = choose_monitors(vec![monitor("HDMI-A-1")], || {
            sysfs_called = true;
            vec![monitor("DP-1")]
        });
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].name, "HDMI-A-1");
        assert!(
            !sysfs_called,
            "/sys nie powinien być czytany, gdy jest migawka"
        );

        let merged = choose_monitors(Vec::new(), || vec![monitor("DP-1")]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].name, "DP-1");
    }

    #[test]
    fn runtime_monitor_dirs_prefer_selene_marker_and_deduplicate() {
        let dirs = runtime_monitor_dirs_from(
            Some("/run/user/1000/nested".into()),
            Some("/run/user/1000".into()),
            Some(1000),
        );
        assert_eq!(
            dirs,
            vec![
                PathBuf::from("/run/user/1000/nested"),
                PathBuf::from("/run/user/1000")
            ],
            "SELENE_MARKER_DIR ma priorytet, /run/user/<uid> nie duplikuje XDG"
        );
        let fallback = runtime_monitor_dirs_from(None, None, Some(1000));
        assert_eq!(fallback, vec![PathBuf::from("/run/user/1000")]);
        assert!(runtime_monitor_dirs_from(Some(String::new().into()), None, None).is_empty());
    }

    #[test]
    fn runtime_outputs_snapshot_parses_layout_and_modes() {
        let text = "# luna-monitors\n\
            eDP-1|1920|1080|60|0|0|1|1920x1080@60,1920x1080@48,1280x720@60\n\
            HDMI-A-1|2560|1440|144|1920|0|1|2560x1440@144,1920x1080@120\n";
        let list = parse_runtime_outputs(text);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "eDP-1");
        assert_eq!(
            list[0].current_mode(),
            Some(OutputMode::new(1920, 1080, 60))
        );
        assert_eq!(list[0].modes.len(), 3);
        assert_eq!(list[1].x, 1920);
        assert_eq!(list[1].refresh, 144);
        assert_eq!(
            list[1].modes.first(),
            Some(&OutputMode::new(2560, 1440, 144))
        );
    }

    #[test]
    fn monitor_lists_resolutions_and_refresh_rates() {
        let monitor = Monitor {
            name: "eDP-1".to_owned(),
            connected: true,
            enabled: true,
            width: 1920,
            height: 1080,
            refresh: 60,
            x: 0,
            y: 0,
            modes: vec![
                OutputMode::new(1920, 1080, 60),
                OutputMode::new(1920, 1080, 144),
                OutputMode::new(1280, 720, 60),
            ],
        };
        assert_eq!(monitor.resolutions(), vec![(1920, 1080), (1280, 720)]);
        assert_eq!(monitor.refresh_rates((1920, 1080)), vec![144, 60]);
        assert_eq!(monitor.refresh_rates((1280, 720)), vec![60]);
    }

    #[test]
    fn displays_page_marks_and_sets_primary_monitor() {
        fn monitor(name: &str, x: i32) -> Monitor {
            Monitor {
                name: name.to_owned(),
                connected: true,
                enabled: true,
                width: 1920,
                height: 1080,
                refresh: 60,
                x,
                y: 0,
                modes: vec![OutputMode::new(1920, 1080, 60)],
            }
        }
        let mut app = app_with(Page::Displays);
        app.monitors = vec![monitor("DP-1", 0), monitor("HDMI-A-1", 1920)];
        app.displays.set_primary(Some("HDMI-A-1"));
        app.selected_monitor = 0;

        let page_groups = groups(&app);
        let monitors = page_groups
            .iter()
            .find(|group| group.title == tr("Monitors"))
            .expect("monitors group");
        // Lista oznacza główny ekran w podtytule.
        assert!(monitors.rows.iter().any(|row| {
            row.title == "HDMI-A-1"
                && row
                    .subtitle
                    .as_deref()
                    .is_some_and(|sub| sub.starts_with(&tr("Primary")))
        }));
        // Wybrany inny ekran można ustawić jako główny.
        assert!(monitors.rows.iter().any(|row| {
            row.title == tr("Primary monitor")
                && row.action == Action::SetPrimaryMonitor(0)
                && matches!(row.control, Control::Button { .. })
        }));

        // Gdy zaznaczony jest już główny, pokazujemy wartość bez akcji.
        app.selected_monitor = 1;
        let page_groups = groups(&app);
        let monitors = page_groups
            .iter()
            .find(|group| group.title == tr("Monitors"))
            .expect("monitors group");
        assert!(monitors.rows.iter().any(|row| {
            row.title == tr("Primary monitor")
                && row.action == Action::None
                && matches!(&row.control, Control::Value(value) if *value == tr("Primary"))
        }));
    }

    #[test]
    fn displays_page_shows_a_graphical_layout() {
        let mut app = SettingsApp::new(&libluna_core::ThemeSettings::load());
        app.page = Page::Displays;
        app.monitors = vec![
            Monitor {
                name: "eDP-1".to_owned(),
                connected: true,
                enabled: true,
                width: 1920,
                height: 1080,
                refresh: 60,
                x: 0,
                y: 0,
                modes: vec![OutputMode::new(1920, 1080, 60)],
            },
            Monitor {
                name: "HDMI-A-1".to_owned(),
                connected: true,
                enabled: true,
                width: 2560,
                height: 1440,
                refresh: 144,
                x: 1920,
                y: 0,
                modes: vec![
                    OutputMode::new(2560, 1440, 144),
                    OutputMode::new(2560, 1440, 60),
                ],
            },
        ];
        app.displays
            .set_mode("HDMI-A-1", Some(OutputMode::new(2560, 1440, 144)));
        app.selected_monitor = 1;

        let groups = groups(&app);
        let mode = groups
            .iter()
            .find(|group| group.title == tr("Mode"))
            .expect("mode group");
        assert!(mode
            .rows
            .iter()
            .any(|row| matches!(row.action, Action::OpenPicker(PickerKind::Resolution))));
        assert!(mode
            .rows
            .iter()
            .any(|row| matches!(row.action, Action::OpenPicker(PickerKind::Refresh))));

        let color = groups
            .iter()
            .find(|group| group.title == tr("Color"))
            .expect("color group");
        assert!(matches!(
            color.rows[0].control,
            Control::Slider {
                kind: SliderKind::NightLight,
                ..
            }
        ));
    }

    #[test]
    fn network_page_lists_wired_ipv4_and_saved_networks() {
        use luna::network::{Device, DeviceKind, DeviceState, Ipv4Method, KnownWifi, WiredConfig};

        let mut app = SettingsApp::new(&libluna_core::ThemeSettings::load());
        app.page = Page::Network;
        app.network.devices = vec![Device {
            path: "/dev/2".to_owned(),
            interface: "enp9s0".to_owned(),
            kind: DeviceKind::Ethernet,
            state: DeviceState::Activated,
            driver: "r8169".to_owned(),
            hw_address: "aa:bb".to_owned(),
            connection: Some("Wired connection".to_owned()),
            ip4: Some("192.168.1.20/24".to_owned()),
            wired: Some(WiredConfig {
                method: Ipv4Method::Manual,
                address: "192.168.1.20/24".to_owned(),
                gateway: "192.168.1.1".to_owned(),
                dns: vec!["1.1.1.1".to_owned()],
                ..WiredConfig::default()
            }),
            metered: true,
        }];
        app.network.known_wifi = vec![KnownWifi {
            ssid: "Pracownia".to_owned(),
            profile: "/settings/1".to_owned(),
            autoconnect: false,
        }];

        let groups = groups(&app);
        let wired = groups
            .iter()
            .find(|group| group.title == tr("Wired"))
            .expect("wired group");
        assert!(wired.rows.iter().any(|row| {
            row.title == tr("IPv4 configuration")
                && matches!(row.action, Action::OpenWiredEditor(_))
        }));
        assert!(wired.rows.iter().any(|row| row.title == tr("DNS")));
        assert!(wired
            .rows
            .iter()
            .any(|row| row.title == tr("Metered connection")));

        let saved = groups
            .iter()
            .find(|group| group.title == tr("Saved networks"))
            .expect("saved group");
        assert_eq!(saved.rows.len(), 1);
        assert_eq!(saved.rows[0].title, "Pracownia");
        assert!(matches!(
            saved.rows[0].action,
            Action::ForgetProfile(ref profile) if profile == "/settings/1"
        ));
    }

    #[test]
    fn technical_groups_are_split_for_the_info_sheet() {
        let mut app = SettingsApp::new(&libluna_core::ThemeSettings::load());
        for page in Page::ALL {
            app.page = page;
            let all = groups(&app);
            let content = content_groups(&app);
            let info = info_groups(&app);
            assert_eq!(content.len() + info.len(), all.len(), "{page:?}");
            assert!(content.iter().all(|group| !group.info), "{page:?}");
            assert!(info.iter().all(|group| group.info), "{page:?}");
        }
    }

    #[test]
    fn global_search_finds_rows_across_pages() {
        let app = app_with(Page::General);
        let hits = search_hits(&app, &tr("System theme"));
        assert!(hits.iter().any(|hit| hit.page == Page::Appearance));
        assert!(search_hits(&app, "zzz-nie-ma").is_empty());
    }

    #[test]
    fn global_search_results_navigate_to_the_page() {
        let mut app = app_with(Page::General);
        app.nav_query.set_text(&tr("System theme"));
        app.search_results = search_groups(&app);
        let groups = display_groups(&app);
        let action = groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .map(|row| row.action.clone())
            .find(|action| matches!(action, Action::SearchResult { .. }));
        assert_eq!(
            action,
            Some(Action::SearchResult {
                page: Page::Appearance,
                info: false,
            })
        );
    }

    #[test]
    fn search_folds_polish_diacritics() {
        assert_eq!(fold("Dźwięk i Łączność"), "dzwiek i lacznosc");
    }

    #[test]
    fn desktop_page_offers_panel_position_and_look() {
        let app = app_with(Page::General);
        let groups = groups(&app);
        let titles = row_titles(&groups);
        assert!(titles.iter().any(|title| title == &tr("Position")));
        assert!(titles.iter().any(|title| title == &tr("Panel look")));

        // Panel ma nowoczesne karty graficzne z kompletnymi akcjami.
        let mut positions = 0;
        let mut looks = 0;
        let mut trays = 0;
        for group in &groups {
            for row in &group.rows {
                match &row.control {
                    Control::PanelPosition { actions, .. } => {
                        positions += actions
                            .iter()
                            .filter(|action| matches!(action, Action::SetPanelPosition(_)))
                            .count();
                    }
                    Control::PanelLook { actions, .. } => {
                        looks += actions
                            .iter()
                            .filter(|action| matches!(action, Action::SetPanelLook(_)))
                            .count();
                    }
                    Control::Segmented { actions, .. } => {
                        trays += actions
                            .iter()
                            .filter(|action| matches!(action, Action::SetTrayStyle(_)))
                            .count();
                    }
                    _ => {}
                }
            }
        }
        assert_eq!(positions, PanelPosition::ALL.len());
        assert_eq!(looks, PanelLook::ALL.len());
        assert_eq!(trays, TrayStyle::ALL.len());

        // Obie opcje wyglądu muszą być dostępne — pływający pasek nie jest
        // już ukryty za obietnicą przyszłej wersji.
        let hint = groups
            .iter()
            .flat_map(|group| &group.rows)
            .find(|row| row.title == tr("Panel look"))
            .and_then(|row| row.subtitle.as_deref())
            .unwrap_or_default();
        assert!(!hint.contains("macOS"), "{hint}");
        let options = groups
            .iter()
            .flat_map(|group| &group.rows)
            .find_map(|row| match &row.control {
                Control::PanelLook { options, .. } if row.title == tr("Panel look") => {
                    Some(options.clone())
                }
                _ => None,
            })
            .expect("graphical panel look");
        assert_eq!(options.len(), PanelLook::ALL.len());
        assert!(options.contains(&tr("Floating")));
    }

    #[test]
    fn desktop_page_has_live_preview_and_quick_wallpaper_gallery() {
        let mut app = app_with(Page::General);
        app.wallpapers = vec![PathBuf::from("/usr/share/wallpapers/a.png")];
        let groups = groups(&app);
        let rows: Vec<&Row> = groups.iter().flat_map(|group| &group.rows).collect();
        // Na karcie pulpitu wystarcza jeden przycisk „Przeglądaj…” (systemowy portal).
        assert!(rows.iter().any(|row| matches!(
            &row.control,
            Control::Button { label, .. } if label == &tr("Browse…")
        ) && row.action == Action::BrowseDesktopWallpaper));
        let tiles = rows
            .iter()
            .find_map(|row| match &row.control {
                Control::WallpaperGallery { tiles } => Some(tiles),
                _ => None,
            })
            .expect("wallpaper gallery");
        assert!(!tiles.is_empty());
        assert!(tiles.iter().any(|tile| tile.path.is_none()));
        assert!(tiles
            .iter()
            .any(|tile| matches!(tile.action, Action::SetDesktopWallpaperPath(_))));
    }

    #[test]
    fn appearance_page_offers_font_choice_and_install() {
        let app = app_with(Page::Appearance);
        let groups = groups(&app);
        let titles = row_titles(&groups);
        assert!(titles.iter().any(|title| title == &tr("Interface font")));
        assert!(titles.iter().any(|title| title == &tr("Install from disk")));

        let actions: Vec<&Action> = groups
            .iter()
            .flat_map(|group| &group.rows)
            .map(|row| &row.action)
            .collect();
        assert!(actions.contains(&&Action::OpenPicker(PickerKind::Font)));
        assert!(actions.contains(&&Action::OpenPicker(PickerKind::FontFile)));
    }

    #[test]
    fn font_picker_lists_system_default_and_families() {
        let mut app = app_with(Page::Appearance);
        app.font_families = vec![libluna_core::fonts::FontFamily {
            name: "Test Sans".to_owned(),
            regular: PathBuf::from("/tmp/TestSans-Regular.ttf"),
            bold: None,
        }];
        let items = app.picker_items(PickerKind::Font);
        assert_eq!(items[0].label, tr("System default"));
        assert_eq!(items[0].value, "");
        assert_eq!(items[1].label, "Test Sans");
        assert_eq!(items[1].value, "/tmp/TestSans-Regular.ttf");
    }

    #[test]
    fn font_file_picker_lists_only_fonts_and_folders() {
        let dir = std::env::temp_dir().join(format!("luna-fonts-picker-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("Example.ttf"), b"x").unwrap();
        std::fs::write(dir.join("photo.png"), b"x").unwrap();

        let mut app = app_with(Page::Appearance);
        app.font_dir = dir.clone();
        app.font_entries = libluna_core::fonts::scan_dir(&dir);
        let items = app.picker_items(PickerKind::FontFile);
        assert!(items.iter().any(|item| item.label == "sub/"));
        assert!(items.iter().any(|item| item.label == "Example.ttf"));
        assert!(!items.iter().any(|item| item.label == "photo.png"));
        assert!(items
            .iter()
            .all(|item| item.value.starts_with("dir:") || item.value.starts_with("file:")));

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn updates_page_shows_daemon_state_and_actions() {
        let mut app = app_with(Page::Updates);
        app.updates = Some(luna_store::updater::UpdateState {
            checked_at: 1,
            total: 1,
            sources: vec![luna_store::updater::UpdateSource {
                id: "arch".to_owned(),
                name: "Arch".to_owned(),
                updates: vec![("bash".to_owned(), "5.3".to_owned())],
                warning: None,
                error: None,
            }],
            errors: Vec::new(),
        });
        let groups = groups_for(&app, Page::Updates);
        let rows: Vec<&Row> = groups.iter().flat_map(|group| group.rows.iter()).collect();
        assert!(rows
            .iter()
            .any(|row| row.title == "bash"
                && matches!(&row.control, Control::Value(v) if v == "5.3")));
        assert!(rows.iter().any(|row| row.action == Action::CheckUpdates));
        assert!(rows
            .iter()
            .any(|row| row.action == Action::OpenStoreUpdates));
    }

    #[test]
    fn plugins_page_renders_settings_controls() {
        let mut app = app_with(Page::Plugins);
        app.plugins = vec![InstalledPlugin {
            id: "weather".to_owned(),
            name: "Pogoda".to_owned(),
            version: "1.0.0".to_owned(),
            author: "Luna".to_owned(),
            description: "Bieżąca pogoda".to_owned(),
            license: Some("GPL-3.0-or-later".to_owned()),
            placements: vec![PluginPlacement::Desktop, PluginPlacement::PopupSettings],
            pseudo_app: true,
            style: WidgetStyle {
                accent: "#abcdef".to_owned(),
                compact: true,
                ..WidgetStyle::default()
            },
            settings: vec![
                PluginSettingField {
                    key: "city".to_owned(),
                    kind: "text".to_owned(),
                    label: "Miasto".to_owned(),
                    description: Some("Nazwa pod temperaturą".to_owned()),
                    value: PluginSettingValue::Text("Warszawa".to_owned()),
                    options: Vec::new(),
                    min: None,
                    max: None,
                    unit: None,
                },
                PluginSettingField {
                    key: "units".to_owned(),
                    kind: "select".to_owned(),
                    label: "Jednostki".to_owned(),
                    description: None,
                    value: PluginSettingValue::Select("metric".to_owned()),
                    options: vec![
                        ("metric".to_owned(), "Metryczne".to_owned()),
                        ("imperial".to_owned(), "Imperialne".to_owned()),
                    ],
                    min: None,
                    max: None,
                    unit: None,
                },
                PluginSettingField {
                    key: "show_wind".to_owned(),
                    kind: "bool".to_owned(),
                    label: "Pokaż wiatr".to_owned(),
                    description: None,
                    value: PluginSettingValue::Bool(true),
                    options: Vec::new(),
                    min: None,
                    max: None,
                    unit: None,
                },
            ],
        }];
        app.plugin_prefs = libluna_plugins::PluginPrefs::default();
        app.plugin_prefs.set_placement(
            "weather",
            PluginPlacement::PopupSettings,
            &[PluginPlacement::Desktop, PluginPlacement::PopupSettings],
            false,
        );
        // Lista wtyczek: nazwa + ikona ustawień otwierająca podstronę.
        let list = content_groups(&app);
        assert_eq!(list.len(), 1);
        assert!(list[0].rows.iter().any(|row|
            row.title == "Pogoda"
                && matches!(row.control, Control::IconButton(IconName::Settings))
                && matches!(&row.action, Action::OpenPluginSettings { plugin_id } if plugin_id == "weather")));

        // Kliknięcie ikony otwiera osobną kartę z ustawieniami wtyczki.
        app.open_plugin_settings("weather");
        assert_eq!(app.plugin_detail.as_deref(), Some("weather"));
        assert!(app.can_go_back());
        let groups = content_groups(&app);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].title, "Pogoda");
        let rows = &groups[0].rows;
        assert!(rows.iter().any(|row| row.title == tr("Show plugin")
            && matches!(row.control, Control::Switch(true))
            && matches!(row.action, Action::SetPluginEnabled { enabled: false, .. })));
        assert!(rows
            .iter()
            .any(|row| row.title == tr("Desktop") && matches!(row.control, Control::Switch(true))));
        assert!(rows.iter().any(|row| row.title == tr("Settings popup")
            && matches!(row.control, Control::Switch(false))
            && matches!(&row.action, Action::SetPluginPlacement { placement, enabled: true, .. } if placement == "popup-settings")));
        assert!(rows.iter().any(|row| row.title == "Miasto"
            && matches!(&row.control, Control::Value(value) if value == "Warszawa")
            && matches!(row.action, Action::OpenPluginSettingEditor { .. })));
        assert!(rows.iter().any(
            |row| row.title == "Jednostki" && matches!(row.control, Control::Segmented { .. })
        ));
        assert!(rows.iter().any(|row| row.title == "Pokaż wiatr"
            && matches!(row.control, Control::Switch(true))
            && matches!(&row.action, Action::SetPluginSetting { value, .. } if value == "false")));

        assert_eq!(groups[1].title, format!("Pogoda · {}", tr("Widget style")));
        let style_rows = &groups[1].rows;
        // Domyślny styl dyktuje libLuna: akcent z motywu, karta pełna na pulpicie.
        assert!(style_rows
            .iter()
            .any(|row| row.title == tr("Accent colour override")
                && matches!(&row.control, Control::Value(value) if value == &tr("Theme default"))
                && matches!(row.action, Action::OpenPluginAccentEditor { .. })));
        assert!(style_rows.iter().any(|row|
            row.title == tr("Compact card")
                && matches!(row.control, Control::Switch(false))
                && matches!(&row.action, Action::SetPluginStyleOption { option, value: true, .. } if option == "compact")));
        assert!(style_rows.iter().any(
            |row| row.title == tr("Show title") && matches!(row.control, Control::Switch(true))
        ));

        // Powrót zamyka podstronę wtyczki i wraca do listy.
        app.on_action(Action::Back);
        assert!(app.plugin_detail.is_none());
        assert_eq!(app.page, Page::Plugins);
        assert!(!app.can_go_back());
    }

    #[test]
    fn plugins_page_without_plugins_shows_hint() {
        let mut app = app_with(Page::Plugins);
        app.plugins.clear();
        let groups = content_groups(&app);
        assert!(groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .any(|row| row.title == tr("No plugins installed")));
    }
}
