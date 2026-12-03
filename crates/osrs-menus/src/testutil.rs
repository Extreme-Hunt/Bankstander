//! Encoders for synthetic item and NPC definitions. No Jagex data is used in tests.

/// A definition under construction: opcodes and their payloads, ended by `done`.
#[derive(Default, Clone)]
pub struct Def(pub Vec<u8>);

impl Def {
    pub fn new() -> Def {
        Def::default()
    }
    pub fn op(mut self, op: u8) -> Def {
        self.0.push(op);
        self
    }
    pub fn u8(mut self, v: u8) -> Def {
        self.0.push(v);
        self
    }
    pub fn u16(mut self, v: u16) -> Def {
        self.0.extend(v.to_be_bytes());
        self
    }
    pub fn u24(mut self, v: u32) -> Def {
        self.0.extend(&v.to_be_bytes()[1..]);
        self
    }
    pub fn i32(mut self, v: i32) -> Def {
        self.0.extend(v.to_be_bytes());
        self
    }
    pub fn i64(mut self, v: i64) -> Def {
        self.0.extend(v.to_be_bytes());
        self
    }
    /// A 0-terminated string (ASCII in tests).
    pub fn s(mut self, v: &str) -> Def {
        self.0.extend(v.bytes());
        self.0.push(0);
        self
    }
    pub fn name(self, n: &str) -> Def {
        self.op(2).s(n)
    }
    /// Opcode 249 with string params.
    pub fn params(self, ps: &[(u32, &str)]) -> Def {
        let mut d = self.op(249).u8(ps.len() as u8);
        for &(id, v) in ps {
            d = d.u8(1).u24(id).s(v);
        }
        d
    }
    pub fn done(mut self) -> Vec<u8> {
        self.0.push(0);
        self.0
    }
}
