use std::{
    io,
    time::{Duration, Instant},
};

use vagus::{
    event::{Event, MouseButton},
    input::{
        ActionBindings, ActionChange, ActionInput, Binding, GamepadButton, KeyCode, KeyboardBackend,
    },
    math::{Vec2, vec2},
    physics::{PhysicsObject2D, hitbox::Hitbox2D},
    render::{
        Color, NamedColor, Renderer, RgbaColor,
        text::{Align, BitmapFont, Glyph, Text, TextBounds, TextStyle, VerticalAlign},
    },
    scene::{
        PointerGrabConfig2D,
        default::{GameObject2D, GameScene2D},
    },
    window::{Window, WindowCfg},
};

const WINDOW_WIDTH: u32 = 960;
const WINDOW_HEIGHT: u32 = 640;
const DEFAULT_GRAVITY: f32 = 900.0;
const GRAVITY_STEP: f32 = 100.0;
const DEFAULT_AIR_DAMPING: f32 = 1.0;
const AIR_DAMPING_STEP: f32 = 0.1;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut bindings = DemoScene::default_bindings()?;
    let mut args = std::env::args_os().skip(1);
    let mut report_fps = false;
    while let Some(arg) = args.next() {
        if arg == "--fps" {
            report_fps = true;
        } else if arg == "--bindings" || arg == "--write-bindings" {
            let path = args.next().ok_or("expected a bindings file path")?;
            if arg == "--write-bindings" {
                bindings.save(path)?;
                return Ok(());
            }
            bindings.overlay(ActionBindings::load(path)?);
        } else {
            return Err(format!("unknown argument: {}", arg.to_string_lossy()).into());
        }
    }
    let mut window =
        Window::create_window("Vagus Physics Playground", WINDOW_WIDTH, WINDOW_HEIGHT)?;
    window.wait_until_configured(WindowCfg {
        fullscreen: true,
        resizable: true,
        ..WindowCfg::default()
    })?;
    let mut playground = DemoScene::new(window.size.0, window.size.1)?;
    playground.keyboard = KeyboardBackend::for_window(&window);
    playground.input = ActionInput::new(bindings);
    #[cfg(feature = "gamepad")]
    let mut gamepads = vagus::input::Gamepads::new()
        .map_err(|err| eprintln!("Controller input unavailable: {err}"))
        .ok();
    let mut renderer = Renderer::new_with_immediate_present(&mut window, true)?;
    println!(
        "Default controls: left mouse drag, G/H gravity, A/D air damping, R reset, Space pause."
    );

    let mut previous_frame = Instant::now();
    let mut fps_hud = FpsHud::new(previous_frame)?;
    let mut timings = [Duration::ZERO; 4];
    while renderer.window_mut().is_open() {
        let start = Instant::now();
        let frame_seconds = (start - previous_frame).as_secs_f32();
        previous_frame = start;

        playground.input.begin_frame();
        for event in renderer.window_mut().poll_events()? {
            playground.handle_event(event, frame_seconds)?;
        }
        #[cfg(feature = "gamepad")]
        if let Some(gamepads) = &mut gamepads {
            for event in gamepads.poll() {
                let changes = playground.input.handle_gamepad(event);
                playground.apply_actions(changes)?;
            }
        }
        if !renderer.window_mut().is_open() {
            break;
        }
        let updating = Instant::now();
        playground.update_physics(frame_seconds.min(1.0 / 30.0))?;
        let drawing = Instant::now();
        renderer.clear(NamedColor::Black);
        playground.draw(&mut renderer);
        fps_hud.draw(&mut renderer)?;
        let presenting = Instant::now();
        renderer.present()?;

        let end = Instant::now();
        if report_fps {
            for (total, duration) in timings.iter_mut().zip([
                updating - start,
                drawing - updating,
                presenting - drawing,
                end - presenting,
            ]) {
                *total += duration;
            }
        }
        if let Some((fps, frames)) = fps_hud.record_frame(end)
            && report_fps
        {
            let [events, physics, draw, present] =
                timings.map(|duration| duration.as_secs_f64() * 1_000.0 / f64::from(frames));
            let frame = events + physics + draw + present;
            println!(
                "demo_fps={fps:.1} frame_ms={frame:.2} events_ms={events:.2} physics_ms={physics:.3} draw_ms={draw:.3} present_ms={present:.2}"
            );
            timings.fill(Duration::ZERO);
        }
    }
    Ok(())
}

struct FpsHud {
    font: BitmapFont,
    text: Text,
    sample_start: Instant,
    frames: u32,
}

impl FpsHud {
    const TEXT_BOUNDS: TextBounds = TextBounds::new(Vec2 { x: 18.0, y: 12.0 }, 128, 22);

    fn new(now: Instant) -> Result<Self, String> {
        // Five 3-bit rows per glyph; the engine handles layout and drawing.
        let mut font = BitmapFont::new(5, 3);
        for (character, rows) in [
            ('F', [7, 4, 6, 4, 4]),
            ('P', [7, 5, 7, 4, 4]),
            ('S', [7, 4, 7, 1, 7]),
            (':', [0, 2, 0, 2, 0]),
            ('-', [0, 0, 7, 0, 0]),
            ('.', [0, 0, 0, 0, 2]),
            ('0', [7, 5, 5, 5, 7]),
            ('1', [2, 6, 2, 2, 7]),
            ('2', [7, 1, 7, 4, 7]),
            ('3', [7, 1, 7, 1, 7]),
            ('4', [5, 5, 7, 1, 1]),
            ('5', [7, 4, 7, 1, 7]),
            ('6', [7, 4, 7, 5, 7]),
            ('7', [7, 1, 1, 1, 1]),
            ('8', [7, 5, 7, 5, 7]),
            ('9', [7, 5, 7, 1, 7]),
        ] {
            let coverage = rows
                .into_iter()
                .flat_map(|row| [4, 2, 1].map(|bit| if row & bit != 0 { 255 } else { 0 }))
                .collect();
            font.insert_glyph(character, Glyph::new(3, 5, 4, coverage)?);
        }
        let mut text = Text::new();
        text.push(
            "FPS: --",
            TextStyle {
                scale: 2,
                ..TextStyle::default()
            },
        );
        Ok(Self {
            font,
            text,
            sample_start: now,
            frames: 0,
        })
    }

    fn record_frame(&mut self, now: Instant) -> Option<(f64, u32)> {
        self.frames += 1;
        let elapsed = now - self.sample_start;
        if elapsed < Duration::from_secs(1) {
            return None;
        }
        let frames = std::mem::take(&mut self.frames);
        self.sample_start = now;
        let fps = f64::from(frames) / elapsed.as_secs_f64();
        self.text.runs[0].text = format!("FPS: {fps:.1}");
        Some((fps, frames))
    }

    fn draw(&self, renderer: &mut Renderer<'_>) -> Result<(), String> {
        renderer.draw_rectangle_gpu_rgba(
            vec2!(12.0, 12.0),
            140,
            Self::TEXT_BOUNDS.height,
            RgbaColor::rgba(22, 27, 34, 255),
        );
        renderer.draw_text(
            &self.font,
            &self.text,
            Self::TEXT_BOUNDS,
            Align::Left,
            VerticalAlign::Middle,
            0,
        )
    }
}

struct DemoScene {
    scene: GameScene2D,
    input: ActionInput,
    keyboard: KeyboardBackend,
    paused: bool,
    gravity: f32,
    air_damping: f32,
    colors: Vec<Color>,
}

impl DemoScene {
    fn default_bindings() -> io::Result<ActionBindings> {
        let mut bindings = ActionBindings::default();
        for (action, key) in [
            ("gravity_down", KeyCode::G),
            ("gravity_up", KeyCode::H),
            ("damping_down", KeyCode::A),
            ("damping_up", KeyCode::D),
            ("reset", KeyCode::R),
            ("pause", KeyCode::Space),
        ] {
            bindings.set(action, vec![Binding::Key(key)])?;
        }
        bindings.set(
            "grab",
            vec![
                Binding::mouse(MouseButton::Left),
                Binding::GamepadButton(GamepadButton::RightShoulder),
            ],
        )?;
        Ok(bindings)
    }

    fn new(width: u32, height: u32) -> io::Result<Self> {
        Self::with_extra_bodies(width, height, 20)
    }

    fn with_extra_bodies(width: u32, height: u32, extras: usize) -> io::Result<Self> {
        let width = width as f32;
        let height = height as f32;
        let mut bodies = vec![
            (
                Hitbox2D::rectangular_at(
                    vec2!(-width * 0.48, -14.0),
                    vec2!(width * 0.48, -14.0),
                    vec2!(width * 0.48, 14.0),
                    vec2!(-width * 0.48, 14.0),
                    vec2!(width * 0.5, height - 40.0),
                ),
                0.0,
                vec2!(0.0, 0.0),
            ),
            (
                Hitbox2D::triangular_at(
                    vec2!(-38.0, 30.0),
                    vec2!(0.0, -40.0),
                    vec2!(38.0, 30.0),
                    vec2!(width * 0.26, 120.0),
                ),
                1.0,
                vec2!(35.0, 0.0),
            ),
            (
                Hitbox2D::rectangular_at(
                    vec2!(0.0, -42.0),
                    vec2!(42.0, 0.0),
                    vec2!(0.0, 42.0),
                    vec2!(-42.0, 0.0),
                    vec2!(width * 0.5, 100.0),
                ),
                10.0,
                vec2!(-20.0, 0.0),
            ),
            (
                Hitbox2D::triangular_at(
                    vec2!(-44.0, 34.0),
                    vec2!(0.0, -46.0),
                    vec2!(44.0, 34.0),
                    vec2!(width * 0.74, 145.0),
                ),
                2.0,
                vec2!(-15.0, 0.0),
            ),
            (
                Hitbox2D::rectangular_at(
                    vec2!(-35.0, -35.0),
                    vec2!(35.0, -35.0),
                    vec2!(35.0, 35.0),
                    vec2!(-35.0, 35.0),
                    vec2!(width * 0.38, 250.0),
                ),
                1.2,
                vec2!(12.0, 0.0),
            ),
            (
                Hitbox2D::circle(26.0, vec2!(width * 0.88, 60.0)),
                1.0,
                vec2!(0.0, 0.0),
            ),
        ];

        for i in 0..extras {
            let column = i % 5;
            let row = i / 5;

            let x = width * 0.15 + column as f32 * 75.0;
            let y = 35.0 + row as f32 * 65.0;

            let position = vec2!(x, y);

            let hitbox = match i % 4 {
                0 => Hitbox2D::circle(14.0 + (i % 3) as f32 * 4.0, position),
                1 => Hitbox2D::rectangular_at(
                    vec2!(-20.0, -20.0),
                    vec2!(20.0, -20.0),
                    vec2!(20.0, 20.0),
                    vec2!(-20.0, 20.0),
                    position,
                ),
                2 => Hitbox2D::triangular_at(
                    vec2!(-22.0, 18.0),
                    vec2!(0.0, -24.0),
                    vec2!(22.0, 18.0),
                    position,
                ),
                _ => Hitbox2D::rectangular_at(
                    vec2!(0.0, -24.0),
                    vec2!(24.0, 0.0),
                    vec2!(0.0, 24.0),
                    vec2!(-24.0, 0.0),
                    position,
                ),
            };

            let velocity = vec2!(
                ((i * 17 % 41) as f32 - 20.0) * 2.0,
                ((i * 13 % 31) as f32 - 15.0) * 2.0
            );

            let mass = 0.8 + (i % 5) as f64 * 0.4;

            bodies.push((hitbox, mass, velocity));
        }
        let mut demo = Self {
            scene: GameScene2D::with_capacity(bodies.len() + 2)?,
            input: ActionInput::new(Self::default_bindings()?),
            keyboard: KeyboardBackend::Wayland,
            paused: false,
            gravity: DEFAULT_GRAVITY,
            air_damping: DEFAULT_AIR_DAMPING,
            colors: Vec::with_capacity(bodies.len()),
        };
        demo.scene.set_pointer_grab(Some(PointerGrabConfig2D {
            button: None,
            ..Default::default()
        }))?;
        for (hitbox, mass, velocity) in bodies {
            demo.add_body(hitbox, mass, 0.0, velocity)?;
        }
        Ok(demo)
    }

    fn add_body(
        &mut self,
        hitbox: Hitbox2D,
        mass: f64,
        elasticity: f64,
        velocity: Vec2,
    ) -> io::Result<()> {
        let mut object = GameObject2D::default();
        let body = object.physics_object_mut();
        *body = PhysicsObject2D::new(hitbox, mass, elasticity, 0.0, velocity);
        body.rotatable[2] = mass > 0.0;
        let color = Color::rgb(rand::random(), rand::random(), rand::random());

        self.colors.push(color);
        self.scene.objects_mut().push(object)
    }

    fn handle_event(&mut self, event: Event, dt: f32) -> io::Result<()> {
        self.scene.handle_pointer_event(&event, dt)?;
        let changes = self.input.handle_event(&event, self.keyboard);
        self.apply_actions(changes)
    }

    fn apply_actions(&mut self, changes: Vec<ActionChange>) -> io::Result<()> {
        for change in changes {
            if change.name == "grab" && (change.state.pressed || change.state.released) {
                self.scene.set_grab_pressed(change.state.down)?;
            } else if change.state.pressed {
                self.handle_action(&change.name);
            }
        }
        Ok(())
    }

    fn handle_action(&mut self, action: &str) -> bool {
        match action {
            "gravity_down" => self.gravity = (self.gravity - GRAVITY_STEP).max(0.0),
            "gravity_up" => self.gravity = (self.gravity + GRAVITY_STEP).min(2_000.0),
            "damping_down" => self.air_damping = (self.air_damping - AIR_DAMPING_STEP).max(0.0),
            "damping_up" => self.air_damping = (self.air_damping + AIR_DAMPING_STEP).min(3.0),
            "reset" => {
                self.gravity = DEFAULT_GRAVITY;
                self.air_damping = DEFAULT_AIR_DAMPING;
            }
            "pause" => {
                self.paused = !self.paused;
                return true;
            }
            _ => return false,
        }
        println!(
            "gravity={:.0} px/s^2, air_damping={:.2}/s",
            self.gravity, self.air_damping
        );
        true
    }

    fn update_physics(&mut self, dt: f32) -> io::Result<()> {
        if self.paused || dt <= 0.0 || !dt.is_finite() {
            return Ok(());
        }
        let damping = (-self.air_damping * dt).exp();
        for body in self.scene.dynamic_physics_objects_mut() {
            if !body.apply_force(vec2!(0.0, self.gravity * body.mass as f32), dt) {
                return Err(io::Error::other("could not apply playground gravity"));
            }
            body.velocity = body.velocity * damping;
            body.angular_velocity *= damping;
        }
        self.scene.step_physics(dt, 0.45)?;
        Ok(())
    }

    fn draw(&self, renderer: &mut Renderer<'_>) {
        let grabbed = self
            .scene
            .grabbed_object()
            .and_then(|id| self.scene.physics_object_by_handle(id));
        for (ordinal, body) in self.scene.physics_objects().enumerate() {
            let color = if grabbed.is_some_and(|held| std::ptr::eq(held, body)) {
                Color(255, 255, 255)
            } else {
                self.colors[ordinal]
            };
            // This playground visualizes colliders, not the scene's axis-aligned sprites.
            match &body.hitbox {
                Hitbox2D::Triangular(a, b, c, origin, ..) => {
                    renderer.draw_triangle_gpu(*a + *origin, *b + *origin, *c + *origin, color);
                }
                Hitbox2D::Rectangular(a, b, c, d, origin, ..) => {
                    let [a, b, c, d] = [a, b, c, d].map(|p| *p + *origin);
                    renderer.draw_triangle_gpu(a, b, c, color);
                    renderer.draw_triangle_gpu(a, c, d, color);
                }
                Hitbox2D::Circle(radius, center) => {
                    renderer.draw_circle_gpu(*center, radius.ceil() as u32, color);
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests;
