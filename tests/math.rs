use vagus::math::Vec3;

#[test]
fn vec3_supports_scalar_and_componentwise_addition_and_subtraction() {
    let vector = Vec3 {
        x: 4.0,
        y: 8.0,
        z: 12.0,
    };

    assert_eq!(
        vector + 2.0,
        Vec3 {
            x: 6.0,
            y: 10.0,
            z: 14.0,
        }
    );
    assert_eq!(
        vector + 2,
        Vec3 {
            x: 6.0,
            y: 10.0,
            z: 14.0,
        }
    );
    assert_eq!(
        vector + (1.0, 2.0, 3.0),
        Vec3 {
            x: 5.0,
            y: 10.0,
            z: 15.0,
        }
    );
    assert_eq!(
        vector + (1, 2, 3),
        Vec3 {
            x: 5.0,
            y: 10.0,
            z: 15.0,
        }
    );
    assert_eq!(
        vector - 2.0,
        Vec3 {
            x: 2.0,
            y: 6.0,
            z: 10.0,
        }
    );
    assert_eq!(
        vector - 2,
        Vec3 {
            x: 2.0,
            y: 6.0,
            z: 10.0,
        }
    );
}

#[test]
fn vec3_supports_scalar_multiplication_and_division() {
    let vector = Vec3 {
        x: 4.0,
        y: 8.0,
        z: 12.0,
    };

    assert_eq!(
        vector * 2.0,
        Vec3 {
            x: 8.0,
            y: 16.0,
            z: 24.0,
        }
    );
    assert_eq!(
        vector * 2,
        Vec3 {
            x: 8.0,
            y: 16.0,
            z: 24.0,
        }
    );
    assert_eq!(
        vector / 2.0,
        Vec3 {
            x: 2.0,
            y: 4.0,
            z: 6.0,
        }
    );
    assert_eq!(
        vector / 2,
        Vec3 {
            x: 2.0,
            y: 4.0,
            z: 6.0,
        }
    );
}
