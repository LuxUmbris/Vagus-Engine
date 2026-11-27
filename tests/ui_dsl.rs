use vagus::{
    math::Vec2,
    ui::{dsl::UiDocument, UiRect},
};

const MARKUP: &str = "window root:\n  direction: column\n  width: fill\n  height: fill\n  panel toolbar:\n    height: 48\n    class: toolbar\n    text: {{project.name}}\n  row content:\n    grow: 1\n    panel sidebar:\n      width: 200\n      class: panel\n    panel canvas:\n      grow: 1\n      class: canvas\n    panel inspector:\n      width: 260\n      class: panel\n";

const STYLES: &str = ".toolbar { background: #1E1E24; }\n.panel { background: #1E1E24; }\n.canvas { background: #141417; }\n";

#[test]
fn retained_document_resolves_flex_layout_and_reactive_text() {
    let mut document = UiDocument::parse(MARKUP, STYLES).expect("valid UI document");
    document.set_data("project.name", "Vagus Engine");
    document.layout(800, 600);

    assert_eq!(
        document.bounds("toolbar"),
        Some(UiRect::new(Vec2 { x: 0.0, y: 0.0 }, 800, 48))
    );
    assert_eq!(
        document.bounds("sidebar"),
        Some(UiRect::new(Vec2 { x: 0.0, y: 48.0 }, 200, 552))
    );
    assert_eq!(
        document.bounds("canvas"),
        Some(UiRect::new(Vec2 { x: 200.0, y: 48.0 }, 340, 552))
    );
    assert_eq!(document.resolved_text("toolbar"), Some("Vagus Engine".into()));

    document.set_data("project.name", "New Project");
    assert_eq!(document.resolved_text("toolbar"), Some("New Project".into()));
}

#[test]
fn parser_reports_invalid_indentation_with_a_line_number() {
    let error = UiDocument::parse("window root:\n   panel child:\n", "")
        .expect_err("three-space indentation is invalid");

    assert!(error.to_string().contains("line 2"));
}
