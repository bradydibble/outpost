//! Normal user-resized dimensions only: no positions, titles, or window states.
use super::{DEFAULT_FLOATING_HEIGHT, DEFAULT_FLOATING_MARGIN, DEFAULT_FLOATING_WIDTH};
use std::collections::BTreeMap;

use outpost_core::{FloatingPlacement, LayoutMode, Rect, WindowId, Workspace};

const MAX_APPS: usize = 256;
pub const MAX_APP_ID_BYTES: usize = 256;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WindowSizes(BTreeMap<String, (i32, i32)>);

fn app_key(app: &str) -> Option<String> {
    let app = app.trim().strip_suffix(".desktop").unwrap_or(app.trim());
    (!app.is_empty() && app.len() <= MAX_APP_ID_BYTES && !app.chars().any(char::is_control))
        .then(|| app.to_ascii_lowercase())
}

impl WindowSizes {
    pub fn get(&self, app: &str) -> Option<(i32, i32)> {
        self.0.get(&app_key(app)?).copied()
    }

    pub fn entries(&self) -> impl Iterator<Item = (&str, (i32, i32))> {
        self.0.iter().map(|(app, size)| (app.as_str(), *size))
    }

    pub fn insert(&mut self, app: &str, size: (i32, i32)) -> bool {
        let Some(key) = app_key(app) else {
            return false;
        };
        if !(1..=16_384).contains(&size.0)
            || !(1..=16_384).contains(&size.1)
            || (self.0.len() >= MAX_APPS && !self.0.contains_key(&key))
            || self.0.get(&key) == Some(&size)
        {
            return false;
        }
        self.0.insert(key, size);
        true
    }

    pub fn remember_resize(
        &mut self,
        app: &str,
        before: Rect,
        workspace: &Workspace,
        window: WindowId,
    ) -> bool {
        if workspace.layout_mode() != LayoutMode::Floating
            || workspace.floating_placement(window) != Some(FloatingPlacement::Normal)
            || workspace.is_fullscreen(window)
            || workspace.is_minimized(window) != Some(false)
        {
            return false;
        }
        let Some(after) = workspace.window_geometry(window) else {
            return false;
        };
        if (before.width, before.height) == (after.width, after.height) {
            return false;
        }
        self.insert(app, (after.width, after.height))
    }
}

/// Dimensions are logical pixels. Client constraints and the current work area
/// apply on every launch without changing the original remembered preference.
pub fn initial_rect(
    work: Rect,
    app: &str,
    saved: Option<(i32, i32)>,
    preferred: Option<(i32, i32)>,
    min: (i32, i32),
    max: (i32, i32),
) -> Rect {
    let key = app_key(app).unwrap_or_default();
    let browser = matches!(
        key.rsplit('.').next().unwrap_or_default(),
        "firefox"
            | "chromium"
            | "chrome"
            | "google-chrome"
            | "google-chrome-stable"
            | "brave"
            | "brave-browser"
            | "vivaldi"
            | "microsoft-edge"
    );
    let fallback = if browser {
        (
            (work.width.saturating_mul(4) / 5).min(1440),
            (work.height.saturating_mul(17) / 20).min(960),
        )
    } else {
        (DEFAULT_FLOATING_WIDTH, DEFAULT_FLOATING_HEIGHT)
    };
    let requested = saved
        .or(preferred.filter(|(w, h)| *w > 0 && *h > 0))
        .unwrap_or(fallback);
    let fit = |value: i32, min: i32, max: i32, available: i32| {
        let bounded = if max > 0 { value.min(max) } else { value };
        bounded.max(min).clamp(
            1,
            available.saturating_sub(DEFAULT_FLOATING_MARGIN * 2).max(1),
        )
    };
    let width = fit(requested.0, min.0, max.0, work.width);
    let height = fit(requested.1, min.1, max.1, work.height);
    Rect::new(
        work.x + (work.width - width) / 2,
        work.y + (work.height - height) / 2,
        width,
        height,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use outpost_core::WorkspaceId;

    #[test]
    fn browser_defaults_are_larger_and_saved_sizes_win() {
        let work = Rect::new(100, 40, 1920, 1024);
        let launch =
            |app, saved, preferred| initial_rect(work, app, saved, preferred, (0, 0), (0, 0));
        let browser = launch("org.mozilla.firefox", None, None);
        let terminal = launch("org.gnome.Ptyxis", None, None);
        assert!(browser.width > terminal.width && browser.height > terminal.height);
        let saved = launch("org.mozilla.firefox", Some((1100, 700)), Some((900, 500)));
        assert_eq!((saved.width, saved.height), (1100, 700));
        let preferred = launch("editor", None, Some((800, 650)));
        assert_eq!((preferred.width, preferred.height), (800, 650));
    }

    #[test]
    fn restored_dimensions_fit_changed_monitors_and_client_limits() {
        let work = Rect::new(-800, 100, 800, 600);
        let rect = initial_rect(
            work,
            "firefox",
            Some((1400, 900)),
            None,
            (200, 100),
            (700, 500),
        );
        assert_eq!((rect.width, rect.height), (700, 500));
        assert_eq!(rect.clamp_within(work), rect);
        let small = initial_rect(
            Rect::new(0, 0, 40, 30),
            "app",
            None,
            None,
            (900, 600),
            (0, 0),
        );
        assert!(small.width > 0 && small.width <= 40 && small.height > 0 && small.height <= 30);
    }

    #[test]
    fn only_deliberate_normal_resizes_replace_memory() {
        let window = WindowId(1);
        let before = Rect::new(50, 50, 900, 600);
        let resized = Rect::new(50, 50, 1000, 700);
        let mut workspace = Workspace::new(WorkspaceId(1), "Test", Rect::new(0, 0, 1920, 1080), 56);
        workspace.map_window(window, before).unwrap();
        let mut sizes = WindowSizes::default();
        assert!(!sizes.remember_resize("firefox", before, &workspace, window));
        workspace.set_floating_geometry(window, resized).unwrap();
        assert!(sizes.remember_resize("firefox", before, &workspace, window));
        for placement in [
            FloatingPlacement::Maximized,
            FloatingPlacement::LeftHalf,
            FloatingPlacement::TopRightQuarter,
        ] {
            workspace.set_floating_placement(window, placement).unwrap();
            assert!(!sizes.remember_resize("firefox", before, &workspace, window));
        }
        workspace
            .set_floating_placement(window, FloatingPlacement::Normal)
            .unwrap();
        workspace.set_fullscreen(window, true).unwrap();
        assert!(!sizes.remember_resize("firefox", before, &workspace, window));
        workspace.set_fullscreen(window, false).unwrap();
        workspace.set_minimized(window, true).unwrap();
        assert!(!sizes.remember_resize("firefox", before, &workspace, window));
        workspace.set_minimized(window, false).unwrap();
        workspace.set_layout_mode(LayoutMode::Tiled);
        assert!(!sizes.remember_resize("firefox", before, &workspace, window));
        assert_eq!(sizes.get("firefox"), Some((1000, 700)));
    }

    #[test]
    fn app_memory_is_bounded_and_rejects_invalid_inputs() {
        let mut sizes = WindowSizes::default();
        assert!(!sizes.insert("", (800, 600)));
        assert!(!sizes.insert("bad\nid", (800, 600)));
        assert!(!sizes.insert("app", (0, 600)));
        assert!(!sizes.insert("app", (800, i32::MAX)));
        for i in 0..MAX_APPS {
            assert!(sizes.insert(&format!("app{i}"), (800, 600)));
        }
        assert!(!sizes.insert("overflow", (800, 600)));
        assert!(sizes.insert("APP0.desktop", (900, 700)));
        assert_eq!(sizes.get("app0"), Some((900, 700)));
    }
}
