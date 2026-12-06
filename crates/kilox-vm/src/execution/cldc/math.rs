// SPDX-License-Identifier: GPL-3.0-only
//! Numeric operations from the CLDC 1.1 java.lang.Math API.

use std::cmp::Ordering;

use crate::execution::vm::{
    double_result, error, float_result, Op, PrepareError, PrepareErrorKind, Value, ValueType,
};

pub(in crate::execution) const CLASS_NAME: &[u8] = b"java/lang/Math";

pub(in crate::execution) fn read_constant(
    op: Op,
    name: &[u8],
    descriptor: &[u8],
    pc: usize,
) -> Result<Op, PrepareError> {
    let value = match (name, descriptor) {
        (b"E", b"D") => std::f64::consts::E,
        (b"PI", b"D") => std::f64::consts::PI,
        _ => return Err(error(pc, PrepareErrorKind::UnresolvedField)),
    };
    if !matches!(op, Op::GetStatic(_)) {
        return Err(error(pc, PrepareErrorKind::InvalidFieldReference));
    }
    Ok(Op::PushDouble(value.to_bits()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum MathCall {
    Abs(ValueType),
    Min(ValueType),
    Max(ValueType),
    Ceil,
    Floor,
    Sqrt,
    Sin,
    Cos,
    Tan,
    ToRadians,
    ToDegrees,
}

impl MathCall {
    pub(in crate::execution) fn resolve(
        owner: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Self> {
        if owner != CLASS_NAME {
            return None;
        }
        use ValueType::{Double, Float, Int, Long};
        Some(match (name, descriptor) {
            (b"abs", b"(I)I") => Self::Abs(Int),
            (b"abs", b"(J)J") => Self::Abs(Long),
            (b"abs", b"(F)F") => Self::Abs(Float),
            (b"abs", b"(D)D") => Self::Abs(Double),
            (b"min", b"(II)I") => Self::Min(Int),
            (b"min", b"(JJ)J") => Self::Min(Long),
            (b"min", b"(FF)F") => Self::Min(Float),
            (b"min", b"(DD)D") => Self::Min(Double),
            (b"max", b"(II)I") => Self::Max(Int),
            (b"max", b"(JJ)J") => Self::Max(Long),
            (b"max", b"(FF)F") => Self::Max(Float),
            (b"max", b"(DD)D") => Self::Max(Double),
            (b"ceil", b"(D)D") => Self::Ceil,
            (b"floor", b"(D)D") => Self::Floor,
            (b"sqrt", b"(D)D") => Self::Sqrt,
            (b"sin", b"(D)D") => Self::Sin,
            (b"cos", b"(D)D") => Self::Cos,
            (b"tan", b"(D)D") => Self::Tan,
            (b"toRadians", b"(D)D") => Self::ToRadians,
            (b"toDegrees", b"(D)D") => Self::ToDegrees,
            _ => return None,
        })
    }

    pub(in crate::execution) fn value_type(self) -> ValueType {
        match self {
            Self::Abs(kind) | Self::Min(kind) | Self::Max(kind) => kind,
            _ => ValueType::Double,
        }
    }

    pub(in crate::execution) fn arity(self) -> usize {
        if matches!(self, Self::Min(_) | Self::Max(_)) {
            2
        } else {
            1
        }
    }

    pub(in crate::execution) fn evaluate(self, arguments: &[Value]) -> Value {
        match (self, arguments) {
            (Self::Abs(_), [Value::Int(value)]) => Value::Int(value.wrapping_abs()),
            (Self::Abs(_), [Value::Long(value)]) => Value::Long(value.wrapping_abs()),
            (Self::Abs(_), [Value::Float(bits)]) => float_result(f32::from_bits(*bits).abs()),
            (Self::Min(_), [Value::Int(a), Value::Int(b)]) => Value::Int(*a.min(b)),
            (Self::Max(_), [Value::Int(a), Value::Int(b)]) => Value::Int(*a.max(b)),
            (Self::Min(_), [Value::Long(a), Value::Long(b)]) => Value::Long(*a.min(b)),
            (Self::Max(_), [Value::Long(a), Value::Long(b)]) => Value::Long(*a.max(b)),
            (Self::Min(_) | Self::Max(_), [Value::Float(a), Value::Float(b)]) => {
                let (a, b) = (f32::from_bits(*a), f32::from_bits(*b));
                float_result(if a.is_nan() || b.is_nan() {
                    f32::NAN
                } else if self.keep_first(a.total_cmp(&b)) {
                    a
                } else {
                    b
                })
            }
            (Self::Min(_) | Self::Max(_), [Value::Double(a), Value::Double(b)]) => {
                let (a, b) = (f64::from_bits(*a), f64::from_bits(*b));
                double_result(if a.is_nan() || b.is_nan() {
                    f64::NAN
                } else if self.keep_first(a.total_cmp(&b)) {
                    a
                } else {
                    b
                })
            }
            (_, [Value::Double(bits)]) => self.evaluate_double(*bits),
            _ => unreachable!("verified Math arguments"),
        }
    }

    // NaNs have been handled separately. The IEEE total order then resolves
    // the signed-zero tie required by CLDC's floating min and max.
    fn keep_first(self, order: Ordering) -> bool {
        match self {
            Self::Min(_) => !order.is_gt(),
            Self::Max(_) => !order.is_lt(),
            _ => unreachable!("numeric minimum or maximum"),
        }
    }

    fn evaluate_double(self, bits: u64) -> Value {
        let value = f64::from_bits(bits);
        double_result(match self {
            Self::Abs(_) => value.abs(),
            Self::Ceil | Self::Floor if value.is_nan() => return Value::Double(bits),
            Self::Ceil => value.ceil(),
            Self::Floor => value.floor(),
            Self::Sqrt => value.sqrt(),
            Self::Sin | Self::Tan if value == 0.0 => return Value::Double(bits),
            Self::Sin => value.sin(),
            Self::Cos => value.cos(),
            Self::Tan => value.tan(),
            Self::ToRadians => value.to_radians(),
            Self::ToDegrees => value.to_degrees(),
            Self::Min(_) | Self::Max(_) => unreachable!("verified unary Math operation"),
        })
    }
}
