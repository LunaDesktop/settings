//! Rysowanie i obsługa wejścia centrum ustawień.
//!
//! Układ jest liczony w jednym miejscu ([`layout`]), więc trafienia klawiszy/myszy
//! i piksele na ekranie nie mogą się rozjechać. Kontrolki pochodzą z
//! `libluna-widgets` (`HeaderBar`, `NavList`, `PreferencesPage`, `Switch`, `Slider`…).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use libluna_core::style::{weight, Appearance};
use libluna_core::{
    ButtonState, Color, DecorationsStyle, Event, IconTheme, Insets, Point, PointerButton, Rect,
    Size, Theme,
};
use libluna_render::wallpaper::decode_png;
use libluna_render::{ImageData, Scene, TextLayout};
use libluna_widgets::{
    arc_points, clipboard_command, edge_scrollbar_viewport, frosted_bg,
    hero_layout as status_hero_layout, hover_fill, paint_frosted_panel, paint_glass_backdrop,
    paint_hero_chip, paint_hero_disc, paint_hero_info, paint_hero_visual_card, paint_icon,
    paint_icon_themed, paint_soft_glow, scrollbar_hover_at, ui_scale, ActionRow, AppearancePreview,
    AppearanceTile, Avatar, Button, ButtonVariant, CheckButton, ColorSwatches, ControlsSide, Entry,
    HeaderBar, HeroLayout as StatusHeroLayout, IconButton, IconName, IconTile, IconTileStyle,
    PaintCtx, PreferencesGroup, PreferencesPage, ScrollDrag, Slider, Switch, TextClipboardCommand,
    Toolbar, ToolbarAction, ToolbarLayout, ToolbarState, ViewSwitcher, WindowControl,
};

use crate::app::{AccountField, AccountForm, AdminPurpose, SettingsApp, TextPasteTarget};
use crate::app::{WallpaperPicker, WallpaperTarget};
use crate::pages::{self, AccentTarget, Action, Control, Group, Page, RowLeading, SliderKind};
use luna::equalizer::{BANDS, BAND_LABELS, MAX_GAIN_DB};
use luna::notifications::Placement;

/// Wysokość zwykłego wiersza ustawień (spójna dla rysowania i trafień).
pub const ROW_H: f64 = 66.0;

/// Wiersze rosną razem z tekstem (dostępność: większa skala bez nachodzenia).
fn row_height(theme: &Theme) -> f64 {
    (ROW_H * ui_scale(theme)).round()
}

/// Height of a row depends on its control (appearance cards and previews are taller).
fn row_height_for(row: &pages::Row, theme: &Theme) -> f64 {
    let base = match &row.control {
        Control::ThemeCards { .. } => 160.0,
        Control::ThemePreview { .. } => 90.0,
        Control::WallpaperGallery { .. } => 128.0,
        Control::PanelPosition { .. } => 136.0,
        Control::PanelLook { .. } => 132.0,
        Control::Equalizer { .. } => 236.0,
        _ => ROW_H,
    };
    (base * ui_scale(theme)).round()
}

/// Per-group, per-row heights used by both painting and hit-testing.
fn row_heights(groups: &[Group], theme: &Theme) -> Vec<Vec<f64>> {
    groups
        .iter()
        .map(|group| {
            group
                .rows
                .iter()
                .map(|row| row_height_for(row, theme))
                .collect()
        })
        .collect()
}

/// Szerokość sidebara.
const SIDEBAR_W: f64 = 272.0;

/// Wysokość pola wyszukiwania i wiersza konta w sidebarze.
const SEARCH_H: f64 = 38.0;
const ACCOUNT_H: f64 = 48.0;

/// Wspólny pasek okna Ustawień — standardowe kontrolki okna z libLuny.
fn settings_header_bar() -> HeaderBar {
    HeaderBar::new().controls(ControlsSide::Right)
}

/// Miniatury tapet (dekodowane raz, przycięte do 16:9).
static THUMBS: OnceLock<Mutex<HashMap<PathBuf, Option<Arc<ImageData>>>>> = OnceLock::new();

fn wallpaper_thumbnail(path: &Path) -> Option<Arc<ImageData>> {
    let cache = THUMBS.get_or_init(Default::default);
    if let Ok(cache) = cache.lock() {
        if let Some(hit) = cache.get(path) {
            return hit.clone();
        }
    }
    let image = std::fs::read(path)
        .ok()
        .and_then(|bytes| decode_png(&bytes))
        .map(|image| Arc::new(cover_thumbnail(&image, 384, 216)));
    if let Ok(mut cache) = cache.lock() {
        cache.insert(path.to_path_buf(), image.clone());
    }
    image
}

/// Skaluje i przycina obraz „cover” do `width × height` (najbliższy sąsiad).
fn cover_thumbnail(image: &ImageData, width: u32, height: u32) -> ImageData {
    let mut out = vec![0u8; (width * height * 4) as usize];
    if image.width == 0 || image.height == 0 {
        return ImageData::new(width, height, out);
    }
    let scale = (width as f64 / image.width as f64).max(height as f64 / image.height as f64);
    let src_w = width as f64 / scale;
    let src_h = height as f64 / scale;
    let off_x = (image.width as f64 - src_w) / 2.0;
    let off_y = (image.height as f64 - src_h) / 2.0;
    for y in 0..height {
        for x in 0..width {
            let sx = (off_x + (x as f64 + 0.5) / scale).clamp(0.0, image.width as f64 - 1.0) as u32;
            let sy =
                (off_y + (y as f64 + 0.5) / scale).clamp(0.0, image.height as f64 - 1.0) as u32;
            let src = ((sy * image.width + sx) * 4) as usize;
            let dst = ((y * width + x) * 4) as usize;
            out[dst..dst + 4].copy_from_slice(&image.rgba[src..src + 4]);
        }
    }
    ImageData::new(width, height, out)
}

fn paint_wallpaper_control(
    ctx: &mut PaintCtx,
    control: Rect,
    path: &Path,
    selected: bool,
    theme: &Theme,
) {
    ctx.scene
        .fill_rounded_rect(control, theme.radius.small, theme.colors.shade);
    if let Some(image) = wallpaper_thumbnail(path) {
        ctx.scene.image(control, image);
    }
    ctx.scene.stroke_rounded_rect(
        control,
        theme.radius.small,
        if selected { 2.0 } else { 1.0 },
        if selected {
            theme.colors.accent
        } else {
            theme.colors.border
        },
    );
    if selected {
        let badge = Rect::from_xywh(control.right() - 20.0, control.y() + 4.0, 16.0, 16.0);
        ctx.scene
            .fill_rounded_rect(badge, badge.width() / 2.0, theme.colors.accent);
        paint_icon_themed(
            ctx,
            IconName::Check,
            Rect::from_xywh(badge.x() + 3.0, badge.y() + 3.0, 10.0, 10.0),
            theme.colors.accent_fg,
            IconTheme::Monochrome,
        );
    }
}

/// Okrągłe zdjęcie profilowe (albo inicjały).
fn paint_avatar_control(
    ctx: &mut PaintCtx,
    rect: Rect,
    image: Option<&Arc<ImageData>>,
    initials: &str,
    theme: &Theme,
) {
    let radius = rect.width().min(rect.height()) / 2.0;
    match image {
        Some(image) => {
            ctx.scene
                .fill_circle(rect.center(), radius, theme.colors.shade);
            ctx.scene.push_clip_rounded(rect, radius);
            let iw = image.width.max(1) as f64;
            let ih = image.height.max(1) as f64;
            let scale = (rect.width() / iw).max(rect.height() / ih);
            let (w, h) = (iw * scale, ih * scale);
            let dest = Rect::from_xywh(rect.center().x - w / 2.0, rect.center().y - h / 2.0, w, h);
            ctx.scene.image(dest, image.clone());
            ctx.scene.pop_clip();
            ctx.scene
                .stroke_rounded_rect(rect, radius, 1.0, theme.colors.border);
        }
        None => Avatar::new(initials).paint(ctx, rect),
    }
}

/// Wysokość grafiki układu monitorów na stronie „Ekrany”.
const DISPLAYS_HERO_H: f64 = 212.0;

/// Wysokość podglądu pulpitu na stronie „Pulpit i panel”.
const DESKTOP_HERO_H: f64 = 204.0;

/// Wysokość kart statusu na stronach Dźwięk, Sieć, Bluetooth i Wejście.
const SOUND_HERO_H: f64 = 196.0;
const NETWORK_HERO_H: f64 = 196.0;
const BLUETOOTH_HERO_H: f64 = 196.0;
const INPUT_HERO_H: f64 = 196.0;
const WORKSPACES_HERO_H: f64 = 196.0;
const LOGIN_HERO_H: f64 = 212.0;
const LOCK_HERO_H: f64 = 212.0;
const DEFAULT_APPS_HERO_H: f64 = 196.0;
const SHORTCUTS_HERO_H: f64 = 196.0;
const USERS_HERO_H: f64 = 196.0;
const STORAGE_HERO_H: f64 = 196.0;
const NOTIFICATIONS_HERO_H: f64 = 196.0;
const SECURITY_HERO_H: f64 = 196.0;
const LANGUAGE_HERO_H: f64 = 196.0;
const ACCESSIBILITY_HERO_H: f64 = 196.0;
const POWER_HERO_H: f64 = 196.0;
const PRINTERS_HERO_H: f64 = 196.0;
const SYSTEM_HERO_H: f64 = 196.0;
const ABOUT_HERO_H: f64 = 188.0;

fn hero_rect(viewport: Rect, height: f64, fraction: f64) -> Rect {
    Rect::from_xywh(
        viewport.x(),
        viewport.y(),
        viewport.width(),
        height.min(viewport.height() * fraction),
    )
}

/// Obszar grafiki układu (tylko strona Ekrany z wykrytymi monitorami).
fn displays_hero_rect(app: &SettingsApp, viewport: Rect) -> Option<Rect> {
    (app.page == Page::Displays
        && !app.monitors.is_empty()
        && app.nav_query.text().trim().is_empty())
    .then(|| hero_rect(viewport, DISPLAYS_HERO_H, 0.46))
}

/// Obszar podglądu pulpitu (tylko strona „Pulpit i panel”, bez wyszukiwania).
fn desktop_hero_rect(app: &SettingsApp, viewport: Rect) -> Option<Rect> {
    (app.page == Page::General && app.nav_query.text().trim().is_empty())
        .then(|| hero_rect(viewport, DESKTOP_HERO_H, 0.42))
}

fn status_hero_rect(app: &SettingsApp, viewport: Rect, page: Page, height: f64) -> Option<Rect> {
    (app.page == page && app.nav_query.text().trim().is_empty())
        .then(|| hero_rect(viewport, height, 0.44))
}

fn sound_hero_rect(app: &SettingsApp, viewport: Rect) -> Option<Rect> {
    status_hero_rect(app, viewport, Page::Sound, SOUND_HERO_H)
}

fn network_hero_rect(app: &SettingsApp, viewport: Rect) -> Option<Rect> {
    status_hero_rect(app, viewport, Page::Network, NETWORK_HERO_H)
}

fn bluetooth_hero_rect(app: &SettingsApp, viewport: Rect) -> Option<Rect> {
    status_hero_rect(app, viewport, Page::Bluetooth, BLUETOOTH_HERO_H)
}

fn input_hero_rect(app: &SettingsApp, viewport: Rect) -> Option<Rect> {
    status_hero_rect(app, viewport, Page::Input, INPUT_HERO_H)
}

fn workspaces_hero_rect(app: &SettingsApp, viewport: Rect) -> Option<Rect> {
    status_hero_rect(app, viewport, Page::Workspaces, WORKSPACES_HERO_H)
}

fn login_hero_rect(app: &SettingsApp, viewport: Rect) -> Option<Rect> {
    status_hero_rect(app, viewport, Page::Login, LOGIN_HERO_H)
}

fn lock_hero_rect(app: &SettingsApp, viewport: Rect) -> Option<Rect> {
    status_hero_rect(app, viewport, Page::LockScreen, LOCK_HERO_H)
}

fn default_apps_hero_rect(app: &SettingsApp, viewport: Rect) -> Option<Rect> {
    status_hero_rect(app, viewport, Page::DefaultApps, DEFAULT_APPS_HERO_H)
}

fn shortcuts_hero_rect(app: &SettingsApp, viewport: Rect) -> Option<Rect> {
    status_hero_rect(app, viewport, Page::Shortcuts, SHORTCUTS_HERO_H)
}

fn users_hero_rect(app: &SettingsApp, viewport: Rect) -> Option<Rect> {
    status_hero_rect(app, viewport, Page::Users, USERS_HERO_H)
}

fn storage_hero_rect(app: &SettingsApp, viewport: Rect) -> Option<Rect> {
    status_hero_rect(app, viewport, Page::Storage, STORAGE_HERO_H)
}

fn notifications_hero_rect(app: &SettingsApp, viewport: Rect) -> Option<Rect> {
    status_hero_rect(app, viewport, Page::Notifications, NOTIFICATIONS_HERO_H)
}

fn security_hero_rect(app: &SettingsApp, viewport: Rect) -> Option<Rect> {
    status_hero_rect(app, viewport, Page::Security, SECURITY_HERO_H)
}

fn language_hero_rect(app: &SettingsApp, viewport: Rect) -> Option<Rect> {
    status_hero_rect(app, viewport, Page::Language, LANGUAGE_HERO_H)
}

fn accessibility_hero_rect(app: &SettingsApp, viewport: Rect) -> Option<Rect> {
    status_hero_rect(app, viewport, Page::Accessibility, ACCESSIBILITY_HERO_H)
}

fn power_hero_rect(app: &SettingsApp, viewport: Rect) -> Option<Rect> {
    status_hero_rect(app, viewport, Page::Power, POWER_HERO_H)
}

fn printers_hero_rect(app: &SettingsApp, viewport: Rect) -> Option<Rect> {
    status_hero_rect(app, viewport, Page::Printers, PRINTERS_HERO_H)
}

fn system_hero_rect(app: &SettingsApp, viewport: Rect) -> Option<Rect> {
    status_hero_rect(app, viewport, Page::System, SYSTEM_HERO_H)
}

fn about_hero_rect(app: &SettingsApp, viewport: Rect) -> Option<Rect> {
    status_hero_rect(app, viewport, Page::About, ABOUT_HERO_H)
}

fn page_hero_rect(app: &SettingsApp, viewport: Rect) -> Option<Rect> {
    desktop_hero_rect(app, viewport)
        .or_else(|| displays_hero_rect(app, viewport))
        .or_else(|| sound_hero_rect(app, viewport))
        .or_else(|| network_hero_rect(app, viewport))
        .or_else(|| bluetooth_hero_rect(app, viewport))
        .or_else(|| input_hero_rect(app, viewport))
        .or_else(|| workspaces_hero_rect(app, viewport))
        .or_else(|| login_hero_rect(app, viewport))
        .or_else(|| lock_hero_rect(app, viewport))
        .or_else(|| default_apps_hero_rect(app, viewport))
        .or_else(|| shortcuts_hero_rect(app, viewport))
        .or_else(|| users_hero_rect(app, viewport))
        .or_else(|| storage_hero_rect(app, viewport))
        .or_else(|| notifications_hero_rect(app, viewport))
        .or_else(|| security_hero_rect(app, viewport))
        .or_else(|| language_hero_rect(app, viewport))
        .or_else(|| accessibility_hero_rect(app, viewport))
        .or_else(|| power_hero_rect(app, viewport))
        .or_else(|| printers_hero_rect(app, viewport))
        .or_else(|| system_hero_rect(app, viewport))
        .or_else(|| about_hero_rect(app, viewport))
}

/// Treść przewijana pod grafiką (hero zostaje na górze).
fn content_viewport(app: &SettingsApp, viewport: Rect) -> Rect {
    match page_hero_rect(app, viewport) {
        Some(hero) => Rect::from_xywh(
            viewport.x(),
            hero.bottom() + 12.0,
            viewport.width(),
            (viewport.height() - hero.height() - 12.0).max(80.0),
        ),
        None => viewport,
    }
}

fn monitor_tiles(app: &SettingsApp) -> Vec<pages::MonitorTile> {
    let selected = app
        .selected_monitor
        .min(app.monitors.len().saturating_sub(1));
    let primary = app.primary_monitor_index();
    app.monitors
        .iter()
        .enumerate()
        .map(|(index, monitor)| pages::MonitorTile {
            name: monitor.name.clone(),
            width: monitor.width.max(1),
            height: monitor.height.max(1),
            x: monitor.x,
            y: monitor.y,
            enabled: monitor.enabled,
            selected: index == selected,
            primary: primary == Some(index),
        })
        .collect()
}

/// Skala grafiki układu: piksele ekranu na jednostkę logiczną.
///
/// Liczona z aktualnych granic układu — używana przy chwytaniu monitora,
/// żeby przeciąganie odpowiadało ruchowi kursora mimo zmieniających się granic.
fn monitor_map_scale(control: Rect, tiles: &[pages::MonitorTile]) -> f64 {
    if tiles.is_empty() {
        return 1.0;
    }
    let min_x = tiles.iter().map(|tile| tile.x).min().unwrap_or(0);
    let min_y = tiles.iter().map(|tile| tile.y).min().unwrap_or(0);
    let max_x = tiles
        .iter()
        .map(|tile| tile.x + tile.width as i32)
        .max()
        .unwrap_or(1);
    let max_y = tiles
        .iter()
        .map(|tile| tile.y + tile.height as i32)
        .max()
        .unwrap_or(1);
    let bound_w = (max_x - min_x).max(1) as f64;
    let bound_h = (max_y - min_y).max(1) as f64;
    ((control.width() - 8.0) / bound_w)
        .min((control.height() - 8.0) / bound_h)
        .max(0.01)
}

/// Prostokąty monitorów na grafice układu — wspólne dla rysowania i trafień myszą.
fn monitor_tile_rects(control: Rect, tiles: &[pages::MonitorTile]) -> Vec<Rect> {
    if tiles.is_empty() {
        return Vec::new();
    }
    let min_x = tiles.iter().map(|tile| tile.x).min().unwrap_or(0);
    let min_y = tiles.iter().map(|tile| tile.y).min().unwrap_or(0);
    let max_x = tiles
        .iter()
        .map(|tile| tile.x + tile.width as i32)
        .max()
        .unwrap_or(1);
    let max_y = tiles
        .iter()
        .map(|tile| tile.y + tile.height as i32)
        .max()
        .unwrap_or(1);
    let bound_w = (max_x - min_x).max(1) as f64;
    let bound_h = (max_y - min_y).max(1) as f64;
    let pad = 4.0;
    let scale = ((control.width() - pad * 2.0) / bound_w)
        .min((control.height() - pad * 2.0) / bound_h)
        .max(0.01);
    let total_w = bound_w * scale;
    let total_h = bound_h * scale;
    let left = control.x() + (control.width() - total_w) / 2.0;
    let top = control.y() + (control.height() - total_h) / 2.0;
    tiles
        .iter()
        .map(|tile| {
            let x = left + (tile.x - min_x) as f64 * scale;
            let y = top + (tile.y - min_y) as f64 * scale;
            Rect::from_xywh(
                x,
                y,
                (tile.width.max(1) as f64 * scale).max(10.0),
                (tile.height.max(1) as f64 * scale).max(8.0),
            )
        })
        .collect()
}

/// Układ hero „Ekrany”: plansza z monitorami po lewej, informacja o wybranym ekranie po prawej.
struct DisplaysHeroLayout {
    canvas: Rect,
    info: Rect,
    primary: Option<Rect>,
}

fn displays_hero_layout(
    app: &SettingsApp,
    hero: Rect,
    theme: &Theme,
    text: &dyn TextLayout,
) -> DisplaysHeroLayout {
    let pad = 16.0;
    let inner = Rect::from_xywh(
        hero.x() + pad,
        hero.y() + pad,
        (hero.width() - 2.0 * pad).max(1.0),
        (hero.height() - 2.0 * pad).max(1.0),
    );
    let header_h = 24.0;
    let body = Rect::from_xywh(
        inner.x(),
        inner.y() + header_h,
        inner.width().max(1.0),
        (inner.height() - header_h).max(1.0),
    );
    let gap = 20.0;
    let info_w = if inner.width() >= 600.0 && body.height() >= 80.0 {
        (inner.width() * 0.31)
            .clamp(190.0, 300.0)
            .min((inner.width() - 280.0).max(0.0))
    } else {
        0.0
    };
    let show_info = info_w >= 170.0;
    let (canvas, info) = if show_info {
        let canvas_w = (body.width() - info_w - gap).max(120.0);
        (
            Rect::from_xywh(body.x(), body.y(), canvas_w, body.height()),
            Rect::from_xywh(
                body.x() + canvas_w + gap,
                body.y(),
                (body.right() - body.x() - canvas_w - gap).max(0.0),
                body.height(),
            ),
        )
    } else {
        (
            body,
            Rect::from_xywh(body.right(), body.y(), 0.0, body.height()),
        )
    };
    let selected = app
        .selected_monitor
        .min(app.monitors.len().saturating_sub(1));
    let selected_is_primary = app.primary_monitor_index() == Some(selected);
    let primary = (show_info && !app.monitors.is_empty() && !selected_is_primary).then(|| {
        let button_h = theme.metrics.button.height.clamp(28.0, 34.0);
        let width = Button::new(app.tr("Set as primary"))
            .width(text, theme)
            .min(info.width());
        Rect::from_xywh(info.x(), info.bottom() - button_h, width, button_h)
    });
    DisplaysHeroLayout {
        canvas,
        info,
        primary,
    }
}

/// Duża grafika układu monitorów w nowym stylu: kafelki ekranów + opis wybranego.
fn paint_displays_hero(app: &SettingsApp, ctx: &mut PaintCtx, hero: Rect) {
    let theme = *ctx.theme;
    let lay = displays_hero_layout(app, hero, &theme, ctx.text);
    paint_frosted_panel(ctx, hero, theme.radius.large);

    let caption = theme.typography.caption.size;
    let kicker = app.tr("Monitor layout");
    let kicker_w = ctx.measure(&kicker, caption, weight::BOLD);
    ctx.label_left(
        hero.x() + 16.0,
        hero.y() + 18.0,
        &kicker,
        caption,
        weight::BOLD,
        theme.colors.accent,
    );
    let hint = app.tr("Drag screens to change the arrangement");
    let hint_x = hero.x() + 16.0 + kicker_w + 8.0;
    if hint_x + 40.0 < hero.right() - 12.0 {
        ctx.label_left(
            hint_x,
            hero.y() + 18.0,
            &hint,
            caption,
            weight::NORMAL,
            theme.colors.dim_text,
        );
    }

    // Plansza układu — delikatne tło odcina ekrany od karty.
    ctx.scene.fill_rounded_rect(
        lay.canvas,
        theme.radius.medium,
        theme.colors.shade.scale_alpha(0.35),
    );
    ctx.scene.stroke_rounded_rect(
        lay.canvas,
        theme.radius.medium,
        1.0,
        theme.colors.border.scale_alpha(0.55),
    );

    let tiles = monitor_tiles(app);
    let dragged = app.monitor_drag.map(|drag| drag.index);
    for (index, (tile, rect)) in tiles
        .iter()
        .zip(monitor_tile_rects(lay.canvas, &tiles))
        .enumerate()
    {
        paint_monitor_tile(app, ctx, tile, rect, dragged == Some(index));
    }
    paint_displays_hero_info(app, ctx, &lay, &theme);
}

fn paint_monitor_tile(
    app: &SettingsApp,
    ctx: &mut PaintCtx,
    tile: &pages::MonitorTile,
    rect: Rect,
    dragged: bool,
) {
    let theme = *ctx.theme;
    let hovered = app.pointer.is_some_and(|p| rect.contains(p)) && !dragged;
    let radius = theme.radius.medium;
    let base = if hovered || dragged {
        theme.colors.shade.scale_alpha(1.8)
    } else {
        theme.colors.shade.scale_alpha(0.9)
    };
    ctx.scene.fill_rounded_rect(rect, radius, base);
    if tile.selected || dragged {
        ctx.scene.fill_rounded_rect(
            rect,
            radius,
            theme
                .colors
                .accent
                .scale_alpha(if dragged { 0.18 } else { 0.10 }),
        );
    }
    let (border, width) = if tile.selected {
        (theme.colors.accent, 2.0)
    } else if tile.primary {
        (theme.colors.accent.scale_alpha(0.7), 1.5)
    } else if hovered {
        (theme.colors.text.scale_alpha(0.5), 1.0)
    } else {
        (theme.colors.border, 1.0)
    };
    ctx.scene.stroke_rounded_rect(rect, radius, width, border);
    // Krótka podstawka — monitor „stoi na biurku”.
    ctx.scene.fill_rounded_rect(
        Rect::from_xywh(rect.center().x - 11.0, rect.bottom() + 4.0, 22.0, 3.0),
        1.5,
        border.scale_alpha(0.7),
    );

    let name_size = theme.typography.body.size;
    let caption = theme.typography.caption.size;
    let icon_size = (rect.height() * 0.24)
        .clamp(16.0, 28.0)
        .min((rect.width() - 16.0).max(0.0));
    let show_icon = icon_size >= 16.0 && rect.height() >= icon_size + name_size + caption + 26.0;
    let text_color = if tile.selected {
        theme.colors.accent
    } else {
        theme.colors.text
    };
    let (name_y, detail_y) = if show_icon {
        let gap = 6.0;
        let block_h = icon_size + gap + name_size + 6.0 + caption;
        let top = rect.center().y - block_h / 2.0;
        paint_icon_themed(
            ctx,
            IconName::Monitor,
            Rect::from_xywh(rect.center().x - icon_size / 2.0, top, icon_size, icon_size),
            if tile.selected {
                theme.colors.accent
            } else {
                theme.colors.text.scale_alpha(0.85)
            },
            IconTheme::Monochrome,
        );
        let name_y = top + icon_size + gap + name_size / 2.0;
        (name_y, name_y + name_size / 2.0 + 6.0 + caption / 2.0)
    } else {
        (rect.center().y - 8.0, rect.center().y + 12.0)
    };
    let name = fit_text(
        &tile.name,
        rect.width() - 12.0,
        name_size,
        weight::MEDIUM,
        ctx.text,
    );
    ctx.label_center(
        rect.center().x,
        name_y,
        &name,
        name_size,
        weight::MEDIUM,
        text_color,
    );
    let detail = format!("{} × {}", tile.width.max(1), tile.height.max(1));
    let detail = fit_text(
        &detail,
        rect.width() - 12.0,
        caption,
        weight::NORMAL,
        ctx.text,
    );
    ctx.label_center(
        rect.center().x,
        detail_y,
        &detail,
        caption,
        weight::NORMAL,
        theme.colors.dim_text,
    );
    // Gwiazdka w rogu oznacza monitor główny.
    if tile.primary && rect.width() >= 56.0 && rect.height() >= 40.0 {
        let center = Point::new(rect.x() + 14.0, rect.y() + 14.0);
        ctx.scene.fill_circle(center, 8.5, theme.colors.accent);
        paint_icon_themed(
            ctx,
            IconName::Star,
            Rect::from_xywh(center.x - 5.0, center.y - 5.0, 10.0, 10.0),
            theme.colors.accent_fg,
            IconTheme::Monochrome,
        );
    }
}

fn paint_displays_hero_info(
    app: &SettingsApp,
    ctx: &mut PaintCtx,
    lay: &DisplaysHeroLayout,
    theme: &Theme,
) {
    if lay.info.width() < 60.0 || app.monitors.is_empty() {
        return;
    }
    let selected = app.selected_monitor.min(app.monitors.len() - 1);
    let monitor = &app.monitors[selected];
    let is_primary = app.primary_monitor_index() == Some(selected);
    let caption = theme.typography.caption.size;
    let heading = theme.typography.heading.size;
    let x = lay.info.x();
    let w = lay.info.width();
    let mut y = lay.info.y() + caption * 0.6;
    ctx.label_left(
        x,
        y,
        &app.tr("Selected screen"),
        caption,
        weight::BOLD,
        theme.colors.accent,
    );
    y += caption * 0.8 + 6.0 + heading * 0.6;
    let name = fit_text(&monitor.name, w, heading, weight::BOLD, ctx.text);
    ctx.label_left(x, y, &name, heading, weight::BOLD, theme.colors.text);
    y += heading * 0.6 + 5.0 + caption * 0.65;
    let mut detail = if monitor.width > 0 && monitor.height > 0 {
        format!("{} × {}", monitor.width, monitor.height)
    } else {
        app.tr("Auto (native)")
    };
    if monitor.refresh > 0 {
        detail.push_str(&format!(" · {} Hz", monitor.refresh));
    }
    let detail = fit_text(&detail, w, caption, weight::NORMAL, ctx.text);
    ctx.label_left(
        x,
        y,
        &detail,
        caption,
        weight::NORMAL,
        theme.colors.dim_text,
    );

    let chip_y = (y + caption * 0.75 + 16.0).min(lay.info.bottom() - 20.0);
    let mut cx = x;
    let scale = app.displays.scale_percent_for(&monitor.name).unwrap_or(100);
    cx += paint_hero_chip(ctx, cx, chip_y, &format!("{scale}%"), false, theme) + 6.0;
    if is_primary && cx + 54.0 <= lay.info.right() + 0.01 {
        let _ = paint_hero_chip(ctx, cx, chip_y, &app.tr("Primary"), true, theme);
    }

    if let Some(rect) = lay.primary {
        let mut button = Button::new(app.tr("Set as primary")).variant(ButtonVariant::Suggested);
        button.set_hovered(app.pointer.is_some_and(|p| rect.contains(p)));
        button.paint(ctx, rect);
    }
}

fn sound_hero_button(app: &SettingsApp) -> Option<(String, Action)> {
    let (_, muted) = app.volume?;
    Some((
        if muted {
            app.tr("Unmute")
        } else {
            app.tr("Mute")
        },
        Action::ToggleMute,
    ))
}

fn network_hero_button(app: &SettingsApp) -> Option<(String, Action)> {
    if !app.network.available {
        return None;
    }
    Some(if app.network.wifi_enabled {
        (app.tr("Scan again"), Action::RefreshWifi)
    } else {
        (app.tr("Turn on Wi-Fi"), Action::ToggleWifi)
    })
}

fn bluetooth_hero_button(app: &SettingsApp) -> Option<(String, Action)> {
    let adapter = app.bluetooth.adapters.first()?;
    Some((
        if adapter.powered {
            app.tr("Turn off")
        } else {
            app.tr("Turn on")
        },
        Action::SetBluetoothPowered {
            adapter: adapter.path.clone(),
            powered: !adapter.powered,
        },
    ))
}

fn input_hero_button(app: &SettingsApp) -> Option<(String, Action)> {
    Some((app.tr("Shortcuts"), Action::GoToPage(Page::Shortcuts)))
}

/// Przycisk kontekstowy karty hero na stronie (wspólny dla rysowania i kliknięć).
fn page_hero_button(app: &SettingsApp, page: Page) -> Option<(String, Action)> {
    match page {
        Page::Sound => sound_hero_button(app),
        Page::Network => network_hero_button(app),
        Page::Bluetooth => bluetooth_hero_button(app),
        Page::Input => input_hero_button(app),
        Page::Notifications => Some((app.tr("Send test"), Action::TestNotification)),
        Page::Security => Some((app.tr("Refresh"), Action::RefreshSecurity)),
        Page::Printers => Some((app.tr("Add printer…"), Action::OpenPrinterAdd)),
        _ => None,
    }
}

/// Informacja karty statusu — kolumna rysowana wspólnym helperem z libLuny.
#[allow(clippy::too_many_arguments)]
fn paint_status_hero_info(
    app: &SettingsApp,
    ctx: &mut PaintCtx,
    lay: &StatusHeroLayout,
    _theme: &Theme,
    kicker: &str,
    heading: &str,
    detail: &str,
    chips: &[(String, bool)],
    action_label: Option<&str>,
) {
    paint_hero_info(
        ctx,
        lay,
        app.pointer,
        kicker,
        heading,
        detail,
        chips,
        action_label,
    );
}

fn paint_sound_hero(app: &SettingsApp, ctx: &mut PaintCtx, hero: Rect) {
    let theme = *ctx.theme;
    let button = sound_hero_button(app);
    let lay = status_hero_layout(
        hero,
        &theme,
        ctx.text,
        button.as_ref().map(|(label, _)| label.as_str()),
    );
    paint_frosted_panel(ctx, hero, theme.radius.large);
    paint_hero_visual_card(ctx, lay.visual, &theme);

    let (volume, muted) = app.volume.unwrap_or((0, false));
    let active = app.volume.is_some() && !muted;
    let fraction = if active { volume as f64 / 100.0 } else { 0.0 };
    let radius = (lay.visual.width().min(lay.visual.height()) * 0.30).clamp(22.0, 46.0);
    let center = Point::new(
        lay.visual.center().x,
        lay.visual.y() + lay.visual.height() * 0.43,
    );
    paint_hero_disc(
        ctx,
        center,
        radius,
        IconName::Volume,
        active,
        Some(fraction),
        &theme,
    );
    ctx.label_center(
        lay.visual.center().x,
        lay.visual.bottom() - 17.0,
        &format!("{volume}%"),
        theme.typography.caption.size,
        weight::MEDIUM,
        if active {
            theme.colors.text
        } else {
            theme.colors.dim_text
        },
    );

    let heading = app
        .audio_sink
        .clone()
        .unwrap_or_else(|| app.tr("Unavailable"));
    let detail = if app.volume.is_none() {
        app.tr("No audio device detected")
    } else if muted {
        app.tr("Muted")
    } else {
        app.tr("Output device")
    };
    let mut chips = Vec::new();
    if app.volume.is_some() && !muted {
        chips.push((format!("{volume}%"), true));
    }
    if muted {
        chips.push((app.tr("Muted"), true));
    }
    if let Some(source) = app.audio.sources.iter().find(|device| device.is_default) {
        chips.push((
            format!("{}: {}", app.tr("Input"), source.description),
            false,
        ));
    }
    if app.eq.enabled {
        chips.push((app.tr("Equalizer"), true));
    }
    paint_status_hero_info(
        app,
        ctx,
        &lay,
        &theme,
        &app.tr("Sound"),
        &heading,
        &detail,
        &chips,
        button.as_ref().map(|(label, _)| label.as_str()),
    );
}

fn paint_network_hero(app: &SettingsApp, ctx: &mut PaintCtx, hero: Rect) {
    let theme = *ctx.theme;
    let button = network_hero_button(app);
    let lay = status_hero_layout(
        hero,
        &theme,
        ctx.text,
        button.as_ref().map(|(label, _)| label.as_str()),
    );
    paint_frosted_panel(ctx, hero, theme.radius.large);
    paint_hero_visual_card(ctx, lay.visual, &theme);

    let snapshot = &app.network;
    let active_wifi = snapshot.active_wifi();
    let active_eth = snapshot
        .ethernet()
        .find(|device| device.state.is_connected());
    let online = snapshot.available && snapshot.is_online();
    let signal = active_wifi
        .map(|network| network.signal)
        .unwrap_or(if active_eth.is_some() { 100 } else { 0 });
    let radius = (lay.visual.width().min(lay.visual.height()) * 0.30).clamp(22.0, 46.0);
    let center = Point::new(
        lay.visual.center().x,
        lay.visual.y() + lay.visual.height() * 0.40,
    );
    let icon = if active_eth.is_some() && active_wifi.is_none() {
        IconName::Globe
    } else {
        IconName::Wifi
    };
    paint_hero_disc(ctx, center, radius, icon, online, None, &theme);

    // Cztery słupki sygnału pod ikoną.
    let bars = 4usize;
    let bar_w = 6.0;
    let gap = 4.0;
    let max_h = 20.0;
    let total_w = bars as f64 * bar_w + (bars - 1) as f64 * gap;
    let start_x = lay.visual.center().x - total_w / 2.0;
    let base_y = lay.visual.bottom() - 16.0;
    let active_bars = if online {
        ((u32::from(signal) + 24) / 25).clamp(1, 4) as usize
    } else {
        0
    };
    for index in 0..bars {
        let h = 6.0 + index as f64 * ((max_h - 6.0) / (bars - 1) as f64);
        let rect = Rect::from_xywh(start_x + index as f64 * (bar_w + gap), base_y - h, bar_w, h);
        let color = if index < active_bars {
            theme.colors.accent
        } else {
            theme.colors.dim_text.scale_alpha(0.35)
        };
        ctx.scene.fill_rounded_rect(rect, bar_w / 2.0, color);
    }

    let heading = if !snapshot.available {
        app.tr("Unavailable")
    } else if let Some(network) = active_wifi {
        network.ssid.clone()
    } else if let Some(device) = active_eth {
        device
            .connection
            .clone()
            .unwrap_or_else(|| device.interface.clone())
    } else if !snapshot.wifi_enabled {
        app.tr("Wi-Fi is off")
    } else {
        app.tr("Not connected")
    };
    let detail = if snapshot.available {
        format!(
            "{}: {}",
            app.tr("Connectivity"),
            app.tr(snapshot.connectivity.label())
        )
    } else {
        snapshot
            .error
            .clone()
            .unwrap_or_else(|| app.tr("Unavailable"))
    };
    let mut chips = Vec::new();
    if snapshot.available {
        chips.push((app.tr("Wi-Fi"), snapshot.wifi_enabled));
        if let Some(network) = active_wifi {
            chips.push((format!("{}%", network.signal), false));
        }
        if let Some(device) = active_eth {
            chips.push((format!("{}: {}", app.tr("Wired"), device.interface), true));
        }
        let active_vpn = app
            .vpn
            .profiles
            .iter()
            .filter(|profile| profile.active)
            .count();
        if active_vpn > 0 {
            chips.push((format!("{}: {active_vpn}", app.tr("VPN")), true));
        }
    }
    paint_status_hero_info(
        app,
        ctx,
        &lay,
        &theme,
        &app.tr("Network"),
        &heading,
        &detail,
        &chips,
        button.as_ref().map(|(label, _)| label.as_str()),
    );
}

fn paint_bluetooth_hero(app: &SettingsApp, ctx: &mut PaintCtx, hero: Rect) {
    let theme = *ctx.theme;
    let button = bluetooth_hero_button(app);
    let lay = status_hero_layout(
        hero,
        &theme,
        ctx.text,
        button.as_ref().map(|(label, _)| label.as_str()),
    );
    paint_frosted_panel(ctx, hero, theme.radius.large);
    paint_hero_visual_card(ctx, lay.visual, &theme);

    let snapshot = &app.bluetooth;
    let adapter = snapshot.adapters.first();
    let powered = adapter.is_some_and(|adapter| adapter.powered);
    let discovering = adapter.is_some_and(|adapter| adapter.discovering);
    let radius = (lay.visual.width().min(lay.visual.height()) * 0.30).clamp(22.0, 46.0);
    let center = Point::new(
        lay.visual.center().x,
        lay.visual.y() + lay.visual.height() * 0.42,
    );
    paint_hero_disc(
        ctx,
        center,
        radius,
        IconName::Bluetooth,
        powered,
        None,
        &theme,
    );
    if discovering {
        let points = arc_points(
            center,
            radius + 9.0,
            -std::f64::consts::FRAC_PI_2,
            std::f64::consts::TAU * 0.72,
            48,
        );
        ctx.scene
            .stroke_polyline(&points, 2.5, theme.colors.accent.scale_alpha(0.8));
    }
    // Kropki urządzeń: podświetlone połączone, jaśniejsze sparowane.
    let connected = snapshot
        .devices
        .iter()
        .filter(|device| device.connected)
        .count();
    if !snapshot.devices.is_empty() {
        let dots = snapshot.devices.len().min(6);
        let dot_r = 3.2;
        let step = 10.0;
        let total = (dots - 1) as f64 * step;
        let start = lay.visual.center().x - total / 2.0;
        let y = lay.visual.bottom() - 16.0;
        for (index, device) in snapshot.devices.iter().take(dots).enumerate() {
            let color = if device.connected {
                theme.colors.accent
            } else if device.paired {
                theme.colors.text.scale_alpha(0.65)
            } else {
                theme.colors.dim_text.scale_alpha(0.4)
            };
            ctx.scene
                .fill_circle(Point::new(start + index as f64 * step, y), dot_r, color);
        }
    }

    let heading = adapter
        .map(|adapter| adapter.name.clone())
        .unwrap_or_else(|| app.tr("No Bluetooth adapter found"));
    let detail = match adapter {
        Some(adapter) => {
            let state = if !adapter.powered {
                app.tr("Off")
            } else if adapter.discovering {
                app.tr("Scanning…")
            } else {
                app.tr("On")
            };
            if adapter.address.is_empty() {
                state
            } else {
                format!("{state} · {}", adapter.address)
            }
        }
        None => snapshot
            .error
            .clone()
            .unwrap_or_else(|| app.tr("Make sure the bluetooth service is running")),
    };
    let mut chips = Vec::new();
    if adapter.is_some() {
        chips.push((if powered { app.tr("On") } else { app.tr("Off") }, powered));
        if discovering {
            chips.push((app.tr("Discovery"), true));
        }
        chips.push((
            format!("{}: {}", app.tr("Devices"), snapshot.devices.len()),
            connected > 0,
        ));
    }
    paint_status_hero_info(
        app,
        ctx,
        &lay,
        &theme,
        &app.tr("Bluetooth"),
        &heading,
        &detail,
        &chips,
        button.as_ref().map(|(label, _)| label.as_str()),
    );
}

fn paint_keyboard_key(ctx: &mut PaintCtx, rect: Rect, active: bool, theme: &Theme) {
    let radius = (rect.height() * 0.22).clamp(2.5, 5.0);
    if active {
        ctx.scene
            .fill_rounded_rect(rect, radius, theme.colors.accent);
    } else {
        ctx.scene
            .fill_rounded_rect(rect, radius, theme.colors.window_bg.scale_alpha(0.55));
        ctx.scene
            .stroke_rounded_rect(rect, radius, 1.0, theme.colors.border.scale_alpha(0.75));
    }
}

fn paint_input_hero(app: &SettingsApp, ctx: &mut PaintCtx, hero: Rect) {
    let theme = *ctx.theme;
    let button = input_hero_button(app);
    let lay = status_hero_layout(
        hero,
        &theme,
        ctx.text,
        button.as_ref().map(|(label, _)| label.as_str()),
    );
    paint_frosted_panel(ctx, hero, theme.radius.large);
    paint_hero_visual_card(ctx, lay.visual, &theme);

    // Ilustracja klawiatury z podświetlonym powtarzanym klawiszem.
    let body_w = (lay.visual.width() - 36.0).clamp(80.0, 210.0);
    let max_h = (lay.visual.height() - 34.0).max(40.0);
    let body_h = (body_w * 0.44).clamp(40.0, 86.0).min(max_h);
    let body = Rect::from_xywh(
        lay.visual.center().x - body_w / 2.0,
        lay.visual.center().y - body_h / 2.0,
        body_w,
        body_h,
    );
    ctx.scene
        .fill_rounded_rect(body, 10.0, theme.colors.window_bg.scale_alpha(0.55));
    ctx.scene
        .stroke_rounded_rect(body, 10.0, 1.2, theme.colors.border.scale_alpha(0.8));
    let pad = 7.0;
    let gap = 4.0;
    let key_w = ((body.width() - 2.0 * pad - 4.0 * gap) / 5.0).max(4.0);
    let key_h = ((body.height() - 2.0 * pad - 2.0 * gap) / 3.0).max(4.0);
    let mut active_key = None;
    for row in 0..3 {
        let y = body.y() + pad + row as f64 * (key_h + gap);
        if row < 2 {
            for col in 0..5 {
                let rect =
                    Rect::from_xywh(body.x() + pad + col as f64 * (key_w + gap), y, key_w, key_h);
                let active = row == 1 && col == 2;
                paint_keyboard_key(ctx, rect, active, &theme);
                if active {
                    active_key = Some(rect);
                }
            }
        } else {
            for (index, span) in [(0usize, 1usize), (1, 1), (2, 2), (4, 1)] {
                let x = body.x() + pad + index as f64 * (key_w + gap);
                let w = span as f64 * key_w + (span as f64 - 1.0) * gap;
                paint_keyboard_key(ctx, Rect::from_xywh(x, y, w, key_h), false, &theme);
            }
        }
    }
    if let Some(key) = active_key {
        let size = (key.height() * 0.62).clamp(8.0, 15.0);
        if key.width() > size * 1.2 && key.height() > size * 1.1 {
            ctx.label_center(
                key.center().x,
                key.center().y,
                "A",
                size,
                weight::BOLD,
                theme.colors.accent_fg,
            );
        }
    }

    let delay = app.input.repeat_delay();
    let rate = app.input.repeat_rate();
    let natural = app.input.natural_scroll();
    let heading = format!("{delay} ms · {rate}/s");
    let detail = format!(
        "{} · {}",
        app.tr("Natural scrolling"),
        if natural { app.tr("On") } else { app.tr("Off") }
    );
    let chips = vec![
        (format!("{}: {delay} ms", app.tr("Delay")), false),
        (format!("{}: {rate}/s", app.tr("Rate")), false),
        (app.tr("Natural scrolling"), natural),
    ];
    paint_status_hero_info(
        app,
        ctx,
        &lay,
        &theme,
        &app.tr("Input Devices"),
        &heading,
        &detail,
        &chips,
        button.as_ref().map(|(label, _)| label.as_str()),
    );
}

fn theme_mode_label(app: &SettingsApp, preference: libluna_core::ThemePreference) -> String {
    match preference {
        libluna_core::ThemePreference::Light => app.tr("Light"),
        libluna_core::ThemePreference::Dark => app.tr("Dark"),
        libluna_core::ThemePreference::System => app.tr("Auto"),
    }
}

/// Siatka kafli w obszarze hero (równa liczba kolumn i wierszy).
fn hero_tile_grid(area: Rect, count: usize, cols: usize, pad: f64, gap: f64) -> Vec<Rect> {
    if count == 0 {
        return Vec::new();
    }
    let cols = cols.clamp(1, count);
    let rows = (count + cols - 1) / cols;
    let inner = Rect::from_xywh(
        area.x() + pad,
        area.y() + pad,
        (area.width() - 2.0 * pad).max(1.0),
        (area.height() - 2.0 * pad).max(1.0),
    );
    let w = ((inner.width() - gap * cols.saturating_sub(1) as f64) / cols as f64).max(8.0);
    let h = ((inner.height() - gap * rows.saturating_sub(1) as f64) / rows as f64).max(8.0);
    (0..count)
        .map(|index| {
            let col = index % cols;
            let row = index / cols;
            Rect::from_xywh(
                inner.x() + col as f64 * (w + gap),
                inner.y() + row as f64 * (h + gap),
                w,
                h,
            )
        })
        .collect()
}

fn workspace_tile_rects(visual: Rect, count: usize) -> Vec<Rect> {
    hero_tile_grid(
        visual,
        count.clamp(1, libluna_core::MAX_WORKSPACES),
        4,
        12.0,
        8.0,
    )
}

fn default_app_tile_rects(visual: Rect, count: usize) -> Vec<Rect> {
    hero_tile_grid(visual, count, 4, 12.0, 8.0)
}

fn paint_workspaces_hero(app: &SettingsApp, ctx: &mut PaintCtx, hero: Rect) {
    let theme = *ctx.theme;
    let lay = status_hero_layout(hero, &theme, ctx.text, None);
    paint_frosted_panel(ctx, hero, theme.radius.large);
    paint_hero_visual_card(ctx, lay.visual, &theme);

    let count = app.workspace_layout.count();
    let tiles = workspace_tile_rects(lay.visual, count);
    let hovered = app
        .pointer
        .and_then(|p| tiles.iter().position(|tile| tile.contains(p)));
    for (index, tile) in tiles.iter().enumerate() {
        let active = index == 0;
        let hover = hovered == Some(index);
        if active || hover {
            paint_soft_glow(
                ctx,
                tile.center(),
                tile.width().max(tile.height()) * 0.75,
                theme.colors.accent,
                if active { 0.10 } else { 0.08 },
            );
        }
        paint_visual_card_bg(ctx, *tile, active, hover, &theme);
        let win = Rect::from_xywh(
            tile.x() + tile.width() * 0.16,
            tile.y() + tile.height() * 0.16,
            tile.width() * 0.68,
            tile.height() * 0.46,
        );
        ctx.scene.fill_rounded_rect(
            win,
            theme.radius.small,
            if active {
                theme.colors.accent.scale_alpha(0.22)
            } else {
                theme.colors.shade.scale_alpha(1.5)
            },
        );
        ctx.scene.fill_rounded_rect(
            Rect::from_xywh(
                win.x() + win.width() * 0.15,
                win.y() + win.height() * 0.22,
                win.width() * 0.70,
                2.5,
            ),
            1.25,
            if active {
                theme.colors.accent
            } else {
                theme.colors.dim_text.scale_alpha(0.6)
            },
        );
        let name = app.workspace_layout.name(index);
        let raw = if name.trim().is_empty() {
            (index + 1).to_string()
        } else {
            name
        };
        let size = (theme.typography.caption.size * 0.86).clamp(8.0, 11.0);
        let label = fit_text(
            &raw,
            (tile.width() - 8.0).max(4.0),
            size,
            weight::MEDIUM,
            ctx.text,
        );
        ctx.label_center(
            tile.center().x,
            tile.bottom() - 10.0,
            &label,
            size,
            weight::MEDIUM,
            if active || hover {
                theme.colors.text
            } else {
                theme.colors.dim_text
            },
        );
    }

    let heading = app.tr_args("{n} workspaces", &[("n", &count.to_string())]);
    let mut chips = Vec::new();
    let first = app.workspace_layout.name(0);
    if !first.trim().is_empty() {
        chips.push((first, true));
    }
    if app.workspace_layout.corner_switch() {
        chips.push((app.tr("Screen corners"), false));
    }
    paint_status_hero_info(
        app,
        ctx,
        &lay,
        &theme,
        &app.tr("Workspaces"),
        &heading,
        &app.tr("The panel and Super+Tab update immediately"),
        &chips,
        None,
    );
}

fn paint_auth_screen_background(
    ctx: &mut PaintCtx,
    rect: Rect,
    image: Option<&Arc<ImageData>>,
    solid: bool,
    accent: Color,
    theme: &Theme,
) {
    let radius = theme.radius.medium;
    ctx.scene
        .fill_rounded_rect(rect, radius, theme.colors.shade);
    if let Some(image) = image {
        paint_image_cover(ctx, image, rect, radius);
        return;
    }
    if solid {
        let base = Color::from_rgba8(0x12, 0x16, 0x1f, 0xff);
        ctx.scene.fill_rounded_rect(rect, radius, base);
        ctx.scene.push_clip_rounded(rect, radius);
        paint_soft_glow(
            ctx,
            Point::new(
                rect.x() + rect.width() * 0.25,
                rect.y() + rect.height() * 0.82,
            ),
            rect.width() * 0.65,
            accent,
            0.18,
        );
        ctx.scene.pop_clip();
        return;
    }
    let dark = theme.appearance == Appearance::Dark;
    let base = if dark {
        Color::from_rgba8(0x0a, 0x12, 0x20, 0xff)
    } else {
        Color::from_rgba8(0xdc, 0xea, 0xf6, 0xff)
    };
    ctx.scene.fill_rounded_rect(rect, radius, base);
    ctx.scene.push_clip_rounded(rect, radius);
    let alpha = if dark { 0.38 } else { 0.28 };
    paint_soft_glow(
        ctx,
        Point::new(
            rect.x() + rect.width() * 0.16,
            rect.y() + rect.height() * 0.86,
        ),
        rect.width() * 0.72,
        accent,
        alpha,
    );
    paint_soft_glow(
        ctx,
        Point::new(
            rect.x() + rect.width() * 0.86,
            rect.y() + rect.height() * 0.14,
        ),
        rect.width() * 0.56,
        accent.lerp(Color::from_rgba8(0x7a, 0x5c, 0xf0, 0xff), 0.5),
        alpha,
    );
    ctx.scene.pop_clip();
}

#[allow(clippy::too_many_arguments)]
fn paint_auth_preview(
    ctx: &mut PaintCtx,
    rect: Rect,
    image: Option<&Arc<ImageData>>,
    solid: bool,
    show_clock: bool,
    accent: Color,
    lock: bool,
    theme: &Theme,
) {
    paint_auth_screen_background(ctx, rect, image, solid, accent, theme);
    let radius = theme.radius.medium;
    ctx.scene.push_clip_rounded(rect, radius);
    if show_clock {
        let clock_size = (rect.height() * 0.135).clamp(11.0, 18.0);
        ctx.label_right(
            rect.right() - 12.0,
            rect.y() + 12.0 + clock_size * 0.4,
            "09:41",
            clock_size,
            weight::BOLD,
            Color::WHITE.with_alpha(0.92),
        );
    }
    let card_w = (rect.width() * 0.46).clamp(66.0, 140.0);
    let card_h = (rect.height() * 0.66).clamp(64.0, 112.0);
    let card = Rect::from_xywh(
        rect.center().x - card_w / 2.0,
        rect.center().y - card_h / 2.0,
        card_w,
        card_h,
    );
    ctx.scene.fill_rounded_rect(
        card,
        theme.radius.medium,
        frosted_bg(theme, theme.colors.card_bg),
    );
    ctx.scene.stroke_rounded_rect(
        card,
        theme.radius.medium,
        1.0,
        theme.colors.border.scale_alpha(0.8),
    );
    let disc_r = (card.height() * 0.15).clamp(8.0, 15.0);
    let disc = Point::new(card.center().x, card.y() + card.height() * 0.27);
    ctx.scene
        .fill_circle(disc, disc_r, accent.scale_alpha(0.22));
    let icon_size = disc_r * 1.08;
    paint_icon_themed(
        ctx,
        if lock { IconName::Lock } else { IconName::User },
        Rect::from_xywh(
            disc.x - icon_size / 2.0,
            disc.y - icon_size / 2.0,
            icon_size,
            icon_size,
        ),
        accent,
        IconTheme::Monochrome,
    );
    let dot_r = (card_w * 0.022).clamp(1.4, 2.6);
    let dot_gap = dot_r * 3.2;
    let dots = 5usize;
    let total = dot_gap * (dots - 1) as f64;
    let dot_y = card.y() + card.height() * 0.53;
    for index in 0..dots {
        ctx.scene.fill_circle(
            Point::new(
                card.center().x - total / 2.0 + index as f64 * dot_gap,
                dot_y,
            ),
            dot_r,
            theme.colors.dim_text.scale_alpha(0.8),
        );
    }
    ctx.scene.fill_rect(
        Rect::from_xywh(
            card.x() + card.width() * 0.18,
            dot_y + dot_r * 3.0,
            card.width() * 0.64,
            1.0,
        ),
        theme.colors.border.scale_alpha(0.8),
    );
    let button_h = (card.height() * 0.11).clamp(5.0, 11.0);
    let button = Rect::from_xywh(
        card.x() + card.width() * 0.20,
        card.bottom() - card.height() * 0.16 - button_h,
        card.width() * 0.60,
        button_h,
    );
    ctx.scene.fill_rounded_rect(button, button_h / 2.0, accent);
    ctx.scene.pop_clip();
    ctx.scene
        .stroke_rounded_rect(rect, radius, 1.0, theme.colors.border);
}

fn paint_login_hero(app: &SettingsApp, ctx: &mut PaintCtx, hero: Rect) {
    let theme = *ctx.theme;
    let action_label = app.tr("Apply changes");
    let lay = status_hero_layout(hero, &theme, ctx.text, Some(action_label.as_str()));
    paint_frosted_panel(ctx, hero, theme.radius.large);
    let accent = app.greeter.accent.unwrap_or(libluna_core::Accent::Blue);
    let image = app
        .greeter
        .wallpaper
        .as_deref()
        .and_then(wallpaper_thumbnail);
    paint_auth_preview(
        ctx,
        lay.visual,
        image.as_ref(),
        false,
        app.greeter.show_clock,
        accent.color(),
        false,
        &theme,
    );
    let heading = app
        .greeter
        .wallpaper
        .as_deref()
        .map(pages::wallpaper_label)
        .unwrap_or_else(|| app.tr("Gradient"));
    let mut chips = vec![(theme_mode_label(app, app.greeter.theme), true)];
    if app.greeter.show_clock {
        chips.push((app.tr("Clock"), false));
    }
    let detail = if app.greeter_dirty {
        app.tr("You have unsaved changes — administrator approval is required")
    } else {
        app.tr("Changes require administrator approval")
    };
    paint_status_hero_info(
        app,
        ctx,
        &lay,
        &theme,
        &app.tr("Sign-in screen"),
        &heading,
        &detail,
        &chips,
        Some(action_label.as_str()),
    );
}

fn paint_lock_hero(app: &SettingsApp, ctx: &mut PaintCtx, hero: Rect) {
    let theme = *ctx.theme;
    let lay = status_hero_layout(hero, &theme, ctx.text, None);
    paint_frosted_panel(ctx, hero, theme.radius.large);
    let accent = app.lock.accent.unwrap_or(libluna_core::Accent::Blue);
    let solid = app.lock.wallpaper == libluna_core::LockWallpaper::None;
    let image = (!solid)
        .then(|| app.desktop_wallpaper.clone())
        .flatten()
        .and_then(|path| wallpaper_thumbnail(&path));
    paint_auth_preview(
        ctx,
        lay.visual,
        image.as_ref(),
        solid,
        app.lock.show_clock,
        accent.color(),
        true,
        &theme,
    );
    let heading = if solid {
        app.tr("Solid color")
    } else {
        app.tr("Desktop wallpaper")
    };
    let detail = if solid {
        app.tr("No image — a quiet, dark background")
    } else {
        app.tr("The same wallpaper as the desktop, dimmed")
    };
    let mut chips = vec![(theme_mode_label(app, app.lock.theme), true)];
    if app.lock.show_clock {
        chips.push((app.tr("Clock"), false));
    }
    chips.push((accent.name().to_owned(), false));
    paint_status_hero_info(
        app,
        ctx,
        &lay,
        &theme,
        &app.tr("Lock screen"),
        &heading,
        &detail,
        &chips,
        None,
    );
}

fn paint_default_apps_hero(app: &SettingsApp, ctx: &mut PaintCtx, hero: Rect) {
    let theme = *ctx.theme;
    let lay = status_hero_layout(hero, &theme, ctx.text, None);
    paint_frosted_panel(ctx, hero, theme.radius.large);
    paint_hero_visual_card(ctx, lay.visual, &theme);
    let total = luna::default_apps::CATEGORIES.len();
    let tiles = default_app_tile_rects(lay.visual, total);
    let hovered = app
        .pointer
        .and_then(|p| tiles.iter().position(|tile| tile.contains(p)));
    for (index, tile) in tiles.iter().enumerate() {
        let assigned = app
            .defaults
            .current
            .get(index)
            .and_then(|value| value.as_ref())
            .is_some();
        let hover = hovered == Some(index);
        if hover {
            paint_soft_glow(
                ctx,
                tile.center(),
                tile.width() * 0.80,
                theme.colors.accent,
                0.08,
            );
        }
        paint_visual_card_bg(ctx, *tile, false, hover, &theme);
        let icon_size = (tile.width().min(tile.height()) * 0.44).clamp(12.0, 26.0);
        paint_icon_themed(
            ctx,
            pages::category_icon(index),
            Rect::from_xywh(
                tile.center().x - icon_size / 2.0,
                tile.center().y - icon_size / 2.0,
                icon_size,
                icon_size,
            ),
            if assigned {
                theme.colors.text
            } else {
                theme.colors.dim_text
            },
            IconTheme::Monochrome,
        );
        if assigned {
            ctx.scene.fill_circle(
                Point::new(tile.center().x, tile.bottom() - 8.0),
                3.0,
                theme.colors.accent,
            );
        }
    }
    let assigned = app
        .defaults
        .current
        .iter()
        .filter(|value| value.is_some())
        .count()
        .min(total);
    let heading = app.tr_args(
        "{n} of {total} set",
        &[("n", &assigned.to_string()), ("total", &total.to_string())],
    );
    let chips = vec![(format!("{assigned}/{total}"), true)];
    paint_status_hero_info(
        app,
        ctx,
        &lay,
        &theme,
        &app.tr("Default apps"),
        &heading,
        &app.tr("Click a tile to choose an application"),
        &chips,
        None,
    );
}

fn paint_shortcuts_hero(app: &SettingsApp, ctx: &mut PaintCtx, hero: Rect) {
    let theme = *ctx.theme;
    let lay = status_hero_layout(hero, &theme, ctx.text, None);
    paint_frosted_panel(ctx, hero, theme.radius.large);
    paint_hero_visual_card(ctx, lay.visual, &theme);

    // W tle delikatna siatka klawiszy klawiatury.
    let body = lay.visual.deflate(Insets::splat(12.0));
    let pad = 8.0;
    let gap = 4.0;
    let rows = 3usize;
    let cols = 6usize;
    let key_w = ((body.width() - 2.0 * pad - (cols - 1) as f64 * gap) / cols as f64).max(4.0);
    let key_h = ((body.height() - 2.0 * pad - (rows - 1) as f64 * gap) / rows as f64).max(4.0);
    for row in 0..rows {
        for col in 0..cols {
            let key = Rect::from_xywh(
                body.x() + pad + col as f64 * (key_w + gap),
                body.y() + pad + row as f64 * (key_h + gap),
                key_w,
                key_h,
            );
            ctx.scene
                .fill_rounded_rect(key, 4.0, theme.colors.shade.scale_alpha(0.75));
            ctx.scene
                .stroke_rounded_rect(key, 4.0, 1.0, theme.colors.border.scale_alpha(0.45));
        }
    }

    let binding = app
        .shortcuts
        .binding(libluna_core::ShortcutAction::Overview)
        .or_else(|| {
            app.shortcuts
                .binding(libluna_core::ShortcutAction::CloseWindow)
        });
    let label = binding
        .map(|binding| binding.format())
        .unwrap_or_else(|| "—".to_owned());
    let parts: Vec<&str> = label.split('+').collect();
    let n = parts.len().max(1) as f64;
    let cap_h = (lay.visual.height() * 0.26).clamp(18.0, 32.0);
    let cap_gap = 6.0;
    let cap_w = ((lay.visual.width() * 0.68 - (n - 1.0) * cap_gap) / n).clamp(22.0, 74.0);
    let total_w = n * cap_w + (n - 1.0) * cap_gap;
    let left = lay.visual.center().x - total_w / 2.0;
    let top = lay.visual.center().y - cap_h / 2.0;
    paint_soft_glow(
        ctx,
        lay.visual.center(),
        lay.visual.width() * 0.50,
        theme.colors.accent,
        0.10,
    );
    for (index, part) in parts.iter().enumerate() {
        let cap = Rect::from_xywh(left + index as f64 * (cap_w + cap_gap), top, cap_w, cap_h);
        ctx.scene
            .fill_rounded_rect(cap, 6.0, theme.colors.accent.scale_alpha(0.22));
        ctx.scene
            .stroke_rounded_rect(cap, 6.0, 1.5, theme.colors.accent);
        let size = (cap_h * 0.42).clamp(8.0, 13.0);
        let text = fit_text(part, (cap_w - 6.0).max(4.0), size, weight::BOLD, ctx.text);
        ctx.label_center(
            cap.center().x,
            cap.center().y,
            &text,
            size,
            weight::BOLD,
            theme.colors.text,
        );
    }

    let heading = app.tr_args(
        "{n} shortcuts",
        &[("n", &libluna_core::ShortcutAction::ALL.len().to_string())],
    );
    let chips = vec![(label, true)];
    paint_status_hero_info(
        app,
        ctx,
        &lay,
        &theme,
        &app.tr("Shortcuts"),
        &heading,
        &app.tr("Click to record a new combination"),
        &chips,
        None,
    );
}

fn paint_users_hero(app: &SettingsApp, ctx: &mut PaintCtx, hero: Rect) {
    let theme = *ctx.theme;
    let action_label = app.tr("Edit account");
    let lay = status_hero_layout(hero, &theme, ctx.text, Some(action_label.as_str()));
    paint_frosted_panel(ctx, hero, theme.radius.large);
    paint_hero_visual_card(ctx, lay.visual, &theme);

    let current = app.accounts.iter().find(|account| account.current);
    let display_name = current
        .map(|account| account.display_name().to_owned())
        .unwrap_or_else(|| app.user.clone());
    let initials = crate::avatar::initials(&display_name, &app.user);
    let side = (lay.visual.width().min(lay.visual.height()) * 0.52).clamp(46.0, 96.0);
    let avatar = Rect::from_xywh(
        lay.visual.center().x - side / 2.0,
        lay.visual.center().y - side / 2.0 - 4.0,
        side,
        side,
    );
    paint_soft_glow(ctx, avatar.center(), side * 0.85, theme.colors.accent, 0.12);
    paint_avatar_control(ctx, avatar, app.avatar.as_ref(), &initials, &theme);
    ctx.scene.stroke_rounded_rect(
        avatar,
        side / 2.0,
        1.5,
        theme.colors.accent.scale_alpha(0.55),
    );

    // Plakietka z kłódką, gdy konto ma klucz USB.
    let has_active_usb = app.usb_keys.iter().any(|key| key.is_active());
    if has_active_usb {
        let badge = (side * 0.34).clamp(18.0, 30.0);
        let rect = Rect::from_xywh(
            avatar.right() - badge * 0.85,
            avatar.bottom() - badge * 0.85,
            badge,
            badge,
        );
        ctx.scene
            .fill_circle(rect.center(), badge / 2.0, theme.colors.accent);
        let icon = badge * 0.56;
        paint_icon_themed(
            ctx,
            IconName::Lock,
            Rect::from_xywh(
                rect.center().x - icon / 2.0,
                rect.center().y - icon / 2.0,
                icon,
                icon,
            ),
            theme.colors.accent_fg,
            IconTheme::Monochrome,
        );
    }

    let role = if current.is_some_and(|account| account.is_admin()) {
        app.tr("Administrator")
    } else {
        app.tr("Standard user")
    };
    let detail = current
        .map(|account| format!("{} · {}", account.login, account.home))
        .unwrap_or_else(|| app.user.clone());
    let mut chips = vec![(role, true)];
    if current.is_some() {
        chips.push((app.tr("Current account"), false));
    }
    if has_active_usb {
        chips.push((app.tr("USB unlock key"), false));
    }
    paint_status_hero_info(
        app,
        ctx,
        &lay,
        &theme,
        &app.tr("Users"),
        &display_name,
        &detail,
        &chips,
        Some(action_label.as_str()),
    );
}

fn hero_disc_geometry(lay: &StatusHeroLayout) -> (Point, f64) {
    let radius = (lay.visual.width().min(lay.visual.height()) * 0.30).clamp(22.0, 46.0);
    let center = Point::new(
        lay.visual.center().x,
        lay.visual.y() + lay.visual.height() * 0.42,
    );
    (center, radius)
}

fn placement_glyph(placement: Placement) -> &'static str {
    match placement {
        Placement::TopLeft => "↖",
        Placement::TopRight => "↗",
        Placement::BottomLeft => "↙",
        Placement::BottomRight => "↘",
    }
}

fn paint_storage_hero(app: &SettingsApp, ctx: &mut PaintCtx, hero: Rect) {
    let theme = *ctx.theme;
    let lay = status_hero_layout(hero, &theme, ctx.text, None);
    paint_frosted_panel(ctx, hero, theme.radius.large);
    paint_hero_visual_card(ctx, lay.visual, &theme);

    let info = app.storage;
    let fraction = info.map(|info| {
        if info.total > 0 {
            info.used as f64 / info.total as f64
        } else {
            0.0
        }
    });
    let (center, radius) = hero_disc_geometry(&lay);
    paint_hero_disc(
        ctx,
        center,
        radius,
        IconName::Memory,
        info.is_some(),
        fraction,
        &theme,
    );
    let mut chips = Vec::new();
    let heading;
    let detail;
    if let Some(info) = info {
        let disk_pct = (fraction.unwrap_or(0.0) * 100.0).round() as u32;
        heading = format!(
            "{} / {}",
            pages::format_bytes(info.used),
            pages::format_bytes(info.total)
        );
        detail = format!(
            "{}: {} ({disk_pct}%)",
            app.tr("Available"),
            pages::format_bytes(info.avail)
        );
        chips.push((format!("{disk_pct}%"), true));
        if info.ram_total > 0 {
            let ram_pct =
                (info.ram_available as f64 / info.ram_total as f64 * 100.0).round() as u32;
            chips.push((format!("{}: {ram_pct}%", app.tr("RAM")), false));
        }
        ctx.label_center(
            lay.visual.center().x,
            lay.visual.bottom() - 17.0,
            &format!("{disk_pct}%"),
            theme.typography.caption.size,
            weight::MEDIUM,
            theme.colors.text,
        );
    } else {
        heading = app.tr("Storage information unavailable");
        detail = app.tr("Could not read disk usage");
    }
    paint_status_hero_info(
        app,
        ctx,
        &lay,
        &theme,
        &app.tr("Storage"),
        &heading,
        &detail,
        &chips,
        None,
    );
}

fn paint_notifications_hero(app: &SettingsApp, ctx: &mut PaintCtx, hero: Rect) {
    let theme = *ctx.theme;
    let button = page_hero_button(app, Page::Notifications);
    let lay = status_hero_layout(
        hero,
        &theme,
        ctx.text,
        button.as_ref().map(|(label, _)| label.as_str()),
    );
    paint_frosted_panel(ctx, hero, theme.radius.large);
    paint_hero_visual_card(ctx, lay.visual, &theme);
    let (center, radius) = hero_disc_geometry(&lay);
    paint_hero_disc(ctx, center, radius, IconName::Bell, !app.dnd, None, &theme);
    let heading = if app.dnd {
        app.tr("Do Not Disturb")
    } else {
        app.tr("Notifications")
    };
    let detail = if app.notification_daemon.is_empty() {
        app.tr("Checking…")
    } else {
        app.notification_daemon.clone()
    };
    let mut chips = vec![(
        placement_glyph(app.notification_placement).to_owned(),
        false,
    )];
    if app.dnd {
        chips.push((app.tr("Do Not Disturb"), true));
    }
    paint_status_hero_info(
        app,
        ctx,
        &lay,
        &theme,
        &app.tr("Notifications"),
        &heading,
        &detail,
        &chips,
        button.as_ref().map(|(label, _)| label.as_str()),
    );
}

fn paint_security_hero(app: &SettingsApp, ctx: &mut PaintCtx, hero: Rect) {
    let theme = *ctx.theme;
    let button = page_hero_button(app, Page::Security);
    let lay = status_hero_layout(
        hero,
        &theme,
        ctx.text,
        button.as_ref().map(|(label, _)| label.as_str()),
    );
    paint_frosted_panel(ctx, hero, theme.radius.large);
    paint_hero_visual_card(ctx, lay.visual, &theme);
    let (center, radius) = hero_disc_geometry(&lay);
    paint_hero_disc(
        ctx,
        center,
        radius,
        IconName::Shield,
        app.security_enabled,
        None,
        &theme,
    );
    let state = if app.security_enabled {
        app.tr("On")
    } else {
        app.tr("Off")
    };
    let heading = format!("{}: {state}", app.tr("Privacy monitor"));
    let detail = app.tr("Monitor and enforce app access to microphone, camera and network");
    let activities = app.security.activities.len();
    let pending = app.security.prompts.len();
    let chips = vec![
        (
            format!("{}: {activities}", app.tr("Active permissions")),
            activities > 0,
        ),
        (
            format!("{}: {pending}", app.tr("Pending requests")),
            pending > 0,
        ),
    ];
    paint_status_hero_info(
        app,
        ctx,
        &lay,
        &theme,
        &app.tr("Privacy and Security"),
        &heading,
        &detail,
        &chips,
        button.as_ref().map(|(label, _)| label.as_str()),
    );
}

fn paint_language_hero(app: &SettingsApp, ctx: &mut PaintCtx, hero: Rect) {
    let theme = *ctx.theme;
    let lay = status_hero_layout(hero, &theme, ctx.text, None);
    paint_frosted_panel(ctx, hero, theme.radius.large);
    paint_hero_visual_card(ctx, lay.visual, &theme);
    let (center, radius) = hero_disc_geometry(&lay);
    paint_hero_disc(ctx, center, radius, IconName::Globe, true, None, &theme);
    let heading = app
        .languages
        .iter()
        .find(|(code, _)| *code == app.language)
        .map(|(code, name)| format!("{name} ({code})"))
        .unwrap_or_else(|| app.language.clone());
    let locale = app.region.effective_locale();
    let timezone = app.region.effective_timezone();
    let detail = format!("{locale} · {timezone}");
    let chips = vec![(app.language.clone(), true), (timezone, false)];
    paint_status_hero_info(
        app,
        ctx,
        &lay,
        &theme,
        &app.tr("Language and Region"),
        &heading,
        &detail,
        &chips,
        None,
    );
}

fn paint_accessibility_hero(app: &SettingsApp, ctx: &mut PaintCtx, hero: Rect) {
    let theme = *ctx.theme;
    let lay = status_hero_layout(hero, &theme, ctx.text, None);
    paint_frosted_panel(ctx, hero, theme.radius.large);
    paint_hero_visual_card(ctx, lay.visual, &theme);
    let (center, radius) = hero_disc_geometry(&lay);
    let scale = app.accessibility.text_scale;
    let active = scale > 100 || app.accessibility.high_contrast || app.accessibility.reduce_motion;
    paint_hero_disc(ctx, center, radius, IconName::User, active, None, &theme);
    let heading = format!("{scale} %");
    let detail = app.tr("Applies to all Luna applications and the shell");
    let mut chips = Vec::new();
    if app.accessibility.high_contrast {
        chips.push((app.tr("High contrast"), true));
    }
    if app.accessibility.reduce_motion {
        chips.push((app.tr("Reduce motion"), true));
    }
    if chips.is_empty() {
        chips.push((app.tr("Contrast"), false));
    }
    paint_status_hero_info(
        app,
        ctx,
        &lay,
        &theme,
        &app.tr("Accessibility"),
        &heading,
        &detail,
        &chips,
        None,
    );
}

fn hero_power_profile_label(app: &SettingsApp, name: &str) -> String {
    match name {
        "power-saver" => app.tr("Power saver"),
        "balanced" => app.tr("Balanced"),
        "performance" => app.tr("Performance"),
        other => other.to_owned(),
    }
}

fn paint_power_hero(app: &SettingsApp, ctx: &mut PaintCtx, hero: Rect) {
    let theme = *ctx.theme;
    let lay = status_hero_layout(hero, &theme, ctx.text, None);
    paint_frosted_panel(ctx, hero, theme.radius.large);
    paint_hero_visual_card(ctx, lay.visual, &theme);
    let (center, radius) = hero_disc_geometry(&lay);
    let battery = app.battery;
    let active = battery.is_some_and(|battery| battery.charging || battery.percent > 20);
    paint_hero_disc(
        ctx,
        center,
        radius,
        if battery.is_some() {
            IconName::Battery
        } else {
            IconName::Power
        },
        active,
        battery.map(|battery| battery.percent as f64 / 100.0),
        &theme,
    );
    let (heading, detail) = match battery {
        Some(battery) => {
            let status = if battery.charging {
                app.tr("Charging")
            } else {
                app.tr("Discharging")
            };
            let detail = match battery.minutes {
                Some(minutes) if minutes > 0 => {
                    format!("{status} · {} h {} min", minutes / 60, minutes % 60)
                }
                _ => status,
            };
            (format!("{}%", battery.percent), detail)
        }
        None => (app.tr("No battery (desktop)"), app.tr("Battery status")),
    };
    let mut chips = Vec::new();
    if let Some(profile) = &app.power_profile {
        chips.push((hero_power_profile_label(app, profile), true));
    }
    if app.power_saver {
        chips.push((app.tr("Power saver"), true));
    }
    if chips.is_empty() {
        chips.push((app.tr("Power"), false));
    }
    paint_status_hero_info(
        app,
        ctx,
        &lay,
        &theme,
        &app.tr("Power"),
        &heading,
        &detail,
        &chips,
        None,
    );
}

fn paint_printers_hero(app: &SettingsApp, ctx: &mut PaintCtx, hero: Rect) {
    let theme = *ctx.theme;
    let button = page_hero_button(app, Page::Printers);
    let lay = status_hero_layout(
        hero,
        &theme,
        ctx.text,
        button.as_ref().map(|(label, _)| label.as_str()),
    );
    paint_frosted_panel(ctx, hero, theme.radius.large);
    paint_hero_visual_card(ctx, lay.visual, &theme);
    let (center, radius) = hero_disc_geometry(&lay);
    let count = app.printers.printers.len();
    paint_hero_disc(
        ctx,
        center,
        radius,
        IconName::Printer,
        count > 0,
        None,
        &theme,
    );
    let heading = if count == 0 {
        app.tr("No printers found")
    } else {
        format!("{}: {count}", app.tr("Printers"))
    };
    let default = app
        .printers
        .printers
        .iter()
        .find(|printer| printer.is_default);
    let detail = if let Some(printer) = default {
        printer.name.clone()
    } else if let Some(error) = &app.printers.error {
        error.clone()
    } else {
        app.tr("Make sure CUPS is running")
    };
    let mut chips = Vec::new();
    if let Some(printer) = default {
        chips.push((printer.name.clone(), true));
    }
    chips.push(("CUPS".to_owned(), false));
    paint_status_hero_info(
        app,
        ctx,
        &lay,
        &theme,
        &app.tr("Printers"),
        &heading,
        &detail,
        &chips,
        button.as_ref().map(|(label, _)| label.as_str()),
    );
}

fn paint_system_hero(app: &SettingsApp, ctx: &mut PaintCtx, hero: Rect) {
    let theme = *ctx.theme;
    let lay = status_hero_layout(hero, &theme, ctx.text, None);
    paint_frosted_panel(ctx, hero, theme.radius.large);
    paint_hero_visual_card(ctx, lay.visual, &theme);
    let (center, radius) = hero_disc_geometry(&lay);
    paint_hero_disc(ctx, center, radius, IconName::Settings, true, None, &theme);
    let system = libluna_services::os::name();
    let heading = if system.trim().is_empty() {
        "Linux".to_owned()
    } else {
        system
    };
    let detail = format!("{} · {}", app.user, std::env::consts::ARCH);
    let chips = vec![
        ("Selene".to_owned(), true),
        ("libLuna".to_owned(), false),
        (libluna_core::VERSION.to_owned(), false),
    ];
    paint_status_hero_info(
        app,
        ctx,
        &lay,
        &theme,
        &app.tr("System"),
        &heading,
        &detail,
        &chips,
        None,
    );
}

fn paint_about_hero(app: &SettingsApp, ctx: &mut PaintCtx, hero: Rect) {
    let theme = *ctx.theme;
    let lay = status_hero_layout(hero, &theme, ctx.text, None);
    paint_frosted_panel(ctx, hero, theme.radius.large);
    paint_hero_visual_card(ctx, lay.visual, &theme);
    let (center, radius) = hero_disc_geometry(&lay);
    paint_hero_disc(ctx, center, radius, IconName::Moon, true, None, &theme);
    let heading = format!("Luna {}", libluna_core::VERSION);
    let detail = app.tr("Luna is a lightweight desktop environment written in Rust.");
    let chips = vec![
        ("Selene".to_owned(), true),
        ("libLuna".to_owned(), false),
        ("GPL-3.0-or-later".to_owned(), false),
    ];
    paint_status_hero_info(
        app,
        ctx,
        &lay,
        &theme,
        &app.tr("About"),
        &heading,
        &detail,
        &chips,
        None,
    );
}

/// Podgląd motywu: miniaturowe okno w barwach akcentu i kilka ikon.
fn paint_theme_preview(
    ctx: &mut PaintCtx,
    rect: Rect,
    accent: libluna_core::Accent,
    icons: &[IconName],
    theme: &Theme,
    icon_theme: IconTheme,
) {
    let radius = theme.radius.medium;
    ctx.scene
        .fill_rounded_rect(rect, radius, frosted_bg(theme, theme.colors.card_bg));
    ctx.scene
        .stroke_rounded_rect(rect, radius, 1.0, theme.colors.border);

    let bar = Rect::from_xywh(rect.x() + 6.0, rect.y() + 6.0, 6.0, rect.height() - 12.0);
    ctx.scene.fill_rounded_rect(bar, 3.0, accent.color());

    let win = Rect::from_xywh(rect.x() + 20.0, rect.y() + 8.0, 76.0, rect.height() - 16.0);
    ctx.scene
        .fill_rounded_rect(win, theme.radius.small, theme.colors.shade);
    ctx.scene.fill_rect(
        Rect::from_xywh(win.x() + 8.0, win.y() + 8.0, 30.0, 3.0),
        theme.colors.text.scale_alpha(0.55),
    );
    for index in 0..2 {
        ctx.scene.fill_rect(
            Rect::from_xywh(
                win.x() + 8.0,
                win.y() + 17.0 + index as f64 * 7.0,
                44.0 - index as f64 * 10.0,
                3.0,
            ),
            theme.colors.dim_text.scale_alpha(0.5),
        );
    }
    ctx.scene.fill_rounded_rect(
        Rect::from_xywh(win.x() + 8.0, win.bottom() - 14.0, 24.0, 8.0),
        theme.radius.small,
        accent.color(),
    );

    let shown = icons.len().min(4) as f64;
    let size = 18.0;
    let gap = 8.0;
    let total = shown * size + (shown - 1.0).max(0.0) * gap;
    let left = rect.right() - 8.0 - total;
    for (index, icon) in icons.iter().take(4).enumerate() {
        let r = Rect::from_xywh(
            left + index as f64 * (size + gap),
            rect.center().y - size / 2.0,
            size,
            size,
        );
        paint_icon_themed(
            ctx,
            *icon,
            r,
            if icon_theme.is_monochrome() {
                theme.colors.text
            } else {
                accent.color()
            },
            icon_theme,
        );
    }
}

/// Szerokość nowoczesnej kontrolki graficznej (karty/miniatury) w wierszu.
fn visual_control_width(row_width: f64, theme: &Theme, fraction: f64, max: f64) -> f64 {
    let pad = 2.0 * theme.metrics.row.pad_x + theme.metrics.row.gap;
    let avail = (row_width - pad).max(240.0);
    (avail * fraction)
        .clamp(260.0, max)
        .min((avail - 170.0).max(220.0))
}

/// Równe prostokąty kart w poziomym rzędzie.
fn visual_card_rects(area: Rect, count: usize, gap: f64) -> Vec<Rect> {
    if count == 0 {
        return Vec::new();
    }
    let width = ((area.width() - gap * (count.saturating_sub(1) as f64)) / count as f64).max(8.0);
    (0..count)
        .map(|index| {
            Rect::from_xywh(
                area.x() + index as f64 * (width + gap),
                area.y(),
                width,
                area.height(),
            )
        })
        .collect()
}

/// Wbudowana grafika pulpitu (podgląd, gdy nie wybrano pliku).
fn paint_builtin_wallpaper(ctx: &mut PaintCtx, rect: Rect, radius: f64, theme: &Theme) {
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let dark = theme.appearance == Appearance::Dark;
    let base = if dark {
        Color::from_rgba8(0x0a, 0x14, 0x24, 0xff)
    } else {
        Color::from_rgba8(0xdc, 0xee, 0xf6, 0xff)
    };
    ctx.scene.fill_rounded_rect(rect, radius, base);
    ctx.scene.push_clip_rounded(rect, radius);
    let accent = theme.colors.accent;
    let violet = Color::from_rgba8(0x7a, 0x5c, 0xf0, 0xff);
    let blue = Color::from_rgba8(0x2e, 0x82, 0xd8, 0xff);
    let alpha = if dark { 0.34 } else { 0.26 };
    let span = rect.width().max(rect.height());
    let blobs = [
        (0.12, 0.88, 0.62, accent),
        (0.86, 0.16, 0.56, accent.lerp(violet, 0.55)),
        (0.62, 0.96, 0.42, accent.lerp(blue, 0.55)),
        (0.10, 0.12, 0.32, accent.lerp(Color::WHITE, 0.35)),
    ];
    for (fx, fy, fr, color) in blobs {
        paint_soft_glow(
            ctx,
            Point::new(rect.x() + rect.width() * fx, rect.y() + rect.height() * fy),
            span * fr,
            color,
            alpha,
        );
    }
    let moon = (rect.height() * 0.30).clamp(16.0, 46.0);
    if rect.width() > moon + 28.0 {
        paint_icon_themed(
            ctx,
            IconName::Moon,
            Rect::from_xywh(rect.right() - moon - 14.0, rect.y() + 12.0, moon, moon),
            accent.lerp(Color::WHITE, 0.45).with_alpha(0.55),
            IconTheme::Monochrome,
        );
    }
    ctx.scene.pop_clip();
}

/// Rysuje obraz wypełniający prostokąt („cover”) z przycięciem do zaokrąglenia.
fn paint_image_cover(ctx: &mut PaintCtx, image: &Arc<ImageData>, rect: Rect, radius: f64) {
    let iw = image.width.max(1) as f64;
    let ih = image.height.max(1) as f64;
    if iw <= 0.0 || ih <= 0.0 {
        return;
    }
    let scale = (rect.width() / iw).max(rect.height() / ih);
    let (w, h) = (iw * scale, ih * scale);
    let dest = Rect::from_xywh(rect.center().x - w / 2.0, rect.center().y - h / 2.0, w, h);
    ctx.scene.push_clip_rounded(rect, radius);
    ctx.scene.image(dest, Arc::clone(image));
    ctx.scene.pop_clip();
}

/// Tło karty graficznej (zaznaczenie akcentem, hover, spoczynek).
fn paint_visual_card_bg(
    ctx: &mut PaintCtx,
    rect: Rect,
    active: bool,
    hovered: bool,
    theme: &Theme,
) {
    let radius = theme.radius.medium;
    if active {
        ctx.scene
            .fill_rounded_rect(rect, radius, theme.colors.accent.scale_alpha(0.16));
        ctx.scene
            .stroke_rounded_rect(rect, radius, 2.0, theme.colors.accent);
    } else if hovered {
        ctx.scene
            .fill_rounded_rect(rect, radius, theme.colors.shade.scale_alpha(1.8));
        ctx.scene
            .stroke_rounded_rect(rect, radius, 1.0, theme.colors.border);
    } else {
        ctx.scene
            .fill_rounded_rect(rect, radius, theme.colors.shade.scale_alpha(0.75));
        ctx.scene
            .stroke_rounded_rect(rect, radius, 1.0, theme.colors.border);
    }
}

/// Galeria miniatur tapet w wierszu „Szybki wybór”.
fn paint_wallpaper_gallery(
    ctx: &mut PaintCtx,
    control: Rect,
    tiles: &[pages::WallpaperTile],
    pointer: Option<Point>,
    theme: &Theme,
) {
    for (tile, rect) in tiles
        .iter()
        .zip(visual_card_rects(control, tiles.len(), 10.0))
    {
        let radius = theme.radius.small.max(8.0);
        let hovered = pointer.is_some_and(|p| rect.contains(p));
        ctx.scene
            .fill_rounded_rect(rect, radius, theme.colors.shade);
        match &tile.path {
            Some(path) => match wallpaper_thumbnail(path) {
                Some(image) => paint_image_cover(ctx, &image, rect, radius),
                None => paint_builtin_wallpaper(ctx, rect, radius, theme),
            },
            None => paint_builtin_wallpaper(ctx, rect, radius, theme),
        }
        let strip_h = 22.0_f64.min(rect.height() * 0.34);
        ctx.scene.push_clip_rounded(rect, radius);
        ctx.scene.fill_rect(
            Rect::from_xywh(rect.x(), rect.bottom() - strip_h, rect.width(), strip_h),
            Color::rgba(0.03, 0.05, 0.08, 0.62),
        );
        ctx.scene.pop_clip();
        let caption = theme.typography.caption.size;
        let label = fit_text(
            &tile.label,
            (rect.width() - 12.0).max(0.0),
            caption,
            weight::MEDIUM,
            ctx.text,
        );
        ctx.label_center(
            rect.center().x,
            rect.bottom() - strip_h / 2.0,
            &label,
            caption,
            weight::MEDIUM,
            Color::rgba(1.0, 1.0, 1.0, 0.95),
        );
        let (width, border) = if tile.selected {
            (2.0, theme.colors.accent)
        } else if hovered {
            (1.5, theme.colors.text.scale_alpha(0.65))
        } else {
            (1.0, theme.colors.border)
        };
        ctx.scene.stroke_rounded_rect(rect, radius, width, border);
        if tile.selected {
            let center = Point::new(rect.right() - 13.0, rect.y() + 13.0);
            ctx.scene.fill_circle(center, 9.0, theme.colors.accent);
            paint_icon_themed(
                ctx,
                IconName::Check,
                Rect::from_xywh(center.x - 5.0, center.y - 5.0, 10.0, 10.0),
                theme.colors.accent_fg,
                IconTheme::Monochrome,
            );
        }
    }
}

/// Graficzny wybór położenia panelu: 4 mini-ekrany z paskiem przy krawędzi.
fn paint_panel_position_cards(
    ctx: &mut PaintCtx,
    control: Rect,
    options: &[String],
    selected: usize,
    pointer: Option<Point>,
    theme: &Theme,
) {
    let rects = visual_card_rects(control, options.len(), 10.0);
    for (index, (rect, label)) in rects.iter().zip(options).enumerate() {
        let active = index == selected;
        let hovered = pointer.is_some_and(|p| rect.contains(p));
        paint_visual_card_bg(ctx, *rect, active, hovered, theme);
        let screen = Rect::from_xywh(
            rect.x() + 8.0,
            rect.y() + 7.0,
            (rect.width() - 16.0).max(12.0),
            (rect.height() - 30.0).max(14.0),
        );
        ctx.scene
            .fill_rounded_rect(screen, 5.0, theme.colors.window_bg.scale_alpha(0.55));
        ctx.scene
            .stroke_rounded_rect(screen, 5.0, 1.0, theme.colors.border.scale_alpha(0.75));
        // Dwie mini-ikonki pulpitu, żeby kafelek czytał się jak ekran.
        for row in 0..2 {
            let icon = Rect::from_xywh(
                screen.x() + 7.0,
                screen.y() + 7.0 + row as f64 * 9.0,
                5.0,
                5.0,
            );
            ctx.scene
                .fill_rounded_rect(icon, 1.5, theme.colors.dim_text.scale_alpha(0.42));
        }
        let thickness = 4.5;
        let bar = match index {
            0 => Rect::from_xywh(screen.x(), screen.y(), screen.width(), thickness),
            1 => Rect::from_xywh(
                screen.x(),
                screen.bottom() - thickness,
                screen.width(),
                thickness,
            ),
            2 => Rect::from_xywh(screen.x(), screen.y(), thickness, screen.height()),
            _ => Rect::from_xywh(
                screen.right() - thickness,
                screen.y(),
                thickness,
                screen.height(),
            ),
        };
        let color = if active {
            theme.colors.accent
        } else {
            theme.colors.dim_text.scale_alpha(0.65)
        };
        ctx.scene.fill_rounded_rect(bar, 2.0, color);
        ctx.label_center(
            rect.center().x,
            rect.bottom() - 14.0,
            label,
            theme.typography.caption.size,
            if active {
                weight::MEDIUM
            } else {
                weight::NORMAL
            },
            if active {
                theme.colors.text
            } else {
                theme.colors.dim_text
            },
        );
    }
}

/// Graficzny wybór wyglądu panelu: pełna belka vs pływająca zaokrąglona.
fn paint_panel_look_cards(
    ctx: &mut PaintCtx,
    control: Rect,
    options: &[String],
    selected: usize,
    pointer: Option<Point>,
    theme: &Theme,
) {
    let rects = visual_card_rects(control, options.len(), 10.0);
    for (index, (rect, label)) in rects.iter().zip(options).enumerate() {
        let active = index == selected;
        let hovered = pointer.is_some_and(|p| rect.contains(p));
        paint_visual_card_bg(ctx, *rect, active, hovered, theme);
        let screen = Rect::from_xywh(
            rect.x() + 8.0,
            rect.y() + 7.0,
            (rect.width() - 16.0).max(12.0),
            (rect.height() - 30.0).max(14.0),
        );
        ctx.scene
            .fill_rounded_rect(screen, 5.0, theme.colors.window_bg.scale_alpha(0.55));
        ctx.scene
            .stroke_rounded_rect(screen, 5.0, 1.0, theme.colors.border.scale_alpha(0.75));
        for row in 0..2 {
            let icon = Rect::from_xywh(
                screen.x() + 9.0,
                screen.y() + 10.0 + row as f64 * 9.0,
                5.0,
                5.0,
            );
            ctx.scene
                .fill_rounded_rect(icon, 1.5, theme.colors.dim_text.scale_alpha(0.42));
        }
        let color = if active {
            theme.colors.accent
        } else {
            theme.colors.dim_text.scale_alpha(0.65)
        };
        if index == 2 {
            // Rozdzielony: cienki górny pasek (Global Menu + tray) i osobny dolny dock.
            let top = Rect::from_xywh(screen.x(), screen.y(), screen.width(), 4.0);
            ctx.scene.fill_rounded_rect(top, 1.5, color);
            let dock_w = (screen.width() * 0.62).max(16.0);
            let dock = Rect::from_xywh(
                screen.center().x - dock_w / 2.0,
                screen.bottom() - 8.5,
                dock_w,
                5.5,
            );
            ctx.scene.fill_rounded_rect(dock, 2.75, color);
        } else {
            let bar = if index == 0 {
                Rect::from_xywh(screen.x(), screen.y(), screen.width(), 5.0)
            } else {
                Rect::from_xywh(
                    screen.x() + 6.0,
                    screen.y() + 6.0,
                    (screen.width() - 12.0).max(8.0),
                    5.5,
                )
            };
            ctx.scene.fill_rounded_rect(bar, 2.5, color);
        }
        ctx.label_center(
            rect.center().x,
            rect.bottom() - 14.0,
            label,
            theme.typography.caption.size,
            if active {
                weight::MEDIUM
            } else {
                weight::NORMAL
            },
            if active {
                theme.colors.text
            } else {
                theme.colors.dim_text
            },
        );
    }
}

struct DesktopHeroLayout {
    preview: Rect,
    info: Rect,
    browse: Rect,
}

fn desktop_hero_layout(
    app: &SettingsApp,
    hero: Rect,
    theme: &Theme,
    text: &dyn TextLayout,
) -> DesktopHeroLayout {
    let pad = 16.0;
    let inner = Rect::from_xywh(
        hero.x() + pad,
        hero.y() + pad,
        (hero.width() - 2.0 * pad).max(1.0),
        (hero.height() - 2.0 * pad).max(1.0),
    );
    let gap = 18.0;
    let max_preview = (inner.height() * 16.0 / 9.0).max(120.0);
    let reserve_info = (inner.width() - 220.0 - gap).max(120.0);
    let preview_w = (inner.width() * 0.40)
        .min(max_preview)
        .min(reserve_info)
        .clamp(120.0_f64.min(inner.width()), inner.width().max(1.0));
    let preview = Rect::from_xywh(inner.x(), inner.y(), preview_w, inner.height());
    let info_x = preview.right() + gap;
    let info = Rect::from_xywh(
        info_x,
        inner.y(),
        (inner.right() - info_x).max(0.0),
        inner.height(),
    );
    let button_h = theme.metrics.button.height.clamp(28.0, 34.0);
    let browse_w = Button::new(app.tr("Browse…")).width(text, theme);
    let browse = Rect::from_xywh(info.x(), inner.bottom() - button_h, browse_w, button_h);
    DesktopHeroLayout {
        preview,
        info,
        browse,
    }
}

fn paint_desktop_hero(app: &SettingsApp, ctx: &mut PaintCtx, hero: Rect, text: &dyn TextLayout) {
    let theme = *ctx.theme;
    paint_frosted_panel(ctx, hero, theme.radius.large);
    let lay = desktop_hero_layout(app, hero, &theme, text);

    // Podgląd pulpitu (16:9): tapeta / wbudowana grafika, ikony i panel.
    let preview_radius = theme.radius.medium;
    let current = if app.demo {
        None
    } else {
        app.desktop_wallpaper.clone()
    };
    let image = current.as_deref().and_then(wallpaper_thumbnail);
    match image {
        Some(image) => {
            ctx.scene
                .fill_rounded_rect(lay.preview, preview_radius, theme.colors.shade);
            paint_image_cover(ctx, &image, lay.preview, preview_radius);
        }
        None => paint_builtin_wallpaper(ctx, lay.preview, preview_radius, &theme),
    }
    ctx.scene.push_clip_rounded(lay.preview, preview_radius);
    paint_desktop_hero_icons(app, ctx, lay.preview);
    paint_desktop_hero_panel(app, ctx, lay.preview);
    ctx.scene.pop_clip();
    ctx.scene
        .stroke_rounded_rect(lay.preview, preview_radius, 1.0, theme.colors.border);

    if lay.info.width() < 60.0 {
        return;
    }
    let caption = theme.typography.caption.size;
    let heading = theme.typography.heading.size;
    let x = lay.info.x();
    let w = lay.info.width();
    let mut y = lay.info.y() + caption * 0.6;
    ctx.label_left(
        x,
        y,
        &app.tr("Desktop preview"),
        caption,
        weight::BOLD,
        theme.colors.accent,
    );
    y += caption * 0.8 + 6.0 + heading * 0.6;
    let name = current
        .as_deref()
        .map(pages::wallpaper_label)
        .unwrap_or_else(|| app.tr("Built-in wallpaper"));
    let name = fit_text(&name, w, heading, weight::BOLD, ctx.text);
    ctx.label_left(x, y, &name, heading, weight::BOLD, theme.colors.text);
    y += heading * 0.6 + 4.0 + caption * 0.65;
    let sub = current
        .as_deref()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| app.tr("Built-in graphic"));
    let sub = fit_text(&sub, w, caption, weight::NORMAL, ctx.text);
    ctx.label_left(x, y, &sub, caption, weight::NORMAL, theme.colors.dim_text);

    let chip_y = (y + caption * 0.75 + 18.0).min(lay.browse.y() - 20.0);
    if chip_y > y + 10.0 {
        let position = match app.panel.position {
            libluna_core::PanelPosition::Top => app.tr("Top"),
            libluna_core::PanelPosition::Bottom => app.tr("Bottom"),
            libluna_core::PanelPosition::Left => app.tr("Left"),
            libluna_core::PanelPosition::Right => app.tr("Right"),
        };
        let look = match app.panel.look {
            libluna_core::PanelLook::Luna => app.tr("Luna"),
            libluna_core::PanelLook::Floating => app.tr("Floating"),
            libluna_core::PanelLook::Split => app.tr("Split"),
        };
        let mut cx = x;
        cx += paint_hero_chip(ctx, cx, chip_y, &position, true, &theme) + 6.0;
        if cx + 60.0 < lay.info.right() {
            cx += paint_hero_chip(ctx, cx, chip_y, &look, false, &theme) + 6.0;
        }
        let size_label = format!("{} px", app.desktop.icon_size.round() as u32);
        if cx + 50.0 < lay.info.right() {
            cx += paint_hero_chip(ctx, cx, chip_y, &size_label, false, &theme) + 6.0;
        }
        if app.desktop.labels && cx + 50.0 < lay.info.right() {
            let _ = paint_hero_chip(ctx, cx, chip_y, &app.tr("Labels"), false, &theme);
        }
    }

    let mut browse = Button::new(app.tr("Browse…")).variant(ButtonVariant::Suggested);
    browse.set_hovered(app.pointer.is_some_and(|p| lay.browse.contains(p)));
    browse.paint(ctx, lay.browse);
}

fn paint_desktop_hero_icons(app: &SettingsApp, ctx: &mut PaintCtx, screen: Rect) {
    let theme = *ctx.theme;
    let inset = 12.0;
    let panel_space = 26.0;
    let content = match app.panel.position {
        libluna_core::PanelPosition::Top => Rect::from_xywh(
            screen.x() + inset,
            screen.y() + panel_space,
            (screen.width() - 2.0 * inset).max(0.0),
            (screen.height() - panel_space - inset).max(0.0),
        ),
        libluna_core::PanelPosition::Bottom => Rect::from_xywh(
            screen.x() + inset,
            screen.y() + inset,
            (screen.width() - 2.0 * inset).max(0.0),
            (screen.height() - panel_space - inset).max(0.0),
        ),
        libluna_core::PanelPosition::Left => Rect::from_xywh(
            screen.x() + panel_space,
            screen.y() + inset,
            (screen.width() - panel_space - inset).max(0.0),
            (screen.height() - 2.0 * inset).max(0.0),
        ),
        libluna_core::PanelPosition::Right => Rect::from_xywh(
            screen.x() + inset,
            screen.y() + inset,
            (screen.width() - panel_space - inset).max(0.0),
            (screen.height() - 2.0 * inset).max(0.0),
        ),
    };
    if content.width() < 60.0 || content.height() < 40.0 {
        return;
    }
    let scale = (app.desktop.icon_size as f64 / 64.0).clamp(0.75, 1.4);
    let icon = (26.0 * scale).clamp(18.0, 36.0);
    let labels = app.desktop.labels;
    let cell_h = icon + if labels { 17.0 } else { 8.0 } + 8.0;
    let cell_w = (icon + 26.0).max(58.0);
    let gap = 6.0;
    let icons = [
        (IconName::Home, "Home"),
        (IconName::Files, "Files"),
        (IconName::Terminal, "Terminal"),
        (IconName::Trash, "Trash"),
    ];
    for (index, (icon_name, label_key)) in icons.iter().enumerate() {
        let column = index % 2;
        let row = index / 2;
        let cell_x = content.x() + column as f64 * (cell_w + gap);
        let cell_y = content.y() + row as f64 * (cell_h + gap);
        if cell_x + cell_w > content.right() + 0.5 || cell_y + cell_h > content.bottom() + 1.0 {
            continue;
        }
        let tile = Rect::from_xywh(cell_x + (cell_w - icon) / 2.0, cell_y, icon, icon);
        ctx.scene.fill_rounded_rect(
            Rect::from_xywh(tile.x(), tile.y() + 1.5, tile.width(), tile.height()),
            theme.radius.small,
            Color::BLACK.with_alpha(0.22),
        );
        ctx.scene.fill_rounded_rect(
            tile,
            theme.radius.small,
            Color::rgba(0.04, 0.07, 0.11, 0.55),
        );
        ctx.scene
            .stroke_rounded_rect(tile, theme.radius.small, 1.0, Color::WHITE.with_alpha(0.22));
        paint_icon(
            ctx,
            *icon_name,
            tile.deflate(Insets::splat(icon * 0.20)),
            Color::WHITE.with_alpha(0.92),
        );
        if labels {
            let caption = (theme.typography.caption.size * 0.82).clamp(8.0, 10.5);
            let label = fit_text(
                &app.tr(*label_key),
                cell_w - 4.0,
                caption,
                weight::MEDIUM,
                ctx.text,
            );
            let text_w = ctx.measure(&label, caption, weight::MEDIUM);
            let pill = Rect::from_xywh(
                tile.center().x - text_w / 2.0 - 4.0,
                tile.bottom() + 3.0,
                text_w + 8.0,
                caption + 5.0,
            );
            ctx.scene
                .fill_rounded_rect(pill, 4.0, Color::BLACK.with_alpha(0.42));
            ctx.label_center(
                pill.center().x,
                pill.center().y,
                &label,
                caption,
                weight::MEDIUM,
                Color::WHITE.with_alpha(0.96),
            );
        }
    }
}

fn paint_desktop_hero_panel(app: &SettingsApp, ctx: &mut PaintCtx, screen: Rect) {
    let theme = *ctx.theme;
    if app.panel.look == libluna_core::PanelLook::Split {
        paint_desktop_hero_split_panel(app, ctx, screen);
        return;
    }
    let position = app.panel.position;
    let floating = app.panel.look == libluna_core::PanelLook::Floating;
    let margin = if floating { 7.0 } else { 0.0 };
    let horizontal = position.is_horizontal();
    let thickness = if horizontal {
        (screen.height() * 0.12).clamp(15.0, 20.0)
    } else {
        (screen.width() * 0.075).clamp(15.0, 20.0)
    };
    let bar = match position {
        libluna_core::PanelPosition::Top => Rect::from_xywh(
            screen.x() + margin,
            screen.y() + margin,
            (screen.width() - 2.0 * margin).max(0.0),
            thickness,
        ),
        libluna_core::PanelPosition::Bottom => Rect::from_xywh(
            screen.x() + margin,
            screen.bottom() - margin - thickness,
            (screen.width() - 2.0 * margin).max(0.0),
            thickness,
        ),
        libluna_core::PanelPosition::Left => Rect::from_xywh(
            screen.x() + margin,
            screen.y() + margin,
            thickness,
            (screen.height() - 2.0 * margin).max(0.0),
        ),
        libluna_core::PanelPosition::Right => Rect::from_xywh(
            screen.right() - margin - thickness,
            screen.y() + margin,
            thickness,
            (screen.height() - 2.0 * margin).max(0.0),
        ),
    };
    let radius = if floating { thickness / 2.0 } else { 0.0 };
    if floating {
        ctx.scene.fill_rounded_rect(
            Rect::from_xywh(bar.x(), bar.y() + 1.5, bar.width(), bar.height()),
            radius,
            Color::BLACK.with_alpha(0.16),
        );
    }
    let fill = frosted_bg(&theme, theme.colors.headerbar_bg);
    ctx.scene.fill_rounded_rect(bar, radius, fill);
    ctx.scene
        .stroke_rounded_rect(bar, radius, 1.0, theme.colors.border.scale_alpha(0.8));
    if horizontal {
        let cy = bar.center().y;
        let dot = (thickness * 0.14).clamp(2.0, 3.0);
        ctx.scene.fill_circle(
            Point::new(bar.x() + thickness * 0.55, cy),
            dot,
            theme.colors.accent,
        );
        let pill_h = (thickness * 0.36).clamp(4.0, 7.0);
        let pill_w = (bar.width() * 0.10).clamp(16.0, 36.0);
        ctx.scene.fill_rounded_rect(
            Rect::from_xywh(
                bar.x() + thickness * 0.95,
                cy - pill_h / 2.0,
                pill_w,
                pill_h,
            ),
            pill_h / 2.0,
            theme.colors.accent.scale_alpha(0.45),
        );
        let clock_w = (bar.width() * 0.13).clamp(34.0, 58.0);
        let clock_h = (thickness * 0.64).clamp(9.0, 13.0);
        let clock = Rect::from_xywh(
            bar.center().x - clock_w / 2.0,
            cy - clock_h / 2.0,
            clock_w,
            clock_h,
        );
        ctx.scene
            .fill_rounded_rect(clock, clock_h / 2.0, theme.colors.shade.scale_alpha(1.4));
        let time_size = (clock_h * 0.78).clamp(7.0, 10.0);
        if clock_w > 34.0 {
            ctx.label_center(
                clock.center().x,
                clock.center().y,
                "12:30",
                time_size,
                weight::MEDIUM,
                theme.colors.text,
            );
        }
        let tray_right = bar.right() - thickness * 0.5;
        if app.panel.tray.labels() {
            for index in 0..2 {
                let x = tray_right - index as f64 * (thickness * 1.55);
                if x - 16.0 < clock.right() + 4.0 {
                    break;
                }
                ctx.scene.fill_circle(
                    Point::new(x, cy),
                    dot * 0.65,
                    theme.colors.text.scale_alpha(0.8),
                );
                ctx.scene.fill_rounded_rect(
                    Rect::from_xywh(x - 15.0, cy - 1.5, 10.0, 3.0),
                    1.5,
                    theme.colors.dim_text.scale_alpha(0.65),
                );
            }
        } else {
            for index in 0..3 {
                let x = tray_right - index as f64 * (thickness * 0.55);
                ctx.scene.fill_circle(
                    Point::new(x, cy),
                    dot * 0.65,
                    theme.colors.dim_text.scale_alpha(0.8),
                );
            }
        }
    } else {
        let cx = bar.center().x;
        let dot = (thickness * 0.16).clamp(2.2, 3.2);
        ctx.scene.fill_circle(
            Point::new(cx, bar.y() + thickness * 0.55),
            dot,
            theme.colors.accent,
        );
        for index in 0..3 {
            let y = bar.y() + thickness * 1.15 + index as f64 * (thickness * 0.55);
            if y > bar.bottom() - thickness * 0.4 {
                break;
            }
            ctx.scene.fill_circle(
                Point::new(cx, y),
                dot * 0.65,
                theme.colors.dim_text.scale_alpha(0.8),
            );
        }
        ctx.scene.fill_circle(
            Point::new(cx, bar.bottom() - thickness * 0.55),
            dot * 0.75,
            theme.colors.text.scale_alpha(0.75),
        );
    }
}

fn paint_desktop_hero_split_panel(app: &SettingsApp, ctx: &mut PaintCtx, screen: Rect) {
    let theme = *ctx.theme;
    let fill = frosted_bg(&theme, theme.colors.headerbar_bg);

    // 1) Górny pasek systemowy (Global Menu + zegar + tray).
    let top_h = (screen.height() * 0.10).clamp(13.0, 17.0);
    let top = Rect::from_xywh(screen.x(), screen.y(), screen.width(), top_h);
    ctx.scene.fill_rect(top, fill);
    ctx.scene.fill_rect(
        Rect::from_xywh(top.x(), top.bottom() - 1.0, top.width(), 1.0),
        theme.colors.border.scale_alpha(0.8),
    );
    let cy = top.center().y;
    let dot = (top_h * 0.15).clamp(1.8, 2.6);
    ctx.scene
        .fill_circle(Point::new(top.x() + top_h * 0.55, cy), dot, theme.colors.accent);
    // Pozycje Global Menu po lewej.
    if app.panel.shows_global_menu() {
        let mut mx = top.x() + top_h * 1.0;
        for (i, w) in [22.0, 16.0, 18.0, 15.0].into_iter().enumerate() {
            if mx + w > top.center().x - 20.0 {
                break;
            }
            let h = if i == 0 { 4.2 } else { 3.2 };
            let c = if i == 0 {
                theme.colors.text.scale_alpha(0.85)
            } else {
                theme.colors.dim_text.scale_alpha(0.65)
            };
            ctx.scene
                .fill_rounded_rect(Rect::from_xywh(mx, cy - h / 2.0, w, h), h / 2.0, c);
            mx += w + 6.0;
        }
    }
    // Prawa strona: tray + zegar.
    let mut tx = top.right() - top_h * 0.55;
    for _ in 0..3 {
        ctx.scene
            .fill_circle(Point::new(tx, cy), dot * 0.72, theme.colors.dim_text.scale_alpha(0.85));
        tx -= top_h * 0.55;
    }

    // 2) Osobny pływający Dock na wybranej krawędzi (dół/lewo/prawo).
    let dock_pos = app.panel.dock_position();
    let margin = 6.0;
    let dock = match dock_pos {
        libluna_core::PanelPosition::Left => {
            let w = (screen.width() * 0.068).clamp(14.0, 18.0);
            let h = ((screen.height() - top_h) * 0.56).clamp(44.0, 96.0);
            Rect::from_xywh(
                screen.x() + margin,
                top.bottom() + (screen.height() - top_h - h) / 2.0,
                w,
                h,
            )
        }
        libluna_core::PanelPosition::Right => {
            let w = (screen.width() * 0.068).clamp(14.0, 18.0);
            let h = ((screen.height() - top_h) * 0.56).clamp(44.0, 96.0);
            Rect::from_xywh(
                screen.right() - margin - w,
                top.bottom() + (screen.height() - top_h - h) / 2.0,
                w,
                h,
            )
        }
        _ => {
            let h = (screen.height() * 0.13).clamp(16.0, 22.0);
            let w = (screen.width() * 0.44).clamp(72.0, 148.0);
            Rect::from_xywh(
                screen.center().x - w / 2.0,
                screen.bottom() - margin - h,
                w,
                h,
            )
        }
    };
    let radius = dock.width().min(dock.height()) * 0.42;
    ctx.scene.fill_rounded_rect(
        Rect::from_xywh(dock.x(), dock.y() + 1.5, dock.width(), dock.height()),
        radius,
        Color::BLACK.with_alpha(0.18),
    );
    ctx.scene.fill_rounded_rect(dock, radius, fill);
    ctx.scene
        .stroke_rounded_rect(dock, radius, 1.0, theme.colors.border.scale_alpha(0.85));

    let count = 5;
    if dock_pos.is_horizontal() {
        let icon_s = (dock.height() * 0.56).clamp(7.0, 12.0);
        let gap = 5.0;
        let total = count as f64 * icon_s + (count - 1) as f64 * gap;
        let start = dock.center().x - total / 2.0;
        for i in 0..count {
            let r = Rect::from_xywh(
                start + i as f64 * (icon_s + gap),
                dock.center().y - icon_s / 2.0,
                icon_s,
                icon_s,
            );
            let col = if i == 0 {
                theme.colors.accent
            } else {
                theme.colors.text.scale_alpha(0.32 + (i % 2) as f32 * 0.18)
            };
            ctx.scene.fill_rounded_rect(r, 3.0, col);
        }
    } else {
        let icon_s = (dock.width() * 0.56).clamp(7.0, 11.0);
        let gap = 5.0;
        let total = count as f64 * icon_s + (count - 1) as f64 * gap;
        let start = dock.center().y - total / 2.0;
        for i in 0..count {
            let r = Rect::from_xywh(
                dock.center().x - icon_s / 2.0,
                start + i as f64 * (icon_s + gap),
                icon_s,
                icon_s,
            );
            let col = if i == 0 {
                theme.colors.accent
            } else {
                theme.colors.text.scale_alpha(0.32 + (i % 2) as f32 * 0.18)
            };
            ctx.scene.fill_rounded_rect(r, 3.0, col);
        }
    }
}

/// Prostokąty okna.
pub struct Layout {
    pub header: Rect,
    pub sidebar: Rect,
    /// Pole wyszukiwania stron u góry sidebara.
    pub search: Rect,
    /// Wiersz konta użytkownika pod wyszukiwarką.
    pub account: Rect,
    pub nav: Rect,
    pub content: Rect,
    pub viewport: Rect,
}

pub fn layout(size: Size, theme: &Theme) -> Layout {
    // Ta sama wysokość belki co w pozostałych aplikacjach libLuny (token motywu).
    let header_h = theme.metrics.headerbar.height;
    let header = Rect::from_xywh(0.0, 0.0, size.width, header_h);
    let sidebar_w = SIDEBAR_W.min((size.width * 0.34).max(220.0));
    let sidebar = Rect::from_xywh(
        0.0,
        header.bottom(),
        sidebar_w,
        (size.height - header_h).max(0.0),
    );
    let pad = 12.0;
    let search = Rect::from_xywh(
        sidebar.x() + pad,
        sidebar.y() + 10.0,
        (sidebar.width() - 2.0 * pad).max(0.0),
        SEARCH_H,
    );
    let account = Rect::from_xywh(
        sidebar.x() + pad * 0.5,
        search.bottom() + 12.0,
        (sidebar.width() - pad).max(0.0),
        ACCOUNT_H,
    );
    let nav_top = account.bottom() + 10.0;
    let nav = Rect::from_xywh(
        sidebar.x() + pad * 0.5,
        nav_top,
        (sidebar.width() - pad).max(0.0),
        (sidebar.bottom() - 16.0 - nav_top).max(0.0),
    );
    let content = Rect::from_xywh(
        sidebar.right(),
        header.bottom(),
        (size.width - sidebar.width()).max(0.0),
        (size.height - header_h).max(0.0),
    );
    // Treść bez dużego nagłówka strony — karty zaczynają się od razu pod belką.
    let pad_x = 24.0_f64.min((content.width() * 0.045).max(14.0));
    let pad_top = 14.0;
    let pad_bottom = 16.0;
    let viewport = Rect::from_xywh(
        content.x() + pad_x,
        content.y() + pad_top,
        (content.width() - 2.0 * pad_x).max(0.0),
        (content.height() - pad_top - pad_bottom).max(0.0),
    );
    Layout {
        header,
        sidebar,
        search,
        account,
        nav,
        content,
        viewport,
    }
}

/// Prostokąt listy stron przesunięty o przewinięcie sidebara.
fn nav_content(app: &SettingsApp, lay: &Layout) -> Rect {
    Rect::from_xywh(
        lay.nav.x(),
        lay.nav.y() - app.nav_scroll,
        lay.nav.width(),
        lay.nav.height(),
    )
}

/// Przewija sidebar tak, żeby wybrana strona była widoczna.
fn reveal_nav(app: &mut SettingsApp, lay: &Layout, theme: &Theme) {
    let Some(selected) = app.nav.selected() else {
        return;
    };
    let content = nav_content(app, lay);
    let Some(row) = app
        .nav
        .rows(content, theme)
        .into_iter()
        .find(|row| row.entry == selected)
    else {
        return;
    };
    let max = (app.nav.height(theme) - lay.nav.height()).max(0.0);
    if row.rect.y() < lay.nav.y() {
        app.nav_scroll = (app.nav_scroll + row.rect.y() - lay.nav.y()).max(0.0);
    } else if row.rect.bottom() > lay.nav.bottom() {
        app.nav_scroll = (app.nav_scroll + row.rect.bottom() - lay.nav.bottom()).min(max);
    }
}

/// Identyfikatory akcji paska narzędzi.
const TOOLBAR_SEARCH: usize = 0;
const TOOLBAR_INFO: usize = 1;

/// Pasek narzędzi nad treścią (widget libLuny): pigułka tytułu, „wstecz”, wyszukiwarka, Info.
fn settings_toolbar(app: &SettingsApp) -> Toolbar {
    let (title, icon) = if app.page == Page::Plugins {
        if let Some(plugin) = app
            .plugin_detail
            .as_deref()
            .and_then(|id| app.plugins.iter().find(|plugin| plugin.id == id))
        {
            (plugin.name.clone(), IconName::Component)
        } else {
            (app.tr(app.page.title_key()), app.page.icon())
        }
    } else {
        (app.tr(app.page.title_key()), app.page.icon())
    };
    Toolbar::new()
        .title(title)
        .icon(icon)
        .back(app.can_go_back())
        .action(
            ToolbarAction::new(TOOLBAR_SEARCH, IconName::Search).active(app.nav_query.is_focused()),
        )
        .action(
            ToolbarAction::new(TOOLBAR_INFO, IconName::Info)
                .filled(true)
                .active(app.info_sheet.is_open()),
        )
}

/// Obszar paska narzędzi: część nagłówka po stronie treści, do miejsca przed
/// standardowymi kontrolkami okna.
fn toolbar_rect(lay: &Layout, theme: &Theme) -> Rect {
    let content = settings_header_bar()
        .controls_layout(lay.header, theme)
        .content;
    let right = content.right().min(lay.header.right());
    Rect::from_xywh(
        lay.content.x(),
        lay.header.y(),
        (right - lay.content.x()).max(0.0),
        lay.header.height(),
    )
}

fn toolbar_layout(
    toolbar: &Toolbar,
    lay: &Layout,
    theme: &Theme,
    text: &dyn TextLayout,
) -> ToolbarLayout {
    toolbar.layout(toolbar_rect(lay, theme), theme, text)
}

/// Rysuje całą klatkę.
pub fn paint(
    app: &SettingsApp,
    scene: &mut Scene,
    size: Size,
    theme: &Theme,
    text: &dyn TextLayout,
) {
    let lay = layout(size, theme);
    let mut ctx = PaintCtx::new(scene, theme, text);

    ctx.scene
        .fill_rect(Rect::from_size(size), theme.colors.window_bg);
    // Motywy z `effects.glass` (np. Aurora) dostają miękkie plamy tła pod półprzezroczystymi kartami.
    if theme.glass > 0.01 {
        paint_glass_backdrop(&mut ctx, Rect::from_size(size));
    }

    // Nagłówek okna — zunifikowany z ciałem okna (macOS-like). Rysujemy go jako pierwszy,
    // żeby panel boczny mógł sięgać górnej krawędzi okna bez poziomej „szczeliny”.
    let header_bar = settings_header_bar();
    header_bar.paint(&mut ctx, lay.header, app.hover_control);

    // Sidebar: lekko przytłumione tło (subtelna „vibrancy” zamiast ostrego podziału),
    // pełna wysokość okna — jego górny fragment zastępuje tło nagłówka po lewej.
    let sidebar_bg = if theme.glass > 0.01 {
        theme.colors.sidebar_bg
    } else {
        theme.colors.sidebar_bg.lerp(theme.colors.window_bg, 0.28)
    };
    ctx.scene.fill_rect(
        Rect::from_xywh(lay.sidebar.x(), 0.0, lay.sidebar.width(), size.height),
        sidebar_bg,
    );
    ctx.scene.fill_rect(
        Rect::from_xywh(lay.sidebar.right() - 1.0, 0.0, 1.0, size.height),
        theme.colors.border.scale_alpha(0.8),
    );
    let mut search = app.nav_query.clone();
    search.set_hover_clear(
        app.pointer
            .is_some_and(|p| app.nav_query.clear_at(lay.search, theme, p)),
    );
    search.paint(&mut ctx, lay.search);

    // Konto użytkownika (klik prowadzi do strony Użytkownicy).
    if app.pointer.is_some_and(|p| lay.account.contains(p)) {
        ctx.scene
            .fill_rounded_rect(lay.account, theme.radius.medium, theme.colors.shade);
    }
    let avatar_side = 36.0;
    let avatar_rect = Rect::from_xywh(
        lay.account.x() + 6.0,
        lay.account.center().y - avatar_side / 2.0,
        avatar_side,
        avatar_side,
    );
    let initials = app
        .user
        .chars()
        .next()
        .map(|ch| ch.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "?".to_owned());
    paint_avatar_control(&mut ctx, avatar_rect, app.avatar.as_ref(), &initials, theme);
    let account_text_x = avatar_rect.right() + 12.0;
    ctx.label_left(
        account_text_x,
        lay.account.center().y - 9.0,
        &app.user,
        theme.typography.body.size,
        weight::MEDIUM,
        theme.colors.text,
    );
    ctx.label_left(
        account_text_x,
        lay.account.center().y + 10.0,
        &app.tr("User account"),
        theme.typography.caption.size,
        weight::NORMAL,
        theme.colors.dim_text,
    );
    let account_chevron = Rect::from_xywh(
        lay.account.right() - 24.0,
        lay.account.center().y - 7.0,
        14.0,
        14.0,
    );
    paint_icon_themed(
        &mut ctx,
        IconName::ChevronRight,
        account_chevron,
        theme.colors.dim_text,
        IconTheme::Monochrome,
    );

    // Pasek narzędzi nad treścią: pigułka z tytułem zakładki, wyszukiwarka, info
    // i standardowe kontrolki okna libLuny.
    let header_layout = header_bar.controls_layout(lay.header, theme);
    let toolbar = settings_toolbar(app);
    toolbar.paint(
        &mut ctx,
        toolbar_rect(&lay, theme),
        ToolbarState::pointer(app.pointer),
    );

    let title_left = header_layout.content.x() + 8.0;
    let title_right = (lay.sidebar.right() - 12.0).max(title_left);
    let title_size = theme.typography.body.size;
    let title = fit_text(
        &app.title,
        (title_right - title_left - 24.0).max(0.0),
        title_size,
        weight::MEDIUM,
        ctx.text,
    );
    let moon = Rect::from_xywh(title_left, lay.header.center().y - 8.0, 16.0, 16.0);
    paint_icon_themed(
        &mut ctx,
        IconName::Moon,
        moon,
        theme.colors.accent,
        IconTheme::Monochrome,
    );
    ctx.label_left(
        moon.right() + 8.0,
        lay.header.center().y,
        &title,
        title_size,
        weight::MEDIUM,
        theme.colors.text,
    );

    // Nawigacja.
    ctx.scene.push_clip(lay.nav);
    app.nav.paint(&mut ctx, nav_content(app, &lay));
    ctx.scene.pop_clip();
    let nav_max = (app.nav.height(theme) - lay.nav.height()).max(0.0);
    if nav_max > 0.5 {
        let track = Rect::from_xywh(
            lay.sidebar.right() - 5.0,
            lay.nav.y(),
            3.0,
            lay.nav.height(),
        );
        let total = app.nav.height(theme);
        let knob_h = (lay.nav.height() * lay.nav.height() / total).max(24.0);
        let y = lay.nav.y()
            + (lay.nav.height() - knob_h) * (app.nav_scroll.clamp(0.0, nav_max) / nav_max);
        ctx.scene.fill_rounded_rect(track, 1.5, theme.colors.shade);
        ctx.scene.fill_rounded_rect(
            Rect::from_xywh(track.x(), y, 3.0, knob_h),
            1.5,
            theme.colors.dim_text.scale_alpha(0.55),
        );
    }

    // Zawartość strony albo wyniki globalnego wyszukiwania.
    let groups = pages::display_groups(app);
    let heights = row_heights(&groups, theme);
    let page = preferences_page(&groups, &heights);
    let row_h = row_height(theme);
    let viewport = content_viewport(app, lay.viewport);
    let mut scroll = app.scroll;
    scroll.set_content_height(page.content_height(row_h, theme));
    let offset = scroll.offset().min(scroll.max_offset(viewport));
    scroll.set_offset(offset, viewport);
    let area = Rect::from_xywh(
        viewport.x(),
        viewport.y() - offset,
        viewport.width(),
        scroll.content_height().max(viewport.height()),
    );

    if let Some(hero) = desktop_hero_rect(app, lay.viewport) {
        paint_desktop_hero(app, &mut ctx, hero, text);
    } else if let Some(hero) = displays_hero_rect(app, lay.viewport) {
        paint_displays_hero(app, &mut ctx, hero);
    } else if let Some(hero) = sound_hero_rect(app, lay.viewport) {
        paint_sound_hero(app, &mut ctx, hero);
    } else if let Some(hero) = network_hero_rect(app, lay.viewport) {
        paint_network_hero(app, &mut ctx, hero);
    } else if let Some(hero) = bluetooth_hero_rect(app, lay.viewport) {
        paint_bluetooth_hero(app, &mut ctx, hero);
    } else if let Some(hero) = input_hero_rect(app, lay.viewport) {
        paint_input_hero(app, &mut ctx, hero);
    } else if let Some(hero) = workspaces_hero_rect(app, lay.viewport) {
        paint_workspaces_hero(app, &mut ctx, hero);
    } else if let Some(hero) = login_hero_rect(app, lay.viewport) {
        paint_login_hero(app, &mut ctx, hero);
    } else if let Some(hero) = lock_hero_rect(app, lay.viewport) {
        paint_lock_hero(app, &mut ctx, hero);
    } else if let Some(hero) = default_apps_hero_rect(app, lay.viewport) {
        paint_default_apps_hero(app, &mut ctx, hero);
    } else if let Some(hero) = shortcuts_hero_rect(app, lay.viewport) {
        paint_shortcuts_hero(app, &mut ctx, hero);
    } else if let Some(hero) = users_hero_rect(app, lay.viewport) {
        paint_users_hero(app, &mut ctx, hero);
    } else if let Some(hero) = storage_hero_rect(app, lay.viewport) {
        paint_storage_hero(app, &mut ctx, hero);
    } else if let Some(hero) = notifications_hero_rect(app, lay.viewport) {
        paint_notifications_hero(app, &mut ctx, hero);
    } else if let Some(hero) = security_hero_rect(app, lay.viewport) {
        paint_security_hero(app, &mut ctx, hero);
    } else if let Some(hero) = language_hero_rect(app, lay.viewport) {
        paint_language_hero(app, &mut ctx, hero);
    } else if let Some(hero) = accessibility_hero_rect(app, lay.viewport) {
        paint_accessibility_hero(app, &mut ctx, hero);
    } else if let Some(hero) = power_hero_rect(app, lay.viewport) {
        paint_power_hero(app, &mut ctx, hero);
    } else if let Some(hero) = printers_hero_rect(app, lay.viewport) {
        paint_printers_hero(app, &mut ctx, hero);
    } else if let Some(hero) = system_hero_rect(app, lay.viewport) {
        paint_system_hero(app, &mut ctx, hero);
    } else if let Some(hero) = about_hero_rect(app, lay.viewport) {
        paint_about_hero(app, &mut ctx, hero);
    }

    ctx.scene.push_clip(viewport);
    let contents = page.paint(&mut ctx, area, row_h);
    for (group_index, (group, content)) in groups.iter().zip(contents.iter()).enumerate() {
        let group_heights = heights.get(group_index).map(Vec::as_slice).unwrap_or(&[]);
        let rects = PreferencesGroup::row_rects(*content, group_heights);
        for (index, row) in group.rows.iter().enumerate() {
            if let Some(rect) = rects.get(index) {
                paint_row(
                    &mut ctx,
                    row,
                    *rect,
                    index + 1 == group.rows.len(),
                    app.icons.theme,
                    app.pointer,
                );
            }
        }
    }
    ctx.scene.pop_clip();
    scroll.paint_scrollbar(
        &mut ctx,
        edge_scrollbar_viewport(viewport, Rect::from_size(size), theme),
    );

    if app.info_sheet.is_open() || app.info_sheet.progress() > 0.001 {
        app.info_sheet.paint(&mut ctx, size);
        paint_info_sheet(app, &mut ctx, size);
    }
    if app.picker.is_some() {
        paint_picker(app, &mut ctx, size);
    }
    if app.editor.is_some() {
        paint_editor(app, &mut ctx, size);
    }
    if app.wallpaper_picker.is_some() {
        paint_wallpaper_picker(app, &mut ctx, size);
    }
    if app.wifi_prompt.is_some() {
        paint_wifi_prompt(app, &mut ctx, size);
    }
    if app.wired_editor.is_some() {
        paint_wired_editor(app, &mut ctx, size);
    }
    if app.admin.is_some() {
        paint_admin(app, &mut ctx, size);
    }
    if app.account_form.is_some() {
        paint_account(app, &mut ctx, size);
    }
    if app.avatar_editor.is_some() {
        paint_avatar_editor(app, &mut ctx, size);
    }
    if app.shortcut_record.is_some() {
        paint_shortcut_record(app, &mut ctx, size);
    }
    app.status.paint(&mut ctx, size);
}

fn preferences_page(groups: &[Group], heights: &[Vec<f64>]) -> PreferencesPage {
    let mut page = PreferencesPage::new();
    for (group, heights) in groups.iter().zip(heights.iter()) {
        page = page.add_sized(
            PreferencesGroup::new(group.title.clone()),
            heights.iter().copied(),
        );
    }
    page
}

/// Czy kliknięcie w dowolnym miejscu wiersza wykonuje jego akcję?
/// Tylko takie wiersze podświetlają się pod kursorem w całości.
fn row_is_clickable(row: &pages::Row) -> bool {
    match &row.control {
        Control::None | Control::Value(_) => row.action != Action::None,
        Control::Select { .. }
        | Control::Switch(_)
        | Control::Check(_)
        | Control::Wallpaper { .. }
        | Control::WallpaperGallery { .. }
        | Control::PanelPosition { .. }
        | Control::PanelLook { .. }
        | Control::Avatar { .. }
        | Control::Chevron
        | Control::IconButton(_)
        | Control::ThemePreview { .. } => true,
        _ => false,
    }
}

/// Przycisk dialogu z podświetleniem wyliczonym z pozycji kursora.
fn dialog_button(
    app: &SettingsApp,
    rect: Rect,
    label: impl Into<String>,
    variant: ButtonVariant,
) -> Button {
    let mut button = Button::new(label).variant(variant);
    button.set_hovered(app.pointer.is_some_and(|p| rect.contains(p)));
    button
}

/// Szerokość elementu wiodącego (kafelek ikony / glif) w wierszu.
const LEADING_W: f64 = 48.0;
const LEADING_TILE: f64 = 38.0;

/// Rysuje kafelek ikony albo glif („Aa”, „{}”) po lewej stronie wiersza.
fn paint_leading(ctx: &mut PaintCtx, leading: &RowLeading, rect: Rect, theme: &Theme) {
    let tile = Rect::from_xywh(
        rect.x() + theme.metrics.row.pad_x,
        rect.center().y - LEADING_TILE / 2.0,
        LEADING_TILE,
        LEADING_TILE,
    );
    match leading {
        RowLeading::Icon(icon) => {
            IconTile::new(*icon)
                .style(IconTileStyle::Neutral)
                .icon_ratio(0.56)
                .paint(ctx, tile);
        }
        RowLeading::Text(text) => {
            ctx.scene
                .fill_rounded_rect(tile, theme.radius.medium, theme.colors.shade);
            let size = (theme.typography.body.size * 1.05).clamp(14.0, 20.0);
            ctx.label_center(
                tile.center().x,
                tile.center().y,
                text,
                size,
                weight::MEDIUM,
                theme.colors.text,
            );
        }
    }
}

fn paint_row(
    ctx: &mut PaintCtx,
    row: &pages::Row,
    rect: Rect,
    last: bool,
    icon_theme: IconTheme,
    pointer: Option<Point>,
) {
    let theme = *ctx.theme;
    let hovered = pointer.is_some_and(|p| rect.contains(p));
    if hovered && row_is_clickable(row) {
        let highlight = Rect::from_xywh(
            rect.x() + 6.0,
            rect.y() + 3.0,
            (rect.width() - 12.0).max(0.0),
            (rect.height() - 6.0).max(0.0),
        );
        ctx.scene
            .fill_rounded_rect(highlight, theme.radius.medium, hover_fill(&theme));
    }
    let leading_w = if let Some(leading) = &row.leading {
        paint_leading(ctx, leading, rect, &theme);
        LEADING_W
    } else {
        0.0
    };
    // Subtelny podział wierszy; przy ikonie wiodącej linia zaczyna się pod tekstem
    // (jak w nowoczesnych listach ustawień), a nie pod ikoną.
    if !last {
        let pad = theme.metrics.group.pad_x + 4.0;
        let start = rect.x() + pad + leading_w;
        ctx.scene.fill_rect(
            Rect::from_xywh(
                start,
                rect.bottom() - 1.0,
                (rect.right() - pad - start).max(0.0),
                1.0,
            ),
            theme.colors.border.scale_alpha(0.42),
        );
    }

    let width = control_width(&row.control, rect.width(), &theme, ctx.text);
    let text_w =
        (rect.width() - 2.0 * theme.metrics.row.pad_x - leading_w - width - theme.metrics.row.gap)
            .max(0.0);
    let title = fit_text(
        &row.title,
        text_w,
        theme.typography.body.size,
        weight::NORMAL,
        ctx.text,
    );
    let subtitle = row.subtitle.as_ref().map(|subtitle| {
        fit_text(
            subtitle,
            text_w,
            theme.typography.caption.size,
            weight::NORMAL,
            ctx.text,
        )
    });
    let mut action_row = ActionRow::new(title).leading(leading_w);
    if let Some(subtitle) = subtitle {
        action_row = action_row.subtitle(subtitle);
    }
    let suffix = action_row.paint(ctx, rect, width);
    let control = control_rect_for(&row.control, rect, &theme, ctx.text, width);
    let control_hovered = pointer.is_some_and(|p| control.contains(p));
    match &row.control {
        Control::None => {}
        Control::Chevron => {
            let chevron = Rect::from_xywh(suffix.right() - 16.0, rect.center().y - 8.0, 16.0, 16.0);
            paint_icon_themed(
                ctx,
                IconName::ChevronRight,
                chevron,
                if hovered || control_hovered {
                    theme.colors.text
                } else {
                    theme.colors.dim_text
                },
                IconTheme::Monochrome,
            );
        }
        Control::Value(value) => ctx.label_right(
            suffix.right(),
            rect.center().y,
            value,
            theme.typography.body.size,
            weight::NORMAL,
            theme.colors.text,
        ),
        Control::Switch(on) => {
            let mut switch = Switch::new(*on);
            switch.set_hovered(control_hovered);
            switch.paint(ctx, control);
        }
        Control::Slider { value, .. } => {
            let percent = (value * 100.0).round() as i64;
            ctx.label_right(
                suffix.right(),
                rect.y() + 16.0,
                &format!("{percent}%"),
                theme.typography.caption.size,
                weight::MEDIUM,
                theme.colors.dim_text,
            );
            Slider::new(*value).paint(ctx, control);
        }
        Control::Segmented {
            options, selected, ..
        } => {
            let mut switcher = ViewSwitcher::new(options.clone());
            switcher.set_selected(*selected);
            let hover = pointer.and_then(|p| switcher.index_at(control, p));
            switcher.set_hovered(hover);
            switcher.paint(ctx, control);
        }
        Control::Accents { selected, .. } => {
            let mut swatches =
                ColorSwatches::new(libluna_core::Accent::ALL.iter().map(|a| a.color()))
                    .dot(24.0)
                    .gap(12.0)
                    .selected(Some(*selected));
            swatches.set_hovered(pointer.and_then(|p| swatches.index_at(control, p)));
            swatches.paint(ctx, control);
        }
        Control::ThemeCards {
            options, selected, ..
        } => {
            let n = options.len().max(1) as f64;
            let gap = 12.0;
            let tile_w = ((control.width() - gap * (n - 1.0)) / n).max(48.0);
            for (index, option) in options.iter().enumerate() {
                let tile_rect = Rect::from_xywh(
                    control.x() + index as f64 * (tile_w + gap),
                    control.y(),
                    tile_w,
                    control.height(),
                );
                let preview = match index {
                    0 => AppearancePreview::Light,
                    1 => AppearancePreview::Dark,
                    _ => AppearancePreview::System,
                };
                let mut tile =
                    AppearanceTile::new(preview, option.clone()).selected(index == *selected);
                tile.set_hovered(pointer.is_some_and(|p| tile_rect.contains(p)));
                tile.paint(ctx, tile_rect);
            }
        }
        Control::Check(checked) => {
            let mut check = CheckButton::new(String::new());
            check.set_checked(*checked);
            check.set_hovered(control_hovered);
            check.paint(ctx, control);
        }
        Control::Select { value } => {
            let mut button = Button::new(value.clone()).dropdown(true);
            button.set_hovered(control_hovered);
            button.paint(ctx, control);
        }
        Control::IconStrip(icons) => {
            let size = 20.0;
            let gap = 8.0;
            for (index, icon) in icons.iter().enumerate() {
                let r = Rect::from_xywh(
                    control.x() + index as f64 * (size + gap),
                    control.center().y - size / 2.0,
                    size,
                    size,
                );
                paint_icon_themed(ctx, *icon, r, theme.colors.text, icon_theme);
                if pointer.is_some_and(|p| r.contains(p)) {
                    ctx.scene.stroke_rounded_rect(
                        r,
                        theme.radius.small,
                        1.5,
                        theme.colors.text.scale_alpha(0.55),
                    );
                }
            }
        }
        Control::ThemePreview { accent, icons, on } => {
            let (sw_w, sw_h) = Switch::new(*on).size(&theme);
            let switch_rect = Rect::from_xywh(
                control.right() - sw_w,
                control.center().y - sw_h / 2.0,
                sw_w,
                sw_h,
            );
            let preview_rect = Rect::from_xywh(
                control.x(),
                control.center().y - 28.0,
                (control.width() - sw_w - 14.0).max(24.0),
                56.0,
            );
            if *on {
                paint_theme_preview(ctx, preview_rect, *accent, icons, &theme, icon_theme);
            } else {
                ctx.scene.fill_rounded_rect(
                    preview_rect,
                    theme.radius.medium,
                    theme.colors.shade.scale_alpha(0.7),
                );
                ctx.scene.stroke_rounded_rect(
                    preview_rect,
                    theme.radius.medium,
                    1.0,
                    theme.colors.border.scale_alpha(0.6),
                );
            }
            let mut switch = Switch::new(*on);
            switch.set_hovered(pointer.is_some_and(|p| switch_rect.contains(p)));
            switch.paint(ctx, switch_rect);
        }
        Control::Wallpaper { path, selected } => {
            paint_wallpaper_control(ctx, control, path, *selected, &theme);
            if control_hovered {
                ctx.scene.stroke_rounded_rect(
                    control,
                    theme.radius.small,
                    1.5,
                    theme.colors.text.scale_alpha(0.55),
                );
            }
        }
        Control::WallpaperGallery { tiles } => {
            paint_wallpaper_gallery(ctx, control, tiles, pointer, &theme);
        }
        Control::PanelPosition {
            options, selected, ..
        } => {
            paint_panel_position_cards(ctx, control, options, *selected, pointer, &theme);
        }
        Control::PanelLook {
            options, selected, ..
        } => {
            paint_panel_look_cards(ctx, control, options, *selected, pointer, &theme);
        }
        Control::Avatar { image, initials } => {
            paint_avatar_control(ctx, control, image.as_ref(), initials, &theme);
            if control_hovered {
                ctx.scene.stroke_rounded_rect(
                    control,
                    control.width() / 2.0,
                    2.0,
                    theme.colors.accent,
                );
            }
        }
        Control::Button { label, suggested } => {
            let mut button = Button::new(label.clone()).variant(if *suggested {
                ButtonVariant::Suggested
            } else {
                ButtonVariant::Default
            });
            button.set_hovered(control_hovered);
            button.paint(ctx, control);
        }
        Control::Buttons {
            labels, suggested, ..
        } => {
            for (index, rect) in buttons_rects(labels, suffix, &theme, ctx.text)
                .into_iter()
                .enumerate()
            {
                let mut button =
                    Button::new(labels[index].clone()).variant(if index == *suggested {
                        ButtonVariant::Suggested
                    } else {
                        ButtonVariant::Default
                    });
                button.set_hovered(pointer.is_some_and(|p| rect.contains(p)));
                button.paint(ctx, rect);
            }
        }
        Control::IconButton(icon) => {
            let mut button = IconButton::new(*icon);
            button.set_hovered(control_hovered);
            button.paint(ctx, control);
        }
        Control::Equalizer { bands, active } => {
            paint_equalizer(ctx, control, bands, *active, pointer, &theme);
        }
    }
}

/// Obszar wykresu korektora (bez pasków wartości i podpisów pasm).
fn eq_plot_rect(rect: Rect) -> Rect {
    let pad_x = 10.0;
    let pad_top = 24.0;
    let pad_bottom = 22.0;
    Rect::from_xywh(
        rect.x() + pad_x,
        rect.y() + pad_top,
        (rect.width() - 2.0 * pad_x).max(1.0),
        (rect.height() - pad_top - pad_bottom).max(20.0),
    )
}

/// Równe kolumny pasm korektora.
fn eq_band_rects(area: Rect, count: usize) -> Vec<Rect> {
    if count == 0 {
        return Vec::new();
    }
    let gap = 6.0;
    let width = ((area.width() - gap * (count - 1) as f64) / count as f64).max(6.0);
    (0..count)
        .map(|index| {
            Rect::from_xywh(
                area.x() + index as f64 * (width + gap),
                area.y(),
                width,
                area.height(),
            )
        })
        .collect()
}

/// Indeks pasma pod wskazaniem x — najbliższa kolumna w obrębie korektora.
///
/// Trafienie obejmuje cały obszar kontrolki (także odstępy między paskami i
/// wewnętrzne marginesy), żeby podświetlenie nie "gubiło się" między kolumnami.
fn eq_band_index_at(rect: Rect, x: f64) -> Option<usize> {
    if x < rect.x() - 3.0 || x > rect.right() + 3.0 {
        return None;
    }
    let cols = eq_band_rects(eq_plot_rect(rect), BANDS);
    cols.iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            (x - a.center().x)
                .abs()
                .partial_cmp(&(x - b.center().x).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(index, _)| index)
}

/// Pasmo podświetlane pod kursorem (gdy kursor jest nad kontrolką korektora).
fn eq_hover_band(rect: Rect, pointer: Option<Point>) -> Option<usize> {
    let p = pointer?;
    rect.contains(p)
        .then(|| eq_band_index_at(rect, p.x))
        .flatten()
}

/// Wzmocnienie (dB) odpowiadające pozycji y wewnątrz korektora.
fn eq_band_db_at(rect: Rect, y: f64) -> i8 {
    let plot = eq_plot_rect(rect);
    let rel = ((y - plot.y()) / plot.height().max(1.0)).clamp(0.0, 1.0);
    ((0.5 - rel) * 2.0 * MAX_GAIN_DB as f64).round() as i8
}

/// Trafienie w pasek: indeks pasma i wzmocnienie.
fn eq_band_at(rect: Rect, p: Point) -> Option<(usize, i8)> {
    if !rect.contains(p) {
        return None;
    }
    let index = eq_band_index_at(rect, p.x)?;
    Some((index, eq_band_db_at(rect, p.y)))
}

fn eq_band_short_label(label: &str) -> String {
    if let Some(rest) = label.strip_suffix(" kHz") {
        format!("{rest}k")
    } else if let Some(rest) = label.strip_suffix(" Hz") {
        rest.to_owned()
    } else {
        label.to_owned()
    }
}

/// Konsolowy korektor: dziesięć pionowych pasków z osią 0 dB i podpisami pasm.
fn paint_equalizer(
    ctx: &mut PaintCtx,
    rect: Rect,
    bands: &[f32; BANDS],
    active: Option<usize>,
    pointer: Option<Point>,
    theme: &Theme,
) {
    paint_hero_visual_card(ctx, rect, theme);
    let plot = eq_plot_rect(rect);
    let cols = eq_band_rects(plot, BANDS);
    let zero_y = plot.center().y;
    let caption = theme.typography.caption.size;
    let label_size = (caption * 0.92).max(9.0);

    for (fraction, strong) in [
        (0.0, false),
        (0.25, false),
        (0.5, true),
        (0.75, false),
        (1.0, false),
    ] {
        let y = plot.y() + plot.height() * fraction;
        let thickness = if strong { 2.0 } else { 1.0 };
        ctx.scene.fill_rect(
            Rect::from_xywh(plot.x(), y - thickness / 2.0, plot.width(), thickness),
            if strong {
                theme.colors.dim_text.scale_alpha(0.5)
            } else {
                theme.colors.border.scale_alpha(0.4)
            },
        );
    }

    let hovered = eq_hover_band(rect, pointer);
    let pointer_y = pointer
        .filter(|p| rect.contains(*p))
        .map(|p| p.y.clamp(plot.y(), plot.bottom()));

    for (index, col) in cols.iter().enumerate() {
        let gain = bands
            .get(index)
            .copied()
            .unwrap_or(0.0)
            .clamp(-MAX_GAIN_DB, MAX_GAIN_DB) as f64;
        let highlight = active == Some(index) || hovered == Some(index);
        if highlight {
            // Wyraźny, tani pasek kolumny pod kursorem — wcześniej widoczna
            // była tylko subtelna poświata, którą łatwo było przeoczyć.
            let column = Rect::from_xywh(
                col.x() - 1.0,
                plot.y() - 4.0,
                col.width() + 2.0,
                plot.height() + 8.0,
            );
            ctx.scene.fill_rounded_rect(
                column,
                theme.radius.small,
                theme
                    .colors
                    .accent
                    .scale_alpha(if active == Some(index) { 0.18 } else { 0.11 }),
            );
            paint_soft_glow(
                ctx,
                Point::new(col.center().x, zero_y),
                col.width() * 0.95,
                theme.colors.accent,
                0.12,
            );
        }
        let track_w = (col.width() * 0.42).clamp(8.0, 16.0);
        let track = Rect::from_xywh(
            col.center().x - track_w / 2.0,
            plot.y(),
            track_w,
            plot.height(),
        );
        ctx.scene.fill_rounded_rect(
            track,
            track_w / 2.0,
            theme
                .colors
                .shade
                .scale_alpha(if highlight { 1.4 } else { 1.0 }),
        );

        let gain_y = zero_y - (gain / MAX_GAIN_DB as f64) * (plot.height() / 2.0);
        let top = gain_y.min(zero_y);
        let height = (gain_y - zero_y).abs();
        if height > 0.5 {
            ctx.scene.fill_rounded_rect(
                Rect::from_xywh(track.x(), top, track.width(), height),
                track_w / 2.0,
                if highlight {
                    theme.colors.accent
                } else {
                    theme.colors.accent.scale_alpha(0.82)
                },
            );
        }

        let knob_w = (col.width() - 4.0).max(12.0);
        let knob_h = 9.0;
        let knob = Rect::from_xywh(
            col.center().x - knob_w / 2.0,
            gain_y - knob_h / 2.0,
            knob_w,
            knob_h,
        );
        ctx.scene.fill_rounded_rect(
            knob,
            knob_h / 2.0,
            if highlight {
                theme.colors.accent
            } else {
                theme.colors.text.scale_alpha(0.86)
            },
        );
        if highlight {
            if let Some(y) = pointer_y {
                ctx.scene.fill_rect(
                    Rect::from_xywh(col.x(), y - 0.5, col.width(), 1.0),
                    theme.colors.accent.scale_alpha(0.65),
                );
            }
            ctx.label_center(
                col.center().x,
                rect.y() + 12.0,
                &format!("{gain:+.0} dB"),
                label_size,
                weight::BOLD,
                theme.colors.accent,
            );
        }
        let label = eq_band_short_label(BAND_LABELS.get(index).copied().unwrap_or(""));
        ctx.label_center(
            col.center().x,
            rect.bottom() - 11.0,
            &label,
            label_size,
            weight::MEDIUM,
            if highlight {
                theme.colors.text
            } else {
                theme.colors.dim_text
            },
        );
    }
}

fn fit_text(text: &str, max_w: f64, size: f64, weight: u16, engine: &dyn TextLayout) -> String {
    if max_w <= 0.0 || engine.measure(text, size, weight).width <= max_w {
        return text.to_owned();
    }
    let dots = "…";
    let dots_w = engine.measure(dots, size, weight).width;
    let mut out = String::new();
    for ch in text.chars() {
        let mut probe = out.clone();
        probe.push(ch);
        if engine.measure(&probe, size, weight).width + dots_w > max_w {
            break;
        }
        out = probe;
    }
    out.push('…');
    out
}

fn control_width(control: &Control, row_width: f64, theme: &Theme, text: &dyn TextLayout) -> f64 {
    match control {
        Control::None => 0.0,
        Control::Value(value) => {
            text.measure(value, theme.typography.body.size, weight::NORMAL)
                .width
        }
        Control::Switch(on) => Switch::new(*on).size(theme).0,
        Control::Slider { .. } => 220.0,
        Control::Segmented { options, .. } => {
            let caption = theme.typography.caption.size;
            let max = options
                .iter()
                .map(|option| text.measure(option, caption, weight::MEDIUM).width)
                .fold(0.0, f64::max);
            ((max + 24.0) * options.len() as f64).clamp(180.0, 340.0)
        }
        Control::Accents { .. } => {
            let n = libluna_core::Accent::ALL.len() as f64;
            n * 24.0 + (n - 1.0) * 12.0
        }
        Control::Check(_) => theme.metrics.check.size,
        Control::Select { value } => Button::new(value.clone())
            .dropdown(true)
            .width(text, theme)
            .clamp(150.0, 260.0),
        Control::IconStrip(icons) => {
            let n = icons.len() as f64;
            n * 20.0 + (n - 1.0).max(0.0) * 8.0
        }
        Control::ThemeCards { .. } => {
            let pad = 2.0 * theme.metrics.row.pad_x + theme.metrics.row.gap;
            let avail = (row_width - pad).max(240.0);
            let preferred = (avail * 0.58).clamp(280.0, 540.0);
            preferred.min((avail - 150.0).max(220.0))
        }
        Control::ThemePreview { .. } => 238.0,
        Control::Chevron => 24.0,
        Control::IconButton(_) => 32.0,
        Control::Wallpaper { .. } => 96.0,
        Control::WallpaperGallery { .. } => visual_control_width(row_width, theme, 0.62, 560.0),
        Control::PanelPosition { .. } => visual_control_width(row_width, theme, 0.58, 440.0),
        Control::PanelLook { .. } => visual_control_width(row_width, theme, 0.58, 360.0),
        Control::Avatar { .. } => 48.0,
        Control::Button { label, .. } => Button::new(label.clone()).width(text, theme),
        Control::Buttons { labels, .. } => {
            const GAP: f64 = 8.0;
            let total: f64 = labels
                .iter()
                .map(|label| Button::new(label.clone()).width(text, theme))
                .sum();
            total + GAP * labels.len().saturating_sub(1) as f64
        }
        Control::Equalizer { .. } => visual_control_width(row_width, theme, 0.66, 500.0),
    }
}

/// Prostokąty kolejnych przycisków w wierszu `Control::Buttons` (od lewej do prawej).
fn buttons_rects(labels: &[String], area: Rect, theme: &Theme, text: &dyn TextLayout) -> Vec<Rect> {
    const GAP: f64 = 8.0;
    let mut rects = Vec::with_capacity(labels.len());
    let mut right = area.right();
    for label in labels.iter().rev() {
        let button = Button::new(label.clone());
        let width = button.width(text, theme);
        let height = button.height(theme);
        let rect = Rect::from_xywh(right - width, area.center().y - height / 2.0, width, height);
        rects.push(rect);
        right = rect.x() - GAP;
    }
    rects.reverse();
    rects
}

fn control_rect_for(
    control: &Control,
    rect: Rect,
    theme: &Theme,
    _text: &dyn TextLayout,
    width: f64,
) -> Rect {
    let suffix = Rect::from_xywh(
        rect.right() - theme.metrics.row.pad_x - width,
        rect.y(),
        width,
        rect.height(),
    );
    match control {
        Control::Switch(on) => {
            let (w, h) = Switch::new(*on).size(theme);
            Rect::from_xywh(suffix.right() - w, suffix.center().y - h / 2.0, w, h)
        }
        Control::Slider { .. } => Rect::from_xywh(
            suffix.x(),
            suffix.center().y + 8.0,
            suffix.width(),
            theme.metrics.slider.track_height,
        ),
        Control::Segmented { .. } => {
            Rect::from_xywh(suffix.x(), suffix.center().y - 15.0, suffix.width(), 30.0)
        }
        Control::Accents { .. } => {
            let h = 36.0;
            Rect::from_xywh(suffix.x(), suffix.center().y - h / 2.0, suffix.width(), h)
        }
        Control::ThemeCards { .. } => Rect::from_xywh(
            suffix.x(),
            suffix.y() + 18.0,
            suffix.width(),
            (suffix.height() - 36.0).max(80.0),
        ),
        Control::ThemePreview { .. } => {
            Rect::from_xywh(suffix.x(), suffix.center().y - 30.0, suffix.width(), 60.0)
        }
        Control::WallpaperGallery { .. }
        | Control::PanelPosition { .. }
        | Control::PanelLook { .. } => Rect::from_xywh(
            suffix.x(),
            suffix.y() + 12.0,
            suffix.width(),
            (suffix.height() - 24.0).max(40.0),
        ),
        Control::Chevron => {
            Rect::from_xywh(suffix.right() - 24.0, suffix.center().y - 12.0, 24.0, 24.0)
        }
        Control::IconButton(_) => {
            Rect::from_xywh(suffix.right() - 32.0, suffix.center().y - 16.0, 32.0, 32.0)
        }
        Control::Check(_) => {
            let size = theme.metrics.check.size;
            Rect::from_xywh(
                suffix.right() - size,
                suffix.center().y - size / 2.0,
                size,
                size,
            )
        }
        Control::Button { label, .. } => {
            let button = Button::new(label.clone());
            let h = button.height(theme);
            Rect::from_xywh(
                suffix.right() - width,
                suffix.center().y - h / 2.0,
                width,
                h,
            )
        }
        Control::Buttons { .. } => {
            let h = theme.metrics.button.height;
            Rect::from_xywh(suffix.x(), suffix.center().y - h / 2.0, width, h)
        }
        Control::Select { value } => {
            let button = Button::new(value.clone()).dropdown(true);
            let h = button.height(theme);
            Rect::from_xywh(
                suffix.right() - width,
                suffix.center().y - h / 2.0,
                width,
                h,
            )
        }
        Control::IconStrip(_) => Rect::from_xywh(
            suffix.right() - width,
            suffix.center().y - 12.0,
            width,
            24.0,
        ),
        Control::Wallpaper { .. } => Rect::from_xywh(
            suffix.right() - width,
            suffix.center().y - 27.0,
            width,
            54.0,
        ),
        Control::Avatar { .. } => {
            let size = 44.0;
            Rect::from_xywh(
                suffix.right() - size,
                suffix.center().y - size / 2.0,
                size,
                size,
            )
        }
        Control::Equalizer { .. } => Rect::from_xywh(
            suffix.x(),
            suffix.y() + 12.0,
            suffix.width(),
            (suffix.height() - 24.0).max(80.0),
        ),
        Control::None | Control::Value(_) => suffix,
    }
}

fn control_rect(control: &Control, rect: Rect, theme: &Theme, text: &dyn TextLayout) -> Rect {
    let width = control_width(control, rect.width(), theme, text);
    control_rect_for(control, rect, theme, text, width)
}

/// Trafienie wiersza strony.
struct RowHit<'a> {
    row: &'a pages::Row,
    rect: Rect,
    control: Rect,
}

/// Układa wiersze aktywnej strony (z uwzględnieniem przewinięcia).
fn row_hits<'a>(
    groups: &'a [Group],
    viewport: Rect,
    theme: &Theme,
    text: &dyn TextLayout,
    offset: f64,
) -> Vec<RowHit<'a>> {
    let heights = row_heights(groups, theme);
    let page = preferences_page(groups, &heights);
    let row_h = row_height(theme);
    let area = Rect::from_xywh(
        viewport.x(),
        viewport.y() - offset,
        viewport.width(),
        page.content_height(row_h, theme).max(viewport.height()),
    );
    let mut out = Vec::new();
    for (group_index, (group, group_rect)) in groups
        .iter()
        .zip(page.group_rects(area, row_h, theme))
        .enumerate()
    {
        let header = if group.title.is_empty() {
            0.0
        } else {
            theme.metrics.group.header
        };
        let content = Rect::from_xywh(
            group_rect.x(),
            group_rect.y() + header,
            group_rect.width(),
            (group_rect.height() - header).max(0.0),
        );
        let rects = PreferencesGroup::row_rects(
            content,
            heights.get(group_index).map(Vec::as_slice).unwrap_or(&[]),
        );
        for (row, rect) in group.rows.iter().zip(rects) {
            let control = control_rect(&row.control, rect, theme, text);
            out.push(RowHit { row, rect, control });
        }
    }
    out
}

pub fn handle_events(
    app: &mut SettingsApp,
    events: &[Event],
    size: Size,
    theme: &Theme,
    text: &dyn TextLayout,
) {
    apply_paste(app, events);
    // Zawsze aktualizuj pozycję kursora przed obsługą modali/pickerów/dialogów,
    // żeby kontrolki wyboru i przyciski podświetlały się pod kursorem w każdym oknie.
    for event in events {
        match event {
            Event::PointerMotion { position, .. } => app.pointer = Some(*position),
            Event::PointerLeave => app.pointer = None,
            _ => {}
        }
    }
    // Brak zdarzeń (tylko timer/animacja): nic do obsłużenia poza odsłonięciem
    // wybranej strony w sidebarze. Wcześniej budowaliśmy wtedy całą stronę
    // ustawień drugi raz w każdej klatce.
    if events.is_empty() && !app.nav_reveal {
        return;
    }
    // Nagrywanie skrótu przechwytuje klawisze przed wszystkim innym.
    if app.shortcut_record.is_some() {
        handle_shortcut_record(app, events);
        return;
    }
    // Modalny formularz/picker/edytor przechwytuje wejście — pod spodem nic nie reaguje.
    if app.avatar_editor.is_some() {
        handle_avatar_events(app, events, size, theme);
        return;
    }
    if app.admin.is_some() {
        handle_admin_events(app, events, size, theme);
        return;
    }
    if app.wifi_prompt.is_some() {
        handle_wifi_events(app, events, size, theme);
        return;
    }
    if app.wired_editor.is_some() {
        handle_wired_events(app, events, size, theme);
        return;
    }
    if app.wallpaper_picker.is_some() {
        handle_wallpaper_events(app, events, size, theme);
        return;
    }
    if app.picker.is_some() {
        handle_picker_events(app, events, size, theme);
        return;
    }
    if app.editor.is_some() {
        handle_editor_events(app, events, size, theme);
        return;
    }
    if app.account_form.is_some() {
        handle_account_events(app, events, size, theme);
        return;
    }
    if app.info_sheet.is_open() {
        handle_info_events(app, events, size, theme, text);
        return;
    }

    let lay = layout(size, theme);
    if app.nav_reveal {
        app.nav_reveal = false;
        reveal_nav(app, &lay, theme);
    }
    let header_bar = settings_header_bar();
    let toolbar = settings_toolbar(app);
    let tb = toolbar_layout(&toolbar, &lay, theme, text);
    let content_vp = content_viewport(app, lay.viewport);
    let scroll_vp = edge_scrollbar_viewport(content_vp, Rect::from_size(size), theme);
    // Ruch kursora nie potrzebuje listy grup/wierszy — budujemy ją tylko, gdy
    // zdarzenie może trafić w treść albo przewinąć listę. Podczas przeciągania
    // paska przewijania geometria musi być aktualna.
    let pointer_only = !events.is_empty()
        && events
            .iter()
            .all(|event| matches!(event, Event::PointerMotion { .. } | Event::PointerLeave))
        && !app.scroll.is_dragging();
    let groups = if pointer_only {
        Vec::new()
    } else {
        let groups = pages::display_groups(app);
        let heights = row_heights(&groups, theme);
        let page = preferences_page(&groups, &heights);
        app.scroll
            .configure(scroll_vp, page.content_height(row_height(theme), theme));
        groups
    };

    for event in events {
        match event {
            Event::PointerMotion { position, .. } => {
                if app.monitor_drag.is_some() {
                    app.drag_monitor(*position);
                }
                app.hover_control = header_bar.control_at(lay.header, theme, *position);
                app.info_hover = toolbar.action_at(&tb, *position) == Some(TOOLBAR_INFO);
                app.back_hover = toolbar.back_at(&tb, *position);
                app.pointer = Some(*position);
                app.scroll
                    .set_hovered(scrollbar_hover_at(scroll_vp, *position, theme));
                if matches!(app.scroll.handle_pointer(event, theme), ScrollDrag::Moved) {
                    continue;
                }
                let nav_rect = nav_content(app, &lay);
                app.nav.hover_at(nav_rect, Some(*position), theme);
                if let Some((kind, track)) = app.drag {
                    let value = Slider::new(0.0).value_at(track, *position);
                    let percent = (value * 100.0).round() as u8;
                    app.on_action(match kind {
                        SliderKind::Volume => Action::SetVolume(percent),
                        SliderKind::Brightness => Action::SetBrightness(percent),
                        SliderKind::NightLight => Action::SetNightLight(percent),
                        SliderKind::EqPreamp => Action::SetEqPreamp(SliderKind::eq_db(percent)),
                        SliderKind::EqBand(index) => {
                            Action::SetEqBand(index, SliderKind::eq_db(percent))
                        }
                    });
                }
                if let Some((index, area)) = app.eq_drag {
                    app.on_action(Action::SetEqBand(index, eq_band_db_at(area, position.y)));
                }
            }
            Event::PointerLeave => {
                app.hover_control = None;
                app.info_hover = false;
                app.back_hover = false;
                app.pointer = None;
                let nav_rect = nav_content(app, &lay);
                app.nav.hover_at(nav_rect, None, theme);
                app.drag = None;
                app.eq_drag = None;
                app.scroll.set_hovered(false);
                app.scroll.release();
            }
            Event::PointerButton(button) if button.state == ButtonState::Pressed => {
                if button.button != PointerButton::Left {
                    continue;
                }
                let p = button.position;
                // Klik poza wyszukiwarką odbiera jej fokus; klik w pole go przywraca.
                if lay.search.contains(p) {
                    app.nav_query.set_focused(true);
                    if app.nav_query.clear_at(lay.search, theme, p) {
                        app.nav_query.clear();
                        app.rebuild_nav();
                        app.reset_scroll();
                    }
                    continue;
                }
                app.nav_query.set_focused(false);
                if toolbar.back_at(&tb, p) {
                    app.on_action(Action::Back);
                    continue;
                }
                if let Some(control) = header_bar.control_at(lay.header, theme, p) {
                    match control {
                        WindowControl::Minimize => app.pending.minimize = true,
                        WindowControl::Maximize => app.pending.maximize = true,
                        WindowControl::Close => app.pending.close = true,
                    }
                    continue;
                }
                match toolbar.action_at(&tb, p) {
                    Some(TOOLBAR_SEARCH) => {
                        app.nav_query.set_focused(true);
                        continue;
                    }
                    Some(TOOLBAR_INFO) => {
                        if app.info_sheet.is_open() {
                            app.close_info_sheet();
                        } else {
                            app.open_info_sheet();
                        }
                        continue;
                    }
                    _ => {}
                }
                if lay.account.contains(p) {
                    app.go_to(Page::Users);
                    continue;
                }
                if lay.header.contains(p) {
                    app.pending.begin_move = true;
                    continue;
                }
                if lay.nav.contains(p) {
                    if app.nav.click_at(nav_content(app, &lay), p, theme) {
                        if let Some(page) = app
                            .nav
                            .selected()
                            .and_then(|index| app.nav_pages.get(index).copied().flatten())
                        {
                            // Wybór strony z sidebara kończy tryb wyszukiwania.
                            if !app.nav_query.text().trim().is_empty() {
                                app.nav_query.clear();
                                app.nav_query.set_focused(false);
                                app.rebuild_nav();
                            }
                            app.go_to(page);
                        }
                    }
                    continue;
                }
                if !lay.viewport.contains(p) && !scroll_vp.contains(p) {
                    continue;
                }
                if matches!(
                    app.scroll.handle_pointer(event, theme),
                    ScrollDrag::Captured
                ) {
                    continue;
                }
                if !lay.viewport.contains(p) {
                    continue;
                }
                if let Some(hero) = desktop_hero_rect(app, lay.viewport) {
                    if hero.contains(p) {
                        let hero_layout = desktop_hero_layout(app, hero, theme, text);
                        if hero_layout.browse.contains(p) {
                            app.on_action(Action::BrowseDesktopWallpaper);
                        }
                        continue;
                    }
                } else if let Some(hero) = displays_hero_rect(app, lay.viewport) {
                    if hero.contains(p) {
                        let hero_layout = displays_hero_layout(app, hero, theme, text);
                        if hero_layout.primary.is_some_and(|rect| rect.contains(p)) {
                            let selected = app
                                .selected_monitor
                                .min(app.monitors.len().saturating_sub(1));
                            app.on_action(Action::SetPrimaryMonitor(selected));
                            continue;
                        }
                        let tiles = monitor_tiles(app);
                        let canvas = hero_layout.canvas;
                        let scale = monitor_map_scale(canvas, &tiles);
                        for (index, rect) in monitor_tile_rects(canvas, &tiles).iter().enumerate() {
                            if rect.contains(p) {
                                app.on_action(Action::SelectMonitor(index));
                                app.begin_monitor_drag(index, p, scale);
                            }
                        }
                        continue;
                    }
                } else if let Some(hero) = page_hero_rect(app, lay.viewport) {
                    if hero.contains(p) {
                        match app.page {
                            Page::Workspaces => {
                                let hero_layout = status_hero_layout(hero, theme, text, None);
                                let tiles = workspace_tile_rects(
                                    hero_layout.visual,
                                    app.workspace_layout.count(),
                                );
                                if let Some(index) = tiles.iter().position(|tile| tile.contains(p))
                                {
                                    app.on_action(Action::EditWorkspaceName(index));
                                }
                            }
                            Page::Login => {
                                let label = app.tr("Apply changes");
                                let hero_layout =
                                    status_hero_layout(hero, theme, text, Some(label.as_str()));
                                if hero_layout.action.is_some_and(|rect| rect.contains(p)) {
                                    app.on_action(Action::ApplyGreeter);
                                }
                            }
                            Page::Users => {
                                let label = app.tr("Edit account");
                                let hero_layout =
                                    status_hero_layout(hero, theme, text, Some(label.as_str()));
                                if hero_layout.action.is_some_and(|rect| rect.contains(p)) {
                                    app.on_action(Action::EditAccount);
                                }
                            }
                            Page::DefaultApps => {
                                let hero_layout = status_hero_layout(hero, theme, text, None);
                                let tiles = default_app_tile_rects(
                                    hero_layout.visual,
                                    luna::default_apps::CATEGORIES.len(),
                                );
                                if let Some(index) = tiles.iter().position(|tile| tile.contains(p))
                                {
                                    app.on_action(Action::OpenDefaultAppPicker(index));
                                }
                            }
                            _ => {
                                if let Some((label, action)) = page_hero_button(app, app.page) {
                                    let hero_layout =
                                        status_hero_layout(hero, theme, text, Some(label.as_str()));
                                    if hero_layout.action.is_some_and(|rect| rect.contains(p)) {
                                        app.on_action(action);
                                    }
                                }
                            }
                        }
                        continue;
                    }
                }

                let content = content_viewport(app, lay.viewport);
                let hits = row_hits(&groups, content, theme, text, app.scroll.offset());
                for hit in hits {
                    handle_click(app, hit, p, theme, text);
                }
            }
            Event::PointerButton(button) if button.state == ButtonState::Released => {
                if button.button == PointerButton::Left {
                    app.scroll.handle_pointer(event, theme);
                    app.drag = None;
                    app.eq_drag = None;
                    app.end_monitor_drag();
                }
            }
            Event::Key(key) if key.state == ButtonState::Pressed => {
                if app.nav_query.is_focused() {
                    let clipboard = clipboard_command(&mut app.nav_query, key);
                    if let Some(cmd) = clipboard {
                        apply_text_clipboard(app, cmd, TextPasteTarget::NavQuery);
                        continue;
                    }
                    let mut changed = false;
                    match key.keysym {
                        0xff08 => {
                            app.nav_query.backspace();
                            changed = true;
                        }
                        0xffff => {
                            app.nav_query.delete_forward();
                            changed = true;
                        }
                        0xff1b => {
                            app.nav_query.clear();
                            app.nav_query.set_focused(false);
                            changed = true;
                        }
                        0xff51 => app.nav_query.move_left(),
                        0xff53 => app.nav_query.move_right(),
                        0xff50 => app.nav_query.home(),
                        0xff57 => app.nav_query.end(),
                        0x61 if key.modifiers.ctrl => app.nav_query.select_all(),
                        _ => {
                            // Platforma libLuny dostarcza wpisane znaki w `KeyEvent.text`
                            // (analogicznie do pól wyboru i formularzy).
                            if !key.modifiers.ctrl {
                                if let Some(text) = &key.text {
                                    app.nav_query.insert_str(text);
                                    changed = true;
                                }
                            }
                        }
                    }
                    if changed {
                        app.rebuild_nav();
                        app.reset_scroll();
                    }
                    continue;
                }
                // Ctrl+F przenosi fokus do wyszukiwarki.
                if key.modifiers.ctrl && (key.keysym == 0x66 || key.keysym == 0x46) {
                    app.nav_query.set_focused(true);
                    app.nav_query.select_all();
                    continue;
                }
            }
            Event::Text(text) if app.nav_query.is_focused() => {
                app.nav_query.insert_str(text);
                app.rebuild_nav();
                app.reset_scroll();
                continue;
            }
            Event::Scroll(scroll) if lay.nav.contains(scroll.position) => {
                let max = (app.nav.height(theme) - lay.nav.height()).max(0.0);
                app.nav_scroll = (app.nav_scroll + scroll.notches_y() * 26.0).clamp(0.0, max);
            }
            Event::Scroll(scroll)
                if edge_scrollbar_viewport(
                    content_viewport(app, lay.viewport),
                    Rect::from_size(size),
                    theme,
                )
                .contains(scroll.position) =>
            {
                app.scroll.handle_wheel_smooth(event, theme.reduce_motion);
            }
            Event::ScrollStop { position, .. }
                if edge_scrollbar_viewport(
                    content_viewport(app, lay.viewport),
                    Rect::from_size(size),
                    theme,
                )
                .contains(*position) =>
            {
                app.scroll.handle_wheel_smooth(event, theme.reduce_motion);
            }
            Event::Scroll(_) | Event::ScrollStop { .. } => {}
            _ => {}
        }
    }
}

/// Rozdziela wklejony tekst do pola, które zgłosiło Ctrl+V.
fn apply_paste(app: &mut SettingsApp, events: &[Event]) {
    for event in events {
        let Event::Paste(text) = event else {
            continue;
        };
        let Some(target) = app.paste_target.take() else {
            break;
        };
        match target {
            TextPasteTarget::PickerQuery => picker_insert(app, text),
            TextPasteTarget::NavQuery => {
                app.nav_query.insert_str(&text);
                app.rebuild_nav();
                app.reset_scroll();
            }
            TextPasteTarget::EditorEntry => editor_insert(app, text),
            TextPasteTarget::AdminPassword => admin_insert(app, text),
            TextPasteTarget::WifiPassword => wifi_insert(app, text),
            TextPasteTarget::WiredEntry(field) => wired_insert(app, field, text),
            TextPasteTarget::AccountEntry(field) => account_insert(app, field, text),
        }
    }
}

fn apply_text_clipboard(app: &mut SettingsApp, cmd: TextClipboardCommand, target: TextPasteTarget) {
    match cmd {
        TextClipboardCommand::Copy(text) | TextClipboardCommand::Cut(text) => {
            if let Some(text) = text {
                app.clipboard_text = Some(text);
            }
        }
        TextClipboardCommand::Paste => {
            app.paste_target = Some(target);
            app.paste_requested = true;
        }
    }
}

fn handle_click(
    app: &mut SettingsApp,
    hit: RowHit,
    p: Point,
    theme: &Theme,
    text: &dyn TextLayout,
) {
    match &hit.row.control {
        Control::None | Control::Value(_) => {
            if hit.row.action != Action::None && hit.rect.contains(p) {
                app.on_action(hit.row.action.clone());
            }
        }
        Control::Select { .. } => {
            if hit.control.contains(p) || hit.rect.contains(p) {
                app.on_action(hit.row.action.clone());
            }
        }
        Control::IconStrip(_) => {}
        Control::Chevron => {
            if hit.rect.contains(p) || hit.control.contains(p) {
                app.on_action(hit.row.action.clone());
            }
        }
        Control::ThemePreview { .. } => {
            if hit.rect.contains(p) || hit.control.contains(p) {
                app.on_action(hit.row.action.clone());
            }
        }
        Control::ThemeCards {
            options, actions, ..
        } => {
            let n = options.len().max(1) as f64;
            let gap = 12.0;
            let tile_w = ((hit.control.width() - gap * (n - 1.0)) / n).max(48.0);
            for index in 0..options.len() {
                let tile = Rect::from_xywh(
                    hit.control.x() + index as f64 * (tile_w + gap),
                    hit.control.y(),
                    tile_w,
                    hit.control.height(),
                );
                if tile.contains(p) {
                    if let Some(action) = actions.get(index) {
                        app.on_action(action.clone());
                    }
                    break;
                }
            }
        }
        Control::Switch(_) => {
            // Klik w cały wiersz jest wygodniejszy niż trafianie w mały przełącznik.
            if hit.rect.contains(p) || hit.control.contains(p) {
                app.on_action(hit.row.action.clone());
            }
        }
        Control::Slider { kind, value } => {
            let slider = Slider::new(*value);
            if slider.hit(hit.control, p, theme) {
                let percent = (slider.value_at(hit.control, p) * 100.0).round() as u8;
                app.drag = Some((*kind, hit.control));
                app.on_action(match kind {
                    SliderKind::Volume => Action::SetVolume(percent),
                    SliderKind::Brightness => Action::SetBrightness(percent),
                    SliderKind::NightLight => Action::SetNightLight(percent),
                    SliderKind::EqPreamp => Action::SetEqPreamp(SliderKind::eq_db(percent)),
                    SliderKind::EqBand(index) => {
                        Action::SetEqBand(*index, SliderKind::eq_db(percent))
                    }
                });
            }
        }
        Control::Segmented {
            options, actions, ..
        } => {
            let switcher = ViewSwitcher::new(options.clone());
            if let Some(index) = switcher.index_at(hit.control, p) {
                if let Some(action) = actions.get(index) {
                    app.on_action(action.clone());
                }
            }
        }
        Control::Accents { target, .. } => {
            let swatches = ColorSwatches::new(libluna_core::Accent::ALL.iter().map(|a| a.color()))
                .dot(24.0)
                .gap(12.0);
            if let Some(index) = swatches.index_at(hit.control, p) {
                let accent = libluna_core::Accent::ALL[index];
                app.on_action(match target {
                    AccentTarget::Desktop => Action::SetAccent(accent),
                    AccentTarget::Greeter => Action::SetGreeterAccent(accent),
                    AccentTarget::Lock => Action::SetLockAccent(accent),
                });
            }
        }
        Control::Check(_) => {
            // Cały wiersz jest wygodnym celem — tak jak przy przełączniku.
            if hit.rect.contains(p) || hit.control.contains(p) {
                app.on_action(hit.row.action.clone());
            }
        }
        Control::Wallpaper { .. } => {
            if hit.rect.contains(p) || hit.control.contains(p) {
                app.on_action(hit.row.action.clone());
            }
        }
        Control::WallpaperGallery { tiles } => {
            if hit.control.contains(p) {
                for (tile, rect) in
                    tiles
                        .iter()
                        .zip(visual_card_rects(hit.control, tiles.len(), 10.0))
                {
                    if rect.contains(p) {
                        app.on_action(tile.action.clone());
                        break;
                    }
                }
            }
        }
        Control::PanelPosition { actions, .. } | Control::PanelLook { actions, .. } => {
            if hit.control.contains(p) {
                for (action, rect) in
                    actions
                        .iter()
                        .zip(visual_card_rects(hit.control, actions.len(), 10.0))
                {
                    if rect.contains(p) {
                        app.on_action(action.clone());
                        break;
                    }
                }
            }
        }
        Control::Avatar { .. } => {
            if hit.rect.contains(p) || hit.control.contains(p) {
                app.on_action(hit.row.action.clone());
            }
        }
        Control::Button { .. } => {
            let button = match &hit.row.control {
                Control::Button { label, .. } => Button::new(label.clone()),
                _ => return,
            };
            if button.click_at(hit.control, p) {
                app.on_action(hit.row.action.clone());
            }
        }
        Control::Buttons {
            labels, actions, ..
        } => {
            for (index, rect) in buttons_rects(labels, hit.control, theme, text)
                .into_iter()
                .enumerate()
            {
                if rect.contains(p) {
                    if let Some(action) = actions.get(index) {
                        app.on_action(action.clone());
                    }
                    break;
                }
            }
        }
        Control::IconButton(icon) => {
            let button = IconButton::new(*icon);
            if button.click_at(hit.control, p) || hit.rect.contains(p) {
                app.on_action(hit.row.action.clone());
            }
        }
        Control::Equalizer { .. } => {
            if let Some((index, db)) = eq_band_at(hit.control, p) {
                app.eq_drag = Some((index, hit.control));
                app.on_action(Action::SetEqBand(index, db));
            }
        }
    }
}

// ── Wyszukiwany wybór (picker) i mały edytor tekstu ──

const PICKER_ROW_H: f64 = 32.0;

struct PickerLayout {
    card: Rect,
    title: Rect,
    search: Rect,
    list: Rect,
    hint: Rect,
}

fn picker_layout(size: Size, _theme: &Theme) -> PickerLayout {
    let w = (size.width - 120.0).clamp(320.0, 560.0);
    let h = (size.height - 140.0).clamp(260.0, 480.0);
    let card = Rect::from_xywh((size.width - w) / 2.0, (size.height - h) / 2.0, w, h);
    let title = Rect::from_xywh(card.x() + 16.0, card.y() + 12.0, card.width() - 32.0, 30.0);
    let search = Rect::from_xywh(
        card.x() + 16.0,
        title.bottom() + 8.0,
        card.width() - 32.0,
        36.0,
    );
    let hint = Rect::from_xywh(
        card.x() + 16.0,
        card.bottom() - 30.0,
        card.width() - 32.0,
        20.0,
    );
    let list = Rect::from_xywh(
        card.x() + 8.0,
        search.bottom() + 8.0,
        card.width() - 16.0,
        (hint.y() - search.bottom() - 16.0).max(0.0),
    );
    PickerLayout {
        card,
        title,
        search,
        list,
        hint,
    }
}

fn picker_row_at(app: &SettingsApp, lay: &PickerLayout, p: Point) -> Option<usize> {
    if !lay.list.contains(p) {
        return None;
    }
    let picker = app.picker.as_ref()?;
    let index = ((p.y - lay.list.y() + picker.scroll) / PICKER_ROW_H).floor() as usize;
    (index < app.picker_filtered().len()).then_some(index)
}

fn picker_max_scroll(app: &SettingsApp, lay: &PickerLayout) -> f64 {
    let count = app.picker_filtered().len() as f64;
    (count * PICKER_ROW_H - lay.list.height()).max(0.0)
}

fn picker_insert(app: &mut SettingsApp, text: &str) {
    let plain: String = text.chars().filter(|c| !c.is_control()).collect();
    if plain.is_empty() {
        return;
    }
    if let Some(picker) = &mut app.picker {
        picker.query.insert_str(&plain);
        picker.selected = 0;
        picker.scroll = 0.0;
    }
}

fn picker_move(app: &mut SettingsApp, lay: &PickerLayout, delta: i64) {
    let count = app.picker_filtered().len();
    if count == 0 {
        return;
    }
    let Some(picker) = &mut app.picker else {
        return;
    };
    let next = (picker.selected as i64 + delta).clamp(0, count as i64 - 1) as usize;
    picker.selected = next;
    let top = next as f64 * PICKER_ROW_H;
    if top < picker.scroll {
        picker.scroll = top;
    } else if top + PICKER_ROW_H > picker.scroll + lay.list.height() {
        picker.scroll = (top + PICKER_ROW_H - lay.list.height()).max(0.0);
    }
}

fn handle_picker_events(app: &mut SettingsApp, events: &[Event], size: Size, theme: &Theme) {
    let lay = picker_layout(size, theme);
    for event in events {
        match event {
            Event::PointerMotion { position, .. } => {
                app.pointer = Some(*position);
                app.picker_hover = picker_row_at(app, &lay, *position);
            }
            Event::PointerLeave => {
                app.pointer = None;
                app.picker_hover = None;
            }
            Event::PointerButton(button)
                if button.state == ButtonState::Pressed && button.button == PointerButton::Left =>
            {
                let p = button.position;
                app.pointer = Some(p);
                if !lay.card.contains(p) {
                    app.picker = None;
                    continue;
                }
                if lay.search.contains(p) {
                    if let Some(picker) = &mut app.picker {
                        picker.query.set_focused(true);
                    }
                } else if let Some(index) = picker_row_at(app, &lay, p) {
                    if let Some(picker) = &mut app.picker {
                        picker.selected = index;
                    }
                    app.apply_picker();
                }
            }
            Event::Scroll(scroll) if lay.list.contains(scroll.position) => {
                let max = picker_max_scroll(app, &lay);
                let step = scroll.notches_y() * PICKER_ROW_H * 2.0;
                if let Some(picker) = &mut app.picker {
                    picker.scroll = (picker.scroll + step).clamp(0.0, max);
                }
                app.pointer = Some(scroll.position);
                app.picker_hover = picker_row_at(app, &lay, scroll.position);
            }
            Event::Key(key) if key.state == ButtonState::Pressed => {
                let clipboard = app
                    .picker
                    .as_mut()
                    .and_then(|picker| clipboard_command(&mut picker.query, key));
                if let Some(cmd) = clipboard {
                    apply_text_clipboard(app, cmd, TextPasteTarget::PickerQuery);
                    continue;
                }
                match key.keysym {
                    0xff1b => app.picker = None,
                    0xff0d | 0xff8d => app.apply_picker(),
                    0xff52 => picker_move(app, &lay, -1),
                    0xff54 => picker_move(app, &lay, 1),
                    0xff50 => picker_move(app, &lay, -(app.picker_filtered().len() as i64)),
                    0xff57 => picker_move(app, &lay, app.picker_filtered().len() as i64),
                    0xff08 => {
                        if let Some(picker) = &mut app.picker {
                            picker.query.backspace();
                            picker.selected = 0;
                            picker.scroll = 0.0;
                        }
                    }
                    0x61 if key.modifiers.ctrl => {
                        if let Some(picker) = &mut app.picker {
                            picker.query.select_all();
                        }
                    }
                    _ => {
                        if !key.modifiers.ctrl {
                            if let Some(text) = &key.text {
                                picker_insert(app, text);
                            }
                        }
                    }
                }
            }
            Event::Text(text) => picker_insert(app, text),
            _ => {}
        }
    }
}

fn paint_picker(app: &SettingsApp, ctx: &mut PaintCtx, size: Size) {
    let Some(picker) = &app.picker else {
        return;
    };
    let theme = *ctx.theme;
    let lay = picker_layout(size, &theme);
    ctx.scene
        .fill_rect(Rect::from_size(size), Color::rgba(0.0, 0.0, 0.0, 0.45));
    paint_frosted_panel(ctx, lay.card, theme.radius.large);

    let title = match picker.kind {
        pages::PickerKind::Language => app.tr("Interface language"),
        pages::PickerKind::Locale => app.tr("Region and formats"),
        pages::PickerKind::Timezone => app.tr("Time zone"),
        pages::PickerKind::IconSet => app.tr("External icon set"),
        pages::PickerKind::Resolution => app.tr("Resolution"),
        pages::PickerKind::Refresh => app.tr("Refresh rate"),
        pages::PickerKind::Scale => app.tr("Scale"),
        pages::PickerKind::ColorProfile => app.tr("Color profile"),
        pages::PickerKind::DefaultApp => app.tr("Default application"),
        pages::PickerKind::Style => app.tr("Style"),
        pages::PickerKind::Font => app.tr("Interface font"),
        pages::PickerKind::MonoFont => app.tr("Monospace font"),
        pages::PickerKind::CursorTheme => app.tr("Cursor theme"),
        pages::PickerKind::CursorSize => app.tr("Cursor size"),
        pages::PickerKind::FontFile => app.tr("Install font from disk"),
        pages::PickerKind::Decorations => app.tr("Window decorations"),
        pages::PickerKind::PluginSetting => app.tr("Plugin setting"),
    };
    ctx.label_left(
        lay.title.x(),
        lay.title.center().y,
        &title,
        theme.typography.heading.size,
        weight::BOLD,
        theme.colors.text,
    );

    let mut query = picker.query.clone();
    query.set_focused(true);
    query.paint(ctx, lay.search);

    let filtered = app.picker_filtered();
    if filtered.is_empty() {
        ctx.label_center(
            lay.list.center().x,
            lay.list.center().y,
            &app.tr("No results"),
            theme.typography.body.size,
            weight::NORMAL,
            theme.colors.dim_text,
        );
    } else {
        ctx.scene.push_clip(lay.list);
        let current = app.picker_current_value(picker.kind);
        for (index, item) in filtered.iter().enumerate() {
            let row = Rect::from_xywh(
                lay.list.x() + 4.0,
                lay.list.y() + index as f64 * PICKER_ROW_H - picker.scroll,
                lay.list.width() - 8.0,
                PICKER_ROW_H,
            );
            if row.bottom() < lay.list.y() || row.y() > lay.list.bottom() {
                continue;
            }
            if index == picker.selected {
                ctx.scene.fill_rounded_rect(
                    row,
                    theme.radius.small,
                    theme.colors.accent.scale_alpha(0.18),
                );
                ctx.scene
                    .stroke_rounded_rect(row, theme.radius.small, 1.5, theme.colors.accent);
            } else if app.picker_hover == Some(index) {
                ctx.scene.fill_rounded_rect(
                    row,
                    theme.radius.small,
                    theme.colors.shade.scale_alpha(1.8),
                );
            }
            ctx.label_left(
                row.x() + 10.0,
                row.center().y,
                &item.label,
                theme.typography.body.size,
                weight::NORMAL,
                theme.colors.text,
            );
            if picker.kind == pages::PickerKind::Decorations {
                let swatch = Rect::from_xywh(row.right() - 94.0, row.center().y - 11.0, 56.0, 22.0);
                let style = decoration_preview_style(&item.value, &theme);
                paint_decoration_swatch(ctx, swatch, style, &theme);
            }
            if item.value == current {
                let check = Rect::from_xywh(row.right() - 22.0, row.center().y - 7.0, 14.0, 14.0);
                paint_icon_themed(
                    ctx,
                    IconName::Check,
                    check,
                    theme.colors.accent,
                    IconTheme::Monochrome,
                );
            }
        }
        ctx.scene.pop_clip();
    }

    ctx.label_center(
        lay.hint.center().x,
        lay.hint.center().y,
        &app.tr("↑↓ select · Enter confirm · Esc close"),
        theme.typography.caption.size,
        weight::NORMAL,
        theme.colors.dim_text,
    );
}

fn decoration_preview_style(value: &str, theme: &Theme) -> DecorationsStyle {
    match value {
        "theme" => theme.decorations,
        "colorful" => DecorationsStyle::Colorful,
        _ => DecorationsStyle::Luna,
    }
}

/// Miniaturka paska tytułu w pickerze dekoracji (monochromatyczne ikony
/// albo trzy kolorowe przyciski).
fn paint_decoration_swatch(ctx: &mut PaintCtx, rect: Rect, style: DecorationsStyle, theme: &Theme) {
    ctx.scene
        .fill_rounded_rect(rect, theme.radius.small, theme.colors.window_bg);
    ctx.scene
        .stroke_rounded_rect(rect, theme.radius.small, 1.0, theme.colors.border);
    // Sugestia tytułu po lewej.
    ctx.scene.fill_rounded_rect(
        Rect::from_xywh(
            rect.x() + 6.0,
            rect.center().y - 1.5,
            (rect.width() * 0.32).min(22.0),
            3.0,
        ),
        1.5,
        theme.colors.dim_text.scale_alpha(0.6),
    );
    let d = 7.0;
    let mut x = rect.right() - 6.0 - d;
    let buttons = match style {
        DecorationsStyle::Colorful => [
            theme.colors.error,
            theme.colors.accent,
            theme.colors.warning,
        ],
        DecorationsStyle::Luna => [theme.colors.dim_text; 3],
    };
    // Od prawej: zamknij, maksymalizuj, minimalizuj.
    for color in buttons {
        ctx.scene.fill_rounded_rect(
            Rect::from_xywh(x, rect.center().y - d / 2.0, d, d),
            2.0,
            color,
        );
        x -= d + 3.0;
    }
}

struct EditorLayout {
    card: Rect,
    title: Rect,
    entry: Rect,
    save: Rect,
    cancel: Rect,
}

fn editor_layout(size: Size, theme: &Theme) -> EditorLayout {
    let w = (size.width - 160.0).clamp(320.0, 520.0);
    let h = 190.0_f64.min(size.height - 80.0);
    let card = Rect::from_xywh((size.width - w) / 2.0, (size.height - h) / 2.0, w, h);
    let title = Rect::from_xywh(card.x() + 20.0, card.y() + 14.0, card.width() - 40.0, 30.0);
    let entry = Rect::from_xywh(
        card.x() + 20.0,
        title.bottom() + 10.0,
        card.width() - 40.0,
        36.0,
    );
    let button_h = theme.metrics.button.height;
    let save = Rect::from_xywh(
        card.right() - 20.0 - 96.0,
        card.bottom() - 16.0 - button_h,
        96.0,
        button_h,
    );
    let cancel = Rect::from_xywh(save.x() - 8.0 - 96.0, save.y(), 96.0, button_h);
    EditorLayout {
        card,
        title,
        entry,
        save,
        cancel,
    }
}

fn editor_insert(app: &mut SettingsApp, text: &str) {
    let plain: String = text.chars().filter(|c| !c.is_control()).collect();
    if plain.is_empty() {
        return;
    }
    if let Some(editor) = &mut app.editor {
        editor.entry.insert_str(&plain);
    }
}

fn handle_editor_events(app: &mut SettingsApp, events: &[Event], size: Size, theme: &Theme) {
    let lay = editor_layout(size, theme);
    for event in events {
        match event {
            Event::PointerButton(button)
                if button.state == ButtonState::Pressed && button.button == PointerButton::Left =>
            {
                let p = button.position;
                if lay.save.contains(p) {
                    app.save_editor();
                } else if lay.cancel.contains(p) || !lay.card.contains(p) {
                    app.editor = None;
                } else if lay.entry.contains(p) {
                    if let Some(editor) = &mut app.editor {
                        editor.entry.set_focused(true);
                    }
                }
            }
            Event::Key(key) if key.state == ButtonState::Pressed => {
                let clipboard = app
                    .editor
                    .as_mut()
                    .and_then(|editor| clipboard_command(&mut editor.entry, key));
                if let Some(cmd) = clipboard {
                    apply_text_clipboard(app, cmd, TextPasteTarget::EditorEntry);
                    continue;
                }
                match key.keysym {
                    0xff1b => app.editor = None,
                    0xff0d | 0xff8d => app.save_editor(),
                    0xff08 => {
                        if let Some(editor) = &mut app.editor {
                            editor.entry.backspace();
                        }
                    }
                    0x61 if key.modifiers.ctrl => {
                        if let Some(editor) = &mut app.editor {
                            editor.entry.select_all();
                        }
                    }
                    _ => {
                        if !key.modifiers.ctrl {
                            if let Some(text) = &key.text {
                                editor_insert(app, text);
                            }
                        }
                    }
                }
            }
            Event::Text(text) => editor_insert(app, text),
            _ => {}
        }
    }
}

struct AdminLayout {
    card: Rect,
    title: Rect,
    subtitle: Rect,
    entry: Rect,
    error: Rect,
    save: Rect,
    cancel: Rect,
}

fn admin_layout(size: Size, theme: &Theme) -> AdminLayout {
    let w = (size.width - 160.0).clamp(360.0, 560.0);
    let h = 244.0_f64.min(size.height - 80.0);
    let card = Rect::from_xywh((size.width - w) / 2.0, (size.height - h) / 2.0, w, h);
    let title = Rect::from_xywh(card.x() + 20.0, card.y() + 14.0, card.width() - 40.0, 28.0);
    let subtitle = Rect::from_xywh(
        card.x() + 20.0,
        title.bottom() + 2.0,
        card.width() - 40.0,
        20.0,
    );
    let entry = Rect::from_xywh(
        card.x() + 20.0,
        subtitle.bottom() + 12.0,
        card.width() - 40.0,
        36.0,
    );
    let error = Rect::from_xywh(
        card.x() + 20.0,
        entry.bottom() + 6.0,
        card.width() - 40.0,
        18.0,
    );
    let button_h = theme.metrics.button.height;
    let save = Rect::from_xywh(
        card.right() - 20.0 - 96.0,
        card.bottom() - 16.0 - button_h,
        96.0,
        button_h,
    );
    let cancel = Rect::from_xywh(save.x() - 8.0 - 96.0, save.y(), 96.0, button_h);
    AdminLayout {
        card,
        title,
        subtitle,
        entry,
        error,
        save,
        cancel,
    }
}

fn admin_insert(app: &mut SettingsApp, text: &str) {
    let plain: String = text.chars().filter(|c| !c.is_control()).collect();
    if plain.is_empty() {
        return;
    }
    if let Some(prompt) = &mut app.admin {
        if !prompt.is_pending() {
            prompt.password.insert_str(&plain);
        }
    }
}

fn handle_admin_events(app: &mut SettingsApp, events: &[Event], size: Size, theme: &Theme) {
    let lay = admin_layout(size, theme);
    for event in events {
        match event {
            Event::PointerButton(button)
                if button.state == ButtonState::Pressed && button.button == PointerButton::Left =>
            {
                let p = button.position;
                if lay.save.contains(p) {
                    app.submit_admin_password();
                } else if lay.cancel.contains(p) || !lay.card.contains(p) {
                    app.admin = None;
                } else if lay.entry.contains(p) {
                    if let Some(prompt) = &mut app.admin {
                        prompt.password.set_focused(true);
                    }
                }
            }
            Event::Key(key) if key.state == ButtonState::Pressed => {
                let clipboard = app
                    .admin
                    .as_mut()
                    .filter(|prompt| !prompt.is_pending())
                    .and_then(|prompt| clipboard_command(&mut prompt.password, key));
                if let Some(cmd) = clipboard {
                    apply_text_clipboard(app, cmd, TextPasteTarget::AdminPassword);
                    continue;
                }
                match key.keysym {
                    0xff1b => app.admin = None,
                    0xff0d | 0xff8d => app.submit_admin_password(),
                    0xff08 => {
                        if let Some(prompt) = &mut app.admin {
                            if !prompt.is_pending() {
                                prompt.password.backspace();
                            }
                        }
                    }
                    0x61 if key.modifiers.ctrl => {
                        if let Some(prompt) = &mut app.admin {
                            if !prompt.is_pending() {
                                prompt.password.select_all();
                            }
                        }
                    }
                    _ => {
                        if !key.modifiers.ctrl {
                            if let Some(text) = &key.text {
                                admin_insert(app, text);
                            }
                        }
                    }
                }
            }
            Event::Text(text) => admin_insert(app, text),
            _ => {}
        }
    }
}

fn paint_admin(app: &SettingsApp, ctx: &mut PaintCtx, size: Size) {
    let Some(prompt) = &app.admin else {
        return;
    };
    let theme = *ctx.theme;
    let lay = admin_layout(size, &theme);
    ctx.scene
        .fill_rect(Rect::from_size(size), Color::rgba(0.0, 0.0, 0.0, 0.45));
    paint_frosted_panel(ctx, lay.card, theme.radius.large);
    ctx.label_left(
        lay.title.x(),
        lay.title.center().y,
        &app.tr("Administrator password"),
        theme.typography.heading.size,
        weight::BOLD,
        theme.colors.text,
    );
    let subtitle = match prompt.purpose {
        AdminPurpose::Greeter => {
            app.tr("Changing the login screen requires administrator approval")
        }
        AdminPurpose::SecurityEnabled(true) => {
            app.tr("Enabling the privacy monitor requires administrator approval")
        }
        AdminPurpose::SecurityEnabled(false) => {
            app.tr("Disabling the privacy monitor requires administrator approval")
        }
        AdminPurpose::UsbKey { .. } => {
            app.tr("Creating a USB unlock key requires administrator approval")
        }
    };
    ctx.label_left(
        lay.subtitle.x(),
        lay.subtitle.center().y,
        &subtitle,
        theme.typography.caption.size,
        weight::NORMAL,
        theme.colors.dim_text,
    );
    let mut password = prompt.password.clone();
    password.set_focused(true);
    password.paint(ctx, lay.entry);
    if let Some(error) = &prompt.error {
        ctx.label_left(
            lay.error.x(),
            lay.error.center().y,
            error,
            theme.typography.caption.size,
            weight::NORMAL,
            theme.colors.warning,
        );
    } else if prompt.is_pending() {
        ctx.label_left(
            lay.error.x(),
            lay.error.center().y,
            &app.tr("Applying changes…"),
            theme.typography.caption.size,
            weight::NORMAL,
            theme.colors.dim_text,
        );
    }
    let apply = match prompt.purpose {
        AdminPurpose::Greeter => app.tr("Apply changes"),
        AdminPurpose::SecurityEnabled(true) => app.tr("Turn on"),
        AdminPurpose::SecurityEnabled(false) => app.tr("Turn off"),
        AdminPurpose::UsbKey { .. } => app.tr("Create key"),
    };
    dialog_button(app, lay.save, apply, ButtonVariant::Suggested).paint(ctx, lay.save);
    dialog_button(app, lay.cancel, app.tr("Cancel"), ButtonVariant::Default).paint(ctx, lay.cancel);
}

/// Układ formularza konta (modal wyśrodkowany).
struct AccountLayout {
    card: Rect,
    title: Rect,
    subtitle: Rect,
    fields: Vec<(AccountField, Rect)>,
    error: Rect,
    submit: Rect,
    cancel: Rect,
}

fn account_layout(size: Size, theme: &Theme, form: &AccountForm) -> AccountLayout {
    let field_h = 38.0;
    let gap = 8.0;
    let w = (size.width - 160.0).clamp(380.0, 560.0);
    let fields = form.fields();
    let button_h = theme.metrics.button.height;
    let needed = 16.0
        + 28.0
        + 2.0
        + 18.0
        + 12.0
        + fields.len() as f64 * (field_h + gap)
        + 20.0
        + button_h
        + 16.0;
    let h = needed.min(size.height - 60.0);
    let card = Rect::from_xywh((size.width - w) / 2.0, (size.height - h) / 2.0, w, h);
    let title = Rect::from_xywh(card.x() + 20.0, card.y() + 14.0, card.width() - 40.0, 28.0);
    let subtitle = Rect::from_xywh(
        card.x() + 20.0,
        title.bottom() + 2.0,
        card.width() - 40.0,
        18.0,
    );
    let mut y = subtitle.bottom() + 12.0;
    let mut rects = Vec::new();
    for field in fields {
        rects.push((
            field,
            Rect::from_xywh(card.x() + 20.0, y, card.width() - 40.0, field_h),
        ));
        y += field_h + gap;
    }
    let error = Rect::from_xywh(card.x() + 20.0, y, card.width() - 40.0, 18.0);
    let submit = Rect::from_xywh(
        card.right() - 20.0 - 120.0,
        card.bottom() - 16.0 - button_h,
        120.0,
        button_h,
    );
    let cancel = Rect::from_xywh(submit.x() - 8.0 - 96.0, submit.y(), 96.0, button_h);
    AccountLayout {
        card,
        title,
        subtitle,
        fields: rects,
        error,
        submit,
        cancel,
    }
}

fn account_insert(app: &mut SettingsApp, field: AccountField, text: &str) {
    let plain: String = text.chars().filter(|c| !c.is_control()).collect();
    if plain.is_empty() {
        return;
    }
    if let Some(form) = &mut app.account_form {
        form.entry_mut(field).insert_str(&plain);
    }
}

fn handle_account_events(app: &mut SettingsApp, events: &[Event], size: Size, theme: &Theme) {
    let Some(form) = &app.account_form else {
        return;
    };
    let lay = account_layout(size, theme, form);
    let pending = form.is_pending();
    for event in events {
        match event {
            Event::PointerButton(button)
                if button.state == ButtonState::Pressed && button.button == PointerButton::Left =>
            {
                let p = button.position;
                if lay.submit.contains(p) {
                    app.submit_account_form();
                } else if lay.cancel.contains(p) || !lay.card.contains(p) {
                    if !pending {
                        app.account_form = None;
                    }
                } else if let Some((field, _)) =
                    lay.fields.iter().find(|(_, rect)| rect.contains(p))
                {
                    if let Some(form) = &mut app.account_form {
                        form.focus = *field;
                        form.sync_focus();
                    }
                }
            }
            Event::Key(key) if key.state == ButtonState::Pressed => {
                if pending {
                    continue;
                }
                let focus = app.account_form.as_ref().map(|form| form.focus);
                let clipboard = match (app.account_form.as_mut(), focus) {
                    (Some(form), Some(focus)) => clipboard_command(form.entry_mut(focus), key),
                    _ => None,
                };
                if let Some(cmd) = clipboard {
                    if let Some(focus) = focus {
                        apply_text_clipboard(app, cmd, TextPasteTarget::AccountEntry(focus));
                    }
                    continue;
                }
                match key.keysym {
                    0xff1b => app.account_form = None,
                    0xff0d | 0xff8d => app.submit_account_form(),
                    0xff09 => {
                        if let Some(form) = &mut app.account_form {
                            form.cycle_focus(key.modifiers.shift);
                        }
                    }
                    0xff08 => {
                        if let (Some(form), Some(focus)) = (&mut app.account_form, focus) {
                            form.entry_mut(focus).backspace();
                        }
                    }
                    0x61 if key.modifiers.ctrl => {
                        if let (Some(form), Some(focus)) = (&mut app.account_form, focus) {
                            form.entry_mut(focus).select_all();
                        }
                    }
                    _ => {
                        if !key.modifiers.ctrl {
                            if let (Some(text), Some(focus)) = (&key.text, focus) {
                                account_insert(app, focus, text);
                            }
                        }
                    }
                }
            }
            Event::Text(text) => {
                if !pending {
                    if let Some(focus) = app.account_form.as_ref().map(|form| form.focus) {
                        account_insert(app, focus, text);
                    }
                }
            }
            _ => {}
        }
    }
}

fn paint_account(app: &SettingsApp, ctx: &mut PaintCtx, size: Size) {
    let Some(form) = &app.account_form else {
        return;
    };
    let theme = *ctx.theme;
    let lay = account_layout(size, &theme, form);
    ctx.scene
        .fill_rect(Rect::from_size(size), Color::rgba(0.0, 0.0, 0.0, 0.45));
    paint_frosted_panel(ctx, lay.card, theme.radius.large);
    ctx.label_left(
        lay.title.x(),
        lay.title.center().y,
        &app.tr(form.mode.title()),
        theme.typography.heading.size,
        weight::BOLD,
        theme.colors.text,
    );
    let subtitle = match &form.mode {
        crate::app::AccountMode::AddUser => app.tr("Creates a home folder and the bash shell"),
        crate::app::AccountMode::ChangePassword { login } => {
            format!("{}: {login}", app.tr("New password for account"))
        }
        crate::app::AccountMode::EditAccount { login, .. } => {
            format!(
                "{}: {login}",
                app.tr("Display name shown on the sign-in screen")
            )
        }
    };
    ctx.label_left(
        lay.subtitle.x(),
        lay.subtitle.center().y,
        &subtitle,
        theme.typography.caption.size,
        weight::NORMAL,
        theme.colors.dim_text,
    );
    for (field, rect) in &lay.fields {
        let mut entry = form.entry(*field).clone();
        // Kursor rysuje tylko aktywne pole — reszta wygląda jak zwykłe pola.
        entry.set_focused(*field == form.focus);
        entry.paint(ctx, *rect);
    }
    if let Some(error) = &form.error {
        ctx.label_left(
            lay.error.x(),
            lay.error.center().y,
            error,
            theme.typography.caption.size,
            weight::NORMAL,
            theme.colors.warning,
        );
    } else if form.is_pending() {
        ctx.label_left(
            lay.error.x(),
            lay.error.center().y,
            &app.tr("Applying changes…"),
            theme.typography.caption.size,
            weight::NORMAL,
            theme.colors.dim_text,
        );
    }
    let submit_label = match form.mode {
        crate::app::AccountMode::AddUser => app.tr("Create account"),
        crate::app::AccountMode::ChangePassword { .. } => app.tr("Change password"),
        crate::app::AccountMode::EditAccount { .. } => app.tr("Save changes"),
    };
    dialog_button(app, lay.submit, submit_label, ButtonVariant::Suggested).paint(ctx, lay.submit);
    dialog_button(app, lay.cancel, app.tr("Cancel"), ButtonVariant::Default).paint(ctx, lay.cancel);
}

/// Geometria modala kadrowania zdjęcia profilowego.
struct AvatarLayout {
    card: Rect,
    title: Rect,
    preview: Rect,
    hint: Rect,
    error: Rect,
    cancel: Rect,
    save: Rect,
}

fn avatar_layout(size: Size, theme: &Theme) -> AvatarLayout {
    let w = (size.width - 120.0).clamp(360.0, 460.0);
    let max_preview = (w - 80.0).min(320.0);
    let preview = (size.height - 300.0).clamp(180.0, max_preview);
    let button_h = theme.metrics.button.height;
    let h = 18.0 + 28.0 + 14.0 + preview + 12.0 + 18.0 + 4.0 + 18.0 + 10.0 + button_h + 16.0;
    let card = Rect::from_xywh((size.width - w) / 2.0, (size.height - h) / 2.0, w, h);
    let title = Rect::from_xywh(card.x() + 24.0, card.y() + 18.0, card.width() - 48.0, 28.0);
    let preview_rect = Rect::from_xywh(
        card.center().x - preview / 2.0,
        title.bottom() + 14.0,
        preview,
        preview,
    );
    let hint = Rect::from_xywh(
        card.x() + 24.0,
        preview_rect.bottom() + 12.0,
        card.width() - 48.0,
        18.0,
    );
    let error = Rect::from_xywh(
        card.x() + 24.0,
        hint.bottom() + 4.0,
        card.width() - 48.0,
        18.0,
    );
    let save = Rect::from_xywh(
        card.right() - 24.0 - 120.0,
        card.bottom() - 16.0 - button_h,
        120.0,
        button_h,
    );
    let cancel = Rect::from_xywh(save.x() - 8.0 - 96.0, save.y(), 96.0, button_h);
    AvatarLayout {
        card,
        title,
        preview: preview_rect,
        hint,
        error,
        cancel,
        save,
    }
}

fn paint_avatar_editor(app: &SettingsApp, ctx: &mut PaintCtx, size: Size) {
    let Some(editor) = &app.avatar_editor else {
        return;
    };
    let theme = *ctx.theme;
    let lay = avatar_layout(size, &theme);
    ctx.scene
        .fill_rect(Rect::from_size(size), Color::rgba(0.0, 0.0, 0.0, 0.45));
    paint_frosted_panel(ctx, lay.card, theme.radius.large);
    ctx.label_left(
        lay.title.x(),
        lay.title.center().y,
        &app.tr("Profile picture"),
        theme.typography.heading.size,
        weight::BOLD,
        theme.colors.text,
    );

    let radius = lay.preview.width().min(lay.preview.height()) / 2.0;
    ctx.scene
        .fill_circle(lay.preview.center(), radius, theme.colors.shade);
    ctx.scene.push_clip_rounded(lay.preview, radius);
    ctx.scene
        .image(editor.image_rect(lay.preview), editor.source.clone());
    ctx.scene.pop_clip();
    ctx.scene.stroke_rounded_rect(
        lay.preview,
        radius,
        2.0,
        theme.colors.accent.scale_alpha(0.85),
    );

    let hint = fit_text(
        &app.tr("Drag to reposition, scroll to zoom"),
        lay.hint.width(),
        theme.typography.caption.size,
        weight::NORMAL,
        ctx.text,
    );
    ctx.label_center(
        lay.hint.center().x,
        lay.hint.center().y,
        &hint,
        theme.typography.caption.size,
        weight::NORMAL,
        theme.colors.dim_text,
    );
    if let Some(error) = &editor.error {
        let error = fit_text(
            error,
            lay.error.width(),
            theme.typography.caption.size,
            weight::NORMAL,
            ctx.text,
        );
        ctx.label_center(
            lay.error.center().x,
            lay.error.center().y,
            &error,
            theme.typography.caption.size,
            weight::NORMAL,
            theme.colors.warning,
        );
    }
    dialog_button(app, lay.cancel, app.tr("Cancel"), ButtonVariant::Default).paint(ctx, lay.cancel);
    dialog_button(app, lay.save, app.tr("Save"), ButtonVariant::Suggested).paint(ctx, lay.save);
}

fn handle_avatar_events(app: &mut SettingsApp, events: &[Event], size: Size, theme: &Theme) {
    let lay = avatar_layout(size, theme);
    for event in events {
        match event {
            Event::PointerButton(button)
                if button.state == ButtonState::Pressed && button.button == PointerButton::Left =>
            {
                let p = button.position;
                if !lay.card.contains(p) {
                    app.avatar_editor = None;
                    continue;
                }
                if lay.cancel.contains(p) {
                    app.avatar_editor = None;
                } else if lay.save.contains(p) {
                    app.save_avatar();
                } else if lay.preview.contains(p) {
                    if let Some(editor) = &mut app.avatar_editor {
                        editor.drag_last = Some(p);
                        editor.error = None;
                    }
                }
            }
            Event::PointerMotion { position, .. } => {
                if let Some(editor) = &mut app.avatar_editor {
                    if let Some(last) = editor.drag_last {
                        let delta = Point::new(position.x - last.x, position.y - last.y);
                        editor.drag(delta, lay.preview);
                        editor.drag_last = Some(*position);
                    }
                }
            }
            Event::PointerButton(button)
                if button.state == ButtonState::Released
                    && button.button == PointerButton::Left =>
            {
                if let Some(editor) = &mut app.avatar_editor {
                    editor.drag_last = None;
                }
            }
            Event::PointerLeave => {
                if let Some(editor) = &mut app.avatar_editor {
                    editor.drag_last = None;
                }
            }
            Event::Scroll(scroll) if lay.preview.contains(scroll.position) => {
                let factor = 1.1_f64.powi(scroll.notches_y().round() as i32);
                if let Some(editor) = &mut app.avatar_editor {
                    editor.zoom_by(factor);
                    editor.error = None;
                }
            }
            Event::Key(key) if key.state == ButtonState::Pressed => match key.keysym {
                0xff1b => app.avatar_editor = None,
                0xff0d | 0xff8d => app.save_avatar(),
                _ => {}
            },
            _ => {}
        }
    }
}

fn paint_editor(app: &SettingsApp, ctx: &mut PaintCtx, size: Size) {
    let Some(editor) = &app.editor else {
        return;
    };
    let theme = *ctx.theme;
    let lay = editor_layout(size, &theme);
    ctx.scene
        .fill_rect(Rect::from_size(size), Color::rgba(0.0, 0.0, 0.0, 0.45));
    paint_frosted_panel(ctx, lay.card, theme.radius.large);
    ctx.label_left(
        lay.title.x(),
        lay.title.center().y,
        &editor.title,
        theme.typography.heading.size,
        weight::BOLD,
        theme.colors.text,
    );
    let mut entry = editor.entry.clone();
    entry.set_focused(true);
    entry.paint(ctx, lay.entry);
    dialog_button(app, lay.save, app.tr("Save"), ButtonVariant::Suggested).paint(ctx, lay.save);
    dialog_button(app, lay.cancel, app.tr("Cancel"), ButtonVariant::Default).paint(ctx, lay.cancel);
}

// ── Nagrywanie skrótu klawiszowego ──

/// Przechwytuje pierwszą kombinację z Super/Ctrl/Alt (Esc anuluje).
fn handle_shortcut_record(app: &mut SettingsApp, events: &[Event]) {
    for event in events {
        if let Event::Key(key) = event {
            if key.state != ButtonState::Pressed {
                continue;
            }
            if key.keysym == 0xff1b {
                app.shortcut_record = None;
                return;
            }
            // Same modyfikatory nie tworzą kombinacji.
            if (0xffe1..=0xffee).contains(&key.keysym) {
                continue;
            }
            let modifiers = key.modifiers;
            if modifiers.logo || modifiers.ctrl || modifiers.alt {
                let binding = libluna_core::shortcuts::Binding::from_key(
                    modifiers.logo,
                    modifiers.ctrl,
                    modifiers.alt,
                    modifiers.shift,
                    key.keysym,
                );
                // Alt+Tab i Alt+F4 obsługuje kompozytor niezależnie od konfiguracji.
                let reserved = !binding.logo
                    && !binding.ctrl
                    && binding.alt
                    && !binding.shift
                    && matches!(binding.keysym, 0xff09 | 0xffbe);
                if reserved {
                    app.show_status(app.tr("This combination is reserved"));
                    continue;
                }
                app.assign_shortcut(binding);
                app.shortcut_record = None;
                return;
            }
        }
    }
}

fn paint_shortcut_record(app: &SettingsApp, ctx: &mut PaintCtx, size: Size) {
    let Some(action) = app.shortcut_record else {
        return;
    };
    let theme = *ctx.theme;
    let w = (size.width - 120.0).clamp(360.0, 520.0);
    let h = 184.0;
    let card = Rect::from_xywh((size.width - w) / 2.0, (size.height - h) / 2.0, w, h);
    ctx.scene
        .fill_rect(Rect::from_size(size), Color::rgba(0.0, 0.0, 0.0, 0.45));
    paint_frosted_panel(ctx, card, theme.radius.large);
    ctx.label_left(
        card.x() + 20.0,
        card.y() + 30.0,
        &app.tr("Press a key combination"),
        theme.typography.heading.size,
        weight::BOLD,
        theme.colors.text,
    );
    ctx.label_left(
        card.x() + 20.0,
        card.y() + 56.0,
        &crate::pages::shortcut_action_label(action, &app.i18n().borrow()),
        theme.typography.body.size,
        weight::NORMAL,
        theme.colors.dim_text,
    );
    let slot = Rect::from_xywh(card.x() + 20.0, card.y() + 74.0, w - 40.0, 48.0);
    ctx.scene.fill_rounded_rect(
        slot,
        theme.radius.small,
        theme.colors.shade.scale_alpha(1.6),
    );
    ctx.scene
        .stroke_rounded_rect(slot, theme.radius.small, 1.5, theme.colors.accent);
    ctx.label_center(
        slot.center().x,
        slot.center().y,
        &app.tr("Super, Ctrl or Alt + key"),
        theme.typography.body.size,
        weight::NORMAL,
        theme.colors.text,
    );
    ctx.label_left(
        card.x() + 20.0,
        card.bottom() - 22.0,
        &app.tr("Press Esc to cancel"),
        theme.typography.caption.size,
        weight::NORMAL,
        theme.colors.dim_text,
    );
}

// ── Panel Info (BottomSheet) ──

/// Wewnętrzny obszar treści panelu Info.
fn info_content_rect(app: &SettingsApp, size: Size, theme: &Theme) -> Rect {
    let content = app.info_sheet.content_rect(size, theme);
    Rect::from_xywh(
        content.x() + 20.0,
        content.y() + 8.0,
        (content.width() - 40.0).max(0.0),
        (content.height() - 16.0).max(0.0),
    )
}

fn paint_info_sheet(app: &SettingsApp, ctx: &mut PaintCtx, size: Size) {
    let theme = *ctx.theme;
    let content = info_content_rect(app, size, &theme);
    let groups = pages::info_groups(app);
    if groups.is_empty() {
        ctx.label_center(
            content.center().x,
            content.center().y,
            &app.tr("No additional information for this page"),
            theme.typography.body.size,
            weight::NORMAL,
            theme.colors.dim_text,
        );
        return;
    }

    let heights = row_heights(&groups, &theme);
    let page = preferences_page(&groups, &heights);
    let mut scroll = app.info_scroll;
    scroll.set_content_height(page.content_height(row_height(&theme), &theme));
    let offset = scroll.offset().min(scroll.max_offset(content));
    let area = Rect::from_xywh(
        content.x(),
        content.y() - offset,
        content.width(),
        scroll.content_height().max(content.height()),
    );

    ctx.scene.push_clip(content);
    let contents = page.paint(ctx, area, row_height(&theme));
    for (group_index, (group, group_rect)) in groups.iter().zip(contents.iter()).enumerate() {
        let rects = PreferencesGroup::row_rects(
            *group_rect,
            heights.get(group_index).map(Vec::as_slice).unwrap_or(&[]),
        );
        for (index, row) in group.rows.iter().enumerate() {
            if let Some(rect) = rects.get(index) {
                paint_row(
                    ctx,
                    row,
                    *rect,
                    index + 1 == group.rows.len(),
                    app.icons.theme,
                    app.pointer,
                );
            }
        }
    }
    ctx.scene.pop_clip();
    scroll.paint_scrollbar(ctx, content);
}

fn handle_info_events(
    app: &mut SettingsApp,
    events: &[Event],
    size: Size,
    theme: &Theme,
    text: &dyn TextLayout,
) {
    let groups = pages::info_groups(app);
    let heights = row_heights(&groups, theme);
    let page = preferences_page(&groups, &heights);
    let content = info_content_rect(app, size, theme);
    app.info_scroll
        .configure(content, page.content_height(row_height(theme), theme));

    for event in events {
        match event {
            Event::PointerMotion { position, .. } => {
                if matches!(
                    app.info_scroll.handle_pointer(event, theme),
                    ScrollDrag::Moved
                ) {
                    continue;
                }
                app.info_sheet.update_drag(position.y);
            }
            Event::PointerButton(button)
                if button.state == ButtonState::Pressed && button.button == PointerButton::Left =>
            {
                let p = button.position;
                if app.info_sheet.close_at(size, theme, p)
                    || app.info_sheet.scrim_at(size, theme, p)
                {
                    app.close_info_sheet();
                } else if app.info_sheet.drag_zone_at(size, theme, p) {
                    app.info_sheet.begin_drag(p.y);
                } else if content.contains(p) {
                    if matches!(
                        app.info_scroll.handle_pointer(event, theme),
                        ScrollDrag::Captured
                    ) {
                        continue;
                    }
                    let hits = row_hits(&groups, content, theme, text, app.info_scroll.offset());
                    for hit in hits {
                        handle_click(app, hit, p, theme, text);
                    }
                }
            }
            Event::PointerButton(button)
                if button.state == ButtonState::Released
                    && button.button == PointerButton::Left =>
            {
                app.info_scroll.handle_pointer(event, theme);
                if app.info_sheet.end_drag(theme) {
                    app.close_info_sheet();
                }
            }
            Event::Scroll(scroll) if content.contains(scroll.position) => {
                app.info_scroll
                    .handle_wheel_smooth(event, theme.reduce_motion);
            }
            Event::ScrollStop { position, .. } if content.contains(*position) => {
                app.info_scroll
                    .handle_wheel_smooth(event, theme.reduce_motion);
            }
            Event::Key(key) if key.state == ButtonState::Pressed && key.keysym == 0xff1b => {
                app.close_info_sheet();
            }
            _ => {}
        }
    }
}

// ── Wybór tapety z dysku ──

const WALLPAPER_COLS: usize = 3;
const WALLPAPER_GAP: f64 = 14.0;
const WALLPAPER_ROW_H: f64 = 34.0;
const WALLPAPER_SHEET_ROW_H: f64 = 44.0;
const WALLPAPER_SHEET_W: f64 = 430.0;

struct WallpaperLayout {
    card: Rect,
    title: Rect,
    path: Rect,
    grid: Rect,
    hint: Rect,
    choose: Rect,
    cancel: Rect,
    toggle: Rect,
    chip: Rect,
    /// Arkusz „Więcej tapet” (liczony zawsze, rysowany gdy otwarty).
    sheet: Rect,
    sheet_title: Rect,
    sheet_rows: Vec<Rect>,
}

fn wallpaper_layout(app: &SettingsApp, size: Size, theme: &Theme) -> WallpaperLayout {
    let w = (size.width - 120.0).clamp(420.0, 900.0);
    let h = (size.height - 100.0).clamp(300.0, 660.0);
    let card = Rect::from_xywh((size.width - w) / 2.0, (size.height - h) / 2.0, w, h);
    let title = Rect::from_xywh(card.x() + 20.0, card.y() + 14.0, card.width() - 88.0, 28.0);
    let toggle = Rect::from_xywh(
        card.right() - 20.0 - 34.0,
        title.center().y - 17.0,
        34.0,
        34.0,
    );
    let path = Rect::from_xywh(
        card.x() + 20.0,
        title.bottom() + 2.0,
        card.width() - 40.0,
        20.0,
    );
    let chip = Rect::from_xywh(path.right() - 132.0, path.y() - 3.0, 132.0, 26.0);
    let button_h = theme.metrics.button.height;
    let choose = Rect::from_xywh(
        card.right() - 20.0 - 120.0,
        card.bottom() - 16.0 - button_h,
        120.0,
        button_h,
    );
    let cancel = Rect::from_xywh(choose.x() - 8.0 - 96.0, choose.y(), 96.0, button_h);
    let hint = Rect::from_xywh(
        card.x() + 20.0,
        choose.y() - 26.0,
        card.width() - 40.0,
        18.0,
    );
    let grid = Rect::from_xywh(
        card.x() + 16.0,
        path.bottom() + 10.0,
        card.width() - 32.0,
        (hint.y() - path.bottom() - 18.0).max(0.0),
    );

    // Arkusz „Więcej tapet” nad kartą.
    let rows = app
        .wallpaper_picker
        .as_ref()
        .map(|picker| picker.sources.len() + 2)
        .unwrap_or(0);
    let sheet_h = 60.0 + rows as f64 * WALLPAPER_SHEET_ROW_H + 14.0;
    let sheet_w = WALLPAPER_SHEET_W.min((size.width - 80.0).max(240.0));
    let sheet = Rect::from_xywh(
        (size.width - sheet_w) / 2.0,
        (size.height - sheet_h) / 2.0,
        sheet_w,
        sheet_h,
    );
    let sheet_title = Rect::from_xywh(
        sheet.x() + 18.0,
        sheet.y() + 14.0,
        sheet.width() - 36.0,
        24.0,
    );
    let sheet_rows = (0..rows)
        .map(|index| {
            Rect::from_xywh(
                sheet.x() + 8.0,
                sheet_title.bottom() + 8.0 + index as f64 * WALLPAPER_SHEET_ROW_H,
                sheet.width() - 16.0,
                WALLPAPER_SHEET_ROW_H,
            )
        })
        .collect();

    WallpaperLayout {
        card,
        title,
        path,
        grid,
        hint,
        choose,
        cancel,
        toggle,
        chip,
        sheet,
        sheet_title,
        sheet_rows,
    }
}

/// Rozmiar kafla: podgląd 16:9 + pasek z nazwą pod nim.
fn wallpaper_tile_size(grid: Rect) -> (f64, f64) {
    let width = ((grid.width() - WALLPAPER_GAP * (WALLPAPER_COLS as f64 - 1.0))
        / WALLPAPER_COLS as f64)
        .max(40.0);
    let inner = (width - 12.0).max(10.0);
    (width, inner * 9.0 / 16.0 + 32.0)
}

fn wallpaper_row_count(app: &SettingsApp) -> usize {
    app.wallpaper_picker
        .as_ref()
        .map(|picker| (picker.entries.len() + 1).div_ceil(WALLPAPER_COLS))
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WallpaperHit {
    Entry(usize),
    More,
}

fn wallpaper_hit(app: &SettingsApp, lay: &WallpaperLayout, p: Point) -> Option<WallpaperHit> {
    let picker = app.wallpaper_picker.as_ref()?;
    if !lay.grid.contains(p) {
        return None;
    }
    if picker.browse {
        let index = ((p.y - lay.grid.y() + picker.scroll) / WALLPAPER_ROW_H).floor() as usize;
        return (index < picker.entries.len()).then_some(WallpaperHit::Entry(index));
    }
    let (tile_w, tile_h) = wallpaper_tile_size(lay.grid);
    let column = ((p.x - lay.grid.x()) / (tile_w + WALLPAPER_GAP)).floor();
    let row = ((p.y - lay.grid.y() + picker.scroll) / (tile_h + WALLPAPER_GAP)).floor();
    if column < 0.0 || column >= WALLPAPER_COLS as f64 || row < 0.0 {
        return None;
    }
    let x0 = lay.grid.x() + column * (tile_w + WALLPAPER_GAP);
    let y0 = lay.grid.y() + row * (tile_h + WALLPAPER_GAP) - picker.scroll;
    if p.x > x0 + tile_w || p.y > y0 + tile_h {
        return None;
    }
    let index = row as usize * WALLPAPER_COLS + column as usize;
    if index == 0 {
        Some(WallpaperHit::More)
    } else if index <= picker.entries.len() {
        Some(WallpaperHit::Entry(index - 1))
    } else {
        None
    }
}

fn wallpaper_max_scroll(app: &SettingsApp, lay: &WallpaperLayout) -> f64 {
    let Some(picker) = &app.wallpaper_picker else {
        return 0.0;
    };
    if picker.browse {
        let content = picker.entries.len() as f64 * WALLPAPER_ROW_H;
        return (content - lay.grid.height()).max(0.0);
    }
    let (_, tile_h) = wallpaper_tile_size(lay.grid);
    let rows = wallpaper_row_count(app) as f64;
    let content = rows * tile_h + (rows - 1.0).max(0.0) * WALLPAPER_GAP;
    (content - lay.grid.height()).max(0.0)
}

/// Przewija siatkę tak, żeby wybrany kafel był widoczny.
fn wallpaper_reveal(app: &mut SettingsApp, lay: &WallpaperLayout) {
    let max = wallpaper_max_scroll(app, lay);
    let Some(picker) = &mut app.wallpaper_picker else {
        return;
    };
    if picker.browse {
        let top = picker.selected as f64 * WALLPAPER_ROW_H;
        if top < picker.scroll {
            picker.scroll = top;
        } else if top + WALLPAPER_ROW_H > picker.scroll + lay.grid.height() {
            picker.scroll = top + WALLPAPER_ROW_H - lay.grid.height();
        }
    } else {
        let (_, tile_h) = wallpaper_tile_size(lay.grid);
        let row = (picker.selected / WALLPAPER_COLS) as f64;
        let top = row * (tile_h + WALLPAPER_GAP);
        if top < picker.scroll {
            picker.scroll = top;
        } else if top + tile_h > picker.scroll + lay.grid.height() {
            picker.scroll = top + tile_h - lay.grid.height();
        }
    }
    picker.scroll = picker.scroll.clamp(0.0, max);
}

fn handle_wallpaper_events(app: &mut SettingsApp, events: &[Event], size: Size, theme: &Theme) {
    let lay = wallpaper_layout(app, size, theme);
    for event in events {
        match event {
            Event::PointerMotion { position, .. } => {
                let more = app
                    .wallpaper_picker
                    .as_ref()
                    .is_some_and(|picker| picker.more);
                let hover = if more {
                    None
                } else {
                    match wallpaper_hit(app, &lay, *position) {
                        Some(WallpaperHit::Entry(index)) => Some(index + 1),
                        Some(WallpaperHit::More) => Some(0),
                        None => None,
                    }
                };
                let more_hover = if more {
                    lay.sheet_rows
                        .iter()
                        .position(|row| row.contains(*position))
                } else {
                    None
                };
                if let Some(picker) = &mut app.wallpaper_picker {
                    picker.hover = hover;
                    picker.more_hover = more_hover;
                }
            }
            Event::PointerLeave => {
                if let Some(picker) = &mut app.wallpaper_picker {
                    picker.hover = None;
                    picker.more_hover = None;
                }
            }
            Event::PointerButton(button)
                if button.state == ButtonState::Pressed && button.button == PointerButton::Left =>
            {
                let p = button.position;
                let more = app
                    .wallpaper_picker
                    .as_ref()
                    .is_some_and(|picker| picker.more);
                if more {
                    if let Some(index) = lay.sheet_rows.iter().position(|row| row.contains(p)) {
                        wallpaper_sheet_action(app, index);
                    } else if !lay.sheet.contains(p) {
                        if let Some(picker) = &mut app.wallpaper_picker {
                            picker.more = false;
                        }
                    }
                    continue;
                }
                if lay.cancel.contains(p) || !lay.card.contains(p) {
                    app.cancel_wallpaper_picker();
                } else if lay.toggle.contains(p) {
                    if let Some(picker) = &mut app.wallpaper_picker {
                        if picker.browse {
                            picker.show_grid();
                        } else {
                            picker.browse_disk();
                        }
                    }
                } else if lay.choose.contains(p) {
                    app.choose_wallpaper();
                } else if let Some(hit) = wallpaper_hit(app, &lay, p) {
                    match hit {
                        WallpaperHit::More => {
                            if let Some(picker) = &mut app.wallpaper_picker {
                                picker.more = true;
                                picker.more_hover = None;
                            }
                        }
                        WallpaperHit::Entry(index) => app.wallpaper_pick(index),
                    }
                }
            }
            Event::Scroll(scroll) if lay.grid.contains(scroll.position) => {
                let max = wallpaper_max_scroll(app, &lay);
                let step = if app
                    .wallpaper_picker
                    .as_ref()
                    .is_some_and(|picker| picker.browse)
                {
                    WALLPAPER_ROW_H * 2.0
                } else {
                    wallpaper_tile_size(lay.grid).1 + WALLPAPER_GAP
                };
                let step = scroll.notches_y() * step;
                if let Some(picker) = &mut app.wallpaper_picker {
                    picker.scroll = (picker.scroll + step).clamp(0.0, max);
                }
            }
            Event::Key(key) if key.state == ButtonState::Pressed => {
                if key.keysym == 0xff1b {
                    if app
                        .wallpaper_picker
                        .as_ref()
                        .is_some_and(|picker| picker.more)
                    {
                        if let Some(picker) = &mut app.wallpaper_picker {
                            picker.more = false;
                        }
                    } else {
                        app.cancel_wallpaper_picker();
                    }
                    continue;
                }
                match key.keysym {
                    0xff0d | 0xff8d => app.choose_wallpaper(),
                    0xff51 => wallpaper_move(app, -1, 0),
                    0xff53 => wallpaper_move(app, 1, 0),
                    0xff52 => wallpaper_move(app, 0, -1),
                    0xff54 => wallpaper_move(app, 0, 1),
                    0xff50 => wallpaper_move(app, 0, -3),
                    0xff57 => wallpaper_move(app, 0, 3),
                    _ => continue,
                }
                wallpaper_reveal(app, &lay);
            }
            _ => {}
        }
    }
}

/// Działanie wiersza arkusza „Więcej tapet”.
fn wallpaper_sheet_action(app: &mut SettingsApp, index: usize) {
    let sources_len = app
        .wallpaper_picker
        .as_ref()
        .map(|picker| picker.sources.len())
        .unwrap_or(0);
    if index < sources_len {
        let path = app
            .wallpaper_picker
            .as_ref()
            .map(|picker| picker.sources[index].path.clone());
        if let (Some(path), Some(picker)) = (path, &mut app.wallpaper_picker) {
            picker.navigate(path);
            picker.more = false;
        }
    } else if index == sources_len {
        app.surprise_wallpaper();
    } else if let Some(picker) = &mut app.wallpaper_picker {
        picker.browse_disk();
    }
}

fn wallpaper_move(app: &mut SettingsApp, dx: i64, dy: i64) {
    let Some(picker) = &mut app.wallpaper_picker else {
        return;
    };
    if picker.entries.is_empty() {
        return;
    }
    let cols = if picker.browse {
        1
    } else {
        WALLPAPER_COLS as i64
    };
    let next = picker.selected as i64 + dx + dy * cols;
    picker.selected = next.clamp(0, picker.entries.len() as i64 - 1) as usize;
}

fn paint_wallpaper_picker(app: &SettingsApp, ctx: &mut PaintCtx, size: Size) {
    let Some(picker) = &app.wallpaper_picker else {
        return;
    };
    let theme = *ctx.theme;
    let lay = wallpaper_layout(app, size, &theme);
    ctx.scene
        .fill_rect(Rect::from_size(size), Color::rgba(0.0, 0.0, 0.0, 0.45));
    paint_frosted_panel(ctx, lay.card, theme.radius.large);

    ctx.label_left(
        lay.title.x(),
        lay.title.center().y,
        &match picker.target {
            WallpaperTarget::Greeter | WallpaperTarget::Desktop => app.tr("Choose a wallpaper"),
            WallpaperTarget::Avatar => app.tr("Choose a profile picture"),
        },
        theme.typography.heading.size,
        weight::BOLD,
        theme.colors.text,
    );

    // Przełącznik: siatka miniatur ↔ lista plików.
    ctx.scene
        .fill_rounded_rect(lay.toggle, theme.radius.small, theme.colors.shade);
    let toggle_icon = if picker.browse {
        IconName::Grid
    } else {
        IconName::List
    };
    paint_icon_themed(
        ctx,
        toggle_icon,
        Rect::from_xywh(
            lay.toggle.center().x - 9.0,
            lay.toggle.center().y - 9.0,
            18.0,
            18.0,
        ),
        theme.colors.dim_text,
        IconTheme::Monochrome,
    );

    // Ścieżka + plakietka miejsca docelowego.
    let path_width = (lay.path.width() - lay.chip.width() - 12.0).max(0.0);
    let path = fit_text(
        &picker.dir.display().to_string(),
        path_width,
        theme.typography.caption.size,
        weight::NORMAL,
        ctx.text,
    );
    ctx.label_left(
        lay.path.x(),
        lay.path.center().y,
        &path,
        theme.typography.caption.size,
        weight::NORMAL,
        theme.colors.dim_text,
    );
    ctx.scene
        .fill_rounded_rect(lay.chip, lay.chip.height() / 2.0, theme.colors.shade);
    let target = match picker.target {
        WallpaperTarget::Greeter => app.tr("Login Screen"),
        WallpaperTarget::Desktop => app.tr("Desktop"),
        WallpaperTarget::Avatar => app.tr("Profile picture"),
    };
    ctx.label_center(
        lay.chip.center().x,
        lay.chip.center().y,
        &target,
        theme.typography.caption.size,
        weight::NORMAL,
        theme.colors.dim_text,
    );

    if picker.browse {
        if picker.entries.is_empty() {
            ctx.label_center(
                lay.grid.center().x,
                lay.grid.center().y,
                &app.tr("No PNG images in this folder"),
                theme.typography.body.size,
                weight::NORMAL,
                theme.colors.dim_text,
            );
        } else {
            paint_wallpaper_list(picker, ctx, &lay, &theme);
        }
    } else {
        // Siatka zawsze rysuje kafel „Więcej tapet” — także w pustym katalogu.
        paint_wallpaper_grid(app, picker, ctx, &lay, &theme);
        if picker.entries.is_empty() {
            let (_, tile_h) = wallpaper_tile_size(lay.grid);
            ctx.label_center(
                lay.grid.center().x,
                lay.grid.y() + tile_h + 26.0,
                &app.tr("No PNG images in this folder"),
                theme.typography.body.size,
                weight::NORMAL,
                theme.colors.dim_text,
            );
        }
    }

    let hint = if picker.target == WallpaperTarget::Desktop && picker.previewed {
        app.tr("Live preview — Cancel restores the previous wallpaper")
    } else {
        match picker.target {
            WallpaperTarget::Greeter => app.tr("Only PNG images are supported by the login screen"),
            WallpaperTarget::Desktop => app.tr("Pick any PNG image from your computer"),
            WallpaperTarget::Avatar => app.tr("Pick a PNG image, then crop it in a circle"),
        }
    };
    ctx.label_left(
        lay.hint.x(),
        lay.hint.center().y,
        &fit_text(
            &hint,
            lay.hint.width(),
            theme.typography.caption.size,
            weight::NORMAL,
            ctx.text,
        ),
        theme.typography.caption.size,
        weight::NORMAL,
        if picker.previewed && picker.target == WallpaperTarget::Desktop {
            theme.colors.accent
        } else {
            theme.colors.dim_text
        },
    );
    let selected_is_dir = picker
        .selected_path()
        .map(|path| path.is_dir())
        .unwrap_or(false);
    dialog_button(
        app,
        lay.choose,
        if selected_is_dir {
            app.tr("Open")
        } else {
            app.tr("Choose")
        },
        ButtonVariant::Suggested,
    )
    .paint(ctx, lay.choose);
    dialog_button(app, lay.cancel, app.tr("Cancel"), ButtonVariant::Default).paint(ctx, lay.cancel);

    if picker.more {
        paint_wallpaper_sheet(app, ctx, size, &lay, &theme);
    }
}

fn paint_wallpaper_grid(
    app: &SettingsApp,
    picker: &WallpaperPicker,
    ctx: &mut PaintCtx,
    lay: &WallpaperLayout,
    theme: &Theme,
) {
    let (tile_w, tile_h) = wallpaper_tile_size(lay.grid);
    let step = tile_h + WALLPAPER_GAP;
    let rows = wallpaper_row_count(app);
    let content = rows as f64 * tile_h + rows.saturating_sub(1) as f64 * WALLPAPER_GAP;
    let max_scroll = (content - lay.grid.height()).max(0.0);
    let scroll = picker.scroll.clamp(0.0, max_scroll);

    // Kafel „Więcej tapet” jest pierwszy — zawsze widoczny, także w pustym katalogu.
    ctx.scene.push_clip(lay.grid);
    for index in 0..=picker.entries.len() {
        let row = index / WALLPAPER_COLS;
        let column = index % WALLPAPER_COLS;
        let tile = Rect::from_xywh(
            lay.grid.x() + column as f64 * (tile_w + WALLPAPER_GAP),
            lay.grid.y() + row as f64 * step - scroll,
            tile_w,
            tile_h,
        );
        if tile.bottom() < lay.grid.y() || tile.y() > lay.grid.bottom() {
            continue;
        }
        let hovered = picker.hover == Some(index);
        if index == 0 {
            paint_wallpaper_more_tile(app, ctx, theme, tile, hovered);
            continue;
        }
        let entry = index - 1;
        let path = &picker.entries[entry];
        let selected = entry == picker.selected;
        if path.is_dir() {
            let is_parent = entry == 0 && picker.dir.parent().is_some();
            paint_wallpaper_folder_tile(app, ctx, theme, tile, path, is_parent, hovered, selected);
        } else {
            paint_wallpaper_image_tile(ctx, theme, picker, tile, path, hovered, selected);
        }
    }
    ctx.scene.pop_clip();

    if max_scroll > 0.5 {
        let track = Rect::from_xywh(lay.grid.right() - 3.0, lay.grid.y(), 3.0, lay.grid.height());
        let ratio = lay.grid.height() / content;
        let knob_h = (lay.grid.height() * ratio).max(24.0);
        let y = lay.grid.y() + (lay.grid.height() - knob_h) * (scroll / max_scroll);
        ctx.scene.fill_rounded_rect(track, 1.5, theme.colors.shade);
        ctx.scene.fill_rounded_rect(
            Rect::from_xywh(track.x(), y, 3.0, knob_h),
            1.5,
            theme.colors.dim_text.scale_alpha(0.55),
        );
    }
}

fn paint_wallpaper_list(
    picker: &WallpaperPicker,
    ctx: &mut PaintCtx,
    lay: &WallpaperLayout,
    theme: &Theme,
) {
    let max_scroll = (picker.entries.len() as f64 * WALLPAPER_ROW_H - lay.grid.height()).max(0.0);
    let scroll = picker.scroll.clamp(0.0, max_scroll);
    ctx.scene.push_clip(lay.grid);
    for (index, entry) in picker.entries.iter().enumerate() {
        let row = Rect::from_xywh(
            lay.grid.x() + 4.0,
            lay.grid.y() + index as f64 * WALLPAPER_ROW_H - scroll,
            lay.grid.width() - 8.0,
            WALLPAPER_ROW_H,
        );
        if row.bottom() < lay.grid.y() || row.y() > lay.grid.bottom() {
            continue;
        }
        if index == picker.selected {
            ctx.scene.fill_rounded_rect(
                row,
                theme.radius.small,
                theme.colors.accent.scale_alpha(0.18),
            );
            ctx.scene
                .stroke_rounded_rect(row, theme.radius.small, 1.5, theme.colors.accent);
        } else if picker.hover == Some(index) {
            ctx.scene.fill_rounded_rect(
                row,
                theme.radius.small,
                theme.colors.shade.scale_alpha(1.8),
            );
        }

        let is_parent = index == 0 && picker.dir.parent().is_some();
        let is_dir = entry.is_dir();
        let label = if is_parent {
            "..".to_owned()
        } else {
            let name = entry
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("?");
            if is_dir {
                format!("{name}/")
            } else {
                name.to_owned()
            }
        };
        let icon_rect = Rect::from_xywh(row.x() + 8.0, row.center().y - 8.0, 16.0, 16.0);
        if is_dir || is_parent {
            libluna_widgets::icon::folder(ctx, theme.colors.dim_text, icon_rect);
        } else {
            paint_icon(ctx, IconName::Image, icon_rect, theme.colors.dim_text);
        }
        ctx.label_left(
            row.x() + 32.0,
            row.center().y,
            &fit_text(
                &label,
                (row.width() - 40.0).max(0.0),
                theme.typography.body.size,
                weight::NORMAL,
                ctx.text,
            ),
            theme.typography.body.size,
            weight::NORMAL,
            theme.colors.text,
        );
    }
    ctx.scene.pop_clip();
}

/// Podgląd kafla (16:9) z paskiem nazwy pod nim.
fn wallpaper_preview_rect(tile: Rect) -> Rect {
    Rect::from_xywh(
        tile.x() + 6.0,
        tile.y() + 6.0,
        tile.width() - 12.0,
        tile.height() - 32.0,
    )
}

fn paint_wallpaper_image_tile(
    ctx: &mut PaintCtx,
    theme: &Theme,
    picker: &WallpaperPicker,
    tile: Rect,
    path: &Path,
    hovered: bool,
    selected: bool,
) {
    let radius = theme.radius.medium;
    if selected {
        ctx.scene
            .fill_rounded_rect(tile, radius, theme.colors.accent.scale_alpha(0.16));
    } else if hovered {
        ctx.scene
            .fill_rounded_rect(tile, radius, theme.colors.shade.scale_alpha(1.6));
    }
    let preview = wallpaper_preview_rect(tile);
    ctx.scene.fill_rounded_rect(
        preview,
        theme.radius.small,
        Color::rgba(0.0, 0.0, 0.0, 0.35),
    );
    match wallpaper_thumbnail(path) {
        Some(image) => {
            ctx.scene.push_clip_rounded(preview, theme.radius.small);
            ctx.scene.image(preview, image);
            ctx.scene.pop_clip();
        }
        None => paint_wallpaper_placeholder(ctx, theme, preview, path, picker.target),
    }
    ctx.scene
        .stroke_rounded_rect(preview, theme.radius.small, 1.0, theme.colors.border);

    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("wallpaper.png");
    let label = fit_text(
        name,
        (tile.width() - 12.0).max(0.0),
        theme.typography.caption.size,
        weight::NORMAL,
        ctx.text,
    );
    ctx.label_center(
        tile.center().x,
        preview.bottom() + 13.0,
        &label,
        theme.typography.caption.size,
        weight::NORMAL,
        if selected {
            theme.colors.text
        } else {
            theme.colors.dim_text
        },
    );

    if selected {
        ctx.scene
            .stroke_rounded_rect(tile, radius, 2.0, theme.colors.accent);
        let center = Point::new(preview.right() - 14.0, preview.y() + 14.0);
        ctx.scene.fill_circle(center, 10.0, theme.colors.accent);
        paint_icon_themed(
            ctx,
            IconName::Check,
            Rect::from_xywh(center.x - 6.0, center.y - 6.0, 12.0, 12.0),
            theme.colors.accent_fg,
            IconTheme::Monochrome,
        );
    }
}

fn paint_wallpaper_folder_tile(
    app: &SettingsApp,
    ctx: &mut PaintCtx,
    theme: &Theme,
    tile: Rect,
    path: &Path,
    is_parent: bool,
    hovered: bool,
    selected: bool,
) {
    let radius = theme.radius.medium;
    if selected {
        ctx.scene
            .fill_rounded_rect(tile, radius, theme.colors.accent.scale_alpha(0.16));
    } else if hovered {
        ctx.scene
            .fill_rounded_rect(tile, radius, theme.colors.shade.scale_alpha(1.6));
    }
    let preview = wallpaper_preview_rect(tile);
    ctx.scene
        .fill_rounded_rect(preview, theme.radius.small, theme.colors.shade);
    ctx.scene
        .stroke_rounded_rect(preview, theme.radius.small, 1.0, theme.colors.border);
    libluna_widgets::icon::folder(
        ctx,
        theme.colors.dim_text,
        Rect::from_xywh(
            preview.center().x - 22.0,
            preview.center().y - 18.0,
            44.0,
            36.0,
        ),
    );
    let name = if is_parent {
        app.tr("Up").to_owned()
    } else {
        format!(
            "{}/",
            path.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("?")
        )
    };
    let label = fit_text(
        &name,
        (tile.width() - 12.0).max(0.0),
        theme.typography.caption.size,
        weight::NORMAL,
        ctx.text,
    );
    ctx.label_center(
        tile.center().x,
        preview.bottom() + 13.0,
        &label,
        theme.typography.caption.size,
        weight::NORMAL,
        theme.colors.dim_text,
    );
    if selected {
        ctx.scene
            .stroke_rounded_rect(tile, radius, 2.0, theme.colors.accent);
    }
}

fn paint_wallpaper_more_tile(
    app: &SettingsApp,
    ctx: &mut PaintCtx,
    theme: &Theme,
    tile: Rect,
    hovered: bool,
) {
    let radius = theme.radius.medium;
    if hovered {
        ctx.scene
            .fill_rounded_rect(tile, radius, theme.colors.shade.scale_alpha(1.6));
    }
    let preview = wallpaper_preview_rect(tile);
    ctx.scene
        .stroke_rounded_rect(preview, theme.radius.small, 1.0, theme.colors.border);
    let center = preview.center();
    ctx.scene
        .fill_circle(center, 22.0, theme.colors.accent.scale_alpha(0.18));
    paint_icon_themed(
        ctx,
        IconName::Plus,
        Rect::from_xywh(center.x - 12.0, center.y - 12.0, 24.0, 24.0),
        theme.colors.accent,
        IconTheme::Monochrome,
    );
    ctx.label_center(
        tile.center().x,
        preview.bottom() + 13.0,
        &app.tr("More wallpapers"),
        theme.typography.caption.size,
        weight::NORMAL,
        theme.colors.dim_text,
    );
}

/// Podgląd zastępczy, gdy PNG nie da się zdekodować — dwukolorowa kompozycja
/// wyliczona z nazwy pliku (każda tapeta wygląda inaczej, bez losowości w klatkach).
fn paint_wallpaper_placeholder(
    ctx: &mut PaintCtx,
    theme: &Theme,
    rect: Rect,
    path: &Path,
    target: WallpaperTarget,
) {
    let seed = path
        .to_string_lossy()
        .bytes()
        .fold(2166136261u32, |acc, byte| {
            (acc ^ byte as u32).wrapping_mul(16777619)
        });
    let hue = (seed % 360) as f64;
    let accent = match target {
        WallpaperTarget::Greeter => theme.colors.accent,
        WallpaperTarget::Desktop => theme.colors.success,
        WallpaperTarget::Avatar => theme.colors.accent,
    };
    let base = accent.scale_alpha(0.35);
    let glow = accent.scale_alpha(0.55);
    ctx.scene.push_clip_rounded(rect, theme.radius.small);
    ctx.scene.fill_rect(rect, base);
    let size = rect.height() * 0.9;
    let dx = (hue / 360.0) as f64 * (rect.width() - size).max(0.0);
    ctx.scene.fill_circle(
        Point::new(rect.x() + dx + size / 2.0, rect.bottom() - size * 0.15),
        size / 2.0,
        glow,
    );
    ctx.scene.pop_clip();
}

fn paint_wallpaper_sheet(
    app: &SettingsApp,
    ctx: &mut PaintCtx,
    size: Size,
    lay: &WallpaperLayout,
    theme: &Theme,
) {
    let Some(picker) = &app.wallpaper_picker else {
        return;
    };
    ctx.scene
        .fill_rect(Rect::from_size(size), Color::rgba(0.0, 0.0, 0.0, 0.35));
    paint_frosted_panel(ctx, lay.sheet, theme.radius.large);
    ctx.label_left(
        lay.sheet_title.x(),
        lay.sheet_title.center().y,
        &app.tr("More wallpapers"),
        theme.typography.body.size,
        weight::BOLD,
        theme.colors.text,
    );

    for (index, row) in lay.sheet_rows.iter().enumerate() {
        let hovered = picker.more_hover == Some(index);
        if hovered {
            ctx.scene.fill_rounded_rect(
                *row,
                theme.radius.small,
                theme.colors.shade.scale_alpha(1.6),
            );
        }
        let (icon, label) = if index < picker.sources.len() {
            let source = &picker.sources[index];
            let icon = match source.key {
                "Home folder" => IconName::Home,
                "System wallpapers" => IconName::Image,
                _ => IconName::Folder,
            };
            (icon, app.tr(source.key).to_owned())
        } else if index == picker.sources.len() {
            (IconName::Star, app.tr("Surprise me").to_owned())
        } else {
            (IconName::Folder, app.tr("Browse the disk…").to_owned())
        };
        paint_icon_themed(
            ctx,
            icon,
            Rect::from_xywh(row.x() + 12.0, row.center().y - 9.0, 18.0, 18.0),
            theme.colors.dim_text,
            IconTheme::Monochrome,
        );
        ctx.label_left(
            row.x() + 42.0,
            row.center().y,
            &fit_text(
                &label,
                (row.width() - 84.0).max(0.0),
                theme.typography.body.size,
                weight::NORMAL,
                ctx.text,
            ),
            theme.typography.body.size,
            weight::NORMAL,
            theme.colors.text,
        );
        paint_icon_themed(
            ctx,
            IconName::ChevronRight,
            Rect::from_xywh(row.right() - 28.0, row.center().y - 8.0, 16.0, 16.0),
            theme.colors.dim_text.scale_alpha(0.8),
            IconTheme::Monochrome,
        );
    }
}

// ── Formularz hasła Wi-Fi ──

fn wifi_insert(app: &mut SettingsApp, text: &str) {
    let plain: String = text.chars().filter(|c| !c.is_control()).collect();
    if plain.is_empty() {
        return;
    }
    if let Some(prompt) = &mut app.wifi_prompt {
        if !prompt.is_pending() {
            prompt.password.insert_str(&plain);
        }
    }
}

fn handle_wifi_events(app: &mut SettingsApp, events: &[Event], size: Size, theme: &Theme) {
    let lay = admin_layout(size, theme);
    for event in events {
        match event {
            Event::PointerButton(button)
                if button.state == ButtonState::Pressed && button.button == PointerButton::Left =>
            {
                let p = button.position;
                if lay.save.contains(p) {
                    app.submit_wifi_password();
                } else if lay.cancel.contains(p) || !lay.card.contains(p) {
                    app.wifi_prompt = None;
                } else if lay.entry.contains(p) {
                    if let Some(prompt) = &mut app.wifi_prompt {
                        prompt.password.set_focused(true);
                    }
                }
            }
            Event::Key(key) if key.state == ButtonState::Pressed => {
                let clipboard = app
                    .wifi_prompt
                    .as_mut()
                    .filter(|prompt| !prompt.is_pending())
                    .and_then(|prompt| clipboard_command(&mut prompt.password, key));
                if let Some(cmd) = clipboard {
                    apply_text_clipboard(app, cmd, TextPasteTarget::WifiPassword);
                    continue;
                }
                match key.keysym {
                    0xff1b => app.wifi_prompt = None,
                    0xff0d | 0xff8d => app.submit_wifi_password(),
                    0xff08 => {
                        if let Some(prompt) = &mut app.wifi_prompt {
                            if !prompt.is_pending() {
                                prompt.password.backspace();
                            }
                        }
                    }
                    0x61 if key.modifiers.ctrl => {
                        if let Some(prompt) = &mut app.wifi_prompt {
                            if !prompt.is_pending() {
                                prompt.password.select_all();
                            }
                        }
                    }
                    _ => {
                        if !key.modifiers.ctrl {
                            if let Some(text) = &key.text {
                                wifi_insert(app, text);
                            }
                        }
                    }
                }
            }
            Event::Text(text) => wifi_insert(app, text),
            _ => {}
        }
    }
}

fn paint_wifi_prompt(app: &SettingsApp, ctx: &mut PaintCtx, size: Size) {
    let Some(prompt) = &app.wifi_prompt else {
        return;
    };
    let theme = *ctx.theme;
    let lay = admin_layout(size, &theme);
    ctx.scene
        .fill_rect(Rect::from_size(size), Color::rgba(0.0, 0.0, 0.0, 0.45));
    paint_frosted_panel(ctx, lay.card, theme.radius.large);
    ctx.label_left(
        lay.title.x(),
        lay.title.center().y,
        &app.tr("Wi-Fi password"),
        theme.typography.heading.size,
        weight::BOLD,
        theme.colors.text,
    );
    ctx.label_left(
        lay.subtitle.x(),
        lay.subtitle.center().y,
        &format!("{}: {}", app.tr("Network"), prompt.ssid),
        theme.typography.caption.size,
        weight::NORMAL,
        theme.colors.dim_text,
    );
    let mut password = prompt.password.clone();
    password.set_focused(true);
    password.paint(ctx, lay.entry);
    if let Some(error) = &prompt.error {
        ctx.label_left(
            lay.error.x(),
            lay.error.center().y,
            error,
            theme.typography.caption.size,
            weight::NORMAL,
            theme.colors.warning,
        );
    } else if prompt.is_pending() {
        ctx.label_left(
            lay.error.x(),
            lay.error.center().y,
            &app.tr("Connecting…"),
            theme.typography.caption.size,
            weight::NORMAL,
            theme.colors.dim_text,
        );
    }
    dialog_button(app, lay.save, app.tr("Connect"), ButtonVariant::Suggested).paint(ctx, lay.save);
    dialog_button(app, lay.cancel, app.tr("Cancel"), ButtonVariant::Default).paint(ctx, lay.cancel);
}

// ── Formularz IPv4 połączenia przewodowego ──

struct WiredLayout {
    card: Rect,
    title: Rect,
    subtitle: Rect,
    address_caption: Rect,
    address: Rect,
    gateway_caption: Rect,
    gateway: Rect,
    dns_caption: Rect,
    dns: Rect,
    hint: Rect,
    save: Rect,
    cancel: Rect,
}

fn wired_layout(size: Size, theme: &Theme) -> WiredLayout {
    let w = (size.width - 120.0).clamp(360.0, 560.0);
    let h = 356.0_f64.min(size.height - 60.0);
    let card = Rect::from_xywh((size.width - w) / 2.0, (size.height - h) / 2.0, w, h);
    let x = card.x() + 20.0;
    let width = card.width() - 40.0;
    let title = Rect::from_xywh(x, card.y() + 14.0, width, 28.0);
    let subtitle = Rect::from_xywh(x, title.bottom() + 2.0, width, 18.0);
    let mut y = subtitle.bottom() + 10.0;
    let mut stack = |height: f64| {
        let rect = Rect::from_xywh(x, y, width, height);
        y += height + 6.0;
        rect
    };
    let address_caption = stack(16.0);
    let address = stack(36.0);
    let gateway_caption = stack(16.0);
    let gateway = stack(36.0);
    let dns_caption = stack(16.0);
    let dns = stack(36.0);
    let hint = Rect::from_xywh(x, y, width, 18.0);
    let button_h = theme.metrics.button.height;
    let save = Rect::from_xywh(
        card.right() - 20.0 - 96.0,
        card.bottom() - 16.0 - button_h,
        96.0,
        button_h,
    );
    let cancel = Rect::from_xywh(save.x() - 8.0 - 96.0, save.y(), 96.0, button_h);
    WiredLayout {
        card,
        title,
        subtitle,
        address_caption,
        address,
        gateway_caption,
        gateway,
        dns_caption,
        dns,
        hint,
        save,
        cancel,
    }
}

fn wired_field_mut(editor: &mut crate::app::WiredEditor, field: usize) -> &mut Entry {
    match field {
        1 => &mut editor.gateway,
        2 => &mut editor.dns,
        _ => &mut editor.address,
    }
}

fn wired_active_field(app: &SettingsApp) -> usize {
    let Some(editor) = &app.wired_editor else {
        return 0;
    };
    if editor.gateway.is_focused() {
        1
    } else if editor.dns.is_focused() {
        2
    } else {
        0
    }
}

fn wired_focus(app: &mut SettingsApp, field: usize) {
    if let Some(editor) = &mut app.wired_editor {
        editor.address.set_focused(field == 0);
        editor.gateway.set_focused(field == 1);
        editor.dns.set_focused(field == 2);
    }
}

fn wired_insert(app: &mut SettingsApp, field: usize, text: &str) {
    let plain: String = text.chars().filter(|ch| !ch.is_control()).collect();
    if plain.is_empty() {
        return;
    }
    if let Some(editor) = &mut app.wired_editor {
        wired_field_mut(editor, field).insert_str(&plain);
    }
}

fn handle_wired_events(app: &mut SettingsApp, events: &[Event], size: Size, theme: &Theme) {
    let lay = wired_layout(size, theme);
    for event in events {
        match event {
            Event::PointerButton(button)
                if button.state == ButtonState::Pressed && button.button == PointerButton::Left =>
            {
                let p = button.position;
                if lay.save.contains(p) {
                    app.save_wired_editor();
                } else if lay.cancel.contains(p) || !lay.card.contains(p) {
                    app.wired_editor = None;
                } else if lay.address.contains(p) {
                    wired_focus(app, 0);
                } else if lay.gateway.contains(p) {
                    wired_focus(app, 1);
                } else if lay.dns.contains(p) {
                    wired_focus(app, 2);
                }
            }
            Event::Key(key) if key.state == ButtonState::Pressed => {
                let field = wired_active_field(app);
                let clipboard = app
                    .wired_editor
                    .as_mut()
                    .and_then(|editor| clipboard_command(wired_field_mut(editor, field), key));
                if let Some(cmd) = clipboard {
                    apply_text_clipboard(app, cmd, TextPasteTarget::WiredEntry(field));
                    continue;
                }
                match key.keysym {
                    0xff1b => app.wired_editor = None,
                    0xff0d | 0xff8d => app.save_wired_editor(),
                    0xff08 => {
                        if let Some(editor) = &mut app.wired_editor {
                            wired_field_mut(editor, field).backspace();
                        }
                    }
                    0x61 if key.modifiers.ctrl => {
                        if let Some(editor) = &mut app.wired_editor {
                            wired_field_mut(editor, field).select_all();
                        }
                    }
                    _ => {
                        if !key.modifiers.ctrl {
                            if let Some(text) = &key.text {
                                wired_insert(app, field, text);
                            }
                        }
                    }
                }
            }
            Event::Text(text) => {
                let field = wired_active_field(app);
                wired_insert(app, field, text);
            }
            _ => {}
        }
    }
}

fn paint_wired_editor(app: &SettingsApp, ctx: &mut PaintCtx, size: Size) {
    let Some(editor) = &app.wired_editor else {
        return;
    };
    let theme = *ctx.theme;
    let lay = wired_layout(size, &theme);
    ctx.scene
        .fill_rect(Rect::from_size(size), Color::rgba(0.0, 0.0, 0.0, 0.45));
    paint_frosted_panel(ctx, lay.card, theme.radius.large);
    ctx.label_left(
        lay.title.x(),
        lay.title.center().y,
        &app.tr("Wired IPv4"),
        theme.typography.heading.size,
        weight::BOLD,
        theme.colors.text,
    );
    ctx.label_left(
        lay.subtitle.x(),
        lay.subtitle.center().y,
        &app.tr("Leave the address empty to use DHCP"),
        theme.typography.caption.size,
        weight::NORMAL,
        theme.colors.dim_text,
    );
    for (rect, caption) in [
        (lay.address_caption, app.tr("IPv4 address")),
        (lay.gateway_caption, app.tr("Gateway")),
        (lay.dns_caption, app.tr("DNS servers (comma separated)")),
    ] {
        ctx.label_left(
            rect.x(),
            rect.center().y,
            &caption,
            theme.typography.caption.size,
            weight::NORMAL,
            theme.colors.dim_text,
        );
    }
    editor.address.clone().paint(ctx, lay.address);
    editor.gateway.clone().paint(ctx, lay.gateway);
    editor.dns.clone().paint(ctx, lay.dns);
    let hint = match &editor.error {
        Some(error) => (error.clone(), theme.colors.warning),
        None => (
            app.tr("Prefix notation, e.g. 192.168.1.20/24"),
            theme.colors.dim_text,
        ),
    };
    ctx.label_left(
        lay.hint.x(),
        lay.hint.center().y,
        &fit_text(
            &hint.0,
            lay.hint.width(),
            theme.typography.caption.size,
            weight::NORMAL,
            ctx.text,
        ),
        theme.typography.caption.size,
        weight::NORMAL,
        hint.1,
    );
    dialog_button(app, lay.save, app.tr("Save"), ButtonVariant::Suggested).paint(ctx, lay.save);
    dialog_button(app, lay.cancel, app.tr("Cancel"), ButtonVariant::Default).paint(ctx, lay.cancel);
}

#[cfg(test)]
mod tests {
    use super::*;
    use libluna_core::{KeyEvent, Modifiers, PointerEvent, ScrollEvent, Theme, ThemeSettings};
    use libluna_render::TextEngine;
    use libluna_widgets::soft_glow_image;

    fn key(keysym: u32, text: Option<&str>) -> Event {
        Event::Key(KeyEvent {
            keysym,
            keycode: 0,
            text: text.map(str::to_owned),
            state: ButtonState::Pressed,
            modifiers: Modifiers::NONE,
            repeat: false,
        })
    }

    #[test]
    fn info_button_opens_sheet_and_escape_closes() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.page = pages::Page::Workspaces;
        let lay = layout(size, &theme);
        let toolbar = settings_toolbar(&app);
        let tb = toolbar_layout(&toolbar, &lay, &theme, &text);
        let index = toolbar
            .actions()
            .iter()
            .position(|action| action.id() == TOOLBAR_INFO)
            .expect("przycisk Info");
        let rect = tb.actions[index];
        let click = Event::PointerButton(PointerEvent {
            position: rect.center(),
            button: PointerButton::Left,
            state: ButtonState::Pressed,
            modifiers: Modifiers::NONE,
        });
        handle_events(&mut app, &[click], size, &theme, &text);
        assert!(app.info_sheet.is_open(), "przycisk Info ma otworzyć panel");
        handle_events(&mut app, &[key(0xff1b, None)], size, &theme, &text);
        assert!(!app.info_sheet.is_open(), "Esc ma zamknąć panel Info");
    }

    #[test]
    fn account_form_paints_and_escape_closes() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.open_account_form(crate::app::AccountMode::AddUser);
        let mut scene = Scene::new();
        paint(&app, &mut scene, size, &theme, &text);
        assert!(!scene.is_empty());
        handle_events(&mut app, &[key(0xff1b, None)], size, &theme, &text);
        assert!(app.account_form.is_none());
    }

    #[test]
    fn avatar_editor_paints_and_escape_closes() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.avatar_editor = Some(crate::app::AvatarEditor::new(
            "ala".to_owned(),
            Arc::new(ImageData::new(8, 8, vec![200; 8 * 8 * 4])),
        ));
        let mut scene = Scene::new();
        paint(&app, &mut scene, size, &theme, &text);
        assert!(!scene.is_empty());
        handle_events(&mut app, &[key(0xff1b, None)], size, &theme, &text);
        assert!(app.avatar_editor.is_none());
    }

    #[test]
    fn wallpaper_picker_and_info_sheet_paint() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.open_wallpaper_picker();
        app.info_sheet.set_open(true);
        let mut scene = Scene::new();
        paint(&app, &mut scene, size, &theme, &text);
        assert!(!scene.is_empty());
    }

    fn wallpaper_temp_dir(count: usize) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "luna-wp-grid-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("katalog");
        for index in 0..count {
            std::fs::write(dir.join(format!("tapeta-{index}.png")), b"png").expect("png");
        }
        dir
    }

    #[test]
    fn wallpaper_grid_maps_clicks_to_tiles() {
        let theme = Theme::dark();
        let size = Size::new(1080.0, 760.0);
        let dir = wallpaper_temp_dir(5);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.open_desktop_wallpaper_picker();
        app.wallpaper_picker.as_mut().unwrap().navigate(dir.clone());

        let lay = wallpaper_layout(&app, size, &theme);
        let (tile_w, tile_h) = wallpaper_tile_size(lay.grid);
        let at = |column: usize, row: usize| {
            Point::new(
                lay.grid.x() + column as f64 * (tile_w + WALLPAPER_GAP) + tile_w / 2.0,
                lay.grid.y() + row as f64 * (tile_h + WALLPAPER_GAP) + tile_h / 2.0,
            )
        };
        // Kafel 0 to „Więcej tapet”, potem katalog nadrzędny i pliki.
        assert_eq!(
            wallpaper_hit(&app, &lay, at(0, 0)),
            Some(WallpaperHit::More)
        );
        assert_eq!(
            wallpaper_hit(&app, &lay, at(2, 0)),
            Some(WallpaperHit::Entry(1))
        );
        assert_eq!(
            wallpaper_hit(&app, &lay, at(0, 1)),
            Some(WallpaperHit::Entry(2))
        );
        assert_eq!(
            wallpaper_hit(&app, &lay, at(1, 1)),
            Some(WallpaperHit::Entry(3))
        );
        assert_eq!(
            wallpaper_hit(&app, &lay, at(2, 1)),
            Some(WallpaperHit::Entry(4))
        );
        assert_eq!(
            wallpaper_hit(&app, &lay, at(0, 2)),
            Some(WallpaperHit::Entry(5))
        );
        // Przerwa między kaflami i obszar poza siatką nie są klikalne.
        assert_eq!(
            wallpaper_hit(
                &app,
                &lay,
                Point::new(
                    lay.grid.x() + tile_w + WALLPAPER_GAP / 2.0,
                    lay.grid.y() + 4.0
                )
            ),
            None
        );
        assert_eq!(wallpaper_hit(&app, &lay, Point::new(0.0, 0.0)), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn more_tile_opens_sheet_and_escape_closes_only_the_sheet() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let dir = wallpaper_temp_dir(1);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.open_wallpaper_picker();
        app.wallpaper_picker.as_mut().unwrap().navigate(dir.clone());

        let lay = wallpaper_layout(&app, size, &theme);
        let click = Event::PointerButton(PointerEvent {
            position: Point::new(lay.grid.x() + 8.0, lay.grid.y() + 8.0),
            button: PointerButton::Left,
            state: ButtonState::Pressed,
            modifiers: Modifiers::NONE,
        });
        handle_events(&mut app, &[click], size, &theme, &text);
        assert!(
            app.wallpaper_picker
                .as_ref()
                .is_some_and(|picker| picker.more),
            "kafel „Więcej tapet” ma otworzyć arkusz"
        );

        handle_events(&mut app, &[key(0xff1b, None)], size, &theme, &text);
        let picker = app
            .wallpaper_picker
            .as_ref()
            .expect("picker zostaje otwarty");
        assert!(!picker.more, "Esc zamyka tylko arkusz");
        assert!(!picker.browse);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn sheet_browse_row_switches_to_the_file_list() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.open_wallpaper_picker();
        let sources = app
            .wallpaper_picker
            .as_ref()
            .map(|picker| picker.sources.len())
            .unwrap_or(0);
        app.wallpaper_picker.as_mut().unwrap().more = true;
        let lay = wallpaper_layout(&app, size, &theme);
        // Ostatni wiersz arkusza to „Przeglądaj dysk…”.
        let row = lay.sheet_rows[sources + 1];
        let click = Event::PointerButton(PointerEvent {
            position: row.center(),
            button: PointerButton::Left,
            state: ButtonState::Pressed,
            modifiers: Modifiers::NONE,
        });
        handle_events(&mut app, &[click], size, &theme, &text);
        let picker = app.wallpaper_picker.as_ref().unwrap();
        assert!(picker.browse, "wiersz ma przełączyć na listę plików");
        assert!(!picker.more);
    }

    #[test]
    fn search_field_accepts_typed_characters() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        let lay = layout(size, &theme);
        let click = Event::PointerButton(PointerEvent {
            position: lay.search.center(),
            button: PointerButton::Left,
            state: ButtonState::Pressed,
            modifiers: Modifiers::NONE,
        });
        handle_events(&mut app, &[click], size, &theme, &text);
        // Platforma libLuny dostarcza znaki w `KeyEvent.text` (nie `Event::Text`).
        handle_events(
            &mut app,
            &[key(0x64, Some("d")), key(0x7a, Some("z"))],
            size,
            &theme,
            &text,
        );
        assert_eq!(app.nav_query.text(), "dz");
    }

    #[test]
    fn picker_typing_filters_and_escape_closes() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.open_picker(pages::PickerKind::Language);
        handle_events(
            &mut app,
            &[key(0x64, Some("d")), key(0x65, Some("e"))],
            size,
            &theme,
            &text,
        );
        let filtered = app.picker_filtered();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].value, "de");
        handle_events(&mut app, &[key(0xff1b, None)], size, &theme, &text);
        assert!(app.picker.is_none());
    }

    #[test]
    fn clipboard_works_in_picker_query() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.open_picker(pages::PickerKind::Language);
        {
            let picker = app.picker.as_mut().unwrap();
            picker.query.set_text("de");
            picker.query.select_all();
        }

        let ctrl = Modifiers {
            ctrl: true,
            ..Modifiers::NONE
        };
        let copy = Event::Key(KeyEvent {
            keysym: 0x63,
            keycode: 0,
            text: None,
            state: ButtonState::Pressed,
            modifiers: ctrl,
            repeat: false,
        });
        handle_events(&mut app, &[copy], size, &theme, &text);
        assert_eq!(app.clipboard_text.as_deref(), Some("de"));

        let paste = Event::Key(KeyEvent {
            keysym: 0x76,
            keycode: 0,
            text: None,
            state: ButtonState::Pressed,
            modifiers: ctrl,
            repeat: false,
        });
        handle_events(&mut app, &[paste], size, &theme, &text);
        assert!(app.paste_requested);
        assert_eq!(app.paste_target, Some(TextPasteTarget::PickerQuery));

        handle_events(
            &mut app,
            &[Event::Paste("pl".to_owned())],
            size,
            &theme,
            &text,
        );
        assert_eq!(app.picker.as_ref().unwrap().query.text(), "pl");
    }

    #[test]
    fn workspace_editor_accepts_typing_and_escape_cancels() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.open_workspace_editor(0);
        handle_events(&mut app, &[key(0x4b, Some("K"))], size, &theme, &text);
        assert!(app.editor.as_ref().unwrap().entry.text().contains('K'));
        handle_events(&mut app, &[key(0xff1b, None)], size, &theme, &text);
        assert!(app.editor.is_none());
    }

    #[test]
    fn usb_key_admin_prompt_paints() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.admin = Some(crate::app::AdminPrompt::with_i18n(
            crate::app::AdminPurpose::UsbKey {
                mount: "/run/media/ala/PEN".to_owned(),
                label: "PEN".to_owned(),
            },
            &crate::i18n::new("en"),
        ));
        let mut scene = Scene::new();
        paint(&app, &mut scene, size, &theme, &text);
        assert!(!scene.is_empty());
    }

    #[test]
    fn admin_prompt_paints_and_escape_closes() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.on_action(Action::ApplyGreeter);
        assert!(app.admin.is_some());
        let mut scene = Scene::new();
        paint(&app, &mut scene, size, &theme, &text);
        assert!(!scene.is_empty());
        handle_events(&mut app, &[key(0xff1b, None)], size, &theme, &text);
        assert!(app.admin.is_none());
    }

    #[test]
    fn wheel_scrolls_the_picker_down_and_back() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.timezones = (0..100).map(|i| format!("Region/City{i}")).collect();
        app.open_picker(crate::pages::PickerKind::Timezone);
        let lay = picker_layout(size, &theme);
        let at = lay.list.center();

        // Jeden „ząbek” kółka w dół (dy = SCROLL_NOTCH_PX) przesuwa listę o dwa wiersze.
        let down = Event::Scroll(ScrollEvent {
            position: at,
            dx: 0.0,
            dy: libluna_core::SCROLL_NOTCH_PX,
            modifiers: Modifiers::NONE,
        });
        handle_events(&mut app, &[down], size, &theme, &text);
        let scroll = app.picker.as_ref().expect("picker").scroll;
        assert!(
            (scroll - PICKER_ROW_H * 2.0).abs() < 0.01,
            "scroll={scroll}"
        );

        // Kółko w górę wraca na początek — ten sam znak co przewijanie strony.
        let up = Event::Scroll(ScrollEvent {
            position: at,
            dx: 0.0,
            dy: -libluna_core::SCROLL_NOTCH_PX,
            modifiers: Modifiers::NONE,
        });
        handle_events(&mut app, &[up], size, &theme, &text);
        assert_eq!(app.picker.as_ref().expect("picker").scroll, 0.0);
    }

    #[test]
    fn wired_editor_paints_and_escape_closes() {
        use luna::network::{Device, DeviceKind, DeviceState};

        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.network.devices = vec![Device {
            path: "/dev/2".to_owned(),
            interface: "enp9s0".to_owned(),
            kind: DeviceKind::Ethernet,
            state: DeviceState::Disconnected,
            driver: String::new(),
            hw_address: String::new(),
            connection: None,
            ip4: None,
            wired: None,
            metered: false,
        }];
        app.open_wired_editor("/dev/2".to_owned());
        let mut scene = Scene::new();
        paint(&app, &mut scene, size, &theme, &text);
        assert!(!scene.is_empty());
        handle_events(&mut app, &[key(0xff1b, None)], size, &theme, &text);
        assert!(app.wired_editor.is_none());
    }

    #[test]
    fn displays_hero_selects_a_monitor() {
        use crate::pages::Monitor;

        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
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
                modes: vec![],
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
                modes: vec![],
            },
        ];
        app.selected_monitor = 0;

        let mut scene = Scene::new();
        paint(&app, &mut scene, size, &theme, &text);
        assert!(!scene.is_empty());

        let lay = layout(size, &theme);
        let hero = displays_hero_rect(&app, lay.viewport).expect("hero");
        let hero_layout = displays_hero_layout(&app, hero, &theme, &text);
        let tiles = monitor_tiles(&app);
        let rects = monitor_tile_rects(hero_layout.canvas, &tiles);
        assert_eq!(rects.len(), 2);
        let click = Event::PointerButton(PointerEvent {
            position: rects[1].center(),
            button: PointerButton::Left,
            state: ButtonState::Pressed,
            modifiers: Modifiers::NONE,
        });
        handle_events(&mut app, &[click], size, &theme, &text);
        assert_eq!(app.selected_monitor, 1);
    }

    #[test]
    fn status_heroes_paint_and_expose_contextual_buttons() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        let lay = layout(size, &theme);

        app.page = Page::Sound;
        app.volume = Some((55, false));
        app.audio_sink = Some("Głośniki".to_owned());
        let sound = sound_hero_rect(&app, lay.viewport).expect("sound hero");
        let (label, action) = sound_hero_button(&app).expect("sound button");
        assert_eq!(action, Action::ToggleMute);
        let hero_layout = status_hero_layout(sound, &theme, &text, Some(label.as_str()));
        assert!(hero_layout.action.is_some());
        let mut scene = Scene::new();
        paint(&app, &mut scene, size, &theme, &text);
        assert!(!scene.is_empty());

        app.page = Page::Network;
        app.network.available = true;
        app.network.wifi_enabled = true;
        assert!(network_hero_rect(&app, lay.viewport).is_some());
        assert_eq!(network_hero_button(&app).unwrap().1, Action::RefreshWifi);
        app.network.wifi_enabled = false;
        assert_eq!(network_hero_button(&app).unwrap().1, Action::ToggleWifi);

        app.page = Page::Bluetooth;
        app.bluetooth.adapters = vec![luna::bluetooth::Adapter {
            path: "/org/bluez/hci0".to_owned(),
            name: "hci0".to_owned(),
            address: "AA:BB".to_owned(),
            powered: true,
            discovering: false,
        }];
        assert!(bluetooth_hero_rect(&app, lay.viewport).is_some());
        assert_eq!(
            bluetooth_hero_button(&app).unwrap().1,
            Action::SetBluetoothPowered {
                adapter: "/org/bluez/hci0".to_owned(),
                powered: false,
            }
        );
        let mut scene = Scene::new();
        paint(&app, &mut scene, size, &theme, &text);
        assert!(!scene.is_empty());
    }

    #[test]
    fn remaining_pages_paint_hero_cards() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.demo = true;
        app.storage = Some(pages::StorageInfo {
            total: 1000,
            used: 400,
            avail: 600,
            ram_total: 800,
            ram_available: 500,
        });
        app.notification_daemon = "Luna".to_owned();
        app.security_enabled = true;
        let lay = layout(size, &theme);
        for page in [
            Page::Storage,
            Page::Notifications,
            Page::Security,
            Page::Language,
            Page::Accessibility,
            Page::Power,
            Page::Printers,
            Page::System,
            Page::About,
        ] {
            app.page = page;
            let hero = page_hero_rect(&app, lay.viewport)
                .unwrap_or_else(|| panic!("brak hero na stronie {page:?}"));
            assert!(hero.height() > 100.0, "hero na {page:?} za niskie");
            let mut scene = Scene::new();
            paint(&app, &mut scene, size, &theme, &text);
            assert!(!scene.is_empty(), "strona {page:?} nic nie rysuje");
        }
        assert_eq!(
            page_hero_button(&app, Page::Notifications).map(|(_, action)| action),
            Some(Action::TestNotification)
        );
        assert_eq!(
            page_hero_button(&app, Page::Security).map(|(_, action)| action),
            Some(Action::RefreshSecurity)
        );
        assert_eq!(
            page_hero_button(&app, Page::Printers).map(|(_, action)| action),
            Some(Action::OpenPrinterAdd)
        );
    }

    #[test]
    fn soft_glow_is_cached_as_a_single_image() {
        let color = Color::from_rgba8(0x35, 0x84, 0xe4, 0xff);
        let first = soft_glow_image(color, 0.10).expect("obraz poświaty");
        let second = soft_glow_image(color, 0.10).expect("obraz poświaty");
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(first.rgba.len(), (first.width * first.height * 4) as usize);
    }

    #[test]
    fn input_hero_shortcuts_button_navigates() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.page = Page::Input;
        let lay = layout(size, &theme);
        let hero = input_hero_rect(&app, lay.viewport).expect("input hero");
        let (label, _) = input_hero_button(&app).expect("shortcuts button");
        let hero_layout = status_hero_layout(hero, &theme, &text, Some(label.as_str()));
        let action_rect = hero_layout.action.expect("action rect");
        let click = Event::PointerButton(PointerEvent {
            position: action_rect.center(),
            button: PointerButton::Left,
            state: ButtonState::Pressed,
            modifiers: Modifiers::NONE,
        });
        handle_events(&mut app, &[click], size, &theme, &text);
        assert_eq!(app.page, Page::Shortcuts);
    }

    #[test]
    fn layout_keeps_content_inside_window() {
        let theme = Theme::dark();
        let lay = layout(Size::new(900.0, 600.0), &theme);
        assert!(lay.header.contains(Point::new(100.0, 10.0)));
        assert!(lay.nav.right() <= lay.sidebar.right());
        assert!(lay.viewport.right() <= 900.0);
        assert!(lay.viewport.bottom() <= 600.0);
        assert!(lay.viewport.height() > 0.0);
    }

    #[test]
    fn buttons_row_paints_and_clicks_the_right_action() {
        use luna::bluetooth::{Adapter, Device, Snapshot};

        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.demo = true;
        app.page = pages::Page::Bluetooth;
        app.bluetooth = Snapshot {
            available: true,
            adapters: vec![Adapter {
                path: "/org/bluez/hci0".to_owned(),
                name: "hci0".to_owned(),
                address: "AA".to_owned(),
                powered: true,
                discovering: false,
            }],
            devices: vec![Device {
                path: "/org/bluez/hci0/dev_1".to_owned(),
                adapter: "/org/bluez/hci0".to_owned(),
                address: "11".to_owned(),
                name: "Klawiatura".to_owned(),
                paired: true,
                connected: false,
                trusted: false,
                rssi: None,
                icon: None,
            }],
            error: None,
        };

        let groups = pages::groups(&app);
        let lay = layout(size, &theme);
        let hit = row_hits(&groups, lay.viewport, &theme, &text, 0.0)
            .into_iter()
            .find(|hit| hit.row.title == "Klawiatura")
            .expect("wiersz urządzenia");
        let rects = buttons_rects(
            match &hit.row.control {
                pages::Control::Buttons { labels, .. } => labels,
                other => panic!("oczekiwano przycisków, jest {other:?}"),
            },
            hit.control,
            &theme,
            &text,
        );
        assert_eq!(rects.len(), 2, "Połącz + Usuń");
        assert!(
            rects[0].right() <= rects[1].x(),
            "przyciski nie mogą się nakładać"
        );
        for rect in &rects {
            assert!(rect.x() >= hit.control.x());
            assert!(rect.right() <= hit.control.right() + 0.5);
            assert!(rect.y() >= hit.rect.y() && rect.bottom() <= hit.rect.bottom());
        }
        // Klik w drugi przycisk trafia w akcję „Remove”.
        let click = Event::PointerButton(PointerEvent {
            position: rects[1].center(),
            button: PointerButton::Left,
            state: ButtonState::Pressed,
            modifiers: Modifiers::NONE,
        });
        handle_events(&mut app, &[click], size, &theme, &text);
        assert!(
            app.action_tasks.len() + usize::from(app.bluetooth_snapshot.is_some()) > 0,
            "akcja ma się uruchomić w tle"
        );
    }

    #[test]
    fn plugin_list_gear_opens_settings_page_and_back_returns() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.demo = true;
        app.page = Page::Plugins;
        app.plugin_prefs = libluna_plugins::PluginPrefs::default();
        app.plugins = vec![pages::InstalledPlugin {
            id: "weather".to_owned(),
            name: "Pogoda".to_owned(),
            version: "1.3.0".to_owned(),
            author: "Luna".to_owned(),
            description: "Bieżąca pogoda".to_owned(),
            license: None,
            placements: vec![libluna_plugins::Placement::Desktop],
            pseudo_app: false,
            style: libluna_plugins::WidgetStyle::default(),
            settings: Vec::new(),
        }];
        app.scroll = libluna_widgets::ScrollArea::new();
        let lay = layout(size, &theme);
        let groups = pages::groups(&app);
        let hit = row_hits(
            &groups,
            content_viewport(&app, lay.viewport),
            &theme,
            &text,
            app.scroll.offset(),
        )
        .into_iter()
        .find(|hit| hit.row.title == "Pogoda")
        .expect("wiersz wtyczki");
        let gear = Event::PointerButton(PointerEvent {
            position: hit.control.center(),
            button: PointerButton::Left,
            state: ButtonState::Pressed,
            modifiers: Modifiers::NONE,
        });
        handle_events(&mut app, &[gear], size, &theme, &text);
        assert_eq!(app.plugin_detail.as_deref(), Some("weather"));
        assert!(app.can_go_back());

        // Pasek narzędzi pokazuje nazwę wtyczki i przycisk wstecz.
        let toolbar = settings_toolbar(&app);
        let tb = toolbar_layout(&toolbar, &lay, &theme, &text);
        let back = tb.back.expect("przycisk wstecz");
        let click_back = Event::PointerButton(PointerEvent {
            position: back.center(),
            button: PointerButton::Left,
            state: ButtonState::Pressed,
            modifiers: Modifiers::NONE,
        });
        handle_events(&mut app, &[click_back], size, &theme, &text);
        assert!(app.plugin_detail.is_none());
        assert_eq!(app.page, Page::Plugins);
    }

    #[test]
    fn shortcut_recording_captures_a_super_combination() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.demo = true;
        app.shortcut_record = Some(libluna_core::ShortcutAction::CloseWindow);
        let press = Event::Key(KeyEvent {
            keysym: 0x006b,
            keycode: 0,
            text: Some("k".to_owned()),
            state: ButtonState::Pressed,
            modifiers: Modifiers {
                logo: true,
                ..Modifiers::NONE
            },
            repeat: false,
        });
        handle_events(&mut app, &[press], size, &theme, &text);
        assert_eq!(
            app.shortcuts
                .binding(libluna_core::ShortcutAction::CloseWindow),
            libluna_core::shortcuts::Binding::parse("Super+K")
        );
        assert!(app.shortcut_record.is_none());
    }

    #[test]
    fn shortcut_recording_ignores_plain_keys_and_escape_cancels() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.demo = true;
        app.shortcut_record = Some(libluna_core::ShortcutAction::Minimize);
        handle_events(&mut app, &[key(0x0061, Some("a"))], size, &theme, &text);
        assert!(
            app.shortcut_record.is_some(),
            "sam klawisz bez modyfikatora nie kończy nagrywania"
        );
        handle_events(&mut app, &[key(0xff1b, None)], size, &theme, &text);
        assert!(app.shortcut_record.is_none(), "Esc anuluje nagrywanie");
    }

    #[test]
    fn shortcut_record_modal_paints() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.demo = true;
        app.page = pages::Page::Shortcuts;
        app.shortcut_record = Some(libluna_core::ShortcutAction::Overview);
        let mut scene = Scene::new();
        paint(&app, &mut scene, size, &theme, &text);
        assert!(!scene.is_empty());
    }

    #[test]
    fn every_page_paints_with_glass_theme() {
        let mut theme = Theme::dark();
        theme.glass = 0.8;
        let text = TextEngine::none();
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.demo = true;
        let size = Size::new(1080.0, 760.0);
        for page in pages::Page::ALL {
            app.page = page;
            let mut scene = Scene::new();
            paint(&app, &mut scene, size, &theme, &text);
            assert!(!scene.is_empty(), "strona {page:?} nie rysuje w glass");
        }
    }

    #[test]
    fn every_page_paints_and_rows_hit() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let mut app = SettingsApp::new(&ThemeSettings::load());
        let size = Size::new(1080.0, 760.0);
        let lay = layout(size, &theme);
        for page in pages::Page::ALL {
            app.page = page;
            let groups = pages::groups(&app);
            let hits = row_hits(&groups, lay.viewport, &theme, &text, 0.0);
            assert!(!hits.is_empty(), "strona {page:?} bez wierszy");
            let mut scene = Scene::new();
            paint(&app, &mut scene, size, &theme, &text);
            assert!(!scene.is_empty());
        }
    }

    #[test]
    fn control_rects_stay_inside_rows() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.demo = true;
        let lay = layout(Size::new(1080.0, 760.0), &theme);
        for page in pages::Page::ALL {
            app.page = page;
            let groups = pages::groups(&app);
            for hit in row_hits(&groups, lay.viewport, &theme, &text, 0.0) {
                assert!(
                    hit.control.x() >= hit.rect.x() - 0.5
                        && hit.control.right() <= hit.rect.right() + 0.5,
                    "kontrolka poza wierszem na stronie {page:?}: {:?}",
                    hit.row.title
                );
            }
        }
    }

    #[test]
    fn dragging_a_slider_updates_the_value_and_releases() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.demo = true;
        app.page = Page::Sound;
        app.volume = Some((20, false));
        app.audio_sink = Some("Test".to_owned());
        let lay = layout(size, &theme);
        let groups = pages::groups(&app);
        let hits = row_hits(
            &groups,
            content_viewport(&app, lay.viewport),
            &theme,
            &text,
            app.scroll.offset(),
        );
        let hit = hits
            .iter()
            .find(|hit| matches!(&hit.row.control, Control::Slider { .. }))
            .expect("suwak na stronie Dźwięk");
        let track = hit.control;
        let press_point = Point::new(track.x() + track.width() * 0.2, track.center().y);
        let drag_point = Point::new(track.x() + track.width() * 0.8, track.center().y);
        handle_events(
            &mut app,
            &[Event::PointerButton(PointerEvent {
                position: press_point,
                button: PointerButton::Left,
                state: ButtonState::Pressed,
                modifiers: Modifiers::NONE,
            })],
            size,
            &theme,
            &text,
        );
        assert!(app.drag.is_some(), "press musi rozpocząć przeciąganie");
        handle_events(
            &mut app,
            &[Event::PointerMotion {
                position: drag_point,
                modifiers: Modifiers::NONE,
            }],
            size,
            &theme,
            &text,
        );
        let (volume, _) = app.volume.expect("głośność");
        assert!((70..=90).contains(&volume), "{volume}");
        handle_events(
            &mut app,
            &[Event::PointerButton(PointerEvent {
                position: drag_point,
                button: PointerButton::Left,
                state: ButtonState::Released,
                modifiers: Modifiers::NONE,
            })],
            size,
            &theme,
            &text,
        );
        assert!(app.drag.is_none());
    }

    #[test]
    fn equalizer_bars_map_vertical_drag_to_band_gain() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.demo = true;
        app.page = Page::Sound;
        app.eq_available = true;
        app.eq.enabled = true;
        let lay = layout(size, &theme);
        let groups = pages::groups(&app);
        let hits = row_hits(
            &groups,
            content_viewport(&app, lay.viewport),
            &theme,
            &text,
            0.0,
        );
        let hit = hits
            .iter()
            .find(|hit| matches!(hit.row.control, Control::Equalizer { .. }))
            .expect("panel korektora");
        let band = hit.control;
        let plot = eq_plot_rect(band);
        let cols = eq_band_rects(plot, BANDS);
        let x = cols[4].center().x;
        let press = Point::new(x, plot.y() + 2.0);
        handle_click(
            &mut app,
            RowHit {
                row: hit.row,
                rect: hit.rect,
                control: hit.control,
            },
            press,
            &theme,
            &text,
        );
        assert_eq!(app.eq_drag.map(|(index, _)| index), Some(4));
        assert!(app.eq.bands[4] >= 10.0, "{}", app.eq.bands[4]);

        let low = Point::new(x, plot.bottom() - 2.0);
        handle_events(
            &mut app,
            &[Event::PointerMotion {
                position: low,
                modifiers: Modifiers::NONE,
            }],
            size,
            &theme,
            &text,
        );
        assert!(app.eq.bands[4] <= -10.0, "{}", app.eq.bands[4]);

        handle_events(
            &mut app,
            &[Event::PointerButton(PointerEvent {
                position: low,
                button: PointerButton::Left,
                state: ButtonState::Released,
                modifiers: Modifiers::NONE,
            })],
            size,
            &theme,
            &text,
        );
        assert!(app.eq_drag.is_none());
    }

    #[test]
    fn equalizer_hover_highlights_nearest_band_under_pointer() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.demo = true;
        app.page = Page::Sound;
        app.eq_available = true;
        app.eq.enabled = true;
        let lay = layout(size, &theme);
        let groups = pages::groups(&app);
        let hits = row_hits(
            &groups,
            content_viewport(&app, lay.viewport),
            &theme,
            &text,
            0.0,
        );
        let hit = hits
            .iter()
            .find(|hit| matches!(hit.row.control, Control::Equalizer { .. }))
            .expect("panel korektora");
        let control = hit.control;
        let plot = eq_plot_rect(control);
        let cols = eq_band_rects(plot, BANDS);
        let p = Point::new(cols[4].center().x, plot.center().y);
        assert_eq!(eq_hover_band(control, Some(p)), Some(4));
        let gap = Point::new((cols[4].right() + cols[5].x()) / 2.0, plot.center().y);
        assert!(matches!(eq_hover_band(control, Some(gap)), Some(4 | 5)));
        assert_eq!(
            eq_hover_band(
                control,
                Some(Point::new(control.x() + 1.0, plot.center().y))
            ),
            Some(0),
            "lewy margines należy do pierwszego pasma"
        );
        assert_eq!(
            eq_hover_band(
                control,
                Some(Point::new(control.right() - 1.0, plot.center().y))
            ),
            Some(BANDS - 1),
            "prawy margines należy do ostatniego pasma"
        );
        assert_eq!(eq_hover_band(control, None), None);
        assert_eq!(
            eq_hover_band(
                control,
                Some(Point::new(control.x() - 50.0, plot.center().y))
            ),
            None
        );

        handle_events(
            &mut app,
            &[Event::PointerMotion {
                position: p,
                modifiers: Modifiers::NONE,
            }],
            size,
            &theme,
            &text,
        );
        assert_eq!(app.pointer, Some(p));
        let mut scene = Scene::new();
        paint(&app, &mut scene, size, &theme, &text);
        assert!(!scene.is_empty());
        let hovered_commands = scene.len();
        app.pointer = None;
        let mut plain = Scene::new();
        paint(&app, &mut plain, size, &theme, &text);
        assert!(
            hovered_commands > plain.len(),
            "hover nad pasmem musi dodać podświetlenie"
        );
    }

    #[test]
    fn workspaces_hero_tile_opens_the_editor() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.demo = true;
        app.page = Page::Workspaces;
        let lay = layout(size, &theme);
        let hero = workspaces_hero_rect(&app, lay.viewport).expect("hero przestrzeni");
        let hero_layout = status_hero_layout(hero, &theme, &text, None);
        let tiles = workspace_tile_rects(hero_layout.visual, app.workspace_layout.count());
        assert!(tiles.len() >= 2);
        let click = Event::PointerButton(PointerEvent {
            position: tiles[1].center(),
            button: PointerButton::Left,
            state: ButtonState::Pressed,
            modifiers: Modifiers::NONE,
        });
        handle_events(&mut app, &[click], size, &theme, &text);
        let editor = app.editor.as_ref().expect("edytor nazwy przestrzeni");
        assert_eq!(editor.purpose, crate::app::EditorPurpose::WorkspaceName(1));
    }

    #[test]
    fn default_apps_hero_tile_opens_the_picker() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.demo = true;
        app.page = Page::DefaultApps;
        app.defaults = luna::default_apps::Defaults {
            available: true,
            apps: Vec::new(),
            current: vec![None; luna::default_apps::CATEGORIES.len()],
            error: None,
        };
        let lay = layout(size, &theme);
        let hero = default_apps_hero_rect(&app, lay.viewport).expect("hero aplikacji");
        let hero_layout = status_hero_layout(hero, &theme, &text, None);
        let tiles =
            default_app_tile_rects(hero_layout.visual, luna::default_apps::CATEGORIES.len());
        let click = Event::PointerButton(PointerEvent {
            position: tiles[2].center(),
            button: PointerButton::Left,
            state: ButtonState::Pressed,
            modifiers: Modifiers::NONE,
        });
        handle_events(&mut app, &[click], size, &theme, &text);
        assert_eq!(app.default_app_target, Some(2));
        assert!(app.picker.is_some());
    }

    #[test]
    fn users_hero_edit_button_opens_the_account_form() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.demo = true;
        app.page = Page::Users;
        let lay = layout(size, &theme);
        let hero = users_hero_rect(&app, lay.viewport).expect("hero użytkowników");
        let label = app.tr("Edit account");
        let hero_layout = status_hero_layout(hero, &theme, &text, Some(label.as_str()));
        let action_rect = hero_layout.action.expect("przycisk edycji");
        let click = Event::PointerButton(PointerEvent {
            position: action_rect.center(),
            button: PointerButton::Left,
            state: ButtonState::Pressed,
            modifiers: Modifiers::NONE,
        });
        handle_events(&mut app, &[click], size, &theme, &text);
        assert!(matches!(
            app.account_form.as_ref().map(|form| &form.mode),
            Some(crate::app::AccountMode::EditAccount { .. })
        ));
    }

    #[test]
    fn login_hero_apply_button_requests_admin_approval() {
        let theme = Theme::dark();
        let text = TextEngine::none();
        let size = Size::new(1080.0, 760.0);
        let mut app = SettingsApp::new(&ThemeSettings::load());
        app.demo = true;
        app.page = Page::Login;
        let lay = layout(size, &theme);
        let hero = login_hero_rect(&app, lay.viewport).expect("hero logowania");
        let label = app.tr("Apply changes");
        let hero_layout = status_hero_layout(hero, &theme, &text, Some(label.as_str()));
        let action_rect = hero_layout.action.expect("przycisk hero");
        let click = Event::PointerButton(PointerEvent {
            position: action_rect.center(),
            button: PointerButton::Left,
            state: ButtonState::Pressed,
            modifiers: Modifiers::NONE,
        });
        handle_events(&mut app, &[click], size, &theme, &text);
        assert!(app.admin.is_some());
    }
}
