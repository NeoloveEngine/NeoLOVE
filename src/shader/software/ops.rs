use super::{Numeric, Slot};
use naga::{BinaryOperator, MathFunction, ScalarKind, UnaryOperator};

#[inline]
pub(super) fn unary(op: UnaryOperator, kind: ScalarKind, value: u32) -> u32 {
    match op {
        UnaryOperator::Negate if kind == ScalarKind::Float => value ^ 0x8000_0000,
        UnaryOperator::Negate => value.wrapping_neg(),
        UnaryOperator::LogicalNot => u32::from(value == 0),
        UnaryOperator::BitwiseNot => !value,
    }
}

#[inline]
pub(super) fn cast(value: u32, from: ScalarKind, to: ScalarKind) -> u32 {
    use ScalarKind::*;
    match (from, to) {
        (Float, Sint) => (f32::from_bits(value) as i32) as u32,
        (Float, Uint) => f32::from_bits(value) as u32,
        (Float, Bool) => u32::from(f32::from_bits(value) != 0.0),
        (Sint, Float) => (value as i32 as f32).to_bits(),
        (Uint | Bool, Float) => (value as f32).to_bits(),
        (Sint | Uint, Bool) => u32::from(value != 0),
        _ => value,
    }
}

#[inline]
pub(super) fn binary(
    r: &mut [u32],
    dst: Slot,
    op: BinaryOperator,
    left: Slot,
    right: Slot,
    lhs: Numeric,
    rhs: Numeric,
) {
    use BinaryOperator::*;
    if op == Multiply && (lhs.columns > 1 || rhs.columns > 1) && left.len > 1 && right.len > 1 {
        matrix_product(r, dst, left.at, right.at, lhs, rhs);
        return;
    }
    for i in 0..dst.len {
        let a = r[left.at + if left.len == 1 { 0 } else { i }];
        let b = r[right.at + if right.len == 1 { 0 } else { i }];
        r[dst.at + i] = if lhs.kind == ScalarKind::Float {
            let x = f32::from_bits(a);
            let y = f32::from_bits(b);
            match op {
                Add => (x + y).to_bits(),
                Subtract => (x - y).to_bits(),
                Multiply => (x * y).to_bits(),
                Divide => (x / y).to_bits(),
                Modulo => (x % y).to_bits(),
                Equal => u32::from(x == y),
                NotEqual => u32::from(x != y),
                Less => u32::from(x < y),
                LessEqual => u32::from(x <= y),
                Greater => u32::from(x > y),
                GreaterEqual => u32::from(x >= y),
                _ => unreachable!("validated floating-point operator"),
            }
        } else {
            let signed = lhs.kind == ScalarKind::Sint;
            let x = a as i32;
            let y = b as i32;
            match op {
                Add => a.wrapping_add(b),
                Subtract => a.wrapping_sub(b),
                Multiply => a.wrapping_mul(b),
                Divide if signed => x.checked_div(y).unwrap_or(0) as u32,
                Divide => a.checked_div(b).unwrap_or(0),
                Modulo if signed => x.checked_rem(y).unwrap_or(0) as u32,
                Modulo => a.checked_rem(b).unwrap_or(0),
                Equal => u32::from(a == b),
                NotEqual => u32::from(a != b),
                Less => u32::from(if signed { x < y } else { a < b }),
                LessEqual => u32::from(if signed { x <= y } else { a <= b }),
                Greater => u32::from(if signed { x > y } else { a > b }),
                GreaterEqual => u32::from(if signed { x >= y } else { a >= b }),
                And | LogicalAnd => a & b,
                InclusiveOr | LogicalOr => a | b,
                ExclusiveOr => a ^ b,
                ShiftLeft => a.wrapping_shl(b),
                ShiftRight if signed => x.wrapping_shr(b) as u32,
                ShiftRight => a.wrapping_shr(b),
            }
        };
    }
}

fn matrix_product(r: &mut [u32], dst: Slot, left: usize, right: usize, lhs: Numeric, rhs: Numeric) {
    // GLSL matrices are column-major. Treat each vector as a single row or
    // column according to the side of the multiply.
    let (rows, inner, cols) = if lhs.columns > 1 {
        (lhs.rows, lhs.columns, rhs.columns)
    } else {
        (1, lhs.rows, rhs.columns)
    };
    for col in 0..cols {
        for row in 0..rows {
            let mut sum = 0.0;
            for i in 0..inner {
                sum += f32::from_bits(r[left + i * rows + row])
                    * f32::from_bits(r[right + col * inner + i]);
            }
            r[dst.at + col * rows + row] = sum.to_bits();
        }
    }
}

pub(super) fn supports_math(fun: MathFunction) -> bool {
    use MathFunction::*;
    matches!(
        fun,
        Abs | Min
            | Max
            | Clamp
            | Saturate
            | Cos
            | Cosh
            | Sin
            | Sinh
            | Tan
            | Tanh
            | Acos
            | Asin
            | Atan
            | Atan2
            | Asinh
            | Acosh
            | Atanh
            | Radians
            | Degrees
            | Ceil
            | Floor
            | Round
            | Fract
            | Trunc
            | Exp
            | Exp2
            | Log
            | Log2
            | Pow
            | Dot
            | Outer
            | Cross
            | Distance
            | Length
            | Normalize
            | FaceForward
            | Reflect
            | Refract
            | Sign
            | Fma
            | Mix
            | Step
            | SmoothStep
            | Sqrt
            | InverseSqrt
            | Transpose
            | Determinant
    )
}

#[inline]
pub(super) fn math(
    r: &mut [u32],
    dst: Slot,
    op: MathFunction,
    args: [Slot; 3],
    ty: Numeric,
    factor: ScalarKind,
) {
    use MathFunction::*;
    match op {
        Dot | Outer | Cross | Distance | Length | Normalize | FaceForward | Reflect | Refract
        | Transpose | Determinant => {
            vector_math(r, dst, op, args, ty);
            return;
        }
        _ => {}
    }

    for i in 0..dst.len {
        let [a, b, c] = args.map(|src| r[src.at + if src.len == 1 { 0 } else { i }]);
        r[dst.at + i] = if ty.kind == ScalarKind::Float {
            let (x, y, z) = (f32::from_bits(a), f32::from_bits(b), f32::from_bits(c));
            match op {
                Abs => x.abs(),
                Min => x.min(y),
                Max => x.max(y),
                Clamp => x.max(y).min(z),
                Saturate => x.clamp(0.0, 1.0),
                Cos => x.cos(),
                Cosh => x.cosh(),
                Sin => x.sin(),
                Sinh => x.sinh(),
                Tan => x.tan(),
                Tanh => x.tanh(),
                Acos => x.acos(),
                Asin => x.asin(),
                Atan => x.atan(),
                Atan2 => x.atan2(y),
                Asinh => x.asinh(),
                Acosh => x.acosh(),
                Atanh => x.atanh(),
                Radians => x.to_radians(),
                Degrees => x.to_degrees(),
                Ceil => x.ceil(),
                Floor => x.floor(),
                Round => x.round_ties_even(),
                Fract => x - x.floor(),
                Trunc => x.trunc(),
                Exp => x.exp(),
                Exp2 => x.exp2(),
                Log => x.ln(),
                Log2 => x.log2(),
                Pow => x.powf(y),
                Sign => (i32::from(x > 0.0) - i32::from(x < 0.0)) as f32,
                Fma => x.mul_add(y, z),
                Mix if factor == ScalarKind::Bool => {
                    if c != 0 {
                        y
                    } else {
                        x
                    }
                }
                Mix => x * (1.0 - z) + y * z,
                Step => {
                    if y < x {
                        0.0
                    } else {
                        1.0
                    }
                }
                SmoothStep => {
                    let t = ((z - x) / (y - x)).clamp(0.0, 1.0);
                    t * t * (3.0 - 2.0 * t)
                }
                Sqrt => x.sqrt(),
                InverseSqrt => 1.0 / x.sqrt(),
                _ => unreachable!("supported floating-point shader math"),
            }
            .to_bits()
        } else if ty.kind == ScalarKind::Sint {
            let (x, y, z) = (a as i32, b as i32, c as i32);
            match op {
                Abs => x.wrapping_abs() as u32,
                Min => x.min(y) as u32,
                Max => x.max(y) as u32,
                Clamp => x.max(y).min(z) as u32,
                Sign => x.signum() as u32,
                Mix => {
                    if c != 0 {
                        b
                    } else {
                        a
                    }
                }
                _ => unreachable!("supported signed shader math"),
            }
        } else {
            match op {
                Min => a.min(b),
                Max => a.max(b),
                Clamp => a.max(b).min(c),
                Mix => {
                    if c != 0 {
                        b
                    } else {
                        a
                    }
                }
                _ => unreachable!("supported unsigned shader math"),
            }
        };
    }
}

fn vector_math(r: &mut [u32], dst: Slot, op: MathFunction, [a, b, c]: [Slot; 3], ty: Numeric) {
    use MathFunction::*;
    let get = |s: Slot, i| f32::from_bits(r[s.at + i]);
    let dot = |s, t| (0..a.len).map(|i| get(s, i) * get(t, i)).sum::<f32>();
    let mut output = [0.0f32; 16];
    match op {
        Dot => output[0] = dot(a, b),
        Length => output[0] = dot(a, a).sqrt(),
        Distance => {
            output[0] = (0..a.len)
                .map(|i| {
                    let delta = get(a, i) - get(b, i);
                    delta * delta
                })
                .sum::<f32>()
                .sqrt();
        }
        Normalize => {
            let inverse_length = 1.0 / dot(a, a).sqrt();
            for (i, value) in output[..dst.len].iter_mut().enumerate() {
                *value = get(a, i) * inverse_length;
            }
        }
        Reflect | Refract | FaceForward => {
            let incident_dot_normal = dot(a, b);
            let (scale_a, scale_b) = match op {
                Reflect => (1.0, -2.0 * incident_dot_normal),
                FaceForward if dot(c, b) < 0.0 => (1.0, 0.0),
                FaceForward => (-1.0, 0.0),
                _ => {
                    let eta = get(c, 0);
                    let k = 1.0 - eta * eta * (1.0 - incident_dot_normal * incident_dot_normal);
                    if k < 0.0 {
                        r[dst.at..][..dst.len].fill(0);
                        return;
                    }
                    (eta, -(eta * incident_dot_normal + k.sqrt()))
                }
            };
            for (i, value) in output[..dst.len].iter_mut().enumerate() {
                *value = get(a, i) * scale_a + get(b, i) * scale_b;
            }
        }
        Cross => {
            for (i, value) in output[..3].iter_mut().enumerate() {
                let j = (i + 1) % 3;
                let k = (i + 2) % 3;
                *value = get(a, j) * get(b, k) - get(a, k) * get(b, j);
            }
        }
        Outer => {
            for col in 0..b.len {
                for row in 0..a.len {
                    output[col * a.len + row] = get(a, row) * get(b, col);
                }
            }
        }
        Transpose => {
            for col in 0..ty.columns {
                for row in 0..ty.rows {
                    output[row * ty.columns + col] = get(a, col * ty.rows + row);
                }
            }
        }
        Determinant => {
            // Pivoted elimination on matrices of at most four rows.
            let mut matrix: [[f32; 4]; 4] = [[0.0; 4]; 4];
            for (row, row_values) in matrix[..ty.rows].iter_mut().enumerate() {
                for (col, value) in row_values[..ty.columns].iter_mut().enumerate() {
                    *value = get(a, col * ty.rows + row);
                }
            }
            let mut determinant = 1.0;
            for col in 0..ty.columns {
                let mut pivot = col;
                for row in col + 1..ty.rows {
                    if matrix[row][col].abs() > matrix[pivot][col].abs() {
                        pivot = row;
                    }
                }
                if pivot != col {
                    matrix.swap(pivot, col);
                    determinant = -determinant;
                }
                let p = matrix[col][col];
                determinant *= p;
                if p == 0.0 {
                    break;
                }
                for row in col + 1..ty.rows {
                    let ratio = matrix[row][col] / p;
                    for k in col + 1..ty.columns {
                        matrix[row][k] -= matrix[col][k] * ratio;
                    }
                }
            }
            output[0] = determinant;
        }
        _ => unreachable!("supported shader vector math"),
    }
    for (dest, value) in r[dst.at..][..dst.len].iter_mut().zip(output) {
        *dest = value.to_bits();
    }
}
