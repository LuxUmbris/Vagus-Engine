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

pub mod dsl;

use crate::api::{
    event::{InputState, MouseButton},
    math::Vec2,
    physics::hitbox::{Hitbox, Hitbox2D},
    render::{Renderer, RgbaColor, text},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiRect {
    pub position: Vec2,
    pub width: u32,
    pub height: u32,
}

impl UiRect {
    pub const fn new(position: Vec2, width: u32, height: u32) -> Self {
        Self {
            position,
            width,
            height,
        }
    }

    fn hitbox(self) -> Hitbox2D {
        let left = self.position.x;
        let top = self.position.y;
        let right = left + self.width as f32;
        let bottom = top + self.height as f32;
        Hitbox2D::rectangular(
            Vec2 { x: left, y: top },
            Vec2 { x: right, y: top },
            Vec2 {
                x: right,
                y: bottom,
            },
            Vec2 { x: left, y: bottom },
        )
    }

    pub fn inset(self, padding: u32) -> Self {
        let inset = padding.saturating_mul(2);
        Self::new(
            Vec2 {
                x: self.position.x + padding as f32,
                y: self.position.y + padding as f32,
            },
            self.width.saturating_sub(inset),
            self.height.saturating_sub(inset),
        )
    }

    pub fn contains(self, point: Vec2) -> bool {
        if self.width == 0
            || self.height == 0
            || !self.position.x.is_finite()
            || !self.position.y.is_finite()
            || !point.x.is_finite()
            || !point.y.is_finite()
        {
            return false;
        }
        let right = self.position.x + self.width as f32;
        let bottom = self.position.y + self.height as f32;
        point.x >= self.position.x
            && point.x < right
            && point.y >= self.position.y
            && point.y < bottom
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ButtonStyle {
    pub background: RgbaColor,
    pub hovered_background: RgbaColor,
    pub pressed_background: RgbaColor,
    pub disabled_background: RgbaColor,
    pub foreground: RgbaColor,
    pub disabled_foreground: RgbaColor,
    pub padding: u32,
    pub text_scale: u32,
    pub bold: bool,
    pub fat: u32,
}

impl Default for ButtonStyle {
    fn default() -> Self {
        Self {
            background: RgbaColor::rgba(55, 65, 81, 255),
            hovered_background: RgbaColor::rgba(75, 85, 99, 255),
            pressed_background: RgbaColor::rgba(31, 41, 55, 255),
            disabled_background: RgbaColor::rgba(55, 65, 81, 128),
            foreground: RgbaColor::rgba(255, 255, 255, 255),
            disabled_foreground: RgbaColor::rgba(156, 163, 175, 255),
            padding: 8,
            text_scale: 1,
            bold: false,
            fat: 0,
        }
    }
}

/// An interactive rectangular button with a bitmap-font label.
pub struct Button {
    bounds: UiRect,
    hitbox: Hitbox2D,
    label: String,
    style: ButtonStyle,
    enabled: bool,
    hovered: bool,
    pressed: bool,
}

impl Button {
    pub fn new(bounds: UiRect, label: impl Into<String>) -> Self {
        Self {
            bounds,
            hitbox: bounds.hitbox(),
            label: label.into(),
            style: ButtonStyle::default(),
            enabled: true,
            hovered: false,
            pressed: false,
        }
    }

    pub fn bounds(&self) -> UiRect {
        self.bounds
    }

    pub fn set_bounds(&mut self, bounds: UiRect) {
        self.bounds = bounds;
        self.hitbox = bounds.hitbox();
        self.hovered = false;
        self.pressed = false;
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn set_label(&mut self, label: impl Into<String>) {
        self.label = label.into();
    }

    pub fn style(&self) -> ButtonStyle {
        self.style
    }

    pub fn set_style(&mut self, style: ButtonStyle) {
        self.style = style;
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.hovered = false;
            self.pressed = false;
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn is_hovered(&self) -> bool {
        self.hovered
    }

    pub fn is_pressed(&self) -> bool {
        self.pressed
    }

    /// Refreshes pointer state and returns true once when left is pressed over the button.
    pub fn update(&mut self, input: &InputState) -> bool {
        let (x, y) = input.pointer_position();
        let pointer = Hitbox2D::circle(
            0.0,
            Vec2 {
                x: x as f32,
                y: y as f32,
            },
        );
        self.hovered = self.enabled
            && input.pointer_inside()
            && self.bounds.width > 0
            && self.bounds.height > 0
            && self.bounds.position.x.is_finite()
            && self.bounds.position.y.is_finite()
            && self.hitbox.intersects(&pointer);
        self.pressed = self.hovered && input.is_mouse_button_down(MouseButton::Left);
        self.hovered && input.was_mouse_button_pressed(MouseButton::Left)
    }

    pub fn draw(&self, renderer: &mut Renderer<'_>, font: &text::BitmapFont) -> Result<(), String> {
        draw_button_face(
            renderer,
            font,
            self.bounds,
            &self.label,
            self.style,
            self.enabled,
            self.pressed,
            self.hovered,
        )
    }
}

fn clicked(bounds: UiRect, input: &InputState) -> bool {
    let (x, y) = input.pointer_position();
    input.pointer_inside()
        && input.was_mouse_button_pressed(MouseButton::Left)
        && bounds.contains(Vec2 {
            x: x as f32,
            y: y as f32,
        })
}

fn draw_text(
    renderer: &mut Renderer<'_>,
    font: &text::BitmapFont,
    value: &str,
    bounds: UiRect,
    style: text::TextStyle,
    horizontal: text::Align,
    vertical: text::VerticalAlign,
) -> Result<(), String> {
    let mut value_text = text::Text::new();
    value_text.push(value, style);
    renderer.draw_text(
        font,
        &value_text,
        text::TextBounds::new(bounds.position, bounds.width, bounds.height),
        horizontal,
        vertical,
        0,
    )
}

/// Background and edge styling for a panel/container.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PanelStyle {
    pub background: RgbaColor,
    pub border: RgbaColor,
    pub border_width: u32,
}

impl Default for PanelStyle {
    fn default() -> Self {
        Self {
            background: RgbaColor::rgba(24, 28, 36, 255),
            border: RgbaColor::rgba(75, 85, 99, 255),
            border_width: 1,
        }
    }
}

/// A drawable padded box suitable for grouping other controls.
pub struct Panel {
    bounds: UiRect,
    padding: u32,
    style: PanelStyle,
}

impl Panel {
    pub fn new(bounds: UiRect) -> Self {
        Self {
            bounds,
            padding: 0,
            style: PanelStyle::default(),
        }
    }

    pub fn bounds(&self) -> UiRect {
        self.bounds
    }

    pub fn set_bounds(&mut self, bounds: UiRect) {
        self.bounds = bounds;
    }

    pub fn content_bounds(&self) -> UiRect {
        self.bounds.inset(self.padding)
    }

    pub fn set_padding(&mut self, padding: u32) {
        self.padding = padding;
    }

    pub fn padding(&self) -> u32 {
        self.padding
    }

    pub fn style(&self) -> PanelStyle {
        self.style
    }

    pub fn set_style(&mut self, style: PanelStyle) {
        self.style = style;
    }

    pub fn draw(&self, renderer: &mut Renderer<'_>) {
        renderer.draw_rectangle_gpu_rgba(
            self.bounds.position,
            self.bounds.width,
            self.bounds.height,
            self.style.background,
        );
        let edge = self
            .style
            .border_width
            .min(self.bounds.width)
            .min(self.bounds.height);
        if edge == 0 {
            return;
        }
        renderer.draw_rectangle_gpu_rgba(
            self.bounds.position,
            self.bounds.width,
            edge,
            self.style.border,
        );
        renderer.draw_rectangle_gpu_rgba(
            Vec2 {
                x: self.bounds.position.x,
                y: self.bounds.position.y + self.bounds.height.saturating_sub(edge) as f32,
            },
            self.bounds.width,
            edge,
            self.style.border,
        );
        renderer.draw_rectangle_gpu_rgba(
            self.bounds.position,
            edge,
            self.bounds.height,
            self.style.border,
        );
        renderer.draw_rectangle_gpu_rgba(
            Vec2 {
                x: self.bounds.position.x + self.bounds.width.saturating_sub(edge) as f32,
                y: self.bounds.position.y,
            },
            edge,
            self.bounds.height,
            self.style.border,
        );
    }
}

/// Compatibility alias for a panel used as a UI box.
pub type UiBox = Panel;

/// Read-only text control with configurable style and alignment.
pub struct Label {
    bounds: UiRect,
    value: String,
    style: text::TextStyle,
    horizontal: text::Align,
    vertical: text::VerticalAlign,
}

impl Label {
    pub fn new(bounds: UiRect, value: impl Into<String>) -> Self {
        Self {
            bounds,
            value: value.into(),
            style: text::TextStyle::default(),
            horizontal: text::Align::Left,
            vertical: text::VerticalAlign::Middle,
        }
    }

    pub fn text(&self) -> &str {
        &self.value
    }

    pub fn set_text(&mut self, value: impl Into<String>) {
        self.value = value.into();
    }

    pub fn bounds(&self) -> UiRect {
        self.bounds
    }

    pub fn set_bounds(&mut self, bounds: UiRect) {
        self.bounds = bounds;
    }

    pub fn style(&self) -> text::TextStyle {
        self.style
    }

    pub fn set_style(&mut self, style: text::TextStyle) {
        self.style = style;
    }

    pub fn alignment(&self) -> (text::Align, text::VerticalAlign) {
        (self.horizontal, self.vertical)
    }

    pub fn set_alignment(&mut self, horizontal: text::Align, vertical: text::VerticalAlign) {
        self.horizontal = horizontal;
        self.vertical = vertical;
    }

    pub fn draw(&self, renderer: &mut Renderer<'_>, font: &text::BitmapFont) -> Result<(), String> {
        draw_text(
            renderer,
            font,
            &self.value,
            self.bounds,
            self.style,
            self.horizontal,
            self.vertical,
        )
    }
}

/// Direction in which a drop-down or popup menu is displayed.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PopupDirection {
    #[default]
    Down,
    Up,
}

fn popup_row(bounds: UiRect, row_height: u32, index: usize, direction: PopupDirection) -> UiRect {
    let distance = (index as f32 + 1.0) * row_height as f32;
    let y = match direction {
        PopupDirection::Down => {
            bounds.position.y + bounds.height as f32 + index as f32 * row_height as f32
        }
        PopupDirection::Up => bounds.position.y - distance,
    };
    UiRect::new(
        Vec2 {
            x: bounds.position.x,
            y,
        },
        bounds.width,
        row_height,
    )
}

/// Drop-down selector with a clickable popup list.
pub struct Dropdown {
    bounds: UiRect,
    options: Vec<String>,
    selected: Option<usize>,
    option_height: u32,
    direction: PopupDirection,
    open: bool,
    enabled: bool,
    style: ButtonStyle,
}

impl Dropdown {
    pub fn new<I, S>(bounds: UiRect, options: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let options: Vec<String> = options.into_iter().map(Into::into).collect();
        let selected = (!options.is_empty()).then_some(0);
        Self {
            bounds,
            options,
            selected,
            option_height: bounds.height.max(1),
            direction: PopupDirection::Down,
            open: false,
            enabled: true,
            style: ButtonStyle::default(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn bounds(&self) -> UiRect {
        self.bounds
    }

    pub fn set_bounds(&mut self, bounds: UiRect) {
        self.bounds = bounds;
    }

    pub fn options(&self) -> &[String] {
        &self.options
    }

    pub fn set_options<I, S>(&mut self, options: I)
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.options = options.into_iter().map(Into::into).collect();
        self.selected = self
            .selected
            .filter(|&index| index < self.options.len())
            .or_else(|| (!self.options.is_empty()).then_some(0));
        if self.options.is_empty() {
            self.open = false;
        }
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.selected
    }

    pub fn selected(&self) -> Option<&str> {
        self.selected
            .and_then(|index| self.options.get(index).map(String::as_str))
    }

    pub fn set_selected(&mut self, index: usize) -> bool {
        if index >= self.options.len() {
            return false;
        }
        self.selected = Some(index);
        true
    }

    pub fn set_option_height(&mut self, height: u32) {
        self.option_height = height.max(1);
    }

    pub fn set_popup_direction(&mut self, direction: PopupDirection) {
        self.direction = direction;
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.open = false;
        }
    }

    pub fn set_style(&mut self, style: ButtonStyle) {
        self.style = style;
    }

    pub fn update(&mut self, input: &InputState) -> Option<usize> {
        if !self.enabled {
            self.open = false;
            return None;
        }
        if clicked(self.bounds, input) {
            self.open = !self.open && !self.options.is_empty();
            return None;
        }
        if !self.open || !input.was_mouse_button_pressed(MouseButton::Left) {
            return None;
        }
        for index in 0..self.options.len() {
            if clicked(
                popup_row(self.bounds, self.option_height, index, self.direction),
                input,
            ) {
                self.selected = Some(index);
                self.open = false;
                return Some(index);
            }
        }
        self.open = false;
        None
    }

    pub fn draw(&self, renderer: &mut Renderer<'_>, font: &text::BitmapFont) -> Result<(), String> {
        draw_button_face(
            renderer,
            font,
            self.bounds,
            self.selected().unwrap_or(""),
            self.style,
            self.enabled,
            false,
            false,
        )?;
        if self.open {
            for (index, option) in self.options.iter().enumerate() {
                let row = popup_row(self.bounds, self.option_height, index, self.direction);
                let color = if Some(index) == self.selected {
                    self.style.pressed_background
                } else {
                    self.style.background
                };
                renderer.draw_rectangle_gpu_rgba(row.position, row.width, row.height, color);
                draw_text(
                    renderer,
                    font,
                    option,
                    row.inset(self.style.padding),
                    button_text_style(self.style, self.enabled),
                    text::Align::Left,
                    text::VerticalAlign::Middle,
                )?;
            }
        }
        Ok(())
    }
}

/// A titled popup menu. `update` returns the index of an activated item.
pub struct Menu {
    bounds: UiRect,
    title: String,
    items: Vec<String>,
    item_height: u32,
    direction: PopupDirection,
    open: bool,
    enabled: bool,
    style: ButtonStyle,
}

impl Menu {
    pub fn new<I, S>(bounds: UiRect, title: impl Into<String>, items: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            bounds,
            title: title.into(),
            items: items.into_iter().map(Into::into).collect(),
            item_height: bounds.height.max(1),
            direction: PopupDirection::Down,
            open: false,
            enabled: true,
            style: ButtonStyle::default(),
        }
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn bounds(&self) -> UiRect {
        self.bounds
    }

    pub fn set_bounds(&mut self, bounds: UiRect) {
        self.bounds = bounds;
    }

    pub fn items(&self) -> &[String] {
        &self.items
    }

    pub fn set_items<I, S>(&mut self, items: I)
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.items = items.into_iter().map(Into::into).collect();
        if self.items.is_empty() {
            self.open = false;
        }
    }

    pub fn set_title(&mut self, title: impl Into<String>) {
        self.title = title.into();
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn set_item_height(&mut self, height: u32) {
        self.item_height = height.max(1);
    }

    pub fn set_popup_direction(&mut self, direction: PopupDirection) {
        self.direction = direction;
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.open = false;
        }
    }

    pub fn set_style(&mut self, style: ButtonStyle) {
        self.style = style;
    }

    pub fn update(&mut self, input: &InputState) -> Option<usize> {
        if !self.enabled {
            self.open = false;
            return None;
        }
        if clicked(self.bounds, input) {
            self.open = !self.open && !self.items.is_empty();
            return None;
        }
        if !self.open || !input.was_mouse_button_pressed(MouseButton::Left) {
            return None;
        }
        for index in 0..self.items.len() {
            if clicked(
                popup_row(self.bounds, self.item_height, index, self.direction),
                input,
            ) {
                self.open = false;
                return Some(index);
            }
        }
        self.open = false;
        None
    }

    pub fn draw(&self, renderer: &mut Renderer<'_>, font: &text::BitmapFont) -> Result<(), String> {
        draw_button_face(
            renderer,
            font,
            self.bounds,
            &self.title,
            self.style,
            self.enabled,
            self.open,
            false,
        )?;
        if self.open {
            for (index, item) in self.items.iter().enumerate() {
                let row = popup_row(self.bounds, self.item_height, index, self.direction);
                renderer.draw_rectangle_gpu_rgba(
                    row.position,
                    row.width,
                    row.height,
                    self.style.background,
                );
                draw_text(
                    renderer,
                    font,
                    item,
                    row.inset(self.style.padding),
                    button_text_style(self.style, self.enabled),
                    text::Align::Left,
                    text::VerticalAlign::Middle,
                )?;
            }
        }
        Ok(())
    }
}

fn button_text_style(style: ButtonStyle, enabled: bool) -> text::TextStyle {
    text::TextStyle {
        color: if enabled {
            style.foreground
        } else {
            style.disabled_foreground
        },
        scale: style.text_scale.max(1),
        bold: style.bold,
        fat: style.fat,
    }
}

fn draw_button_face(
    renderer: &mut Renderer<'_>,
    font: &text::BitmapFont,
    bounds: UiRect,
    label: &str,
    style: ButtonStyle,
    enabled: bool,
    active: bool,
    hovered: bool,
) -> Result<(), String> {
    let background = if !enabled {
        style.disabled_background
    } else if active {
        style.pressed_background
    } else if hovered {
        style.hovered_background
    } else {
        style.background
    };
    renderer.draw_rectangle_gpu_rgba(bounds.position, bounds.width, bounds.height, background);
    draw_text(
        renderer,
        font,
        label,
        bounds.inset(style.padding),
        button_text_style(style, enabled),
        text::Align::Left,
        text::VerticalAlign::Middle,
    )
}

/// A toggling check box; the label is included in the hit area.
pub struct Checkbox {
    bounds: UiRect,
    label: String,
    checked: bool,
    enabled: bool,
    style: ButtonStyle,
}

impl Checkbox {
    pub fn new(bounds: UiRect, label: impl Into<String>, checked: bool) -> Self {
        Self {
            bounds,
            label: label.into(),
            checked,
            enabled: true,
            style: ButtonStyle::default(),
        }
    }

    pub fn is_checked(&self) -> bool {
        self.checked
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn set_label(&mut self, label: impl Into<String>) {
        self.label = label.into();
    }

    pub fn set_style(&mut self, style: ButtonStyle) {
        self.style = style;
    }

    pub fn set_checked(&mut self, checked: bool) {
        self.checked = checked;
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn update(&mut self, input: &InputState) -> bool {
        if self.enabled && clicked(self.bounds, input) {
            self.checked = !self.checked;
            true
        } else {
            false
        }
    }

    pub fn draw(&self, renderer: &mut Renderer<'_>, font: &text::BitmapFont) -> Result<(), String> {
        let side = self.bounds.height.min(self.bounds.width);
        let background = if self.enabled {
            self.style.background
        } else {
            self.style.disabled_background
        };
        renderer.draw_rectangle_gpu_rgba(self.bounds.position, side, side, background);
        if self.checked && side > 6 {
            renderer.draw_rectangle_gpu_rgba(
                Vec2 {
                    x: self.bounds.position.x + 3.0,
                    y: self.bounds.position.y + 3.0,
                },
                side - 6,
                side - 6,
                self.style.foreground,
            );
        }
        let label_bounds = UiRect::new(
            Vec2 {
                x: self.bounds.position.x + side as f32 + self.style.padding as f32,
                y: self.bounds.position.y,
            },
            self.bounds
                .width
                .saturating_sub(side)
                .saturating_sub(self.style.padding),
            self.bounds.height,
        );
        draw_text(
            renderer,
            font,
            &self.label,
            label_bounds,
            button_text_style(self.style, self.enabled),
            text::Align::Left,
            text::VerticalAlign::Middle,
        )
    }
}

/// Horizontal value slider. Dragging clamps the value to the configured finite range.
pub struct Slider {
    bounds: UiRect,
    min: f32,
    max: f32,
    value: f32,
    dragging: bool,
    enabled: bool,
    track: RgbaColor,
    knob: RgbaColor,
}

impl Slider {
    pub fn new(bounds: UiRect, min: f32, max: f32, value: f32) -> Self {
        let (min, max) = if min.is_finite() && max.is_finite() && min < max {
            (min, max)
        } else {
            (0.0, 1.0)
        };
        Self {
            bounds,
            min,
            max,
            value: if value.is_finite() {
                value.clamp(min, max)
            } else {
                min
            },
            dragging: false,
            enabled: true,
            track: RgbaColor::rgba(75, 85, 99, 255),
            knob: RgbaColor::rgba(96, 165, 250, 255),
        }
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn set_value(&mut self, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        let next = value.clamp(self.min, self.max);
        let changed = next != self.value;
        self.value = next;
        changed
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.dragging = false;
        }
    }

    pub fn update(&mut self, input: &InputState) -> bool {
        if !self.enabled {
            self.dragging = false;
            return false;
        }
        if input.was_mouse_button_pressed(MouseButton::Left) && clicked(self.bounds, input) {
            self.dragging = true;
        }
        if self.dragging
            && (input.is_mouse_button_down(MouseButton::Left)
                || input.was_mouse_button_released(MouseButton::Left))
        {
            let (x, _) = input.pointer_position();
            let width = self.bounds.width.max(1) as f32;
            let t = ((x as f32 - self.bounds.position.x) / width).clamp(0.0, 1.0);
            let changed = self.set_value(self.min + (self.max - self.min) * t);
            if input.was_mouse_button_released(MouseButton::Left) {
                self.dragging = false;
            }
            return changed;
        }
        if !input.is_mouse_button_down(MouseButton::Left) {
            self.dragging = false;
        }
        false
    }

    pub fn draw(&self, renderer: &mut Renderer<'_>) {
        let track_height = self.bounds.height.min(4);
        let center_y = self.bounds.position.y + self.bounds.height as f32 / 2.0;
        renderer.draw_rectangle_gpu_rgba(
            Vec2 {
                x: self.bounds.position.x,
                y: center_y - track_height as f32 / 2.0,
            },
            self.bounds.width,
            track_height,
            self.track,
        );
        let ratio = (self.value - self.min) / (self.max - self.min);
        let knob_x = self.bounds.position.x + ratio * self.bounds.width.saturating_sub(1) as f32;
        let knob_size = self.bounds.height.min(12);
        renderer.draw_rectangle_gpu_rgba(
            Vec2 {
                x: knob_x - knob_size as f32 / 2.0,
                y: center_y - knob_size as f32 / 2.0,
            },
            knob_size,
            knob_size,
            self.knob,
        );
    }
}

/// Editable single-line field that consumes ordered text/IME edits while focused.
pub struct TextInput {
    bounds: UiRect,
    value: String,
    cursor: usize,
    placeholder: String,
    preedit: Option<String>,
    focused: bool,
    enabled: bool,
    background: RgbaColor,
    border: RgbaColor,
    focus_border: RgbaColor,
    text_style: text::TextStyle,
}

impl TextInput {
    pub fn new(bounds: UiRect) -> Self {
        Self {
            bounds,
            value: String::new(),
            cursor: 0,
            placeholder: String::new(),
            preedit: None,
            focused: false,
            enabled: true,
            background: RgbaColor::rgba(24, 28, 36, 255),
            border: RgbaColor::rgba(75, 85, 99, 255),
            focus_border: RgbaColor::rgba(96, 165, 250, 255),
            text_style: text::TextStyle::default(),
        }
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    pub fn set_value(&mut self, value: impl Into<String>) {
        self.value = value.into();
        self.cursor = self.value.len();
    }

    pub fn cursor_byte_offset(&self) -> usize {
        self.cursor
    }

    pub fn set_cursor_byte_offset(&mut self, offset: usize) -> bool {
        if offset > self.value.len() || !self.value.is_char_boundary(offset) {
            return false;
        }
        self.cursor = offset;
        true
    }

    pub fn set_placeholder(&mut self, placeholder: impl Into<String>) {
        self.placeholder = placeholder.into();
    }

    pub fn is_focused(&self) -> bool {
        self.focused
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.focused = false;
            self.preedit = None;
        }
    }

    pub fn update(&mut self, input: &mut InputState) -> bool {
        if input.was_mouse_button_pressed(MouseButton::Left) {
            self.focused = self.enabled && clicked(self.bounds, input);
            if !self.focused {
                self.preedit = None;
            }
        }
        if !self.focused {
            return false;
        }

        self.preedit = input.text_preedit().map(|preedit| preedit.text.clone());
        let mut changed = false;
        for edit in input.take_text_edits() {
            if edit.apply_to(&mut self.value, &mut self.cursor).is_ok() {
                changed = true;
            }
        }
        changed
    }

    pub fn draw(&self, renderer: &mut Renderer<'_>, font: &text::BitmapFont) -> Result<(), String> {
        renderer.draw_rectangle_gpu_rgba(
            self.bounds.position,
            self.bounds.width,
            self.bounds.height,
            self.background,
        );
        let edge_color = if self.focused {
            self.focus_border
        } else {
            self.border
        };
        let edge = 1.min(self.bounds.width).min(self.bounds.height);
        if edge > 0 {
            renderer.draw_rectangle_gpu_rgba(
                self.bounds.position,
                self.bounds.width,
                edge,
                edge_color,
            );
            renderer.draw_rectangle_gpu_rgba(
                Vec2 {
                    x: self.bounds.position.x,
                    y: self.bounds.position.y + self.bounds.height.saturating_sub(edge) as f32,
                },
                self.bounds.width,
                edge,
                edge_color,
            );
        }

        let mut display = self.value.clone();
        if let Some(preedit) = &self.preedit {
            display.insert_str(self.cursor, preedit);
        }
        if display.is_empty() {
            display.clone_from(&self.placeholder);
        }
        let style = if self.value.is_empty() && self.preedit.is_none() {
            text::TextStyle {
                color: RgbaColor::rgba(156, 163, 175, 255),
                ..self.text_style
            }
        } else {
            self.text_style
        };
        draw_text(
            renderer,
            font,
            &display,
            self.bounds.inset(6),
            style,
            text::Align::Left,
            text::VerticalAlign::Middle,
        )
    }
}

/// Non-interactive filled bar for progress and meter displays.
pub struct ProgressBar {
    bounds: UiRect,
    min: f32,
    max: f32,
    value: f32,
    background: RgbaColor,
    foreground: RgbaColor,
}

impl ProgressBar {
    pub fn new(bounds: UiRect, min: f32, max: f32, value: f32) -> Self {
        let (min, max) = if min.is_finite() && max.is_finite() && min < max {
            (min, max)
        } else {
            (0.0, 1.0)
        };
        Self {
            bounds,
            min,
            max,
            value: if value.is_finite() {
                value.clamp(min, max)
            } else {
                min
            },
            background: RgbaColor::rgba(55, 65, 81, 255),
            foreground: RgbaColor::rgba(96, 165, 250, 255),
        }
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn set_value(&mut self, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        let value = value.clamp(self.min, self.max);
        let changed = value != self.value;
        self.value = value;
        changed
    }

    pub fn draw(&self, renderer: &mut Renderer<'_>) {
        renderer.draw_rectangle_gpu_rgba(
            self.bounds.position,
            self.bounds.width,
            self.bounds.height,
            self.background,
        );
        let ratio = (self.value - self.min) / (self.max - self.min);
        let width = (self.bounds.width as f32 * ratio).round() as u32;
        renderer.draw_rectangle_gpu_rgba(
            self.bounds.position,
            width.min(self.bounds.width),
            self.bounds.height,
            self.foreground,
        );
    }
}
