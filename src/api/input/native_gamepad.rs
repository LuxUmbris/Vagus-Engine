use gilrs::{Axis, Button, EventType, Gilrs, GilrsBuilder};

use super::{GamepadAxis, GamepadButton, GamepadInput};

/// Nonblocking controller event source. The action map applies the configured dead zones.
pub struct Gamepads(Gilrs);

impl Gamepads {
    pub fn new() -> Result<Self, String> {
        GilrsBuilder::new()
            .with_default_filters(false)
            .build()
            .map(Self)
            .map_err(|e| e.to_string())
    }

    pub fn poll(&mut self) -> impl Iterator<Item = GamepadInput> + '_ {
        std::iter::from_fn(|| self.0.next_event()).filter_map(|event| {
            let id = event.id.into();
            match event.event {
                EventType::ButtonPressed(button, _) => Some(GamepadInput::Button {
                    id,
                    button: map_button(button)?,
                    pressed: true,
                }),
                EventType::ButtonReleased(button, _) => Some(GamepadInput::Button {
                    id,
                    button: map_button(button)?,
                    pressed: false,
                }),
                EventType::AxisChanged(axis, value, _) => Some(GamepadInput::Axis {
                    id,
                    axis: map_axis(axis)?,
                    value,
                }),
                EventType::Disconnected => Some(GamepadInput::Disconnected { id }),
                _ => None,
            }
        })
    }
}

fn map_axis(axis: Axis) -> Option<GamepadAxis> {
    Some(match axis {
        Axis::LeftStickX => GamepadAxis::LeftStickX,
        Axis::LeftStickY => GamepadAxis::LeftStickY,
        Axis::RightStickX => GamepadAxis::RightStickX,
        Axis::RightStickY => GamepadAxis::RightStickY,
        Axis::LeftZ => GamepadAxis::LeftTrigger,
        Axis::RightZ => GamepadAxis::RightTrigger,
        Axis::DPadX => GamepadAxis::DPadX,
        Axis::DPadY => GamepadAxis::DPadY,
        _ => return None,
    })
}

fn map_button(button: Button) -> Option<GamepadButton> {
    Some(match button {
        Button::South => GamepadButton::South,
        Button::East => GamepadButton::East,
        Button::North => GamepadButton::North,
        Button::West => GamepadButton::West,
        Button::LeftTrigger => GamepadButton::LeftShoulder,
        Button::RightTrigger => GamepadButton::RightShoulder,
        Button::LeftTrigger2 => GamepadButton::LeftTrigger,
        Button::RightTrigger2 => GamepadButton::RightTrigger,
        Button::Select => GamepadButton::Select,
        Button::Start => GamepadButton::Start,
        Button::Mode => GamepadButton::Mode,
        Button::LeftThumb => GamepadButton::LeftThumb,
        Button::RightThumb => GamepadButton::RightThumb,
        Button::DPadUp => GamepadButton::DPadUp,
        Button::DPadDown => GamepadButton::DPadDown,
        Button::DPadLeft => GamepadButton::DPadLeft,
        Button::DPadRight => GamepadButton::DPadRight,
        _ => return None,
    })
}
