use std::collections::HashSet;

use anyhow::{Context, Result, bail, ensure};
use glam::{Mat4, Quat, Vec3, Vec4};
use gltf::{
    accessor::{DataType, Dimensions},
    animation::{Interpolation, Property, util::ReadOutputs},
    scene::Transform,
};

use super::{Clip, Node};

#[derive(Clone, Copy, Debug)]
pub(super) enum LocalTransform {
    Matrix(Mat4),
    Trs {
        translation: Vec3,
        rotation: Quat,
        scale: Vec3,
    },
}

impl LocalTransform {
    pub(super) fn read(transform: Transform) -> Result<Self> {
        Ok(match transform {
            Transform::Matrix { matrix } => {
                ensure!(
                    matrix[0][3] == 0.0
                        && matrix[1][3] == 0.0
                        && matrix[2][3] == 0.0
                        && matrix[3][3] == 1.0,
                    "expected affine glTF node matrix"
                );
                let matrix = Mat4::from_cols_array_2d(&matrix);
                ensure!(matrix.is_finite(), "non-finite glTF node matrix");
                Self::Matrix(matrix)
            }
            Transform::Decomposed {
                translation,
                rotation,
                scale,
            } => {
                let translation = Vec3::from_array(translation);
                let scale = Vec3::from_array(scale);
                ensure!(
                    translation.is_finite() && scale.is_finite(),
                    "non-finite glTF node TRS"
                );
                Self::Trs {
                    translation,
                    rotation: normalized_quat(Vec4::from_array(rotation))?,
                    scale,
                }
            }
        })
    }

    pub(super) fn matrix(self) -> Mat4 {
        match self {
            Self::Matrix(matrix) => matrix,
            Self::Trs {
                translation,
                rotation,
                scale,
            } => Mat4::from_scale_rotation_translation(scale, rotation, translation),
        }
    }

    pub(super) fn blend(self, to: Self, weight: f32) -> Self {
        match (self, to) {
            (
                Self::Trs {
                    translation,
                    rotation,
                    scale,
                },
                Self::Trs {
                    translation: t,
                    rotation: r,
                    scale: s,
                },
            ) => Self::Trs {
                translation: translation.lerp(t, weight),
                rotation: rotation.slerp(r, weight).normalize(),
                scale: scale.lerp(s, weight),
            },
            // Matrix nodes cannot have animated channels, so both matrices are identical.
            _ => self,
        }
    }
}

fn normalized_quat(value: Vec4) -> Result<Quat> {
    let length = value.length();
    ensure!(
        length.is_finite() && length > 0.0,
        "invalid glTF quaternion"
    );
    Ok(Quat::from_vec4(value / length))
}

#[derive(Clone, Debug)]
pub(super) struct Track {
    pub(super) node: usize,
    property: Property,
    interpolation: Interpolation,
    times: Vec<f32>,
    values: Vec<Vec4>,
}

impl Track {
    pub(super) fn apply(&self, time: f32, transform: &mut LocalTransform) -> Result<()> {
        let LocalTransform::Trs {
            translation,
            rotation,
            scale,
        } = transform
        else {
            bail!("glTF animation targets a matrix node");
        };
        let upper = self.times.partition_point(|&key| key <= time);
        let cubic = self.interpolation == Interpolation::CubicSpline;
        let key = |i: usize| self.values[if cubic { i * 3 + 1 } else { i }];
        let value = if upper == 0 {
            key(0)
        } else if upper == self.times.len() || self.interpolation == Interpolation::Step {
            key(upper - 1)
        } else {
            let lower = upper - 1;
            let step = self.times[upper] - self.times[lower];
            let t = ((time - self.times[lower]) / step).clamp(0.0, 1.0);
            let a = key(lower);
            let b = key(upper);
            if cubic {
                // glTF stores in-tangent, value, out-tangent in that order.
                let out = self.values[lower * 3 + 2];
                let incoming = self.values[upper * 3];
                let t2 = t * t;
                let t3 = t2 * t;
                (2.0 * t3 - 3.0 * t2 + 1.0) * a
                    + ((t3 - 2.0 * t2 + t) * step) * out
                    + (-2.0 * t3 + 3.0 * t2) * b
                    + ((t3 - t2) * step) * incoming
            } else if self.property == Property::Rotation {
                normalized_quat(a)?.slerp(normalized_quat(b)?, t).into()
            } else {
                a.lerp(b, t)
            }
        };
        ensure!(value.is_finite(), "non-finite glTF animation output");
        match self.property {
            Property::Translation => *translation = value.truncate(),
            Property::Scale => *scale = value.truncate(),
            Property::Rotation => *rotation = normalized_quat(value)?,
            Property::MorphTargetWeights => unreachable!("rejected during import"),
        }
        Ok(())
    }
}

pub(super) fn read_clip(
    clip: gltf::Animation<'_>,
    nodes: &[Node],
    buffers: &[Vec<u8>],
) -> Result<Clip> {
    let mut tracks = Vec::new();
    let mut targets = HashSet::new();
    let mut duration = 0.0_f32;
    for channel in clip.channels() {
        let target = channel.target();
        let node = target.node().index();
        let property = target.property();
        ensure!(
            !matches!(nodes[node].rest, LocalTransform::Matrix(_)),
            "glTF animation targets matrix node {node}"
        );
        let kind = match property {
            Property::Translation | Property::Scale => Dimensions::Vec3,
            Property::Rotation => Dimensions::Vec4,
            Property::MorphTargetWeights => bail!("glTF morph target animation is not supported"),
        };
        ensure!(
            targets.insert((node, property as u8)),
            "duplicate glTF animation channel for node {node}"
        );
        let sampler = channel.sampler();
        let input = sampler.input();
        let output = sampler.output();
        let interpolation = sampler.interpolation();
        let cubic = interpolation == Interpolation::CubicSpline;
        ensure!(
            input.data_type() == DataType::F32
                && input.dimensions() == Dimensions::Scalar
                && !input.normalized(),
            "invalid glTF animation times accessor"
        );
        ensure!(
            output.dimensions() == kind,
            "invalid glTF animation values dimensions"
        );
        ensure!(
            (output.data_type() == DataType::F32 && !output.normalized())
                || (property == Property::Rotation
                    && !cubic
                    && output.normalized()
                    && matches!(
                        output.data_type(),
                        DataType::U8 | DataType::U16 | DataType::I8 | DataType::I16
                    )),
            "invalid glTF animation values component type"
        );
        ensure!(
            !cubic || input.count() >= 2,
            "glTF cubic spline needs at least two keys"
        );
        ensure!(
            input.count().checked_mul(if cubic { 3 } else { 1 }) == Some(output.count()),
            "glTF animation key count mismatch"
        );
        let reader = channel.reader(|buffer| Some(&buffers[buffer.index()]));
        let times = reader
            .read_inputs()
            .context("invalid glTF animation times")?
            .collect::<Vec<_>>();
        ensure!(
            !times.is_empty()
                && times.iter().all(|t| t.is_finite() && *t >= 0.0)
                && times.windows(2).all(|pair| pair[0] < pair[1]),
            "glTF animation times must be finite, nonnegative, and strictly increasing"
        );
        duration = duration.max(times[times.len() - 1]);
        let values = match reader
            .read_outputs()
            .context("invalid glTF animation values")?
        {
            ReadOutputs::Translations(v) | ReadOutputs::Scales(v) => v
                .map(|v| Vec3::from_array(v).extend(0.0))
                .collect::<Vec<_>>(),
            ReadOutputs::Rotations(v) => v.into_f32().map(Vec4::from_array).collect(),
            ReadOutputs::MorphTargetWeights(_) => unreachable!("rejected before reading"),
        };
        ensure!(
            values.len() == output.count() && values.iter().all(|v| v.is_finite()),
            "invalid glTF animation values"
        );
        if property == Property::Rotation {
            for &value in values
                .iter()
                .skip(usize::from(cubic))
                .step_by(if cubic { 3 } else { 1 })
            {
                normalized_quat(value)?;
            }
        }
        tracks.push(Track {
            node,
            property,
            interpolation,
            times,
            values,
        });
    }
    Ok(Clip {
        name: clip.name().map(str::to_owned),
        duration,
        tracks,
    })
}
