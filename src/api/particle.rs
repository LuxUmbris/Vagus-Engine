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

use crate::{
    math::Vec2,
    render::{Renderer, RgbaColor},
};

/// A finite interval used to sample particle properties.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloatRange {
    pub min: f32,
    pub max: f32,
}

impl FloatRange {
    pub const fn new(min: f32, max: f32) -> Self {
        Self { min, max }
    }

    fn is_valid(self) -> bool {
        self.min.is_finite() && self.max.is_finite() && self.min <= self.max
    }

    fn sample(self, random: f32) -> f32 {
        (f64::from(self.min) + (f64::from(self.max) - f64::from(self.min)) * f64::from(random))
            as f32
    }
}

/// Primitive used to render a particle.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ParticleShape {
    #[default]
    Circle,
    Square,
}

/// Configuration shared by every particle emitted from a 2D emitter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticleEmitterConfig {
    /// Maximum number of live particles retained by the emitter.
    pub capacity: usize,
    /// Continuous emission rate in particles per second.
    pub emission_rate: f32,
    pub origin: Vec2,
    /// Maximum symmetric x/y offsets from `origin`.
    pub position_spread: Vec2,
    /// Initial speed magnitude in pixels per second.
    pub speed: FloatRange,
    /// Initial direction in radians, with zero pointing right and positive y downward.
    pub direction_radians: FloatRange,
    /// Constant acceleration in pixels per second squared.
    pub acceleration: Vec2,
    /// Particle lifetime in seconds; values must be positive.
    pub lifetime: FloatRange,
    /// Initial rendered diameter/side length in pixels.
    pub start_size: FloatRange,
    /// Final rendered diameter/side length in pixels.
    pub end_size: FloatRange,
    pub start_color: RgbaColor,
    pub end_color: RgbaColor,
    pub shape: ParticleShape,
}

impl Default for ParticleEmitterConfig {
    fn default() -> Self {
        Self {
            capacity: 256,
            emission_rate: 10.0,
            origin: Vec2 { x: 0.0, y: 0.0 },
            position_spread: Vec2 { x: 0.0, y: 0.0 },
            speed: FloatRange::new(20.0, 60.0),
            direction_radians: FloatRange::new(0.0, std::f32::consts::TAU),
            acceleration: Vec2 { x: 0.0, y: 30.0 },
            lifetime: FloatRange::new(0.5, 1.5),
            start_size: FloatRange::new(4.0, 8.0),
            end_size: FloatRange::new(0.0, 2.0),
            start_color: RgbaColor::rgba(255, 255, 255, 255),
            end_color: RgbaColor::rgba(255, 255, 255, 0),
            shape: ParticleShape::Circle,
        }
    }
}

impl ParticleEmitterConfig {
    fn validate(self) -> Result<(), String> {
        if !self.emission_rate.is_finite() || self.emission_rate < 0.0 {
            return Err("particle emission rate must be finite and non-negative".to_owned());
        }
        if !self.origin.x.is_finite()
            || !self.origin.y.is_finite()
            || !self.position_spread.x.is_finite()
            || !self.position_spread.y.is_finite()
            || self.position_spread.x < 0.0
            || self.position_spread.y < 0.0
            || !self.acceleration.x.is_finite()
            || !self.acceleration.y.is_finite()
        {
            return Err("particle positions, spread, and acceleration must be finite".to_owned());
        }
        let max_position = f64::from(f32::MAX);
        if f64::from(self.origin.x).abs() + f64::from(self.position_spread.x) > max_position
            || f64::from(self.origin.y).abs() + f64::from(self.position_spread.y) > max_position
        {
            return Err("particle spawn bounds must fit finite coordinates".to_owned());
        }
        if !self.speed.is_valid() || self.speed.min < 0.0 {
            return Err("particle speed range must be finite and non-negative".to_owned());
        }
        if !self.direction_radians.is_valid() {
            return Err("particle direction range must be finite".to_owned());
        }
        if !self.lifetime.is_valid() || self.lifetime.min <= 0.0 {
            return Err("particle lifetime range must be finite and positive".to_owned());
        }
        if !self.start_size.is_valid()
            || !self.end_size.is_valid()
            || self.start_size.min < 0.0
            || self.end_size.min < 0.0
        {
            return Err("particle size ranges must be finite and non-negative".to_owned());
        }
        Ok(())
    }
}

/// One simulated particle. Values are interpolated from start to end over its lifetime.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Particle {
    pub position: Vec2,
    pub velocity: Vec2,
    pub acceleration: Vec2,
    pub age: f32,
    pub lifetime: f32,
    pub start_size: f32,
    pub end_size: f32,
    pub start_color: RgbaColor,
    pub end_color: RgbaColor,
    pub shape: ParticleShape,
}

impl Particle {
    /// Returns normalized lifetime progress clamped to `0..=1`.
    pub fn progress(&self) -> f32 {
        if self.lifetime.is_finite() && self.lifetime > 0.0 && self.age.is_finite() {
            (self.age / self.lifetime).clamp(0.0, 1.0)
        } else {
            1.0
        }
    }

    pub fn current_size(&self) -> f32 {
        lerp(self.start_size, self.end_size, self.progress())
    }

    pub fn current_color(&self) -> RgbaColor {
        let progress = self.progress();
        let RgbaColor(sr, sg, sb, sa) = self.start_color;
        let RgbaColor(er, eg, eb, ea) = self.end_color;
        RgbaColor(
            lerp_channel(sr, er, progress),
            lerp_channel(sg, eg, progress),
            lerp_channel(sb, eb, progress),
            lerp_channel(sa, ea, progress),
        )
    }
}

/// Deterministic, capacity-bounded 2D particle simulation and renderer adapter.
pub struct ParticleEmitter2D {
    config: ParticleEmitterConfig,
    particles: Vec<Particle>,
    random_state: u64,
    emission_remainder: f64,
    emitting: bool,
}

impl ParticleEmitter2D {
    pub fn new(config: ParticleEmitterConfig, seed: u64) -> Result<Self, String> {
        config.validate()?;
        let mut particles = Vec::new();
        particles
            .try_reserve_exact(config.capacity)
            .map_err(|error| format!("could not reserve particle capacity: {error}"))?;
        Ok(Self {
            config,
            particles,
            random_state: if seed == 0 {
                0x9e37_79b9_7f4a_7c15
            } else {
                seed
            },
            emission_remainder: 0.0,
            emitting: true,
        })
    }

    pub fn config(&self) -> &ParticleEmitterConfig {
        &self.config
    }

    pub fn particles(&self) -> &[Particle] {
        &self.particles
    }

    pub fn len(&self) -> usize {
        self.particles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.particles.is_empty()
    }

    pub fn is_emitting(&self) -> bool {
        self.emitting
    }

    pub fn set_emitting(&mut self, emitting: bool) {
        self.emitting = emitting;
    }

    /// Removes live particles and resets the fractional emission timer.
    pub fn clear(&mut self) {
        self.particles.clear();
        self.emission_remainder = 0.0;
    }

    /// Emits up to `count` particles immediately, stopping at the configured capacity.
    pub fn emit_burst(&mut self, count: usize) -> usize {
        let emitted = count.min(self.config.capacity.saturating_sub(self.particles.len()));
        for _ in 0..emitted {
            self.spawn_one();
        }
        emitted
    }

    /// Advances simulation time and emits particles accumulated from the configured rate.
    /// Returns the number of newly emitted particles. Negative or non-finite time is rejected
    /// without changing the emitter.
    pub fn update(&mut self, delta_seconds: f32) -> Result<usize, String> {
        if !delta_seconds.is_finite() || delta_seconds < 0.0 {
            return Err("particle delta time must be finite and non-negative".to_owned());
        }

        let dt = f64::from(delta_seconds);
        self.particles.retain_mut(|particle| {
            let age = f64::from(particle.age) + dt;
            if age >= f64::from(particle.lifetime) {
                return false;
            }
            let velocity_x =
                f64::from(particle.velocity.x) + f64::from(particle.acceleration.x) * dt;
            let velocity_y =
                f64::from(particle.velocity.y) + f64::from(particle.acceleration.y) * dt;
            let position_x = f64::from(particle.position.x) + velocity_x * dt;
            let position_y = f64::from(particle.position.y) + velocity_y * dt;
            let Some(velocity_x) = finite_f32(velocity_x) else {
                return false;
            };
            let Some(velocity_y) = finite_f32(velocity_y) else {
                return false;
            };
            let Some(position_x) = finite_f32(position_x) else {
                return false;
            };
            let Some(position_y) = finite_f32(position_y) else {
                return false;
            };
            particle.age = age as f32;
            particle.velocity = Vec2 {
                x: velocity_x,
                y: velocity_y,
            };
            particle.position = Vec2 {
                x: position_x,
                y: position_y,
            };
            true
        });

        if !self.emitting || self.config.emission_rate == 0.0 {
            return Ok(0);
        }
        self.emission_remainder += f64::from(self.config.emission_rate) * dt;
        let due = self.emission_remainder.floor();
        self.emission_remainder -= due;
        let requested = due.min(usize::MAX as f64) as usize;
        Ok(self.emit_burst(requested))
    }

    /// Appends all currently live particles to the renderer's GPU primitive batch.
    pub fn draw(&self, renderer: &mut Renderer<'_>) {
        for particle in &self.particles {
            let size = particle.current_size();
            if !size.is_finite() || size <= 0.0 {
                continue;
            }
            let color = particle.current_color();
            match particle.shape {
                ParticleShape::Circle => {
                    let radius = (size * 0.5).round().clamp(0.0, u32::MAX as f32) as u32;
                    renderer.draw_circle_gpu_rgba(particle.position, radius, color);
                }
                ParticleShape::Square => {
                    let side = size.round().clamp(1.0, u32::MAX as f32) as u32;
                    let half = side as f32 * 0.5;
                    renderer.draw_rectangle_gpu_rgba(
                        Vec2 {
                            x: particle.position.x - half,
                            y: particle.position.y - half,
                        },
                        side,
                        side,
                        color,
                    );
                }
            }
        }
    }

    fn spawn_one(&mut self) {
        let lifetime = self.config.lifetime.sample(self.next_random());
        let speed = self.config.speed.sample(self.next_random());
        let angle = self.config.direction_radians.sample(self.next_random());
        let start_size = self.config.start_size.sample(self.next_random());
        let end_size = self.config.end_size.sample(self.next_random());
        let position = Vec2 {
            x: self.config.origin.x + self.sample_offset(self.config.position_spread.x),
            y: self.config.origin.y + self.sample_offset(self.config.position_spread.y),
        };
        self.particles.push(Particle {
            position,
            velocity: Vec2 {
                x: angle.cos() * speed,
                y: angle.sin() * speed,
            },
            acceleration: self.config.acceleration,
            age: 0.0,
            lifetime,
            start_size,
            end_size,
            start_color: self.config.start_color,
            end_color: self.config.end_color,
            shape: self.config.shape,
        });
    }

    fn sample_offset(&mut self, spread: f32) -> f32 {
        (f64::from(self.next_random()) * 2.0 - 1.0) as f32 * spread
    }

    fn next_random(&mut self) -> f32 {
        let mut value = self.random_state;
        value ^= value << 13;
        value ^= value >> 7;
        value ^= value << 17;
        self.random_state = value;
        (value >> 40) as f32 / (1_u32 << 24) as f32
    }
}

fn lerp(start: f32, end: f32, progress: f32) -> f32 {
    start + (end - start) * progress
}

fn lerp_channel(start: u8, end: u8, progress: f32) -> u8 {
    (f32::from(start) + (f32::from(end) - f32::from(start)) * progress).round() as u8
}

fn finite_f32(value: f64) -> Option<f32> {
    if value.is_finite() && value >= -f64::from(f32::MAX) && value <= f64::from(f32::MAX) {
        Some(value as f32)
    } else {
        None
    }
}
