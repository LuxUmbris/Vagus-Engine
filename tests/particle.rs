use vagus::{
    math::Vec2,
    particle::{FloatRange, ParticleEmitter2D, ParticleEmitterConfig, ParticleShape},
    render::RgbaColor,
};

fn fixed_config() -> ParticleEmitterConfig {
    ParticleEmitterConfig {
        capacity: 4,
        emission_rate: 0.0,
        origin: Vec2 { x: 0.0, y: 0.0 },
        position_spread: Vec2 { x: 0.0, y: 0.0 },
        speed: FloatRange::new(10.0, 10.0),
        direction_radians: FloatRange::new(0.0, 0.0),
        acceleration: Vec2 { x: 0.0, y: 0.0 },
        lifetime: FloatRange::new(1.0, 1.0),
        start_size: FloatRange::new(10.0, 10.0),
        end_size: FloatRange::new(2.0, 2.0),
        start_color: RgbaColor::rgba(200, 0, 0, 255),
        end_color: RgbaColor::rgba(0, 0, 200, 0),
        shape: ParticleShape::Circle,
    }
}

#[test]
fn burst_particles_integrate_and_interpolate_until_expiration() {
    let mut emitter = ParticleEmitter2D::new(fixed_config(), 7).unwrap();
    assert_eq!(emitter.emit_burst(1), 1);

    let particle = &emitter.particles()[0];
    assert_eq!(particle.position, Vec2 { x: 0.0, y: 0.0 });
    assert_eq!(particle.current_size(), 10.0);
    assert_eq!(particle.current_color(), RgbaColor::rgba(200, 0, 0, 255));

    assert_eq!(emitter.update(0.5).unwrap(), 0);
    let particle = &emitter.particles()[0];
    assert_eq!(particle.position, Vec2 { x: 5.0, y: 0.0 });
    assert_eq!(particle.current_size(), 6.0);
    assert_eq!(particle.current_color(), RgbaColor::rgba(100, 0, 100, 128));

    emitter.update(0.5).unwrap();
    assert!(emitter.particles().is_empty());
}

#[test]
fn continuous_emission_preserves_fractional_time_and_respects_capacity() {
    let mut config = fixed_config();
    config.capacity = 3;
    config.emission_rate = 4.0;
    config.lifetime = FloatRange::new(10.0, 10.0);
    let mut emitter = ParticleEmitter2D::new(config, 11).unwrap();

    assert_eq!(emitter.update(0.125).unwrap(), 0);
    assert_eq!(emitter.update(0.125).unwrap(), 1);
    assert_eq!(emitter.particles().len(), 1);
    assert_eq!(emitter.update(2.0).unwrap(), 2);
    assert_eq!(emitter.particles().len(), 3);
}

#[test]
fn invalid_configuration_and_delta_time_are_rejected() {
    let mut config = fixed_config();
    config.lifetime = FloatRange::new(0.0, 0.0);
    assert!(ParticleEmitter2D::new(config, 0).is_err());

    let mut emitter = ParticleEmitter2D::new(fixed_config(), 0).unwrap();
    emitter.emit_burst(1);
    assert!(emitter.update(f32::NAN).is_err());
    assert_eq!(emitter.particles()[0].age, 0.0);
}

#[test]
fn spawn_extents_that_overflow_f32_are_rejected() {
    let mut config = fixed_config();
    config.origin.x = f32::MAX;
    config.position_spread.x = f32::MAX;
    assert!(ParticleEmitter2D::new(config, 3).is_err());
}

#[test]
fn equal_seeds_produce_identical_particles() {
    let config = ParticleEmitterConfig {
        position_spread: Vec2 { x: 8.0, y: 4.0 },
        ..ParticleEmitterConfig::default()
    };
    let mut first = ParticleEmitter2D::new(config, 91).unwrap();
    let mut second = ParticleEmitter2D::new(config, 91).unwrap();

    assert_eq!(first.emit_burst(16), 16);
    assert_eq!(second.emit_burst(16), 16);
    assert_eq!(first.particles(), second.particles());
}
