use std::io;

use crate::{
    ecs::EcsRowHandle,
    event::{Event, MouseButton},
    math::Vec2,
    physics::hitbox::{Hitbox, Hitbox2D},
};

use super::default::GameScene2D;

/// Settings for an opt-in, collision-aware pointer grab on a 2D scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerGrabConfig2D {
    /// Set to `None` to drive the grab through a named input action.
    pub button: Option<MouseButton>,
    /// Pick tolerance in scene units (framebuffer pixels for native pointer events).
    pub pick_radius: f32,
    /// Maximum throw speed in scene units per second; zero disables throwing.
    pub max_release_speed: f32,
}

impl Default for PointerGrabConfig2D {
    fn default() -> Self {
        Self {
            button: Some(MouseButton::Left),
            pick_radius: 1.0,
            max_release_speed: 900.0,
        }
    }
}

#[derive(Clone, Copy)]
struct Grab {
    target: EcsRowHandle,
    release_velocity: Vec2,
}

pub(super) struct PointerGrab2D {
    config: PointerGrabConfig2D,
    cursor: Option<Vec2>,
    grab: Option<Grab>,
}

const ZERO: Vec2 = Vec2 { x: 0.0, y: 0.0 };

impl GameScene2D {
    /// Configures pointer grabbing. Reconfiguring or disabling cancels any current grab.
    pub fn set_pointer_grab(&mut self, config: Option<PointerGrabConfig2D>) -> io::Result<()> {
        if let Some(config) = config {
            if !config.pick_radius.is_finite()
                || config.pick_radius < 0.0
                || !config.max_release_speed.is_finite()
                || config.max_release_speed < 0.0
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "pointer grab radius and speed must be finite and nonnegative",
                ));
            }
            self.objects_mut().enable_row_handles()?;
        }
        self.finish_pointer_grab(false);
        self.pointer_grab = config.map(|config| PointerGrab2D {
            config,
            cursor: None,
            grab: None,
        });
        Ok(())
    }

    /// Returns the currently grabbed object, or `None` if it has been removed.
    pub fn grabbed_object(&self) -> Option<EcsRowHandle> {
        let handle = self.pointer_grab.as_ref()?.grab?.target;
        self.objects().row_index(handle).map(|_| handle)
    }

    pub(super) fn grabbed_row(&self) -> Option<usize> {
        self.objects()
            .row_index(self.pointer_grab.as_ref()?.grab?.target)
    }

    /// Consumes ordered native pointer events in framebuffer coordinates. Pass events in poll
    /// order rather than an end-of-frame input snapshot. Returns whether a grab was affected.
    pub fn handle_pointer_event(&mut self, event: &Event, delta_time: f32) -> io::Result<bool> {
        let Some(config) = self.pointer_grab.as_ref().map(|state| state.config) else {
            return Ok(false);
        };
        let grabbed_row = self.grabbed_row();
        if grabbed_row.is_none() {
            self.pointer_grab.as_mut().unwrap().grab = None;
        }
        match *event {
            Event::PointerMoved { x, y } => {
                let position = Vec2 {
                    x: x as f32,
                    y: y as f32,
                };
                let state = self.pointer_grab.as_mut().unwrap();
                let previous = state.cursor.replace(position);
                let (Some(row), Some(previous)) = (grabbed_row, previous) else {
                    return Ok(false);
                };
                state.grab.as_mut().unwrap().release_velocity = ZERO;
                let moved = self.translate_against_static(row, position - previous)?;
                let speed = config.max_release_speed;
                if speed > 0.0 && delta_time.is_finite() && delta_time > 0.0 {
                    let seconds = delta_time.max(moved.x.hypot(moved.y) / speed);
                    self.pointer_grab
                        .as_mut()
                        .unwrap()
                        .grab
                        .as_mut()
                        .unwrap()
                        .release_velocity = moved / seconds;
                }
                Ok(true)
            }
            Event::Mouse {
                button,
                pressed: true,
            } if Some(button) == config.button => self.set_grab_pressed(true),
            Event::Mouse {
                button,
                pressed: false,
            } if Some(button) == config.button => self.set_grab_pressed(false),
            Event::FocusChanged { focused: false } | Event::PointerLeft | Event::CloseRequested => {
                self.pointer_grab.as_mut().unwrap().cursor = None;
                Ok(self.finish_pointer_grab(false))
            }
            _ => Ok(false),
        }
    }

    /// Applies an ordered grab action edge using the latest pointer position.
    pub fn set_grab_pressed(&mut self, pressed: bool) -> io::Result<bool> {
        let Some(state) = self.pointer_grab.as_ref() else {
            return Ok(false);
        };
        if pressed {
            let radius = state.config.pick_radius;
            if self.grabbed_row().is_none() {
                self.pointer_grab.as_mut().unwrap().grab = None;
            }
            self.begin_pointer_grab(radius)
        } else {
            Ok(self.finish_pointer_grab(true))
        }
    }

    fn begin_pointer_grab(&mut self, radius: f32) -> io::Result<bool> {
        let state = self.pointer_grab.as_ref().unwrap();
        let Some(cursor) = state.cursor.filter(|_| state.grab.is_none()) else {
            return Ok(false);
        };
        let probe = Hitbox2D::circle(radius, cursor);
        self.objects_mut().enable_row_handles()?;
        let Some(row) = (0..self.objects().len()).rev().find(|&row| {
            self.physics_object(row).is_some_and(|body| {
                !body.collision.sensor
                    && body.mass.is_finite()
                    && body.mass > 0.0
                    && body.hitbox.intersects(&probe)
            })
        }) else {
            return Ok(false);
        };
        let target = self.objects().row_handle(row).unwrap();
        self.physics_object_mut(row).unwrap().velocity = ZERO;
        self.pointer_grab.as_mut().unwrap().grab = Some(Grab {
            target,
            release_velocity: ZERO,
        });
        Ok(true)
    }

    fn finish_pointer_grab(&mut self, throw: bool) -> bool {
        let Some(grab) = self
            .pointer_grab
            .as_mut()
            .and_then(|state| state.grab.take())
        else {
            return false;
        };
        let Some(row) = self.objects().row_index(grab.target) else {
            return false;
        };
        self.physics_object_mut(row).unwrap().velocity =
            if throw { grab.release_velocity } else { ZERO };
        true
    }
}
