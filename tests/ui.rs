use vagus::{
    event::{Event, InputState, MouseButton},
    math::Vec2,
    render::{
        RgbaColor,
        text::{Align, TextStyle, VerticalAlign},
    },
    ui::{Button, Checkbox, Dropdown, Label, Menu, Panel, ProgressBar, Slider, TextInput, UiRect},
};

fn pointer_input(x: i32, y: i32, pressed: bool) -> InputState {
    let mut input = InputState::default();
    input.apply(&Event::PointerEntered);
    input.apply(&Event::PointerMoved { x, y });
    if pressed {
        input.apply(&Event::Mouse {
            button: MouseButton::Left,
            pressed: true,
        });
    }
    input
}

#[test]
fn button_tracks_hover_press_and_click_edges() {
    let mut button = Button::new(UiRect::new(Vec2 { x: 10.0, y: 20.0 }, 80, 32), "Launch");

    assert!(!button.update(&pointer_input(0, 0, false)));
    assert!(!button.is_hovered());

    let input = pointer_input(30, 30, true);
    assert!(button.update(&input));
    assert!(button.is_hovered());
    assert!(button.is_pressed());

    let mut held = InputState::default();
    held.apply(&Event::PointerEntered);
    held.apply(&Event::PointerMoved { x: 30, y: 30 });
    held.apply(&Event::Mouse {
        button: MouseButton::Left,
        pressed: true,
    });
    held.begin_frame();
    held.apply(&Event::PointerMoved { x: 31, y: 30 });
    assert!(!button.update(&held));
    assert!(button.is_pressed());
}

#[test]
fn disabled_buttons_never_hover_or_click_and_bounds_are_replaceable() {
    let mut button = Button::new(UiRect::new(Vec2 { x: 10.0, y: 20.0 }, 80, 32), "Disabled");
    button.set_enabled(false);
    assert!(!button.update(&pointer_input(30, 30, true)));
    assert!(!button.is_hovered());

    button.set_enabled(true);
    button.set_bounds(UiRect::new(Vec2 { x: 100.0, y: 100.0 }, 40, 24));
    assert!(!button.update(&pointer_input(30, 30, true)));
    assert!(button.update(&pointer_input(120, 110, true)));
}

#[test]
fn panel_padding_produces_inset_content_bounds() {
    let mut panel = Panel::new(UiRect::new(Vec2 { x: 5.0, y: 7.0 }, 100, 80));
    panel.set_padding(12);
    assert_eq!(
        panel.content_bounds(),
        UiRect::new(Vec2 { x: 17.0, y: 19.0 }, 76, 56)
    );
    panel.set_padding(60);
    assert_eq!(panel.content_bounds().width, 0);
    assert_eq!(panel.content_bounds().height, 0);
}

#[test]
fn label_preserves_text_style_and_alignment() {
    let mut label = Label::new(UiRect::new(Vec2 { x: 0.0, y: 0.0 }, 64, 16), "Status");
    let style = TextStyle {
        color: RgbaColor::rgba(20, 40, 60, 255),
        bold: true,
        ..TextStyle::default()
    };
    label.set_style(style);
    label.set_alignment(Align::Right, VerticalAlign::Bottom);
    assert_eq!(label.text(), "Status");
    assert_eq!(label.style(), style);
    assert_eq!(label.alignment(), (Align::Right, VerticalAlign::Bottom));
}

#[test]
fn dropdown_opens_and_selects_an_option() {
    let mut dropdown = Dropdown::new(
        UiRect::new(Vec2 { x: 10.0, y: 20.0 }, 100, 20),
        ["Low", "Medium", "High"],
    );
    dropdown.set_option_height(14);
    assert_eq!(dropdown.selected_index(), Some(0));
    assert!(dropdown.update(&pointer_input(20, 25, true)).is_none());
    assert!(dropdown.is_open());

    assert_eq!(dropdown.update(&pointer_input(20, 75, true)), Some(2));
    assert_eq!(dropdown.selected(), Some("High"));
    assert!(!dropdown.is_open());
}

#[test]
fn menu_returns_the_activated_item_and_closes() {
    let mut menu = Menu::new(
        UiRect::new(Vec2 { x: 10.0, y: 10.0 }, 90, 24),
        "File",
        ["New", "Open", "Quit"],
    );
    assert_eq!(menu.update(&pointer_input(25, 18, true)), None);
    assert!(menu.is_open());
    assert_eq!(menu.update(&pointer_input(25, 94, true)), Some(2));
    assert!(!menu.is_open());
}

#[test]
fn dropdown_can_open_upward() {
    let mut dropdown = Dropdown::new(
        UiRect::new(Vec2 { x: 10.0, y: 100.0 }, 80, 20),
        ["First", "Last"],
    );
    dropdown.set_option_height(16);
    dropdown.set_popup_direction(vagus::ui::PopupDirection::Up);
    dropdown.update(&pointer_input(15, 105, true));
    assert_eq!(dropdown.update(&pointer_input(15, 75, true)), Some(1));
    assert_eq!(dropdown.selected(), Some("Last"));
}

#[test]
fn checkbox_toggles_once_per_press() {
    let mut checkbox = Checkbox::new(
        UiRect::new(Vec2 { x: 10.0, y: 10.0 }, 20, 20),
        "Music",
        false,
    );
    assert!(checkbox.update(&pointer_input(15, 15, true)));
    assert!(checkbox.is_checked());

    let mut held = pointer_input(15, 15, true);
    held.begin_frame();
    assert!(!checkbox.update(&held));
    assert!(checkbox.is_checked());
}

#[test]
fn slider_clamps_dragged_value_to_its_range() {
    let mut slider = Slider::new(
        UiRect::new(Vec2 { x: 10.0, y: 10.0 }, 100, 12),
        0.0,
        10.0,
        5.0,
    );
    assert!(slider.update(&pointer_input(20, 16, true)));
    assert!(slider.value() < 2.0);

    let mut drag = pointer_input(20, 16, true);
    drag.begin_frame();
    drag.apply(&Event::PointerMoved { x: 120, y: 16 });
    assert!(slider.update(&drag));
    assert_eq!(slider.value(), 10.0);
}

#[test]
fn text_input_applies_ordered_unicode_edits_at_its_cursor() {
    let mut field = TextInput::new(UiRect::new(Vec2 { x: 10.0, y: 10.0 }, 160, 24));
    let mut input = pointer_input(20, 20, true);
    field.update(&mut input);
    assert!(field.is_focused());

    input.begin_frame();
    input.apply(&Event::TextInput {
        codepoint: 'a' as u32,
    });
    input.apply(&Event::TextInput {
        codepoint: 'é' as u32,
    });
    assert!(field.update(&mut input));
    assert_eq!(field.value(), "aé");

    input.begin_frame();
    input.apply(&Event::TextDeleteSurrounding {
        before_bytes: 2,
        after_bytes: 0,
    });
    assert!(field.update(&mut input));
    assert_eq!(field.value(), "a");
}

#[test]
fn progress_bar_values_are_clamped_and_non_finite_values_are_ignored() {
    let mut progress = ProgressBar::new(
        UiRect::new(Vec2 { x: 0.0, y: 0.0 }, 100, 8),
        0.0,
        100.0,
        40.0,
    );
    assert_eq!(progress.value(), 40.0);
    assert!(progress.set_value(150.0));
    assert_eq!(progress.value(), 100.0);
    assert!(!progress.set_value(f32::NAN));
    assert_eq!(progress.value(), 100.0);
}
