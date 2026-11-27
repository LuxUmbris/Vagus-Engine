//! Named actions over ordered native window and controller events.
use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::{self, BufReader, BufWriter, Write},
    path::Path,
};

use serde::{Deserialize, Serialize};

use crate::{
    event::{Event, MouseButton},
    window::Window,
};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub enum KeyCode {
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,
    Escape,
    Space,
    Enter,
    Tab,
    Backspace,
    Up,
    Down,
    Left,
    Right,
    Native(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyboardBackend {
    Wayland,
    X11,
    Windows,
}

impl KeyboardBackend {
    pub fn for_window(window: &Window) -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if window.is_wayland() {
            Self::Wayland
        } else {
            Self::X11
        }
    }

    /// Translates common gameplay keys from the window backend's native code.
    pub fn key(self, native: u32) -> KeyCode {
        use KeyCode::*;
        const LETTERS: [KeyCode; 26] = [
            A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z,
        ];
        const EVDEV: [u32; 26] = [
            30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, 49, 24, 25, 16, 19, 31, 20, 22, 47,
            17, 45, 21, 44,
        ];
        let key = match self {
            Self::Windows => match native {
                0x41..=0x5a => return LETTERS[(native - 0x41) as usize],
                0x1b => return Escape,
                0x20 => return Space,
                0x0d => return Enter,
                0x09 => return Tab,
                0x08 => return Backspace,
                0x26 => return Up,
                0x28 => return Down,
                0x25 => return Left,
                0x27 => return Right,
                _ => return Native(native),
            },
            Self::Wayland => native,
            Self::X11 => match native.checked_sub(8) {
                Some(key) => key,
                None => return Native(native),
            },
        };
        if let Some(i) = EVDEV.iter().position(|&k| k == key) {
            return LETTERS[i];
        }
        match key {
            1 => Escape,
            57 => Space,
            28 => Enter,
            15 => Tab,
            14 => Backspace,
            103 => Up,
            108 => Down,
            105 => Left,
            106 => Right,
            _ => Native(native),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub enum GamepadAxis {
    LeftStickX,
    LeftStickY,
    RightStickX,
    RightStickY,
    LeftTrigger,
    RightTrigger,
    DPadX,
    DPadY,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub enum GamepadButton {
    South,
    East,
    North,
    West,
    LeftShoulder,
    RightShoulder,
    LeftTrigger,
    RightTrigger,
    Select,
    Start,
    Mode,
    LeftThumb,
    RightThumb,
    DPadUp,
    DPadDown,
    DPadLeft,
    DPadRight,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Binding {
    Key(KeyCode),
    Mouse(u32),
    GamepadButton(GamepadButton),
    GamepadAxis {
        axis: GamepadAxis,
        direction: i8,
        dead_zone: f32,
    },
}

impl Binding {
    pub fn mouse(button: MouseButton) -> Self {
        Self::Mouse(button.code())
    }
    pub fn axis(axis: GamepadAxis, direction: i8, dead_zone: f32) -> Self {
        Self::GamepadAxis {
            axis,
            direction,
            dead_zone,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ActionBindings(BTreeMap<String, Vec<Binding>>);

impl ActionBindings {
    /// Replaces all bindings for an action. An empty list unbinds it.
    pub fn set(&mut self, name: impl Into<String>, bindings: Vec<Binding>) -> io::Result<()> {
        let name = name.into();
        validate(&name, &bindings)?;
        self.0.insert(name, bindings);
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&[Binding]> {
        self.0.get(name).map(Vec::as_slice)
    }

    /// Overlays saved bindings on top of game defaults, preserving new actions.
    pub fn overlay(&mut self, bindings: Self) {
        self.0.extend(bindings.0);
    }

    pub fn load(path: impl AsRef<Path>) -> io::Result<Self> {
        let bindings: Self =
            serde_json::from_reader(BufReader::new(File::open(path)?)).map_err(io::Error::other)?;
        for (name, sources) in &bindings.0 {
            validate(name, sources)?;
        }
        Ok(bindings)
    }

    pub fn save(&self, path: impl AsRef<Path>) -> io::Result<()> {
        for (name, sources) in &self.0 {
            validate(name, sources)?;
        }
        let mut file = BufWriter::new(File::create(path)?);
        serde_json::to_writer_pretty(&mut file, self).map_err(io::Error::other)?;
        file.write_all(b"\n")?;
        file.flush()
    }
}

fn validate(name: &str, bindings: &[Binding]) -> io::Result<()> {
    if name.trim().is_empty()
        || bindings.iter().any(|binding| {
            matches!(binding,
        Binding::GamepadAxis { direction, dead_zone, .. }
        if !matches!(direction, -1 | 1) || !(0.0..1.0).contains(dead_zone))
        })
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid action name, axis direction, or dead zone",
        ));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ActionState {
    pub down: bool,
    pub pressed: bool,
    pub released: bool,
    pub value: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActionChange {
    pub name: String,
    pub state: ActionState,
}

#[derive(Clone, Copy, Debug)]
pub enum GamepadInput {
    Button {
        id: usize,
        button: GamepadButton,
        pressed: bool,
    },
    Axis {
        id: usize,
        axis: GamepadAxis,
        value: f32,
    },
    Disconnected {
        id: usize,
    },
}

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
enum Source {
    Key(KeyCode),
    Mouse(u32),
    Button(usize, GamepadButton),
    Axis(usize, GamepadAxis),
}

pub struct ActionInput {
    bindings: ActionBindings,
    values: HashMap<Source, f32>,
    states: BTreeMap<String, ActionState>,
    focused: bool,
}

impl ActionInput {
    pub fn new(bindings: ActionBindings) -> Self {
        Self {
            bindings,
            values: HashMap::new(),
            states: BTreeMap::new(),
            focused: true,
        }
    }

    pub fn bindings(&self) -> &ActionBindings {
        &self.bindings
    }

    pub fn rebind(
        &mut self,
        name: impl Into<String>,
        bindings: Vec<Binding>,
    ) -> io::Result<Vec<ActionChange>> {
        self.bindings.set(name, bindings)?;
        Ok(self.update_actions())
    }

    /// Clears edge flags while leaving held states intact.
    pub fn begin_frame(&mut self) {
        for state in self.states.values_mut() {
            state.pressed = false;
            state.released = false;
        }
    }

    pub fn state(&self, name: &str) -> ActionState {
        self.states.get(name).copied().unwrap_or_default()
    }

    /// Apply events in poll order. Each returned transition describes this event only.
    pub fn handle_event(&mut self, event: &Event, keyboard: KeyboardBackend) -> Vec<ActionChange> {
        match *event {
            Event::FocusChanged { focused } => {
                self.focused = focused;
                if !focused {
                    self.values.clear();
                }
            }
            Event::PointerLeft => self
                .values
                .retain(|key, _| !matches!(key, Source::Mouse(_))),
            Event::CloseRequested => {
                self.focused = false;
                self.values.clear();
            }
            Event::Key(key) if self.focused => {
                self.set(Source::Key(keyboard.key(key.code)), f32::from(key.pressed))
            }
            Event::Mouse { button, pressed } if self.focused => {
                self.set(Source::Mouse(button.code()), f32::from(pressed))
            }
            _ => return Vec::new(),
        }
        self.update_actions()
    }

    pub fn handle_gamepad(&mut self, event: GamepadInput) -> Vec<ActionChange> {
        match event {
            GamepadInput::Button { id, button, pressed } if self.focused => self.set(Source::Button(id, button), f32::from(pressed)),
            GamepadInput::Axis { id, axis, value } if self.focused => self.set(Source::Axis(id, axis), if value.is_finite() { value.clamp(-1., 1.) } else { 0. }),
            GamepadInput::Disconnected { id } => self.values.retain(|source, _| !matches!(source, Source::Button(i, _) | Source::Axis(i, _) if *i == id)),
            _ => return Vec::new(),
        }
        self.update_actions()
    }

    fn set(&mut self, source: Source, value: f32) {
        if value == 0. {
            self.values.remove(&source);
        } else {
            self.values.insert(source, value);
        }
    }

    fn update_actions(&mut self) -> Vec<ActionChange> {
        let mut changes = Vec::new();
        for (name, bindings) in &self.bindings.0 {
            let value = bindings
                .iter()
                .map(|binding| match *binding {
                    Binding::Key(key) => self.values.get(&Source::Key(key)).copied().unwrap_or(0.),
                    Binding::Mouse(code) => {
                        self.values.get(&Source::Mouse(code)).copied().unwrap_or(0.)
                    }
                    Binding::GamepadButton(button) => self
                        .values
                        .keys()
                        .any(|key| matches!(key, Source::Button(_, b) if *b == button))
                        as u8 as f32,
                    Binding::GamepadAxis {
                        axis,
                        direction,
                        dead_zone,
                    } => self
                        .values
                        .iter()
                        .filter_map(|(key, value)| {
                            matches!(key, Source::Axis(_, a) if *a == axis).then_some(
                                ((value * f32::from(direction) - dead_zone) / (1. - dead_zone))
                                    .max(0.),
                            )
                        })
                        .fold(0., f32::max),
                })
                .fold(0., f32::max);
            let state = self.states.entry(name.clone()).or_default();
            if state.value == value {
                continue;
            }
            let down = value > 0.;
            let pressed = down && !state.down;
            let released = !down && state.down;
            state.value = value;
            state.down = down;
            state.pressed |= pressed;
            state.released |= released;
            changes.push(ActionChange {
                name: name.clone(),
                state: ActionState {
                    down,
                    pressed,
                    released,
                    value,
                },
            });
        }
        changes
    }
}

#[cfg(feature = "gamepad")]
mod native_gamepad;
#[cfg(feature = "gamepad")]
pub use native_gamepad::Gamepads;
