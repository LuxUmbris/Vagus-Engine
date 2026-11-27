//! Retained file-backed UI documents with reactive text and flex-style layout.

use std::{
    collections::HashMap,
    fmt, fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use crate::api::{
    math::Vec2,
    render::{Renderer, RgbaColor, text},
};

use super::UiRect;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UiError(String);

impl fmt::Display for UiError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for UiError {}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Direction {
    Row,
    #[default]
    Column,
}

#[derive(Clone, Copy, Debug, Default)]
struct Style {
    background: Option<RgbaColor>,
    color: Option<RgbaColor>,
    padding: u32,
    gap: u32,
    radius: u32,
    font_size: u32,
}

#[derive(Clone, Debug)]
struct Node {
    kind: String,
    id: String,
    class: Option<String>,
    properties: HashMap<String, String>,
    children: Vec<Node>,
    bounds: UiRect,
}

impl Node {
    fn property<'a>(&'a self, name: &str, data: &'a HashMap<String, String>) -> Option<String> {
        self.properties
            .get(name)
            .map(|value| resolve_binding(value, data))
    }

    fn find(&self, id: &str) -> Option<&Self> {
        if self.id == id {
            return Some(self);
        }
        self.children.iter().find_map(|child| child.find(id))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct FileStamp {
    modified: Option<SystemTime>,
    length: u64,
}

impl FileStamp {
    fn read(path: &Path) -> Result<Self, UiError> {
        let metadata = fs::metadata(path).map_err(|error| {
            UiError(format!(
                "reading UI file metadata {}: {error}",
                path.display()
            ))
        })?;
        Ok(Self {
            modified: metadata.modified().ok(),
            length: metadata.len(),
        })
    }
}

#[derive(Clone, Debug)]
struct FileSources {
    markup: PathBuf,
    styles: PathBuf,
    markup_stamp: FileStamp,
    styles_stamp: FileStamp,
}

/// A parsed UI tree kept between frames. Data changes re-resolve bindings without reparsing.
#[derive(Clone, Debug)]
pub struct UiDocument {
    root: Node,
    styles: HashMap<String, Style>,
    data: HashMap<String, String>,
    sources: Option<FileSources>,
    viewport: (u32, u32),
    dirty_layout: bool,
}

impl UiDocument {
    /// Parses an indented `.vui` tree and a compact `.vust` stylesheet.
    pub fn parse(markup: &str, stylesheet: &str) -> Result<Self, UiError> {
        let root = parse_markup(markup)?;
        let styles = parse_styles(stylesheet)?;
        Ok(Self {
            root,
            styles,
            data: HashMap::new(),
            sources: None,
            viewport: (0, 0),
            dirty_layout: true,
        })
    }

    /// Loads a document and stylesheet from disk, retaining their paths for hot reload.
    pub fn load_files(
        markup: impl Into<PathBuf>,
        stylesheet: impl Into<PathBuf>,
    ) -> Result<Self, UiError> {
        let markup_path = markup.into();
        let style_path = stylesheet.into();
        let markup_text = fs::read_to_string(&markup_path)
            .map_err(|error| UiError(format!("reading {}: {error}", markup_path.display())))?;
        let style_text = fs::read_to_string(&style_path)
            .map_err(|error| UiError(format!("reading {}: {error}", style_path.display())))?;
        let mut document = Self::parse(&markup_text, &style_text)?;
        document.sources = Some(FileSources {
            markup_stamp: FileStamp::read(&markup_path)?,
            styles_stamp: FileStamp::read(&style_path)?,
            markup: markup_path,
            styles: style_path,
        });
        Ok(document)
    }

    /// Reloads changed source files, preserving bound data. Returns whether either file changed.
    pub fn reload_if_changed(&mut self) -> Result<bool, UiError> {
        let Some(sources) = self.sources.as_ref() else {
            return Ok(false);
        };
        let markup_stamp = FileStamp::read(&sources.markup)?;
        let styles_stamp = FileStamp::read(&sources.styles)?;
        if markup_stamp == sources.markup_stamp && styles_stamp == sources.styles_stamp {
            return Ok(false);
        }

        let markup = fs::read_to_string(&sources.markup)
            .map_err(|error| UiError(format!("reading {}: {error}", sources.markup.display())))?;
        let stylesheet = fs::read_to_string(&sources.styles)
            .map_err(|error| UiError(format!("reading {}: {error}", sources.styles.display())))?;
        let mut replacement = Self::parse(&markup, &stylesheet)?;
        replacement.data.clone_from(&self.data);
        replacement.viewport = self.viewport;
        replacement.sources = Some(FileSources {
            markup: sources.markup.clone(),
            styles: sources.styles.clone(),
            markup_stamp,
            styles_stamp,
        });
        *self = replacement;
        Ok(true)
    }

    /// Sets a reactive string value, such as `project.name`; equal values are ignored.
    pub fn set_data(&mut self, path: impl Into<String>, value: impl Into<String>) -> bool {
        let path = path.into();
        let value = value.into();
        if self.data.get(&path) == Some(&value) {
            return false;
        }
        self.data.insert(path, value);
        self.dirty_layout = true;
        true
    }

    /// Resolves layout against a framebuffer-sized viewport. Repeated identical calls are cheap.
    pub fn layout(&mut self, width: u32, height: u32) {
        if self.viewport == (width, height) && !self.dirty_layout {
            return;
        }
        self.viewport = (width, height);
        self.dirty_layout = false;
        let bounds = UiRect::new(Vec2 { x: 0.0, y: 0.0 }, width, height);
        let data = &self.data;
        layout_node(&mut self.root, bounds, &self.styles, data);
    }

    /// Returns a node's most recently resolved framebuffer bounds.
    pub fn bounds(&self, id: &str) -> Option<UiRect> {
        self.root.find(id).map(|node| node.bounds)
    }

    /// Returns a node's current text after resolving every `{{data.path}}` binding.
    pub fn resolved_text(&self, id: &str) -> Option<String> {
        self.root
            .find(id)
            .and_then(|node| node.properties.get("text"))
            .map(|value| resolve_bindings(value, &self.data))
    }

    /// Queues styled node backgrounds and text into the renderer's GPU primitive batch.
    pub fn draw(&self, renderer: &mut Renderer<'_>, font: &text::BitmapFont) -> Result<(), String> {
        draw_node(&self.root, &self.styles, &self.data, renderer, font)
    }
}

#[derive(Clone, Debug)]
struct SourceLine {
    number: usize,
    indent: usize,
    content: String,
}

fn parse_markup(source: &str) -> Result<Node, UiError> {
    let mut lines = Vec::new();
    for (index, raw) in source.lines().enumerate() {
        if raw.trim().is_empty() || raw.trim_start().starts_with('#') {
            continue;
        }
        if raw.contains('\t') {
            return Err(UiError(format!(
                "line {}: tabs are not valid indentation",
                index + 1
            )));
        }
        let indent = raw.len() - raw.trim_start().len();
        if indent % 2 != 0 {
            return Err(UiError(format!(
                "line {}: indentation must use two-space steps",
                index + 1
            )));
        }
        lines.push(SourceLine {
            number: index + 1,
            indent,
            content: raw.trim().to_owned(),
        });
    }
    if lines.is_empty() {
        return Err(UiError("line 1: UI document is empty".into()));
    }
    let mut cursor = 0;
    let root = parse_node(&lines, &mut cursor, 0)?;
    if cursor != lines.len() {
        return Err(UiError(format!(
            "line {}: unexpected top-level item",
            lines[cursor].number
        )));
    }
    if root.kind != "window" {
        return Err(UiError(format!(
            "line {}: root node must be `window`",
            lines[0].number
        )));
    }
    Ok(root)
}

fn parse_node(lines: &[SourceLine], cursor: &mut usize, indent: usize) -> Result<Node, UiError> {
    let line = lines
        .get(*cursor)
        .ok_or_else(|| UiError("unexpected end of UI document".into()))?;
    if line.indent != indent {
        return Err(UiError(format!(
            "line {}: unexpected indentation",
            line.number
        )));
    }
    let declaration = line.content.strip_suffix(':').ok_or_else(|| {
        UiError(format!(
            "line {}: expected a node declaration ending in `:`",
            line.number
        ))
    })?;
    let (kind, id) = declaration.split_once(' ').ok_or_else(|| {
        UiError(format!(
            "line {}: node declaration needs a type and id",
            line.number
        ))
    })?;
    if kind.is_empty() || id.trim().is_empty() {
        return Err(UiError(format!(
            "line {}: node type and id cannot be empty",
            line.number
        )));
    }
    let mut node = Node {
        kind: kind.to_owned(),
        id: id.trim().to_owned(),
        class: None,
        properties: HashMap::new(),
        children: Vec::new(),
        bounds: UiRect::new(crate::math::vec2!(0), 0, 0),
    };
    *cursor += 1;

    while let Some(child_line) = lines.get(*cursor) {
        if child_line.indent <= indent {
            break;
        }
        if child_line.indent != indent + 2 {
            return Err(UiError(format!(
                "line {}: indentation must increase by two spaces",
                child_line.number
            )));
        }
        if child_line.content.ends_with(':') {
            node.children.push(parse_node(lines, cursor, indent + 2)?);
            continue;
        }
        let (key, value) = child_line.content.split_once(':').ok_or_else(|| {
            UiError(format!(
                "line {}: expected `property: value`",
                child_line.number
            ))
        })?;
        let key = key.trim();
        if key.is_empty() || value.trim().is_empty() {
            return Err(UiError(format!(
                "line {}: property and value cannot be empty",
                child_line.number
            )));
        }
        let value = unquote(value.trim());
        if key == "class" {
            node.class = Some(value);
        } else if node.properties.insert(key.to_owned(), value).is_some() {
            return Err(UiError(format!(
                "line {}: duplicate property `{key}`",
                child_line.number
            )));
        }
        *cursor += 1;
    }
    Ok(node)
}

fn unquote(value: &str) -> String {
    if value.len() >= 2 {
        let first = value.as_bytes()[0];
        let last = value.as_bytes()[value.len() - 1];
        if (first == b'"' && last == b'"') || (first == b'\'' && last == b'\'') {
            return value[1..value.len() - 1].to_owned();
        }
    }
    value.to_owned()
}

fn parse_styles(source: &str) -> Result<HashMap<String, Style>, UiError> {
    let mut styles = HashMap::new();
    let mut pending = String::new();
    for raw in source.lines() {
        let line = raw.trim();
        if !line.is_empty() && !line.starts_with("//") {
            pending.push_str(line);
            pending.push(' ');
        }
    }
    let mut rest = pending.as_str();
    while let Some(open) = rest.find('{') {
        let selector = rest[..open].trim();
        let after_open = &rest[open + 1..];
        let close = after_open
            .find('}')
            .ok_or_else(|| UiError(format!("stylesheet selector `{selector}` is missing `}}`")))?;
        if selector.is_empty() {
            return Err(UiError("stylesheet selector cannot be empty".into()));
        }
        let key = selector.trim_start_matches('.').to_owned();
        let style = styles.entry(key).or_insert_with(Style::default);
        for declaration in after_open[..close]
            .split(';')
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let (property, value) = declaration
                .split_once(':')
                .ok_or_else(|| UiError(format!("invalid style declaration `{declaration}`")))?;
            apply_style(style, property.trim(), value.trim())?;
        }
        rest = &after_open[close + 1..];
    }
    if !rest.trim().is_empty() {
        return Err(UiError("stylesheet contains text outside a rule".into()));
    }
    Ok(styles)
}

fn apply_style(style: &mut Style, property: &str, value: &str) -> Result<(), UiError> {
    match property {
        "background" | "color" => {
            let color = parse_color(value)?;
            if property == "background" {
                style.background = Some(color);
            } else {
                style.color = Some(color);
            }
        }
        "padding" => style.padding = parse_number(value, property)?,
        "gap" => style.gap = parse_number(value, property)?,
        "radius" => style.radius = parse_number(value, property)?,
        "font-size" => style.font_size = parse_number(value, property)?.max(1),
        _ => return Err(UiError(format!("unsupported style property `{property}`"))),
    }
    Ok(())
}

fn parse_number(value: &str, property: &str) -> Result<u32, UiError> {
    value
        .trim_end_matches("px")
        .parse()
        .map_err(|_| UiError(format!("invalid numeric value `{value}` for `{property}`")))
}

fn parse_color(value: &str) -> Result<RgbaColor, UiError> {
    let hex = value
        .strip_prefix('#')
        .ok_or_else(|| UiError(format!("expected hex color, got `{value}`")))?;
    if hex.len() != 6 && hex.len() != 8 {
        return Err(UiError(format!(
            "hex color `{value}` must be #RRGGBB or #RRGGBBAA"
        )));
    }
    let mut channels = [255_u8; 4];
    for (index, channel) in hex.as_bytes().chunks_exact(2).enumerate() {
        let byte = std::str::from_utf8(channel)
            .ok()
            .and_then(|digits| u8::from_str_radix(digits, 16).ok())
            .ok_or_else(|| UiError(format!("invalid hex color `{value}`")))?;
        channels[index] = byte;
    }
    Ok(RgbaColor::rgba(
        channels[0],
        channels[1],
        channels[2],
        channels[3],
    ))
}

fn resolve_binding(value: &str, data: &HashMap<String, String>) -> String {
    if let Some(path) = value
        .strip_prefix("{{")
        .and_then(|value| value.strip_suffix("}}"))
    {
        return data.get(path.trim()).cloned().unwrap_or_default();
    }
    value.to_owned()
}

fn resolve_bindings(value: &str, data: &HashMap<String, String>) -> String {
    let mut resolved = String::new();
    let mut remainder = value;
    while let Some(start) = remainder.find("{{") {
        resolved.push_str(&remainder[..start]);
        let after_open = &remainder[start + 2..];
        let Some(end) = after_open.find("}}") else {
            resolved.push_str(&remainder[start..]);
            return resolved;
        };
        let path = after_open[..end].trim();
        if let Some(bound) = data.get(path) {
            resolved.push_str(bound);
        }
        remainder = &after_open[end + 2..];
    }
    resolved.push_str(remainder);
    resolved
}

fn resolve_style(node: &Node, styles: &HashMap<String, Style>) -> Style {
    let mut style = styles.get(&node.kind).copied().unwrap_or_default();
    if let Some(class) = &node.class {
        if let Some(class_style) = styles.get(class) {
            if class_style.background.is_some() {
                style.background = class_style.background;
            }
            if class_style.color.is_some() {
                style.color = class_style.color;
            }
            if class_style.padding != 0 {
                style.padding = class_style.padding;
            }
            if class_style.gap != 0 {
                style.gap = class_style.gap;
            }
            if class_style.radius != 0 {
                style.radius = class_style.radius;
            }
            if class_style.font_size != 0 {
                style.font_size = class_style.font_size;
            }
        }
    }
    style
}

fn layout_node(
    node: &mut Node,
    bounds: UiRect,
    styles: &HashMap<String, Style>,
    data: &HashMap<String, String>,
) {
    node.bounds = bounds;
    if node.children.is_empty() {
        return;
    }
    let style = resolve_style(node, styles);
    let inset = style.padding.saturating_mul(2);
    let content = UiRect::new(
        Vec2 {
            x: bounds.position.x + style.padding as f32,
            y: bounds.position.y + style.padding as f32,
        },
        bounds.width.saturating_sub(inset),
        bounds.height.saturating_sub(inset),
    );
    let direction = node.property("direction", data).map_or_else(
        || {
            if node.kind == "row" {
                Direction::Row
            } else {
                Direction::Column
            }
        },
        |value| {
            if value == "row" {
                Direction::Row
            } else {
                Direction::Column
            }
        },
    );
    let gap = node
        .property("gap", data)
        .and_then(|value| value.parse().ok())
        .unwrap_or(style.gap);
    let horizontal = direction == Direction::Row;
    let main_extent = if horizontal {
        content.width
    } else {
        content.height
    };
    let gaps = gap.saturating_mul(node.children.len().saturating_sub(1) as u32);
    let available = main_extent.saturating_sub(gaps);
    let fixed = node
        .children
        .iter()
        .map(|child| {
            child
                .property(if horizontal { "width" } else { "height" }, data)
                .and_then(|value| value.parse::<u32>().ok())
                .unwrap_or(0)
        })
        .fold(0_u32, u32::saturating_add);
    let total_grow = node
        .children
        .iter()
        .map(|child| {
            child
                .property("grow", data)
                .and_then(|value| value.parse::<u32>().ok())
                .unwrap_or(0)
        })
        .fold(0_u32, u32::saturating_add);
    let remaining = available.saturating_sub(fixed);
    let mut cursor = if horizontal {
        content.position.x
    } else {
        content.position.y
    };
    for child in &mut node.children {
        let main_key = if horizontal { "width" } else { "height" };
        let cross_key = if horizontal { "height" } else { "width" };
        let requested = child
            .property(main_key, data)
            .and_then(|value| value.parse::<u32>().ok());
        let grow = child
            .property("grow", data)
            .and_then(|value| value.parse::<u32>().ok())
            .unwrap_or(0);
        let main_size = requested.unwrap_or_else(|| {
            if total_grow == 0 {
                0
            } else {
                ((u64::from(remaining) * u64::from(grow)) / u64::from(total_grow)) as u32
            }
        });
        let cross_size = child
            .property(cross_key, data)
            .and_then(|value| value.parse::<u32>().ok())
            .unwrap_or(if horizontal {
                content.height
            } else {
                content.width
            });
        let child_bounds = if horizontal {
            UiRect::new(
                Vec2 {
                    x: cursor,
                    y: content.position.y,
                },
                main_size,
                cross_size.min(content.height),
            )
        } else {
            UiRect::new(
                Vec2 {
                    x: content.position.x,
                    y: cursor,
                },
                cross_size.min(content.width),
                main_size,
            )
        };
        layout_node(child, child_bounds, styles, data);
        cursor += main_size as f32 + gap as f32;
    }
}

fn draw_node(
    node: &Node,
    styles: &HashMap<String, Style>,
    data: &HashMap<String, String>,
    renderer: &mut Renderer<'_>,
    font: &text::BitmapFont,
) -> Result<(), String> {
    let style = resolve_style(node, styles);
    if let Some(background) = style.background {
        draw_rounded_rect(renderer, node.bounds, style.radius, background);
    }
    if let Some(content) = node.properties.get("text") {
        let color = style.color.unwrap_or(RgbaColor::rgba(235, 235, 242, 255));
        let font_size = if style.font_size == 0 {
            font.line_height().max(1)
        } else {
            style.font_size
        };
        let mut text_value = text::Text::new();
        text_value.push(
            resolve_bindings(content, data),
            text::TextStyle {
                color,
                scale: (font_size / font.line_height().max(1)).max(1),
                ..text::TextStyle::default()
            },
        );
        let bounds = node.bounds.inset(style.padding);
        renderer.draw_text(
            font,
            &text_value,
            text::TextBounds::new(bounds.position, bounds.width, bounds.height),
            text::Align::Left,
            text::VerticalAlign::Middle,
            0,
        )?;
    }
    for child in &node.children {
        draw_node(child, styles, data, renderer, font)?;
    }
    Ok(())
}

fn draw_rounded_rect(renderer: &mut Renderer<'_>, bounds: UiRect, radius: u32, color: RgbaColor) {
    let radius = radius.min(bounds.width / 2).min(bounds.height / 2);
    if radius == 0 {
        renderer.draw_rectangle_gpu_rgba(bounds.position, bounds.width, bounds.height, color);
        return;
    }
    let diameter = radius.saturating_mul(2);
    renderer.draw_rectangle_gpu_rgba(
        Vec2 {
            x: bounds.position.x + radius as f32,
            y: bounds.position.y,
        },
        bounds.width.saturating_sub(diameter),
        bounds.height,
        color,
    );
    renderer.draw_rectangle_gpu_rgba(
        Vec2 {
            x: bounds.position.x,
            y: bounds.position.y + radius as f32,
        },
        bounds.width,
        bounds.height.saturating_sub(diameter),
        color,
    );
    for center in [
        Vec2 {
            x: bounds.position.x + radius as f32,
            y: bounds.position.y + radius as f32,
        },
        Vec2 {
            x: bounds.position.x + bounds.width.saturating_sub(radius) as f32,
            y: bounds.position.y + radius as f32,
        },
        Vec2 {
            x: bounds.position.x + radius as f32,
            y: bounds.position.y + bounds.height.saturating_sub(radius) as f32,
        },
        Vec2 {
            x: bounds.position.x + bounds.width.saturating_sub(radius) as f32,
            y: bounds.position.y + bounds.height.saturating_sub(radius) as f32,
        },
    ] {
        renderer.draw_circle_gpu_rgba(center, radius, color);
    }
}
