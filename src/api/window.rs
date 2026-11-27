//! Copyright © 2026 Vagus Engine Contributors
//! The authors of this file (the "Software") are not reliable
//! for any damages caused by the Software.
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
//! NEITHER EXPRESS OR IMPLIED. EVERY COPY OF THE SOFTWARE MUST
//! CONTAIN THIS TEXT. ANY MODIFICATIONS OF ANY KIND OF THE
//! SOFTWARE MUST BE EXPLICITLY STATED.
//!
//! For further information, see:
//! github.com/LuxUmbris/Vagus-Engine/LICENSE.
//!
//! Authors: Vincent Noll

use crate::essential::window::InputState;
use nucleus::WindowHandle;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

static NEXT_WINDOW_ID: AtomicU32 = AtomicU32::new(1);

/// OS application identity used when a window is created without an override.
pub const DEFAULT_APPLICATION_ID: &str = "vagus";

fn resolve_application_id(application_id: Option<&str>) -> Result<&str, String> {
    let application_id = application_id.unwrap_or(DEFAULT_APPLICATION_ID);
    if application_id.is_empty() || application_id.contains('\0') {
        return Err("application ID must be non-empty and must not contain NUL".into());
    }
    Ok(application_id)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
/// Requested native window properties. Window-state flags represent requests, not confirmed state.
pub struct WindowCfg {
    pub fullscreen: bool,
    pub resizable: bool,
    pub borderless: bool,
    pub focused: bool,
    pub visible: bool,
    pub minimized: bool,
    pub maximized: bool,
    pub should_close: bool,
}

impl Default for WindowCfg {
    fn default() -> Self {
        Self {
            fullscreen: false,
            resizable: true,
            borderless: false,
            focused: false,
            visible: true,
            minimized: false,
            maximized: false,
            should_close: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct WindowId(u32);

impl WindowId {
    pub fn get(self) -> u32 {
        self.0
    }
}

pub struct Window {
    pub title: String,
    pub(crate) backend: WindowHandle,
    pub size: (u32, u32),
    pub position: (i32, i32),
    pub framebuffer_size: (u32, u32),
    pub scale_factor: f32,
    pub cfg: WindowCfg,
    pub id: WindowId,
    pub cursor_position: (f64, f64),
    pub cursor_inside: bool,
    pub input: InputState,
    configured: bool,
    pending_events: Vec<super::event::Event>,
}

impl Window {
    /// Creates a window using [`DEFAULT_APPLICATION_ID`].
    pub fn create_window(title: &str, width: u32, height: u32) -> Result<Self, String> {
        Self::create_window_with_optional_app_id(title, width, height, None)
    }

    /// Creates a window with a caller-defined OS application identity.
    /// On Windows, the identity is process-wide and must match for every window.
    pub fn create_window_with_app_id(
        title: &str,
        width: u32,
        height: u32,
        application_id: &str,
    ) -> Result<Self, String> {
        Self::create_window_with_optional_app_id(title, width, height, Some(application_id))
    }

    fn create_window_with_optional_app_id(
        title: &str,
        width: u32,
        height: u32,
        application_id: Option<&str>,
    ) -> Result<Self, String> {
        if width == 0 || height == 0 {
            return Err("window dimensions must be positive".into());
        }
        let application_id = resolve_application_id(application_id)?;
        let backend = WindowHandle::create(title, width, height, application_id)?;
        Ok(Self {
            title: title.to_owned(),
            backend,
            size: (width, height),
            position: (0, 0),
            framebuffer_size: (width, height),
            scale_factor: 1.0,
            cfg: WindowCfg::default(),
            id: WindowId(NEXT_WINDOW_ID.fetch_add(1, Ordering::Relaxed)),
            cursor_position: (0.0, 0.0),
            cursor_inside: false,
            input: InputState::default(),
            configured: false,
            pending_events: Vec::new(),
        })
    }

    /// Applies native settings, returning an error for unsupported requests.
    pub fn apply_cfg(&mut self, cfg: WindowCfg) -> Result<(), String> {
        if cfg.minimized && cfg.maximized {
            return Err("a window cannot be minimized and maximized simultaneously".into());
        }
        self.backend
            .apply_settings(cfg.fullscreen, cfg.resizable, cfg.borderless)?;
        let state_changed =
            cfg.minimized != self.cfg.minimized || cfg.maximized != self.cfg.maximized;
        if state_changed {
            self.backend
                .set_window_state(self.cfg.minimized, cfg.minimized, cfg.maximized)?;
        }
        if state_changed && !cfg.visible {
            self.set_visible(false)?;
        }
        if cfg.visible != self.cfg.visible {
            self.set_visible(cfg.visible)?;
        }
        if cfg.focused && !self.cfg.focused {
            self.request_focus()?;
        }
        self.cfg = cfg;
        Ok(())
    }

    /// Applies `cfg` and waits up to five seconds for a native resize/configure event.
    /// Already-configured windows wait only when geometry-related settings change.
    /// Events received while waiting are returned by the next call to `poll_events`.
    pub fn wait_until_configured(&mut self, cfg: WindowCfg) -> Result<(), String> {
        let waits_for_reconfigure = cfg.fullscreen != self.cfg.fullscreen
            || cfg.resizable != self.cfg.resizable
            || cfg.borderless != self.cfg.borderless
            || cfg.minimized != self.cfg.minimized
            || cfg.maximized != self.cfg.maximized;
        if !waits_for_reconfigure && self.configured {
            return self.apply_cfg(cfg);
        }
        let mut deferred_events = Vec::new();

        if waits_for_reconfigure {
            loop {
                match self.poll_events() {
                    Ok(events) if events.is_empty() => break,
                    Ok(events) => deferred_events.extend(events),
                    Err(error) => {
                        self.pending_events.extend(deferred_events);
                        return Err(error);
                    }
                }
            }
        }

        if let Err(error) = self.apply_cfg(cfg) {
            self.pending_events.extend(deferred_events);
            return Err(error);
        }

        let result = wait_for_native_configure(Duration::from_secs(5), || {
            let events = self.poll_events()?;
            let configured = events
                .iter()
                .any(|event| matches!(event, super::event::Event::Resized { .. }));
            deferred_events.extend(events);
            Ok(configured)
        });
        self.pending_events.extend(deferred_events);
        result
    }

    /// Requests minimization through the native backend.
    pub fn minimize(&mut self) -> Result<(), String> {
        let mut cfg = self.cfg;
        cfg.minimized = true;
        cfg.maximized = false;
        self.apply_cfg(cfg)
    }

    /// Requests maximization through the native backend.
    pub fn maximize(&mut self) -> Result<(), String> {
        let mut cfg = self.cfg;
        cfg.minimized = false;
        cfg.maximized = true;
        self.apply_cfg(cfg)
    }

    /// Requests restoration to a normal window state.
    pub fn restore(&mut self) -> Result<(), String> {
        let mut cfg = self.cfg;
        cfg.minimized = false;
        cfg.maximized = false;
        self.apply_cfg(cfg)
    }

    /// Returns the stable identifier assigned to this API window.
    pub fn id(&self) -> WindowId {
        self.id
    }

    /// Returns false after a close event or an explicit close request.
    pub fn is_open(&self) -> bool {
        !self.cfg.should_close
    }

    /// Marks the window as ready to close; the owner should stop rendering and drop it.
    pub fn request_close(&mut self) {
        self.cfg.should_close = true;
    }

    /// Returns whether this window uses native Wayland, whose key events carry evdev codes.
    pub fn is_wayland(&self) -> bool {
        self.backend.is_wayland()
    }

    pub fn input_state(&self) -> &InputState {
        &self.input
    }

    pub fn input_state_mut(&mut self) -> &mut InputState {
        &mut self.input
    }

    /// Changes the native window title.
    pub fn set_title(&mut self, title: &str) -> Result<(), String> {
        if title.contains('\0') {
            return Err("window title contains NUL".into());
        }
        self.backend.set_title(title)?;
        self.title.clear();
        self.title.push_str(title);
        Ok(())
    }

    /// Updates the surrounding UTF-8 text used by Wayland input methods.
    /// Cursor and anchor are byte offsets into `text` and must be character boundaries.
    pub fn set_text_input_surrounding_text(
        &mut self,
        text: &str,
        cursor_byte_offset: usize,
        anchor_byte_offset: usize,
    ) -> Result<(), String> {
        self.backend
            .set_surrounding_text(text, cursor_byte_offset, anchor_byte_offset)
    }

    /// Requests a native resize; cached dimensions update when the backend reports it.
    pub fn set_size(&mut self, width: u32, height: u32) -> Result<(), String> {
        if width == 0 || height == 0 {
            return Err("window dimensions must be positive".into());
        }
        self.backend.set_size(width, height)
    }

    /// Requests a screen position.
    pub fn set_position(&mut self, x: i32, y: i32) -> Result<(), String> {
        self.backend.set_position(x, y)
    }

    /// Shows or hides the window.
    pub fn set_visible(&mut self, visible: bool) -> Result<(), String> {
        self.backend.set_visible(visible)?;
        self.cfg.visible = visible;
        Ok(())
    }

    /// Requests keyboard focus; the operating system or compositor may deny it.
    pub fn request_focus(&mut self) -> Result<(), String> {
        self.backend.request_focus()
    }

    pub fn poll_events(&mut self) -> Result<Vec<super::event::Event>, String> {
        self.input.begin_frame();
        let native_events = self.backend.poll_events()?;
        let mut events = std::mem::take(&mut self.pending_events);
        events.extend(native_events.into_iter().map(super::event::from_native));
        for event in &events {
            self.input.apply(event);
            match event {
                super::event::Event::CloseRequested => self.cfg.should_close = true,
                super::event::Event::Resized { width, height } => {
                    self.size = (*width, *height);
                    self.framebuffer_size = (*width, *height);
                    self.configured = true;
                }
                super::event::Event::WindowMoved { x, y } => self.position = (*x, *y),
                super::event::Event::FocusChanged { focused } => self.cfg.focused = *focused,
                super::event::Event::PointerMoved { x, y } => {
                    self.cursor_position = (*x as f64, *y as f64);
                }
                super::event::Event::PointerEntered => self.cursor_inside = true,
                super::event::Event::PointerLeft => self.cursor_inside = false,
                _ => {}
            }
        }
        Ok(events)
    }
}

fn wait_for_native_configure<F>(timeout: Duration, mut poll: F) -> Result<(), String>
where
    F: FnMut() -> Result<bool, String>,
{
    let deadline = Instant::now() + timeout;
    loop {
        if poll()? {
            return Ok(());
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("timed out waiting for window configuration".into());
        }
        std::thread::sleep(Duration::from_millis(10).min(remaining));
    }
}

#[cfg(test)]
mod tests {
    use super::{resolve_application_id, wait_for_native_configure};
    use std::time::Duration;

    #[test]
    fn application_id_defaults_to_vagus() {
        assert_eq!(resolve_application_id(None).unwrap(), "vagus");
    }

    #[test]
    fn application_id_preserves_custom_value() {
        assert_eq!(
            resolve_application_id(Some("org.example.product")).unwrap(),
            "org.example.product"
        );
    }

    #[test]
    fn configure_wait_returns_when_native_resize_arrives() {
        let mut polls = 0;
        wait_for_native_configure(Duration::from_secs(1), || {
            polls += 1;
            Ok(polls == 2)
        })
        .unwrap();
        assert_eq!(polls, 2);
    }

    #[test]
    fn configure_wait_times_out_without_native_resize() {
        let result = wait_for_native_configure(Duration::ZERO, || Ok(false));
        assert_eq!(
            result.unwrap_err(),
            "timed out waiting for window configuration"
        );
    }
}
