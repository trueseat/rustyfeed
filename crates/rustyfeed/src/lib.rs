//! rustyfeed GPUI shell: the -1 feed panel and the settings
//! screen, rendered by GPUI (vendored gpui-mobile, same stack as
//! rustyhome) into a SurfaceView hosted by the overlay service
//! window or by the companion's own activities. All feed logic
//! is Rust (rustyfeed-core + engine); Java only hosts surfaces,
//! the overlay protocol, HTTP and intents (see bridge.rs).
//!
//! Touch: GPUI's recognizer does not stream finger moves; pans
//! arrive as ScrollEvents (see rustyhome). The list is scrolled
//! manually from the root pan handler with a virtualized row
//! window, which keeps old devices fast.

pub mod agent;
pub mod endpoint;
pub mod engine;

#[cfg(target_os = "android")]
pub mod bridge;

use engine::{now_millis, Engine, FeedResult};
use gpui::{
    canvas, div, img, prelude::*, px, relative, rgb, App, Context, DispatchPhase, Div, ElementId,
    LongPressEvent, RenderImage, ScrollDelta, ScrollEvent, ScrollSource, TouchPhase, Window,
    WindowOptions,
};
use rustyfeed_core::compose::{node_count, ResolvedNode};
use rustyfeed_core::ranker::{rank, SourceFilter, WINDOW_HOURS};
use rustyfeed_core::settings::{Settings, INTERVAL_CHOICES};
use rustyfeed_core::source::{invalid_entries, MAX_SUBREDDITS, MAX_TAGS};
use rustyfeed_core::FeedItem;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const COLOR_BG: u32 = 0x121212;
const COLOR_CARD: u32 = 0x1e1e1e;
const COLOR_TEXT: u32 = 0xececec;
const COLOR_MUTED: u32 = 0xa8a8a8;
const COLOR_ACCENT: u32 = 0x4fc3d9;
const COLOR_ERROR: u32 = 0xffb38a;

/// How to reach this feed from the launcher (shown in the
/// standalone app and in Settings; the panel itself needs no
/// instructions). Wording matches rustyhome Settings -> Feed.
const ACCESS_NOTE: &str = "In rustyhome, this feed is the -1 panel: swipe right on the first home screen. If it does not appear, check rustyhome Settings \u{2192} Feed (provider: rustyfeed), then the overlay bind status in Settings here.";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Panel,
    Main,
    Settings,
}

impl Mode {
    fn from_code(code: i32) -> Mode {
        match code {
            0 => Mode::Panel,
            2 => Mode::Settings,
            _ => Mode::Main,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Field {
    Subreddits,
    WykopTags,
    WykopKey,
    WykopSecret,
    GenericUrls,
    MuteWords,
    EndpointUrl,
    EndpointCredential,
}

struct Pan {
    start_x: f32,
    start_y: f32,
    dx: f32,
    dy: f32,
    start_offset: f32,
}

pub struct FeedApp {
    engine: Arc<Engine>,
    mode: Mode,
    result: Option<FeedResult>,
    refreshing: bool,
    engine_version: u64,
    ranked: Vec<FeedItem>,
    scroll_offset: f32,
    settings_offset: f32,
    viewport: (f32, f32),
    pan: Option<Pan>,
    status_override: Option<String>,
    draft: Settings,
    focused: Option<Field>,
    settings_message: String,
    images: HashMap<String, Option<Arc<RenderImage>>>,
    images_pending: HashSet<String>,
    image_results: Arc<Mutex<Vec<(String, Vec<u8>)>>>,
    poll_started: bool,
    agent_rows: Vec<agent::AgentRow>,
    quarantine_rows: Vec<agent::AgentRow>,
    component_rows: Vec<agent::ComponentRow>,
    show_review: bool,
    why: Option<(String, Vec<String>)>,
    endpoint_url: String,
    endpoint_credential: String,
    endpoint_auth: String,
    endpoint_insecure: bool,
    endpoint_disclosure: Option<String>,
    endpoint_message: String,
    unsubscribe_confirm: Option<String>,
    /// Last overlay bind outcome (Java diagnostic, Settings).
    overlay_bind_status: String,
}

#[cfg(target_os = "android")]
fn platform_engine() -> Arc<Engine> {
    bridge::engine().expect("engine created in nativeInit before GPUI starts")
}

#[cfg(not(target_os = "android"))]
fn platform_engine() -> Arc<Engine> {
    struct NoHttp;
    impl engine::HttpClient for NoHttp {
        fn request(
            &self,
            _m: &str,
            _u: &str,
            _h: &[(String, String)],
            _b: Option<&[u8]>,
        ) -> Result<engine::HttpResponse, String> {
            Err("not Android".into())
        }
    }
    Engine::new(
        std::env::temp_dir(),
        Arc::new(NoHttp),
        0,
        Settings::default(),
    )
}

#[cfg(target_os = "android")]
fn platform_mode() -> Mode {
    Mode::from_code(bridge::mode())
}

#[cfg(not(target_os = "android"))]
fn platform_mode() -> Mode {
    Mode::Main
}

#[cfg(target_os = "android")]
fn poll_platform_events() -> Vec<String> {
    bridge::poll_events()
}

#[cfg(not(target_os = "android"))]
fn poll_platform_events() -> Vec<String> {
    Vec::new()
}

#[cfg(target_os = "android")]
fn platform_open_url(url: &str) -> bool {
    bridge::open_url(url)
}

#[cfg(not(target_os = "android"))]
fn platform_open_url(_url: &str) -> bool {
    false
}

#[cfg(target_os = "android")]
fn platform_open_settings() {
    bridge::open_settings();
}

#[cfg(not(target_os = "android"))]
fn platform_open_settings() {}

#[cfg(target_os = "android")]
fn platform_close() {
    bridge::close_panel_or_finish();
}

#[cfg(not(target_os = "android"))]
fn platform_close() {}

#[cfg(target_os = "android")]
fn platform_show_keyboard() {
    bridge::show_keyboard();
}

#[cfg(not(target_os = "android"))]
fn platform_show_keyboard() {}

#[cfg(target_os = "android")]
fn platform_hide_keyboard() {
    bridge::hide_keyboard();
}

#[cfg(not(target_os = "android"))]
fn platform_hide_keyboard() {}

#[cfg(target_os = "android")]
fn platform_fetch_image(url: &str) -> Vec<u8> {
    bridge::fetch_image_png(url)
}

#[cfg(not(target_os = "android"))]
fn platform_fetch_image(_url: &str) -> Vec<u8> {
    Vec::new()
}

#[cfg(target_os = "android")]
fn platform_import_opml() {
    bridge::import_opml();
}

#[cfg(not(target_os = "android"))]
fn platform_import_opml() {}

#[cfg(target_os = "android")]
fn platform_export_opml(content: &str) {
    bridge::export_opml(content);
}

#[cfg(not(target_os = "android"))]
fn platform_export_opml(_content: &str) {}

#[cfg(target_os = "android")]
fn platform_import_bundle() {
    bridge::import_bundle();
}

#[cfg(not(target_os = "android"))]
fn platform_import_bundle() {}

thread_local! {
    static PENDING_TEXT: std::cell::RefCell<Vec<String>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

impl FeedApp {
    fn new() -> Self {
        let engine = platform_engine();
        let draft = engine.settings();
        let overlay_bind_status = draft.overlay_bind_status.clone();
        FeedApp {
            engine,
            mode: platform_mode(),
            result: None,
            refreshing: false,
            engine_version: 0,
            ranked: Vec::new(),
            scroll_offset: 0.0,
            settings_offset: 0.0,
            viewport: (400.0, 800.0),
            pan: None,
            status_override: None,
            draft,
            focused: None,
            settings_message: String::new(),
            images: HashMap::new(),
            images_pending: HashSet::new(),
            image_results: Arc::new(Mutex::new(Vec::new())),
            poll_started: false,
            agent_rows: agent::published_rows(),
            quarantine_rows: agent::quarantined_rows(),
            component_rows: agent::proposed_component_rows(),
            show_review: false,
            why: None,
            endpoint_url: String::new(),
            endpoint_credential: String::new(),
            endpoint_auth: "none".into(),
            endpoint_insecure: false,
            endpoint_disclosure: None,
            endpoint_message: String::new(),
            unsubscribe_confirm: None,
            overlay_bind_status,
        }
    }

    fn refresh_agent(&mut self) {
        self.agent_rows = agent::published_rows();
        self.quarantine_rows = agent::quarantined_rows();
        self.component_rows = agent::proposed_component_rows();
    }

    fn apply_ranking(&mut self) {
        let settings = self.engine.settings();
        let source_ranked = match &self.result {
            Some(result) => rank(&result.items, &settings.ranker_options(now_millis())),
            None => Vec::new(),
        };
        // Extension-endpoint skeleton (§24): endpoint items render
        // first, in the producer's skeleton order for the selected
        // timeline window, with why-shown reasons as data. Paused/
        // expired endpoints hide their items; skeleton-governed
        // endpoints hide items the skeleton does not list.
        let skeleton = endpoint::skeleton_index(settings.window_hours);
        let mut ranked: Vec<FeedItem> = Vec::new();
        let mut skeleton_rows: Vec<(usize, &agent::AgentRow)> = Vec::new();
        for row in &self.agent_rows {
            if let Some((order, _score, _reasons, _title)) = skeleton.entries.get(&row.id) {
                skeleton_rows.push((*order, row));
            }
        }
        skeleton_rows.sort_by_key(|(order, _)| *order);
        let filter_allows_agent = |item: &FeedItem| match settings.source_filter {
            SourceFilter::All | SourceFilter::Custom => true,
            SourceFilter::Saved => settings.saved_keys.contains(&item.key()),
            _ => false,
        };
        for (_order, row) in &skeleton_rows {
            if filter_allows_agent(&row.item)
                && !skeleton.hidden_callers.contains(&row.caller)
                && !ranked.iter().any(|i| i.id == row.id)
            {
                ranked.push(row.item.clone());
            }
        }
        self.ranked = ranked;
        self.ranked.extend(source_ranked);
        // Published agent items (ontology spec v1) join the list
        // under All/Custom (and Saved when saved), inside the
        // timeline window, interleaved by publication time.
        let now = now_millis();
        let window_ms = settings.window_hours as i64 * 3_600_000;
        for row in &self.agent_rows {
            if skeleton.entries.contains_key(&row.id)
                || skeleton.hidden_callers.contains(&row.caller)
                || skeleton.skeleton_callers.contains(&row.caller)
            {
                continue;
            }
            let item = &row.item;
            if !filter_allows_agent(item) {
                continue;
            }
            if settings.source_filter != SourceFilter::Saved
                && (item.published_millis <= 0 || now - item.published_millis > window_ms)
            {
                continue;
            }
            // Keep skeleton items pinned at the top.
            let pinned = skeleton_rows.len().min(self.ranked.len());
            let pos = self
                .ranked
                .iter()
                .enumerate()
                .skip(pinned)
                .find(|(_, i)| i.published_millis < item.published_millis)
                .map(|(idx, _)| idx)
                .unwrap_or(self.ranked.len());
            self.ranked.insert(pos, item.clone());
        }
        let min = self.min_scroll_offset();
        if self.scroll_offset < min {
            self.scroll_offset = min;
        }
        if self.scroll_offset > 0.0 {
            self.scroll_offset = 0.0;
        }
    }
    fn row_height(&self, item: &FeedItem) -> f32 {
        let width = self.viewport.0.max(280.0);
        let title_chars = ((width - 60.0) / 9.0).max(20.0) as usize;
        let summary_chars = ((width - 60.0) / 7.5).max(24.0) as usize;
        let title_lines = (item.title.chars().count() / title_chars + 1).min(3) as f32;
        let summary_lines = if item.summary.is_empty() {
            0.0
        } else {
            (item.summary.chars().count() / summary_chars + 1).min(2) as f32
        };
        let mut h = 24.0 + title_lines * 21.0 + 20.0;
        // A resolved component tree replaces the summary; its
        // height is estimated from the node count (the gate
        // already bounds tree size), capped like the summary.
        let component_nodes = self
            .agent_rows
            .iter()
            .find(|r| r.id == item.id)
            .and_then(|r| r.component.as_ref())
            .map(node_count);
        if let Some(nodes) = component_nodes {
            h += 4.0 + (nodes as f32 * 22.0).min(320.0);
        } else if summary_lines > 0.0 {
            h += 4.0 + summary_lines * 17.0;
        }
        if self.engine.settings().images_enabled
            && !item.image_url.is_empty()
            && matches!(self.images.get(&item.image_url), Some(Some(_)))
        {
            h += 188.0;
        }
        h
    }

    fn content_height(&self) -> f32 {
        self.ranked.iter().map(|i| self.row_height(i) + 8.0).sum()
    }

    fn list_viewport_height(&self) -> f32 {
        (self.viewport.1 - 230.0).max(200.0)
    }

    fn min_scroll_offset(&self) -> f32 {
        let excess = self.content_height() - self.list_viewport_height();
        if excess > 0.0 {
            -excess
        } else {
            0.0
        }
    }

    fn set_window_hours(&mut self, hours: i32) {
        let mut settings = self.engine.settings();
        settings.window_hours = hours;
        self.engine.update_settings(settings, true);
        self.scroll_offset = 0.0;
        self.apply_ranking();
    }

    fn set_filter(&mut self, filter: SourceFilter) {
        let mut settings = self.engine.settings();
        settings.source_filter = filter;
        self.engine.update_settings(settings, true);
        self.scroll_offset = 0.0;
        self.apply_ranking();
    }

    fn open_item(&mut self, item: &FeedItem) {
        if item.link.is_empty() {
            self.show_why(item);
            return;
        }
        let mut settings = self.engine.settings();
        settings.mark_read(&item.key());
        self.engine.update_settings(settings, true);
        if !platform_open_url(&item.link) {
            self.status_override = Some("No browser found to open this link.".into());
        }
    }

    fn toggle_saved(&mut self, item: &FeedItem) {
        let mut settings = self.engine.settings();
        let now_saved = settings.toggle_saved(&item.key());
        self.engine.update_settings(settings, true);
        self.status_override = Some(if now_saved {
            "Saved".into()
        } else {
            "Removed from saved".into()
        });
        self.apply_ranking();
    }

    fn show_why(&mut self, item: &FeedItem) {
        let settings = self.engine.settings();
        let mut lines = agent::why_shown(&item.id);
        let skeleton = endpoint::skeleton_index(settings.window_hours);
        if let Some((_order, score, reasons, title)) = skeleton.entries.get(&item.id) {
            lines.insert(0, format!("Endpoint skeleton: {title} (score {score:.2})"));
            for reason in reasons {
                lines.insert(1, format!("Skeleton reason: {reason}"));
            }
        }
        if lines.is_empty() {
            // Source item: ranking record from local signals.
            lines.push(format!("Source: {} ({:?})", item.source, item.category));
            let followed = settings.wykop_tags();
            let matched: Vec<&String> = item
                .tags
                .iter()
                .filter(|t| followed.iter().any(|f| f.eq_ignore_ascii_case(t)))
                .collect();
            if !matched.is_empty() {
                lines.push(format!(
                    "Followed tag(s): {} — ranked before popular topics",
                    matched
                        .iter()
                        .map(|t| format!("#{t}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                ));
            }
            if item.category == rustyfeed_core::Category::Mikroblog {
                lines.push("Mikroblog is preferred over news (guideline weight)".into());
            }
            if item.score != 0 {
                lines.push(format!("Source score: {:+}", item.score));
            }
            if item.published_millis > 0 {
                lines.push(format!(
                    "Published {} · inside the {}h window",
                    relative_time(item.published_millis),
                    settings.window_hours
                ));
            }
            if settings.saved_keys.contains(&item.key()) {
                lines.push("Saved by you".into());
            }
            if settings.read_keys.contains(&item.key()) {
                lines.push("Already read — demoted".into());
            }
        }
        self.why = Some((item.title.clone(), lines));
    }

    fn drain_events(&mut self) -> bool {
        let mut changed = false;
        for event in poll_platform_events() {
            changed = true;
            let mut lines = event.splitn(2, '\n');
            let head = lines.next().unwrap_or("");
            let body = lines.next().unwrap_or("");
            if let Some(code) = head.strip_prefix("mode ") {
                let mode = Mode::from_code(code.trim().parse().unwrap_or(1));
                if mode != self.mode {
                    self.mode = mode;
                    if mode == Mode::Settings {
                        self.draft = self.engine.settings();
                        self.settings_offset = 0.0;
                        self.settings_message.clear();
                        self.focused = None;
                    } else {
                        self.engine.refresh(false);
                    }
                }
            } else {
                match head {
                    "panel_open" | "activity_resume" => {
                        self.engine.refresh(false);
                        self.refresh_agent();
                        self.apply_ranking();
                    }
                    "overlay_bind" => {
                        self.overlay_bind_status = body.to_string();
                    }
                    "back" => {
                        if self.why.is_some() {
                            self.why = None;
                        } else if self.show_review {
                            self.show_review = false;
                        } else if self.focused.is_some() {
                            self.focused = None;
                            platform_hide_keyboard();
                        } else {
                            platform_close();
                        }
                    }
                    "opml_import" => {
                        let urls = rustyfeed_core::opml::parse(body);
                        let existing = self.draft.generic_urls_raw.trim().to_string();
                        let mut merged = existing.clone();
                        for url in &urls {
                            if !existing.contains(url.as_str()) {
                                if !merged.is_empty() {
                                    merged.push('\n');
                                }
                                merged.push_str(url);
                            }
                        }
                        self.draft.generic_urls_raw = merged;
                        self.settings_message =
                            format!("Imported {} feeds — tap Save.", urls.len());
                    }
                    "bundle_import" => {
                        let summary = agent::import_bundle(&self.engine, body, "file-bundle");
                        self.status_override = Some(summary.clone());
                        self.settings_message = summary;
                        self.refresh_agent();
                        self.apply_ranking();
                    }
                    "opml_exported" => {
                        self.settings_message = "OPML exported.".into();
                    }
                    "opml_error" => {
                        self.settings_message = format!("OPML failed: {body}");
                    }
                    _ => {}
                }
            }
        }
        // Engine snapshot.
        let (version, result, refreshing) = self.engine.snapshot();
        if version != self.engine_version {
            self.engine_version = version;
            self.result = result;
            self.refreshing = refreshing;
            self.refresh_agent();
            self.apply_ranking();
            changed = true;
        }
        // Image results.
        let images: Vec<(String, Vec<u8>)> = self.image_results.lock().unwrap().drain(..).collect();
        for (url, bytes) in images {
            self.images_pending.remove(&url);
            self.images.insert(url, decode_image(&bytes));
            changed = true;
        }
        if changed {
            self.apply_ranking();
        }
        changed
    }

    fn drain_text(&mut self) -> bool {
        let texts: Vec<String> = PENDING_TEXT.with(|p| p.borrow_mut().drain(..).collect());
        if texts.is_empty() || self.mode != Mode::Settings {
            return false;
        }
        let Some(field) = self.focused else {
            return false;
        };
        for text in texts {
            match text.as_str() {
                "\x08" => {
                    self.field_value_mut(field).pop();
                }
                "\x1b" => {
                    self.focused = None;
                    platform_hide_keyboard();
                }
                "\n" | "\r" => {
                    if matches!(field, Field::GenericUrls | Field::MuteWords) {
                        self.field_value_mut(field).push('\n');
                    } else {
                        self.focused = None;
                        platform_hide_keyboard();
                    }
                }
                other => {
                    self.field_value_mut(field).push_str(other);
                }
            }
        }
        true
    }

    fn field_value(&self, field: Field) -> &str {
        match field {
            Field::Subreddits => &self.draft.subreddits_raw,
            Field::WykopTags => &self.draft.wykop_tags_raw,
            Field::WykopKey => &self.draft.wykop_app_key,
            Field::WykopSecret => &self.draft.wykop_app_secret,
            Field::GenericUrls => &self.draft.generic_urls_raw,
            Field::MuteWords => &self.draft.mute_words_raw,
            Field::EndpointUrl => &self.endpoint_url,
            Field::EndpointCredential => &self.endpoint_credential,
        }
    }

    fn field_value_mut(&mut self, field: Field) -> &mut String {
        match field {
            Field::Subreddits => &mut self.draft.subreddits_raw,
            Field::WykopTags => &mut self.draft.wykop_tags_raw,
            Field::WykopKey => &mut self.draft.wykop_app_key,
            Field::WykopSecret => &mut self.draft.wykop_app_secret,
            Field::GenericUrls => &mut self.draft.generic_urls_raw,
            Field::MuteWords => &mut self.draft.mute_words_raw,
            Field::EndpointUrl => &mut self.endpoint_url,
            Field::EndpointCredential => &mut self.endpoint_credential,
        }
    }

    fn save_settings(&mut self) {
        let bad_subs = invalid_entries(&self.draft.subreddits_raw, true);
        let bad_tags = invalid_entries(&self.draft.wykop_tags_raw, false);
        if !bad_subs.is_empty() || !bad_tags.is_empty() {
            self.settings_message = format!(
                "Invalid names: {} {}\nSubreddits: letters, digits, underscore. Tags may also use Polish letters.",
                bad_subs.join(" "),
                bad_tags.join(" ")
            );
            return;
        }
        // Preserve panel state (window/filter/read/saved) from the
        // live settings, like the Java save() reloading first.
        let live = self.engine.settings();
        let mut settings = self.draft.clone();
        settings.window_hours = live.window_hours;
        settings.source_filter = live.source_filter;
        settings.read_keys = live.read_keys;
        settings.saved_keys = live.saved_keys;
        settings.subreddits_raw = settings.subreddits_raw.trim().to_string();
        settings.wykop_tags_raw = settings.wykop_tags_raw.trim().to_string();
        settings.wykop_app_key = settings.wykop_app_key.trim().to_string();
        settings.wykop_app_secret = settings.wykop_app_secret.trim().to_string();
        settings.generic_urls_raw = settings.generic_urls_raw.trim().to_string();
        settings.mute_words_raw = settings.mute_words_raw.trim().to_string();
        settings.onboarded = true;
        self.engine.update_settings(settings, true);
        self.focused = None;
        platform_hide_keyboard();
        self.engine.refresh(true);
        platform_close();
    }

    fn ensure_images(&mut self) {
        if !self.engine.settings().images_enabled {
            return;
        }
        let urls: Vec<String> = self
            .ranked
            .iter()
            .map(|i| i.image_url.clone())
            .filter(|u| {
                !u.is_empty() && !self.images.contains_key(u) && !self.images_pending.contains(u)
            })
            .take(12)
            .collect();
        for url in urls {
            self.images_pending.insert(url.clone());
            let results = Arc::clone(&self.image_results);
            std::thread::spawn(move || {
                let bytes = platform_fetch_image(&url);
                results.lock().unwrap().push((url, bytes));
            });
        }
    }

    fn on_pan_scroll(&mut self, ev: &ScrollEvent) {
        let (ddx, ddy) = match ev.delta {
            ScrollDelta::Pixels(delta) => (f32::from(delta.x), f32::from(delta.y)),
            ScrollDelta::Lines(delta) => (delta.x * 20.0, delta.y * 20.0),
        };
        if ev.source != ScrollSource::Touch {
            self.apply_scroll_delta(ddy);
            return;
        }
        match ev.touch_phase {
            TouchPhase::Started => {
                let start_offset = if self.mode == Mode::Settings {
                    self.settings_offset
                } else {
                    self.scroll_offset
                };
                self.pan = Some(Pan {
                    start_x: f32::from(ev.position.x),
                    start_y: f32::from(ev.position.y),
                    dx: ddx,
                    dy: ddy,
                    start_offset,
                });
                self.drive_pan();
            }
            TouchPhase::Moved => {
                if self.pan.is_none() {
                    // Momentum after release.
                    self.apply_scroll_delta(ddy);
                    return;
                }
                let pan = self.pan.as_mut().unwrap();
                pan.dx += ddx;
                pan.dy += ddy;
                self.drive_pan();
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                let Some(mut pan) = self.pan.take() else {
                    self.apply_scroll_delta(ddy);
                    return;
                };
                pan.dx += ddx;
                pan.dy += ddy;
                if ev.touch_phase == TouchPhase::Ended {
                    // Swipe-left closes the panel (not from chip rows).
                    if self.mode != Mode::Settings
                        && pan.start_y > 170.0
                        && pan.dx < -72.0
                        && pan.dx.abs() > pan.dy.abs() * 1.5
                    {
                        platform_close();
                        return;
                    }
                    // Pull-to-refresh at the top.
                    if self.mode != Mode::Settings
                        && pan.start_offset >= -1.0
                        && pan.dy > 90.0
                        && pan.dy.abs() > pan.dx.abs()
                        && !self.refreshing
                    {
                        self.scroll_offset = 0.0;
                        self.engine.refresh(true);
                        return;
                    }
                }
                self.pan = Some(pan);
                self.drive_pan();
                self.pan = None;
            }
        }
    }

    fn drive_pan(&mut self) {
        let Some(pan) = &self.pan else { return };
        // Horizontal pans do not scroll the list.
        if pan.dx.abs() > pan.dy.abs() * 1.5 {
            return;
        }
        let target = pan.start_offset + pan.dy;
        if self.mode == Mode::Settings {
            self.settings_offset = target.clamp(-5600.0, 0.0);
        } else {
            self.scroll_offset = target.clamp(self.min_scroll_offset(), 0.0);
        }
    }

    fn apply_scroll_delta(&mut self, ddy: f32) {
        if self.mode == Mode::Settings {
            self.settings_offset = (self.settings_offset + ddy).clamp(-5600.0, 0.0);
        } else {
            self.scroll_offset = (self.scroll_offset + ddy).clamp(self.min_scroll_offset(), 0.0);
        }
    }

    // ---- rendering helpers ----

    fn chip(
        &self,
        id: String,
        label: String,
        aria: String,
        selected: bool,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self) + 'static,
    ) -> gpui::Stateful<Div> {
        div()
            .id(ElementId::Name(id.into()))
            .role(gpui::Role::Button)
            .aria_label(aria)
            .min_h(px(40.0))
            .px_3()
            .py_2()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(rgb(if selected { COLOR_ACCENT } else { COLOR_CARD }))
            .text_sm()
            .text_color(rgb(if selected { COLOR_BG } else { COLOR_TEXT }))
            .child(label)
            .on_click(cx.listener(move |this, _ev, _win, cx| {
                cx.stop_propagation();
                action(this);
                cx.notify();
            }))
    }

    fn status_text(&self) -> (String, bool) {
        if let Some(override_text) = &self.status_override {
            return (override_text.clone(), false);
        }
        let settings = self.engine.settings();
        let Some(result) = &self.result else {
            return (
                if self.refreshing {
                    "Loading…".into()
                } else {
                    "Not loaded yet".into()
                },
                false,
            );
        };
        let mut status = String::new();
        if self.refreshing {
            status.push_str("Refreshing…  ");
        }
        if result.last_fetched_at_millis > 0 {
            status.push_str(&format!(
                "Updated {}",
                relative_time(result.last_fetched_at_millis)
            ));
            if result.any_stale {
                status.push_str(" (offline copy)");
            }
            status.push_str("  ");
        }
        for error in &result.errors {
            if !status.trim().is_empty() {
                status.push('\n');
            }
            status.push_str(error);
        }
        for line in &result.endpoint_status {
            if !status.trim().is_empty() {
                status.push('\n');
            }
            status.push_str(line);
        }
        if settings.wykop_enabled && !settings.wykop_api_configured() {
            if !status.trim().is_empty() {
                status.push('\n');
            }
            status.push_str(
                "Mikroblog needs your Wykop API key/secret (Settings) — news RSS works without it.",
            );
        }
        (
            status.trim().to_string(),
            !result.errors.is_empty() || !result.endpoint_status.is_empty(),
        )
    }

    fn empty_text(&self) -> Option<String> {
        if !self.ranked.is_empty() {
            return None;
        }
        let settings = self.engine.settings();
        match &self.result {
            None => {
                if self.refreshing {
                    None
                } else {
                    Some("Pull the panel open or tap Refresh.".into())
                }
            }
            Some(result) => {
                if result.no_sources {
                    Some(
                        "No sources enabled.\nOpen Settings to turn on Reddit/Wykop or subscribe to an extension endpoint.".into(),
                    )
                } else if !result.errors.is_empty() {
                    Some(
                        "Could not load the feed and no offline copy is cached yet.\nCheck the connection and tap Refresh."
                            .into(),
                    )
                } else if !result.items.is_empty() {
                    Some(format!(
                        "Nothing in the last {}h for this source.\nTry a longer timeline or All.",
                        settings.window_hours
                    ))
                } else {
                    Some("No items yet.\nTap Refresh to load the feed.".into())
                }
            }
        }
    }

    fn render_feed(&mut self, cx: &mut Context<Self>) -> Div {
        let settings = self.engine.settings();
        let (status, status_is_error) = self.status_text();
        let mut window_row = div().flex().flex_row().flex_wrap().gap_2().pt_2();
        for hours in WINDOW_HOURS {
            window_row = window_row.child(self.chip(
                format!("window-{hours}"),
                format!("{hours}h"),
                format!("Timeline {hours} hours"),
                settings.window_hours == hours,
                cx,
                move |this| this.set_window_hours(hours),
            ));
        }
        let mut source_row = div().flex().flex_row().flex_wrap().gap_2().pt_2();
        for filter in SourceFilter::ALL_FILTERS {
            source_row = source_row.child(self.chip(
                format!("source-{}", filter.name()),
                filter.label().to_string(),
                format!("Source {}", filter.label()),
                settings.source_filter == filter,
                cx,
                move |this| this.set_filter(filter),
            ));
        }

        // Virtualized list: only rows intersecting the viewport
        // (plus overscan) are laid out.
        let view_h = self.list_viewport_height();
        let top = -self.scroll_offset;
        let mut y = 0.0f32;
        let mut top_spacer = 0.0f32;
        let mut rows: Vec<gpui::AnyElement> = Vec::new();
        let mut rendered_end = 0.0f32;
        for (index, item) in self.ranked.iter().enumerate() {
            let h = self.row_height(item) + 8.0;
            if y + h < top - 400.0 {
                top_spacer += h;
            } else if y < top + view_h + 400.0 {
                rows.push(self.render_row(index, item, cx).into_any_element());
                rendered_end = y + h;
            }
            y += h;
        }
        let bottom_spacer = (y - rendered_end).max(0.0);
        let mut list_inner = div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(self.scroll_offset))
            .flex()
            .flex_col()
            .gap_2();
        if top_spacer > 0.0 {
            list_inner = list_inner.child(div().h(px(top_spacer)).flex_shrink_0());
        }
        for row in rows {
            list_inner = list_inner.child(row);
        }
        if bottom_spacer > 0.0 {
            list_inner = list_inner.child(div().h(px(bottom_spacer)).flex_shrink_0());
        }
        let mut list_area = div()
            .flex_1()
            .relative()
            .overflow_hidden()
            .child(list_inner);
        if let Some(empty) = self.empty_text() {
            list_area = list_area.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px_6()
                    .text_center()
                    .text_color(rgb(COLOR_MUTED))
                    .child(empty),
            );
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(COLOR_BG))
            .text_color(rgb(COLOR_TEXT))
            .px_4()
            .pt_5()
            .pb_4()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .text_xl()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child("rustyhome Feed"),
                    )
                    .child(self.chip(
                        "refresh".into(),
                        if self.refreshing {
                            "Refreshing…".into()
                        } else {
                            "Refresh".into()
                        },
                        "Refresh feed".into(),
                        false,
                        cx,
                        |this| {
                            if !this.refreshing {
                                this.status_override = None;
                                this.engine.refresh(true);
                            }
                        },
                    ))
                    .children(
                        if self.quarantine_rows.is_empty() && self.component_rows.is_empty() {
                            Vec::new()
                        } else {
                            vec![self.chip(
                                "open-review".into(),
                                format!(
                                    "Review ({})",
                                    self.quarantine_rows.len() + self.component_rows.len()
                                ),
                                "Review quarantined agent items and proposed components".into(),
                                self.show_review,
                                cx,
                                |this| {
                                    this.show_review = !this.show_review;
                                    this.scroll_offset = 0.0;
                                },
                            )]
                        },
                    )
                    .child(self.chip(
                        "open-settings".into(),
                        "Settings".into(),
                        "Open feed settings".into(),
                        false,
                        cx,
                        |_this| platform_open_settings(),
                    )),
            )
            .child(window_row)
            .child(source_row)
            .child(
                div()
                    .pt_2()
                    .pb_2()
                    .text_sm()
                    .text_color(rgb(if status_is_error {
                        COLOR_ERROR
                    } else {
                        COLOR_MUTED
                    }))
                    .child(status),
            )
            .children(if self.mode == Mode::Main {
                // Standalone app entry: say how the panel is
                // reached in rustyhome (the panel itself does not
                // need this note).
                vec![div()
                    .pb_2()
                    .text_sm()
                    .text_color(rgb(COLOR_MUTED))
                    .child(ACCESS_NOTE)]
            } else {
                Vec::new()
            })
            .children(self.why.clone().map(|(title, lines)| {
                let mut panel = div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .rounded_lg()
                    .bg(rgb(COLOR_CARD))
                    .px_4()
                    .py_3()
                    .mb_2()
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(format!("Why shown: {title}")),
                    );
                for line in lines {
                    panel = panel.child(div().text_sm().text_color(rgb(COLOR_MUTED)).child(line));
                }
                panel.child(self.chip(
                    "why-close".into(),
                    "Close".into(),
                    "Close why shown".into(),
                    false,
                    cx,
                    |this| this.why = None,
                ))
            }))
            .child(if self.show_review {
                self.render_review(cx)
            } else {
                list_area
            })
    }

    fn render_review(&mut self, cx: &mut Context<Self>) -> Div {
        let list = div()
            .flex_1()
            .relative()
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(self.scroll_offset))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(COLOR_MUTED))
                            .child(if self.component_rows.is_empty() {
                                "Quarantined agent items — held by the publish gate (auto+quarantine). Approve to publish, reject to discard."
                            } else {
                                "Quarantined agent items and proposed components — held by the publish gate (auto+quarantine). Approve to publish, reject to discard."
                            }),
                    )
                    .children(self.quarantine_rows.clone().into_iter().map(|row| {
                        let approve_id = row.id.clone();
                        let reject_id = row.id.clone();
                        let mut card = div()
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .rounded_lg()
                            .bg(rgb(COLOR_CARD))
                            .px_4()
                            .py_3()
                            .child(div().font_weight(gpui::FontWeight::BOLD).child(row.item.title.clone()))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(COLOR_ACCENT))
                                    .child(format!("{} · via {}", row.item.source, row.caller)),
                            );
                        if !row.item.summary.is_empty() {
                            card = card.child(
                                div().text_sm().text_color(rgb(COLOR_MUTED)).child(row.item.summary.clone()),
                            );
                        }
                        if let Some(node) = &row.component {
                            card = card.child(self.render_node(node, &row.item, cx));
                        }
                        for reason in &row.reasons {
                            card = card.child(
                                div().text_sm().text_color(rgb(COLOR_ERROR)).child(format!("Quarantine: {reason}")),
                            );
                        }
                        for label in &row.labels {
                            card = card.child(
                                div().text_sm().text_color(rgb(COLOR_MUTED)).child(format!("Label: {label}")),
                            );
                        }
                        card.child(
                            div()
                                .flex()
                                .flex_row()
                                .gap_2()
                                .pt_2()
                                .child(self.chip(
                                    format!("approve-{}", row.id),
                                    "Approve".into(),
                                    "Approve quarantined item".into(),
                                    true,
                                    cx,
                                    move |this| {
                                        agent::approve(&approve_id);
                                        this.refresh_agent();
                                        this.apply_ranking();
                                    },
                                ))
                                .child(self.chip(
                                    format!("reject-{}", row.id),
                                    "Reject".into(),
                                    "Reject quarantined item".into(),
                                    false,
                                    cx,
                                    move |this| {
                                        agent::reject_quarantined(&reject_id);
                                        this.refresh_agent();
                                        this.apply_ranking();
                                    },
                                )),
                        )
                    }))
                    // Proposed component definitions: declarative
                    // compositions of primitives, previewed from
                    // their sample data. Approving one lets agent
                    // items render with it; until then items using
                    // it fall back to plain text.
                    .children(self.component_rows.clone().into_iter().map(|row| {
                        let approve_name = row.name.clone();
                        let reject_name = row.name.clone();
                        let version = row.version;
                        let title = if row.title.is_empty() {
                            row.name.clone()
                        } else {
                            row.title.clone()
                        };
                        let mut card = div()
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .rounded_lg()
                            .bg(rgb(COLOR_CARD))
                            .px_4()
                            .py_3()
                            .child(div().font_weight(gpui::FontWeight::BOLD).child(title))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(COLOR_ACCENT))
                                    .child(format!(
                                        "Component {} v{} · via {}",
                                        row.name, row.version, row.caller
                                    )),
                            );
                        if !row.description.is_empty() {
                            card = card.child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(COLOR_MUTED))
                                    .child(row.description.clone()),
                            );
                        }
                        for label in &row.labels {
                            card = card.child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(COLOR_MUTED))
                                    .child(format!("Label: {label}")),
                            );
                        }
                        if let Some(preview) = &row.preview {
                            // Dummy item: preview actions have no
                            // real item to act on, so open/save/
                            // why resolve against this placeholder.
                            let preview_item = FeedItem {
                                id: format!("component:{}:v{}", row.name, row.version),
                                title: row.title.clone(),
                                ..FeedItem::default()
                            };
                            card = card
                                .child(
                                    div()
                                        .pt_1()
                                        .text_xs()
                                        .text_color(rgb(COLOR_MUTED))
                                        .child("Preview (sample data)"),
                                )
                                .child(self.render_node(preview, &preview_item, cx));
                        }
                        card.child(
                            div()
                                .flex()
                                .flex_row()
                                .gap_2()
                                .pt_2()
                                .child(self.chip(
                                    format!("approve-component-{}-v{}", row.name, row.version),
                                    "Approve component".into(),
                                    "Approve proposed component".into(),
                                    true,
                                    cx,
                                    move |this| {
                                        agent::approve_component(&approve_name, version);
                                        this.refresh_agent();
                                        this.apply_ranking();
                                    },
                                ))
                                .child(self.chip(
                                    format!("reject-component-{}-v{}", row.name, row.version),
                                    "Reject".into(),
                                    "Reject proposed component".into(),
                                    false,
                                    cx,
                                    move |this| {
                                        agent::reject_component(&reject_name, version);
                                        this.refresh_agent();
                                        this.apply_ranking();
                                    },
                                )),
                        )
                    })),
            );
        list
    }

    /// Render a resolved declarative component tree. The tree
    /// was resolved once in agent.rs (never per frame); the
    /// gate bounds its size, and depth is capped here too.
    fn render_node(&self, node: &ResolvedNode, item: &FeedItem, cx: &mut Context<Self>) -> Div {
        self.render_node_at(node, item, 0, &item.id, cx)
    }

    fn render_node_at(
        &self,
        node: &ResolvedNode,
        item: &FeedItem,
        depth: usize,
        seed: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        if depth > 8 {
            return div().text_sm().text_color(rgb(COLOR_MUTED)).child("…");
        }
        match node {
            ResolvedNode::Text { text, style } => {
                let color = match style.as_str() {
                    "muted" => COLOR_MUTED,
                    "accent" => COLOR_ACCENT,
                    "error" => COLOR_ERROR,
                    _ => COLOR_TEXT,
                };
                div().text_sm().text_color(rgb(color)).child(text.clone())
            }
            ResolvedNode::Heading { text } => div()
                .font_weight(gpui::FontWeight::BOLD)
                .child(text.clone()),
            ResolvedNode::Badge { text } => div().flex().flex_row().child(
                div()
                    .px_2()
                    .py_1()
                    .rounded_full()
                    .border_1()
                    .border_color(rgb(COLOR_ACCENT))
                    .text_xs()
                    .text_color(rgb(COLOR_ACCENT))
                    .child(text.clone()),
            ),
            ResolvedNode::Divider => div().mt_1().mb_1().h(px(1.0)).w_full().bg(rgb(0x333333)),
            ResolvedNode::KeyValue { label, value } => div()
                .flex()
                .flex_row()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(COLOR_MUTED))
                        .child(label.clone()),
                )
                .child(div().flex_1().text_sm().child(value.clone())),
            ResolvedNode::Progress { label, fraction } => {
                let frac = (*fraction as f32).clamp(0.0, 1.0);
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .text_sm()
                                    .text_color(rgb(COLOR_MUTED))
                                    .child(label.clone()),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(COLOR_MUTED))
                                    .child(format!("{:.0}%", frac * 100.0)),
                            ),
                    )
                    .child(
                        div()
                            .h(px(8.0))
                            .w_full()
                            .rounded_full()
                            .bg(rgb(0x333333))
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(frac))
                                    .rounded_full()
                                    .bg(rgb(COLOR_ACCENT)),
                            ),
                    )
            }
            ResolvedNode::Checklist { items } => {
                let mut col = div().flex().flex_col().gap_1();
                for (text, done) in items {
                    col = col.child(
                        div()
                            .text_sm()
                            .text_color(rgb(if *done { COLOR_MUTED } else { COLOR_TEXT }))
                            .child(format!("{} {text}", if *done { "☑" } else { "☐" })),
                    );
                }
                col
            }
            ResolvedNode::Image { url, alt } => {
                let loaded = if self.engine.settings().images_enabled {
                    match self.images.get(url) {
                        Some(Some(image)) => Some(image.clone()),
                        _ => None,
                    }
                } else {
                    None
                };
                match loaded {
                    Some(image) => div().child(img(image).w_full().h(px(180.0)).rounded_lg()),
                    None => div()
                        .text_sm()
                        .text_color(rgb(COLOR_MUTED))
                        .child(if alt.is_empty() {
                            "Image".to_string()
                        } else {
                            alt.clone()
                        }),
                }
            }
            ResolvedNode::Action { label, action } => {
                let action_item = item.clone();
                let action_name = action.clone();
                div().flex().flex_row().child(self.chip(
                    format!("component-action-{seed}-{action}"),
                    label.clone(),
                    label.clone(),
                    false,
                    cx,
                    move |this| match action_name.as_str() {
                        "openSource" => this.open_item(&action_item),
                        "save" => this.toggle_saved(&action_item),
                        "whyShown" => this.show_why(&action_item),
                        // dismiss / mute* / report (and anything
                        // unknown) are not wired to real effects
                        // yet — say so instead of pretending.
                        other => {
                            this.status_override = Some(format!(
                                "Action '{other}' is not available in this build yet — nothing was done."
                            ));
                        }
                    },
                ))
            }
            ResolvedNode::ChartLite { label, values } => {
                let max = values.iter().cloned().fold(0.0f64, f64::max);
                let mut bars = div().flex().flex_row().items_end().gap_1().h(px(52.0));
                for value in values {
                    let norm = if max > 0.0 {
                        (value.max(0.0) / max) as f32
                    } else {
                        0.0
                    };
                    bars = bars.child(
                        div()
                            .w(px(14.0))
                            .h(px(4.0 + norm * 44.0))
                            .bg(rgb(COLOR_ACCENT)),
                    );
                }
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(COLOR_MUTED))
                            .child(label.clone()),
                    )
                    .child(bars)
            }
            ResolvedNode::Row { children } => {
                let mut row = div().flex().flex_row().flex_wrap().gap_2().items_center();
                for (i, child) in children.iter().enumerate() {
                    row = row.child(self.render_node_at(
                        child,
                        item,
                        depth + 1,
                        &format!("{seed}.{i}"),
                        cx,
                    ));
                }
                row
            }
            ResolvedNode::Column { children } | ResolvedNode::Stack { children } => {
                let mut col = div().flex().flex_col().gap_1();
                for (i, child) in children.iter().enumerate() {
                    col = col.child(self.render_node_at(
                        child,
                        item,
                        depth + 1,
                        &format!("{seed}.{i}"),
                        cx,
                    ));
                }
                col
            }
        }
    }

    fn render_row(
        &self,
        index: usize,
        item: &FeedItem,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let settings = self.engine.settings();
        let saved = settings.saved_keys.contains(&item.key());
        let read = settings.read_keys.contains(&item.key());
        let title = if saved {
            format!("★ {}", item.title)
        } else {
            item.title.clone()
        };
        let mut meta = item.source.clone();
        if !item.author.is_empty() {
            meta.push_str(&format!("  ·  @{}", item.author));
        }
        if item.score != 0 {
            meta.push_str(&format!(
                "  ·  {}{}",
                if item.score > 0 { "+" } else { "" },
                item.score
            ));
        }
        for tag in &item.tags {
            if !meta.contains(&format!("#{tag}")) {
                meta.push_str(&format!("  #{tag}"));
            }
        }
        if item.published_millis > 0 {
            if !meta.is_empty() {
                meta.push_str("  ·  ");
            }
            meta.push_str(&relative_time(item.published_millis));
        }
        if let Some(agent_row) = self.agent_rows.iter().find(|r| r.id == item.id) {
            for label in &agent_row.labels {
                meta.push_str(&format!("  ·  {label}"));
            }
        }
        let click_item = item.clone();
        let why_item = item.clone();
        let long_item = item.clone();
        let weak = cx.weak_entity();
        let mut row = div()
            .id(ElementId::Name(format!("row-{index}").into()))
            .role(gpui::Role::Button)
            .aria_label(format!(
                "{}, {}. Tap opens, long press saves.",
                item.title, meta
            ))
            .relative()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .rounded_lg()
            .bg(rgb(COLOR_CARD))
            .px_4()
            .py_3()
            .child(
                div()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(if read { COLOR_MUTED } else { COLOR_TEXT }))
                    .child(title),
            )
            .child(
                div()
                    .pt_1()
                    .text_xs()
                    .text_color(rgb(COLOR_ACCENT))
                    .child(meta),
            );
        // A resolved component tree replaces the summary (title,
        // meta/labels and the why chip stay); its Image nodes
        // render inline, so the standalone image is skipped.
        let component = self
            .agent_rows
            .iter()
            .find(|r| r.id == item.id)
            .and_then(|r| r.component.as_ref());
        if let Some(node) = component {
            row = row.child(div().pt_1().child(self.render_node(node, item, cx)));
        } else if !item.summary.is_empty() {
            row = row.child(
                div()
                    .pt_1()
                    .text_sm()
                    .text_color(rgb(COLOR_MUTED))
                    .child(item.summary.clone()),
            );
        }
        if component.is_none() && settings.images_enabled {
            if let Some(Some(image)) = self.images.get(&item.image_url) {
                row = row.child(img(image.clone()).mt_2().w_full().h(px(180.0)).rounded_lg());
            }
        }
        row = row.child(div().flex().flex_row().pt_2().child(self.chip(
            format!("why-{index}"),
            "Why shown".into(),
            "Why is this shown".into(),
            false,
            cx,
            move |this| this.show_why(&why_item),
        )));
        row.on_click(cx.listener(move |this, _ev, _win, cx| {
            this.open_item(&click_item);
            cx.notify();
        }))
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _cx| {
                    let weak = weak.clone();
                    let long_item = long_item.clone();
                    window.on_mouse_event(move |ev: &LongPressEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble {
                            return;
                        }
                        if ev.phase == TouchPhase::Started && bounds.contains(&ev.start_position) {
                            let item = long_item.clone();
                            let _ = weak.update(cx, |this, cx| {
                                this.toggle_saved(&item);
                                cx.notify();
                            });
                            window.prevent_default();
                            cx.stop_propagation();
                        }
                    });
                },
            )
            .absolute()
            .inset_0(),
        )
    }

    fn toggle_row(
        &self,
        id: &str,
        label: &str,
        value: bool,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self) + 'static,
    ) -> gpui::Stateful<Div> {
        div()
            .id(ElementId::Name(id.to_string().into()))
            .role(gpui::Role::Switch)
            .aria_label(label.to_string())
            .aria_toggled(if value {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            })
            .w_full()
            .min_h(px(52.0))
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .child(div().flex_1().child(label.to_string()))
            .child(
                div()
                    .w(px(52.0))
                    .h(px(30.0))
                    .rounded_full()
                    .bg(rgb(if value { COLOR_ACCENT } else { 0x3a3a3a }))
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .size(px(24.0))
                            .rounded_full()
                            .bg(rgb(0xffffff))
                            .ml(px(if value { 25.0 } else { 3.0 })),
                    ),
            )
            .on_click(cx.listener(move |this, _ev, _win, cx| {
                action(this);
                cx.notify();
            }))
    }

    fn text_field(
        &self,
        field: Field,
        label: &str,
        hint: &str,
        secret: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let value = self.field_value(field);
        let display = if value.is_empty() {
            hint.to_string()
        } else if secret {
            "•".repeat(value.chars().count())
        } else {
            value.to_string()
        };
        let focused = self.focused == Some(field);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .pt_3()
            .child(div().text_sm().child(label.to_string()))
            .child(
                div()
                    .id(ElementId::Name(format!("field-{field:?}").into()))
                    .role(gpui::Role::TextInput)
                    .aria_label(label.to_string())
                    .min_h(px(48.0))
                    .flex()
                    .items_center()
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .bg(rgb(COLOR_CARD))
                    .border_1()
                    .border_color(rgb(if focused { COLOR_ACCENT } else { 0x333333 }))
                    .text_color(rgb(if value.is_empty() {
                        COLOR_MUTED
                    } else {
                        COLOR_TEXT
                    }))
                    .child(display)
                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                        this.focused = Some(field);
                        platform_show_keyboard();
                        cx.notify();
                    })),
            )
    }

    fn note(&self, text: &str) -> Div {
        div()
            .pt_2()
            .text_xs()
            .text_color(rgb(COLOR_MUTED))
            .child(text.to_string())
    }

    fn heading(&self, text: &str) -> Div {
        div()
            .pt_5()
            .pb_1()
            .text_lg()
            .font_weight(gpui::FontWeight::BOLD)
            .child(text.to_string())
    }

    fn weight_row(
        &self,
        id: &str,
        label: &str,
        value: i32,
        cx: &mut Context<Self>,
        set: impl Fn(&mut Settings, i32) + Copy + 'static,
    ) -> Div {
        let mut row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .pt_3()
            .child(div().flex_1().text_sm().child(label.to_string()));
        for (level, name) in [(0, "Low"), (1, "Normal"), (2, "High")] {
            row = row.child(self.chip(
                format!("{id}-{level}"),
                name.into(),
                format!("{label} {name}"),
                value == level,
                cx,
                move |this| set(&mut this.draft, level),
            ));
        }
        row
    }

    fn render_endpoint_settings(&mut self, cx: &mut Context<Self>) -> Div {
        let subs = endpoint::subscriptions();
        let now = now_millis();
        let mut section = div()
            .flex()
            .flex_col()
            .child(self.heading("Extension endpoints (JSON-LD feed document)"))
            .child(self.note(
                "Subscribe to a shared rf:FeedDocument (FEED-SPEC §24, static profile): an agent service or static HTTPS file maintains the document; rustyfeed fetches it with conditional GET, runs every item through the publish gate (auto+quarantine), proposes component definitions for your approval, and renders the skeleton in order. No background polling — fetch on panel open or Refresh.",
            ))
            .child(self.text_field(
                Field::EndpointUrl,
                "Endpoint URL (https)",
                "https://feed.example.com/main.jsonld",
                false,
                cx,
            ));
        let mut auth_row = div().flex().flex_row().flex_wrap().gap_2().pt_3();
        for (value, label) in [
            ("none", "No auth"),
            ("bearer", "Bearer token"),
            ("basic", "Basic user:pass"),
        ] {
            let selected = self.endpoint_auth == value;
            auth_row = auth_row.child(self.chip(
                format!("endpoint-auth-{value}"),
                label.into(),
                format!("Endpoint auth {label}"),
                selected,
                cx,
                move |this| {
                    this.endpoint_auth = value.to_string();
                    this.endpoint_disclosure = None;
                },
            ));
        }
        section = section.child(auth_row);
        if self.endpoint_auth != "none" {
            section = section.child(self.text_field(
                Field::EndpointCredential,
                if self.endpoint_auth == "bearer" {
                    "Bearer token (stored on this device only)"
                } else {
                    "Basic credential user:password (stored on this device only)"
                },
                "credential",
                true,
                cx,
            ));
        }
        section = section
            .child(self.toggle_row(
                "endpoint-insecure",
                "Allow insecure-local HTTP (loopback/LAN only)",
                self.endpoint_insecure,
                cx,
                |this| {
                    this.endpoint_insecure = !this.endpoint_insecure;
                    this.endpoint_disclosure = None;
                },
            ))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
                    .pt_3()
                    .child(self.chip(
                        "endpoint-review".into(),
                        "Review subscription".into(),
                        "Review endpoint subscription and privacy disclosure".into(),
                        self.endpoint_disclosure.is_some(),
                        cx,
                        |this| {
                            match endpoint::review_subscription(
                                &this.endpoint_url,
                                &this.endpoint_auth,
                                &this.endpoint_credential,
                                this.endpoint_insecure,
                            ) {
                                Ok((_parsed, disclosure)) => {
                                    this.endpoint_disclosure = Some(disclosure);
                                    this.endpoint_message.clear();
                                }
                                Err(message) => {
                                    this.endpoint_disclosure = None;
                                    this.endpoint_message = message;
                                }
                            }
                            this.focused = None;
                            platform_hide_keyboard();
                        },
                    )),
            );
        if let Some(disclosure) = self.endpoint_disclosure.clone() {
            section = section.child(self.note(&disclosure)).child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
                    .pt_2()
                    .child(self.chip(
                        "endpoint-confirm".into(),
                        "Confirm subscribe".into(),
                        "Confirm endpoint subscription".into(),
                        true,
                        cx,
                        |this| match endpoint::subscribe(
                            &this.endpoint_url,
                            &this.endpoint_auth,
                            &this.endpoint_credential,
                            this.endpoint_insecure,
                        ) {
                            Ok(_id) => {
                                this.endpoint_message =
                                    "Subscribed — fetching the document now.".into();
                                this.endpoint_url.clear();
                                this.endpoint_credential.clear();
                                this.endpoint_disclosure = None;
                                this.engine.refresh(true);
                            }
                            Err(message) => {
                                this.endpoint_message = message;
                            }
                        },
                    ))
                    .child(self.chip(
                        "endpoint-cancel".into(),
                        "Cancel".into(),
                        "Cancel endpoint subscription".into(),
                        false,
                        cx,
                        |this| this.endpoint_disclosure = None,
                    )),
            );
        }
        if !self.endpoint_message.is_empty() {
            section = section.child(
                div()
                    .pt_2()
                    .text_sm()
                    .text_color(rgb(COLOR_ERROR))
                    .child(self.endpoint_message.clone()),
            );
        }
        for sub in subs {
            let state = sub.display_state(now);
            let pause_id = sub.id.clone();
            let refresh_id = sub.id.clone();
            let unsub_id = sub.id.clone();
            let confirming = self.unsubscribe_confirm.as_deref() == Some(sub.id.as_str());
            let mut card = div()
                .flex()
                .flex_col()
                .gap_1()
                .rounded_lg()
                .bg(rgb(COLOR_CARD))
                .px_4()
                .py_3()
                .mt_3()
                .child(
                    div()
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(format!("{} · {state}", sub.title)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(COLOR_MUTED))
                        .child(sub.redacted_url()),
                )
                .child(div().text_xs().text_color(rgb(COLOR_MUTED)).child(format!(
                    "auth {} · {} published · {} quarantined · {} rejected · {} components proposed{}",
                    sub.auth,
                    sub.published,
                    sub.quarantined,
                    sub.rejected,
                    sub.components_proposed,
                    if sub.allow_insecure_local {
                        " · insecure-local"
                    } else {
                        ""
                    }
                )));
            if !sub.error.is_empty() {
                card = card.child(
                    div()
                        .text_xs()
                        .text_color(rgb(COLOR_ERROR))
                        .child(sub.error.clone()),
                );
            }
            if !sub.audit.is_empty() {
                let tail: Vec<String> = sub.audit.iter().rev().take(3).cloned().collect();
                card = card.child(self.note(&format!("Endpoint audit:\n{}", tail.join("\n"))));
            }
            let paused = sub.paused;
            card = card.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
                    .pt_2()
                    .child(self.chip(
                        format!("endpoint-pause-{}", sub.id),
                        if paused {
                            "Resume".into()
                        } else {
                            "Pause".into()
                        },
                        if paused {
                            "Resume endpoint".into()
                        } else {
                            "Pause endpoint".into()
                        },
                        paused,
                        cx,
                        move |this| {
                            endpoint::set_paused(&pause_id, !paused);
                            if paused {
                                this.engine.refresh(true);
                            }
                            this.refresh_agent();
                            this.apply_ranking();
                        },
                    ))
                    .child(self.chip(
                        format!("endpoint-refresh-{}", sub.id),
                        "Refresh".into(),
                        "Refresh endpoint now".into(),
                        false,
                        cx,
                        move |this| {
                            endpoint::request_refresh(&refresh_id);
                            this.engine.refresh(true);
                        },
                    ))
                    .child(self.chip(
                        format!("endpoint-unsubscribe-{}", sub.id),
                        if confirming {
                            "Confirm unsubscribe".into()
                        } else {
                            "Unsubscribe".into()
                        },
                        "Unsubscribe endpoint, delete cache and credentials".into(),
                        confirming,
                        cx,
                        move |this| {
                            if this.unsubscribe_confirm.as_deref() == Some(unsub_id.as_str()) {
                                endpoint::unsubscribe(&unsub_id);
                                this.unsubscribe_confirm = None;
                                this.endpoint_message =
                                    "Unsubscribed — cache, credentials and its items removed."
                                        .into();
                                this.refresh_agent();
                                this.apply_ranking();
                            } else {
                                this.unsubscribe_confirm = Some(unsub_id.clone());
                            }
                        },
                    )),
            );
            section = section.child(card);
        }
        section
    }

    fn render_settings(&mut self, cx: &mut Context<Self>) -> Div {
        let draft = self.draft.clone();
        let mut form = div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(self.settings_offset))
            .flex()
            .flex_col()
            .px_5()
            .pt_5()
            .pb_8()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .text_xl()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child("rustyhome Feed settings"),
                    )
                    .child(self.chip(
                        "settings-back".into(),
                        "Back".into(),
                        "Back".into(),
                        false,
                        cx,
                        |_this| platform_close(),
                    )),
            )
            .child(self.note(ACCESS_NOTE))
            .child(self.note(&format!(
                "Overlay bind status: {}",
                if self.overlay_bind_status.is_empty() {
                    "no launcher bind attempt recorded yet — open rustyhome and swipe right on the first home screen"
                } else {
                    &self.overlay_bind_status
                }
            )))
            .child(self.toggle_row("set-reddit", "Reddit", draft.reddit_enabled, cx, |this| {
                this.draft.reddit_enabled = !this.draft.reddit_enabled;
            }))
            .child(self.text_field(
                Field::Subreddits,
                &format!("Subreddits (comma separated, max {MAX_SUBREDDITS})"),
                "android, polska",
                false,
                cx,
            ))
            .child(self.note(
                "Fetched as one combined public RSS request (reddit.com/r/<sub>/.rss). No login, no API key. Reddit rate-limits unauthenticated RSS hard, so refreshes are spaced out locally.",
            ))
            .child(self.toggle_row("set-wykop", "Wykop", draft.wykop_enabled, cx, |this| {
                this.draft.wykop_enabled = !this.draft.wykop_enabled;
            }))
            .child(self.text_field(
                Field::WykopTags,
                &format!("Wykop tags (optional, comma separated, max {MAX_TAGS})"),
                "technologia, polska",
                false,
                cx,
            ))
            .child(self.note(
                "News: wykop.pl/rss/ (no key needed). Mikroblog and tag streams have no RSS (verified 2026-12-21) and use the official Wykop API v3: register your own application in the Wykop developer panel and paste its app key/secret below. They stay on this device; nothing is bundled in the app. Mikroblog is preferred over news and followed tags rank first.",
            ))
            .child(self.text_field(Field::WykopKey, "Wykop API app key", "app key", false, cx))
            .child(self.text_field(
                Field::WykopSecret,
                "Wykop API app secret",
                "app secret",
                true,
                cx,
            ))
            .child(self.heading("More sources"))
            .child(self.text_field(
                Field::GenericUrls,
                "Custom RSS / Atom / JSON Feed URLs (one per line, https only)",
                "https://example.com/feed.xml",
                false,
                cx,
            ))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .pt_3()
                    .child(self.chip(
                        "opml-import".into(),
                        "Import OPML".into(),
                        "Import OPML".into(),
                        false,
                        cx,
                        |_this| platform_import_opml(),
                    ))
                    .child(self.chip(
                        "opml-export".into(),
                        "Export OPML".into(),
                        "Export OPML".into(),
                        false,
                        cx,
                        |this| {
                            let urls =
                                rustyfeed_core::source::parse_urls(&this.draft.generic_urls_raw);
                            platform_export_opml(&rustyfeed_core::opml::generate(&urls, "rustyfeed"));
                        },
                    )),
            )
            .child(self.heading("Ranking"))
            .child(self.text_field(
                Field::MuteWords,
                "Mute words (comma separated)",
                "spoiler, reklama",
                false,
                cx,
            ))
            .child(self.weight_row("w-mikro", "Mikroblog weight", draft.weight_mikroblog, cx, |s, v| {
                s.weight_mikroblog = v;
            }))
            .child(self.weight_row("w-news", "News weight", draft.weight_news, cx, |s, v| {
                s.weight_news = v;
            }))
            .child(self.weight_row("w-reddit", "Reddit weight", draft.weight_reddit, cx, |s, v| {
                s.weight_reddit = v;
            }))
            .child(self.weight_row("w-custom", "Custom feeds weight", draft.weight_custom, cx, |s, v| {
                s.weight_custom = v;
            }))
            .child(self.toggle_row(
                "set-images",
                "Show images (off = faster, less data)",
                draft.images_enabled,
                cx,
                |this| {
                    this.draft.images_enabled = !this.draft.images_enabled;
                },
            ))
            .child(
                div()
                    .pt_4()
                    .text_sm()
                    .child("Refresh interval (only while the panel or app is opened; nothing polls in the background)"),
            );
        let mut interval_row = div().flex().flex_row().flex_wrap().gap_2().pt_2();
        for minutes in INTERVAL_CHOICES {
            let label = if minutes == 0 {
                "Manual only".to_string()
            } else if minutes < 60 {
                format!("{minutes} minutes")
            } else if minutes == 60 {
                "1 hour".to_string()
            } else {
                format!("{} hours", minutes / 60)
            };
            interval_row = interval_row.child(self.chip(
                format!("interval-{minutes}"),
                label.clone(),
                format!("Refresh interval {label}"),
                draft.interval_minutes == minutes,
                cx,
                move |this| this.draft.interval_minutes = minutes,
            ));
        }
        form = form
            .child(interval_row)
            .child(
                div()
                    .pt_3()
                    .text_sm()
                    .text_color(rgb(COLOR_ERROR))
                    .child(self.settings_message.clone()),
            )
            .child(
                div()
                    .id(ElementId::Name("settings-save".into()))
                    .role(gpui::Role::Button)
                    .aria_label("Save settings")
                    .mt_4()
                    .min_h(px(52.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(rgb(COLOR_ACCENT))
                    .text_color(rgb(COLOR_BG))
                    .font_weight(gpui::FontWeight::BOLD)
                    .child("Save")
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.save_settings();
                        cx.notify();
                    })),
            )
            .child(self.heading("Agent-built feed (ontology spec v1)"))
            .child(self.note(
                "An agent may publish typed items (rf:Post, rf:Digest, rf:Claim…) under a versioned guideline through the local agent service or an .rf.json bundle. Every item passes the publish gate: schema + evidence, dedupe, expiry, quotas, provenance. Approval default: auto+quarantine — clean items publish labelled, sensitive/low-evidence items wait in Review on the panel.",
            ))
            .children(agent::guideline_info().map(|info| {
                let mut section = div()
                    .flex()
                    .flex_col()
                    .child(self.note(&format!(
                        "Guideline v{} · {} published · {} quarantined{}",
                        info.version,
                        info.published,
                        info.quarantined,
                        if info.paused { " · PAUSED" } else { "" }
                    )))
                    .child(self.note(&format!(
                        "Components: {} approved · {} proposed{}",
                        info.components_approved,
                        info.components_proposed,
                        if info.components_proposed > 0 {
                            " (approve in Review on the panel)"
                        } else {
                            ""
                        }
                    )))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap_2()
                            .pt_2()
                            .child(self.chip(
                                "approval-auto".into(),
                                "Auto+quarantine".into(),
                                "Approval auto with quarantine".into(),
                                info.approval_mode == "auto",
                                cx,
                                |_this| agent::set_approval_mode("auto"),
                            ))
                            .child(self.chip(
                                "approval-queue".into(),
                                "Queue all".into(),
                                "Approval queue all for review".into(),
                                info.approval_mode == "queue",
                                cx,
                                |_this| agent::set_approval_mode("queue"),
                            ))
                            .child(self.chip(
                                "approval-manual".into(),
                                "Manual".into(),
                                "Approval manual".into(),
                                info.approval_mode == "manual",
                                cx,
                                |_this| agent::set_approval_mode("manual"),
                            )),
                    )
                    .child(self.toggle_row(
                        "set-agent-paused",
                        "Pause agent publishing (kill switch)",
                        info.paused,
                        cx,
                        move |_this| agent::set_paused(!info.paused),
                    ))
                    .child(
                        div().flex().flex_row().gap_2().pt_2().child(self.chip(
                            "bundle-import".into(),
                            "Import agent bundle (.rf.json)".into(),
                            "Import agent bundle".into(),
                            false,
                            cx,
                            |_this| platform_import_bundle(),
                        )),
                    );
                if !info.audit_tail.is_empty() {
                    section = section.child(self.note(&format!(
                        "Recent agent audit:\n{}",
                        info.audit_tail.join("\n")
                    )));
                }
                section
            }))
            .child(self.render_endpoint_settings(cx))
            .child(self.note(
                "Privacy: this companion is the only rustyhome app with the INTERNET permission, and it uses it solely to fetch the feeds above. No accounts, no tracking, no ads. Items are cached on-device for offline reading; tapping an item opens it in your browser.",
            ));
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(rgb(COLOR_BG))
            .text_color(rgb(COLOR_TEXT))
            .child(form)
    }
}

impl Render for FeedApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bounds = window.bounds();
        self.viewport = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        self.drain_events();
        self.drain_text();
        if !self.poll_started {
            self.poll_started = true;
            #[cfg(target_os = "android")]
            gpui_mobile::set_text_input_callback(Some(Box::new(|text: &str| {
                PENDING_TEXT.with(|p| p.borrow_mut().push(text.to_string()));
            })));
            self.engine.refresh(false);
            cx.spawn(async move |weak, cx| loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let alive = weak
                    .update(cx, |this, cx| {
                        let changed = this.drain_events() | this.drain_text();
                        if changed {
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            })
            .detach();
        }
        self.ensure_images();
        let body = if self.mode == Mode::Settings {
            self.render_settings(cx)
        } else {
            self.render_feed(cx)
        };
        div()
            .size_full()
            .bg(rgb(COLOR_BG))
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _win, cx| {
                this.on_pan_scroll(ev);
                cx.notify();
            }))
            .child(body)
    }
}

fn relative_time(then_millis: i64) -> String {
    let diff = now_millis() - then_millis;
    if diff < 60_000 {
        return "just now".into();
    }
    let minutes = diff / 60_000;
    if minutes < 60 {
        return format!("{minutes} min ago");
    }
    let hours = minutes / 60;
    if hours < 24 {
        return format!("{hours} {} ago", if hours == 1 { "hour" } else { "hours" });
    }
    let days = hours / 24;
    format!("{days} {} ago", if days == 1 { "day" } else { "days" })
}

fn decode_image(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    if bytes.is_empty() {
        return None;
    }
    let decoded = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = decoded.dimensions();
    if w == 0 || h == 0 || w > 2048 || h > 2048 {
        return None;
    }
    let mut bgra = decoded;
    for pixel in bgra.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(smallvec::smallvec![
        image::Frame::new(bgra)
    ])))
}

fn open_feed(cx: &mut App) {
    let open_window = cx.open_window(WindowOptions::default(), |_window, cx| {
        cx.new(|_| FeedApp::new())
    });
    cx.spawn(async move |_cx| match open_window.await {
        Ok(_) => log::info!("rustyfeed window opened"),
        Err(e) => log::error!("open_window failed: {e:#}"),
    })
    .detach();
    cx.activate(true);
}

/// Start the GPUI render thread (host-driven path: surfaces are
/// handed in from Java as the overlay/activity windows come and
/// go; the thread and App outlive them).
#[cfg(target_os = "android")]
pub fn start_gpui() {
    gpui_mobile::android::host::start(open_feed);
}

/// Whether a `nativeSurfaceDestroyed(mode)` callback applies to
/// the surface currently hosted. The panel (mode 0), main (1) and
/// settings (2) surfaces share one GPUI host; a stale destroy from
/// a surface that is no longer current (e.g. the panel window
/// being torn down after the main activity took over) must not
/// destroy the live surface. Only a destroy whose mode matches
/// the current mode applies.
pub(crate) fn surface_destroy_applies(current_mode: i32, destroyed_mode: i32) -> bool {
    current_mode == destroyed_mode
}

/// `android-activity` native-activity glue entry point.
///
/// This app is host-driven: Java (`FeedBridge`) loads the library
/// with `System.loadLibrary`, calls `nativeInit`, and hands
/// SurfaceViews in via `nativeSurfaceCreated` (see bridge.rs and
/// `start_gpui` above). No `NativeActivity` is declared in the
/// manifest, so the glue's `ANativeActivity_onCreate` — and
/// therefore this function — is never invoked at runtime.
///
/// The definition must exist anyway: vendored gpui-mobile links
/// the `android-activity` native-activity glue, whose
/// `ANativeActivity_onCreate` references `android_main`. Without
/// a definition the cdylib shipped (0.3.0–0.5.1) with
/// `U android_main`; with `BIND_NOW`/`FLAGS_1 NOW` the dynamic
/// linker resolves it eagerly, so `System.loadLibrary("rustyfeed")`
/// threw `UnsatisfiedLinkError` and the service/activity crashed
/// before `onBind` ever ran — the feed could not appear at all.
/// rustyhome defines the same symbol for real (it runs
/// `platform::run(app, open_home)`); here the host-driven path
/// needs only a stub that cannot break anything if some future
/// manifest change ever routes a NativeActivity at it: it drops
/// the handle and returns, leaving the Java-hosted surfaces as
/// the sole drivers. CI gates on this symbol never being
/// undefined again (scripts/check-native-symbols.sh).
#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(_app: android_activity::AndroidApp) {}

#[cfg(test)]
mod tests {
    use super::surface_destroy_applies;

    #[test]
    fn surface_destroy_only_applies_to_current_mode() {
        // Panel 0, main 1, settings 2 (FeedBridge MODE_*).
        assert!(surface_destroy_applies(0, 0));
        assert!(surface_destroy_applies(1, 1));
        assert!(surface_destroy_applies(2, 2));
        // Stale destroys from a non-current surface are ignored.
        assert!(!surface_destroy_applies(1, 0));
        assert!(!surface_destroy_applies(0, 1));
        assert!(!surface_destroy_applies(0, 2));
        assert!(!surface_destroy_applies(2, 0));
    }
}
