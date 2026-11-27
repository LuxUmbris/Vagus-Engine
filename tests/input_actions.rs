use vagus::{
    event::{Event, Key, MouseButton},
    input::{
        ActionBindings, ActionInput, Binding, GamepadAxis, GamepadInput, KeyCode, KeyboardBackend,
    },
};

#[test]
fn action_rebinding_round_trips_and_aggregates_ordered_edges() {
    let mut bindings = ActionBindings::default();
    bindings
        .set(
            "grab",
            vec![Binding::mouse(MouseButton::Right), Binding::Key(KeyCode::G)],
        )
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bindings.json");
    bindings.save(&path).unwrap();
    let mut input = ActionInput::new(ActionBindings::load(&path).unwrap());
    let key = |pressed| Event::Key(Key { code: 34, pressed });
    let mouse = |pressed| Event::Mouse {
        button: MouseButton::Right,
        pressed,
    };
    assert!(
        input.handle_event(&key(true), KeyboardBackend::Wayland)[0]
            .state
            .pressed
    );
    assert!(
        input
            .handle_event(&key(true), KeyboardBackend::Wayland)
            .is_empty()
    );
    assert!(
        input
            .handle_event(&mouse(true), KeyboardBackend::Wayland)
            .is_empty()
    );
    assert!(
        input
            .handle_event(&key(false), KeyboardBackend::Wayland)
            .is_empty()
    );
    assert!(
        input.handle_event(&mouse(false), KeyboardBackend::Wayland)[0]
            .state
            .released
    );
    assert!(!input.state("grab").down);
    assert!(input.state("grab").pressed && input.state("grab").released);
    input.begin_frame();
    assert!(!input.state("grab").pressed && !input.state("grab").released);
}

#[test]
fn gamepad_axes_apply_dead_zones_and_disconnect_releases_held_actions() {
    let mut bindings = ActionBindings::default();
    bindings
        .set(
            "move",
            vec![Binding::axis(GamepadAxis::LeftStickX, -1, 0.2)],
        )
        .unwrap();
    let mut input = ActionInput::new(bindings);
    let axis = |value| GamepadInput::Axis {
        id: 1,
        axis: GamepadAxis::LeftStickX,
        value,
    };
    assert!(input.handle_gamepad(axis(-0.1)).is_empty());
    assert!(input.handle_gamepad(axis(0.9)).is_empty());
    let active = input.handle_gamepad(axis(-0.6));
    assert!(active[0].state.pressed);
    assert!((input.state("move").value - 0.5).abs() < 0.00001);
    assert!(
        input.handle_gamepad(GamepadInput::Disconnected { id: 1 })[0]
            .state
            .released
    );
    assert_eq!(input.state("move").value, 0.0);
}
