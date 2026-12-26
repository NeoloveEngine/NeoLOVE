//! Values that games send: numbers, texts, lists, tables, players and entities.
use crate::bits::{Reader, Writer};

/// How deep tables may be in each other.
const DEPTH: u32 = 24;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Val {
    #[default]
    Nil,
    Bool(bool),
    Int(i64),
    Num(f64),
    Text(String),
    Bytes(Vec<u8>),
    List(Vec<Val>),
    Map(Vec<(Val, Val)>),
    /// A networked entity by its number.
    Entity(u32),
    Player(u8),
}

impl Val {
    /// Whole numbers become `Int`, which is shorter.
    pub fn number(value: f64) -> Self {
        if value.fract() == 0.0 && value.abs() < 9.0e15 {
            Val::Int(value as i64)
        } else {
            Val::Num(value)
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Val::Int(value) => Some(*value as f64),
            Val::Num(value) => Some(*value),
            _ => None,
        }
    }
    pub fn write(&self, out: &mut Writer) {
        match self {
            Val::Nil => out.bits(0, 4),
            Val::Bool(value) => out.bits(1 + u64::from(*value), 4),
            Val::Int(value) => {
                out.bits(3, 4);
                out.int(*value);
            }
            Val::Num(value) => {
                let short = *value as f32;
                if f64::from(short) == *value || value.is_nan() {
                    out.bits(4, 4);
                    out.f32(short);
                } else {
                    out.bits(5, 4);
                    out.f64(*value);
                }
            }
            Val::Text(text) => {
                out.bits(6, 4);
                out.text(text);
            }
            Val::Bytes(bytes) => {
                out.bits(7, 4);
                out.bytes(bytes);
            }
            Val::List(items) => {
                out.bits(8, 4);
                out.uint(items.len() as u64);
                for item in items {
                    item.write(out);
                }
            }
            Val::Map(pairs) => {
                out.bits(9, 4);
                out.uint(pairs.len() as u64);
                for (key, value) in pairs {
                    key.write(out);
                    value.write(out);
                }
            }
            Val::Entity(id) => {
                out.bits(10, 4);
                out.uint(u64::from(*id));
            }
            Val::Player(id) => {
                out.bits(11, 4);
                out.bits(u64::from(*id), 8);
            }
        }
    }
    pub fn read(from: &mut Reader) -> Option<Self> {
        Self::read_in(from, 0)
    }
    fn read_in(from: &mut Reader, depth: u32) -> Option<Self> {
        if depth > DEPTH {
            return None;
        }
        Some(match from.bits(4)? {
            0 => Val::Nil,
            1 => Val::Bool(false),
            2 => Val::Bool(true),
            3 => Val::Int(from.int()?),
            4 => Val::Num(f64::from(from.f32()?)),
            5 => Val::Num(from.f64()?),
            6 => Val::Text(from.text()?),
            7 => Val::Bytes(from.bytes()?),
            8 => {
                // Every item takes at least four bits.
                let count = usize::try_from(from.uint()?).ok()?;
                if count > from.left() / 4 {
                    return None;
                }
                let mut items = Vec::new();
                for _ in 0..count {
                    items.push(Self::read_in(from, depth + 1)?);
                }
                Val::List(items)
            }
            9 => {
                let count = usize::try_from(from.uint()?).ok()?;
                if count > from.left() / 8 {
                    return None;
                }
                let mut pairs = Vec::new();
                for _ in 0..count {
                    let key = Self::read_in(from, depth + 1)?;
                    // A table can't have these as keys.
                    if matches!(key, Val::Nil) || matches!(key, Val::Num(n) if n.is_nan()) {
                        return None;
                    }
                    pairs.push((key, Self::read_in(from, depth + 1)?));
                }
                Val::Map(pairs)
            }
            10 => Val::Entity(u32::try_from(from.uint()?).ok()?),
            11 => Val::Player(from.bits(8)? as u8),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_survive() {
        let value = Val::Map(vec![
            (
                Val::Text("at".into()),
                Val::List(vec![Val::Num(0.1), Val::Num(0.5), Val::Int(-3)]),
            ),
            (Val::Int(7), Val::Bool(true)),
            (Val::Text("who".into()), Val::Player(3)),
            (Val::Text("what".into()), Val::Entity(90000)),
            (Val::Text("raw".into()), Val::Bytes(vec![0, 255])),
            (Val::Text("none".into()), Val::Nil),
        ]);
        let mut out = Writer::new();
        value.write(&mut out);
        assert_eq!(Val::read(&mut Reader::new(&out.finish())), Some(value));
        assert_eq!(Val::number(4.0), Val::Int(4));
    }

    #[test]
    fn hostile_input_fails_quietly() {
        // A list that claims to be endless, and lists in lists without end.
        let mut out = Writer::new();
        out.bits(8, 4);
        out.uint(u64::MAX);
        assert_eq!(Val::read(&mut Reader::new(&out.finish())), None);
        let mut out = Writer::new();
        for _ in 0..1000 {
            out.bits(8, 4);
            out.uint(1);
        }
        assert_eq!(Val::read(&mut Reader::new(&out.finish())), None);
        let mut seed = 1u64;
        for _ in 0..20_000 {
            let bytes: Vec<u8> = (0..40)
                .map(|_| {
                    seed = seed
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    (seed >> 56) as u8
                })
                .collect();
            let _ = Val::read(&mut Reader::new(&bytes));
        }
    }
}
