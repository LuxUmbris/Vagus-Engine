use vagus::math::Vec2;
use vagus::render::{
    Color, Renderer, RgbaColor,
    text::{Align, BitmapFont, Glyph, Text, TextBounds, TextStyle, VerticalAlign},
};

// Reference the public layout and the original per-coverage rectangle submission.
fn draw_reference(
    renderer: &mut Renderer<'_>,
    font: &BitmapFont,
    text: &Text,
    bounds: TextBounds,
    h: Align,
    v: VerticalAlign,
    spacing: u32,
) {
    for placed in text.layout(font, bounds, h, v, spacing).glyphs {
        let TextStyle {
            color: RgbaColor(r, g, b, a),
            scale,
            bold,
            fat,
        } = placed.style;
        let scale = scale.max(1);
        for (index, &coverage) in placed.glyph.coverage.iter().enumerate() {
            if coverage == 0 {
                continue;
            }
            let column = index as u32 % placed.glyph.width;
            let row = index as u32 / placed.glyph.width;
            renderer.draw_rectangle_gpu_rgba(
                Vec2 {
                    x: placed.position.x + column.saturating_mul(scale) as f32,
                    y: placed.position.y + row.saturating_mul(scale) as f32,
                },
                scale.saturating_add(u32::from(bold).saturating_add(fat)),
                scale.saturating_add(fat),
                RgbaColor::rgba(
                    r,
                    g,
                    b,
                    ((u16::from(a) * u16::from(coverage) + 127) / 255) as u8,
                ),
            );
        }
    }
}

#[test]
fn repeated_bitmap_text_draw_matches_ordered_rectangle_readback() {
    let mut font = BitmapFont::new(3, 2);
    font.insert_glyph(
        'A',
        Glyph::new(3, 2, 2, vec![255, 80, 0, 1, 160, 255]).unwrap(),
    );
    font.insert_glyph('β', Glyph::new(3, 1, 1, vec![128, 1, 255]).unwrap());
    let mut text = Text::new();
    text.push(
        "Aβ?\tA\n",
        TextStyle {
            color: RgbaColor::rgba(251, 14, 58, 151),
            scale: 2,
            bold: true,
            fat: 1,
        },
    );
    text.push(
        "βAA",
        TextStyle {
            color: RgbaColor::rgba(27, 227, 192, 97),
            scale: 0,
            bold: true,
            fat: 2,
        },
    );
    let mut renderer = Renderer::new_offscreen(64, 40).unwrap();
    let clear = Color::rgb(13, 31, 49);
    let origin = Vec2 { x: 3.5, y: 2.49 };
    let bounds = TextBounds::new(origin, 49, 31);
    let h = Align::Center;
    let v = VerticalAlign::Middle;
    let spacing = 2;
    let mut compare = |font: &BitmapFont, text: &Text, bounds, h, v, spacing| {
        let mut frame = |reference| {
            renderer.clear(clear);
            for rgba in [[83, 35, 221, 167], [247, 198, 36, 109]] {
                renderer.draw_rectangle_gpu_rgba(
                    Vec2 { x: 10.0, y: 8.0 },
                    30,
                    19,
                    RgbaColor::rgba(rgba[0], rgba[1], rgba[2], rgba[3]),
                );
                if reference {
                    draw_reference(&mut renderer, font, text, bounds, h, v, spacing);
                } else {
                    renderer
                        .draw_text(font, text, bounds, h, v, spacing)
                        .unwrap();
                }
            }
            renderer.present_gpu_readback(clear).unwrap()
        };
        let expected = frame(true);
        assert_eq!(frame(false), expected);
        assert_eq!(frame(false), expected);
        expected
    };

    let original = compare(&font, &text, bounds, h, v, spacing);
    // Same text and run styles; a cloned font can initially share the cached revision.
    let cloned = font.clone();
    assert_eq!(
        compare(&cloned, &text.clone(), bounds, h, v, spacing),
        original
    );
    font.insert_glyph('A', Glyph::new(1, 1, 4, vec![255]).unwrap());
    assert_ne!(compare(&font, &text, bounds, h, v, spacing), original);
    assert_eq!(compare(&cloned, &text, bounds, h, v, spacing), original);

    assert_ne!(
        compare(
            &cloned,
            &text,
            TextBounds::new(Vec2 { x: 3.49, ..origin }, 49, 31),
            h,
            v,
            spacing
        ),
        original
    );
    assert_ne!(
        compare(
            &cloned,
            &text,
            TextBounds::new(origin, 53, 35),
            h,
            v,
            spacing
        ),
        original
    );
    assert_ne!(
        compare(&cloned, &text, bounds, Align::Right, v, spacing),
        original
    );
    assert_ne!(
        compare(&cloned, &text, bounds, h, VerticalAlign::Bottom, spacing),
        original
    );
    assert_ne!(compare(&cloned, &text, bounds, h, v, spacing + 3), original);
    text.runs[0].style.color = RgbaColor::rgba(251, 14, 58, 0);
    assert_ne!(compare(&cloned, &text, bounds, h, v, spacing), original);
    text.runs[0].text.clear();
    assert_ne!(compare(&cloned, &text, bounds, h, v, spacing), original);
}

#[test]
fn custom_bitmap_text_layout_applies_alignment_and_per_run_formatting() {
    let mut font = BitmapFont::new(3, 2);
    font.insert_glyph('A', Glyph::new(2, 2, 3, vec![255, 0, 0, 255]).unwrap());
    let mut text = Text::new();
    text.push(
        "A",
        TextStyle {
            color: RgbaColor::rgba(20, 40, 60, 255),
            scale: 1,
            bold: true,
            fat: 1,
        },
    );

    let layout = text.layout(
        &font,
        TextBounds::new(Vec2 { x: 10.0, y: 20.0 }, 9, 8),
        Align::Center,
        VerticalAlign::Middle,
        0,
    );

    assert_eq!(layout.width, 5);
    assert_eq!(layout.height, 4);
    assert_eq!(layout.glyphs.len(), 1);
    assert_eq!(layout.glyphs[0].position, Vec2 { x: 12.0, y: 22.0 });
    assert_eq!(
        layout.glyphs[0].style.color,
        RgbaColor::rgba(20, 40, 60, 255)
    );
    assert!(layout.glyphs[0].style.bold);
    assert_eq!(layout.glyphs[0].style.fat, 1);
}

#[test]
fn text_layout_centers_multiline_scaled_runs_independently() {
    let mut font = BitmapFont::new(3, 2);
    font.insert_glyph('A', Glyph::new(2, 2, 3, vec![255; 4]).unwrap());
    let mut text = Text::new();
    text.push(
        "A\nA",
        TextStyle {
            scale: 2,
            ..TextStyle::default()
        },
    );

    let layout = text.layout(
        &font,
        TextBounds::new(Vec2 { x: 20.0, y: 10.0 }, 12, 10),
        Align::Center,
        VerticalAlign::Middle,
        1,
    );

    assert_eq!(layout.width, 6);
    assert_eq!(layout.height, 13);
    assert_eq!(layout.glyphs[0].position, Vec2 { x: 23.0, y: 10.0 });
    assert_eq!(layout.glyphs[1].position, Vec2 { x: 23.0, y: 17.0 });
}
