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

use std::ops::{Add, Div, Mul, Sub};
use vstd::prelude::*;

pub trait MathVec {}

pub trait MathVec2D: MathVec {}

pub trait MathVec3D: MathVec {}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl MathVec for Vec2 {}
impl MathVec2D for Vec2 {}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl MathVec for Vec3 {}
impl MathVec3D for Vec3 {}

#[derive(Clone, Copy)]
pub struct Mat2 {
    pub m: [[f32; 2]; 2],
}

#[derive(Clone, Copy)]
pub struct Mat3 {
    pub m: [[f32; 3]; 3],
}

#[derive(Clone, Copy)]
pub struct Mat4 {
    pub m: [[f32; 4]; 4], // Corrected to 4x4 matrix
}

impl Add for Vec2 {
    type Output = Self;

    fn add(self, rhs: Self) -> Self {
        Self {
            x: self.x + rhs.x,
            y: self.y + rhs.y, // Fixed: changed self.x to self.y
        }
    }
}

impl Add<f32> for Vec2 {
    type Output = Self;

    fn add(self, rhs: f32) -> Self {
        Self {
            x: self.x + rhs,
            y: self.y + rhs,
        }
    }
}

impl Add<i32> for Vec2 {
    type Output = Self;

    fn add(self, rhs: i32) -> Self {
        Self {
            x: self.x + rhs as f32,
            y: self.y + rhs as f32,
        }
    }
}

impl Add<(f32, f32)> for Vec2 {
    type Output = Self;

    fn add(self, rhs: (f32, f32)) -> Self {
        Self {
            x: self.x + rhs.0,
            y: self.y + rhs.1,
        }
    }
}

impl Add<(i32, i32)> for Vec2 {
    type Output = Self;

    fn add(self, rhs: (i32, i32)) -> Self {
        Self {
            x: self.x + rhs.0 as f32,
            y: self.y + rhs.1 as f32,
        }
    }
}

impl Sub for Vec2 {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self {
        Self {
            x: self.x - rhs.x,
            y: self.y - rhs.y,
        }
    }
}

impl Sub<f32> for Vec2 {
    type Output = Self;

    fn sub(self, rhs: f32) -> Self {
        Self {
            x: self.x - rhs,
            y: self.y - rhs,
        }
    }
}

impl Sub<i32> for Vec2 {
    type Output = Self;

    fn sub(self, rhs: i32) -> Self {
        Self {
            x: self.x - rhs as f32,
            y: self.y - rhs as f32,
        }
    }
}

impl Mul for Vec2 {
    type Output = Self;

    fn mul(self, rhs: Self) -> Self {
        Self {
            x: self.x * rhs.x,
            y: self.y * rhs.y,
        }
    }
}

impl Mul<Mat2> for Vec2 {
    type Output = Self;

    fn mul(self, rhs: Mat2) -> Self {
        Self {
            x: rhs.m[0][0] * self.x + rhs.m[0][1] * self.y,
            y: rhs.m[1][0] * self.x + rhs.m[1][1] * self.y,
        }
    }
}

impl Mul<f32> for Vec2 {
    type Output = Self;

    fn mul(self, rhs: f32) -> Self {
        Self {
            x: self.x * rhs,
            y: self.y * rhs,
        }
    }
}

impl Mul<i32> for Vec2 {
    type Output = Self;

    fn mul(self, rhs: i32) -> Self {
        Self {
            x: self.x * rhs as f32,
            y: self.y * rhs as f32,
        }
    }
}

impl Div for Vec2 {
    type Output = Self;

    verus! {
        fn div(self, rhs: Vec2) -> Self
            requires
                rhs.x > 0.0,
                rhs.y > 0.0,
        {
            Self {
                x: self.x / rhs.x,
                y: self.y / rhs.y,
            }
        }
    }
}

impl Div<f32> for Vec2 {
    type Output = Self;

    verus! {
        fn div(self, rhs: f32) -> Self
            requires
                rhs > 0.0,
        {
            Self {
                x: self.x / rhs,
                y: self.y / rhs,
            }
        }
    }
}

impl Div<i32> for Vec2 {
    type Output = Self;

    verus! {
        fn div(self, rhs: i32) -> Self
            requires
                rhs > 0.0,
        {
            Self {
                x: self.x / rhs as f32,
                y: self.y / rhs as f32,
            }
        }
    }
}

impl Add for Vec3 {
    type Output = Self;

    fn add(self, rhs: Self) -> Self {
        Self {
            x: self.x + rhs.x,
            y: self.y + rhs.y,
            z: self.z + rhs.z,
        }
    }
}

impl Add<f32> for Vec3 {
    type Output = Self;

    fn add(self, rhs: f32) -> Self {
        Self {
            x: self.x + rhs,
            y: self.y + rhs,
            z: self.z + rhs,
        }
    }
}

impl Add<i32> for Vec3 {
    type Output = Self;

    fn add(self, rhs: i32) -> Self {
        self + rhs as f32
    }
}

impl Add<(f32, f32, f32)> for Vec3 {
    type Output = Self;

    fn add(self, rhs: (f32, f32, f32)) -> Self {
        Self {
            x: self.x + rhs.0,
            y: self.y + rhs.1,
            z: self.z + rhs.2,
        }
    }
}

impl Add<(i32, i32, i32)> for Vec3 {
    type Output = Self;

    fn add(self, rhs: (i32, i32, i32)) -> Self {
        self + (rhs.0 as f32, rhs.1 as f32, rhs.2 as f32)
    }
}

impl Sub for Vec3 {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self {
        Self {
            x: self.x - rhs.x,
            y: self.y - rhs.y,
            z: self.z - rhs.z,
        }
    }
}

impl Sub<f32> for Vec3 {
    type Output = Self;

    fn sub(self, rhs: f32) -> Self {
        Self {
            x: self.x - rhs,
            y: self.y - rhs,
            z: self.z - rhs,
        }
    }
}

impl Sub<i32> for Vec3 {
    type Output = Self;

    fn sub(self, rhs: i32) -> Self {
        self - rhs as f32
    }
}

impl Mul for Vec3 {
    type Output = Self;

    fn mul(self, rhs: Self) -> Self {
        Self {
            x: self.x * rhs.x,
            y: self.y * rhs.y,
            z: self.z * rhs.z,
        }
    }
}

impl Mul<f32> for Vec3 {
    type Output = Self;

    fn mul(self, rhs: f32) -> Self {
        Self {
            x: self.x * rhs,
            y: self.y * rhs,
            z: self.z * rhs,
        }
    }
}

impl Mul<i32> for Vec3 {
    type Output = Self;

    fn mul(self, rhs: i32) -> Self {
        self * rhs as f32
    }
}

impl Mul<Mat3> for Vec3 {
    type Output = Self;

    fn mul(self, rhs: Mat3) -> Self {
        Self {
            x: rhs.m[0][0] * self.x + rhs.m[0][1] * self.y + self.z * rhs.m[0][2],
            y: rhs.m[1][0] * self.x + rhs.m[1][1] * self.y + self.z * rhs.m[1][2],
            z: rhs.m[2][0] * self.x + rhs.m[2][1] * self.y + self.z * rhs.m[2][2],
        }
    }
}

impl Div for Vec3 {
    type Output = Self;

    verus! {
        fn div(self, rhs: Self) -> Self
            requires
                rhs.x > 0.0,
                rhs.y > 0.0,
                rhs.z > 0.0,
        {
            Self {
                x: self.x / rhs.x,
                y: self.y / rhs.y,
                z: self.z / rhs.z,
            }
        }
    }
}

impl Div<f32> for Vec3 {
    type Output = Self;

    verus! {
        fn div(self, rhs: f32) -> Self
            requires
                rhs > 0.0,
        {
            Self {
                x: self.x / rhs,
                y: self.y / rhs,
                z: self.z / rhs,
            }
        }
    }
}

impl Div<i32> for Vec3 {
    type Output = Self;

    verus! {
        fn div(self, rhs: i32) -> Self
            requires
                rhs > 0,
        {
            self / rhs as f32
        }
    }
}

#[macro_export]
macro_rules! __math_vec2_impl {
    ($x:expr, $y:expr) => {
        Vec2 {
            x: $x as f32,
            y: $y as f32,
        }
    };

    ($x:expr, $y:expr,) => {
        Vec2 {
            x: $x as f32,
            y: $y as f32,
        }
    };

    ($val:expr) => {
        Vec2 {
            x: $val as f32,
            y: $val as f32,
        }
    };
}

#[macro_export]
macro_rules! __math_vec3_impl {
    ($x:expr, $y:expr, &z:expr) => {
        Vec3 {
            x: $x as f32,
            y: $y as f32,
            z: $z as f32,
        }
    };

    ($x:expr, $y:expr, &z:expr,) => {
        Vec3 {
            x: $x as f32,
            y: $y as f32,
            z: $z as f32,
        }
    };

    ($val:expr) => {
        Vec3 {
            x: $val as f32,
            y: $val as f32,
            z: $val as f32,
        }
    };
}

pub use crate::__math_vec2_impl as vec2;
pub use crate::__math_vec3_impl as vec3;

impl Default for Vec2 {
    fn default() -> Self {
        vec2!(0)
    }
}

impl Vec2 {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn distance(&self, rhs: &Self) -> Option<f32> {
        let result = ((self.x - rhs.x) * (self.y - rhs.y)).sqrt();
        if result.is_nan() { None } else { Some(result) }
    }
}

impl Default for Vec3 {
    fn default() -> Self {
        vec3!(0)
    }
}

impl Vec3 {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn distance(&self, rhs: &Self) -> Option<f32> {
        let result = ((self.x - rhs.x) * (self.y - rhs.y) * (self.z - rhs.z)).sqrt();
        if result.is_nan() { None } else { Some(result) }
    }
}
