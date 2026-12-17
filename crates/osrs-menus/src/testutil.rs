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

/// An item definition using every opcode the decoder knows, then Rub, Light and its name.
pub fn every_item_opcode() -> Vec<u8> {
    let mut d = Def::new();
    for op in [1, 4, 5, 6, 7, 8, 24, 26, 78, 79, 90, 91, 92, 93, 94, 95, 97, 99, 110, 111, 112, 139, 148] {
        d = d.op(op).u16(0x0102);
    }
    d = d.op(3).s("Examine text").op(9).s("unknown");
    for op in [11, 15, 16, 65, 160, 251] {
        d = d.op(op);
    }
    d = d.op(12).i32(1_000_000);
    for op in [13, 14, 27, 42, 113, 114, 115] {
        d = d.op(op).u8(0xff);
    }
    d = d.op(23).u16(1).u8(2).op(25).u16(1).u8(2);
    for op in [40, 41] {
        d = d.op(op).u8(2).u16(1).u16(2).u16(3).u16(4);
    }
    // Sub-ops for op 1: two entries, then the 0 end marker.
    d = d.op(43).u8(0).u8(1).s("Sub A").u8(2).s("Sub B").u8(0);
    d = d.op(44).i32(70_000);
    for op in [45, 48] {
        d = d.op(op).i32(70_000).u8(3);
    }
    for op in [46, 47, 49, 50, 51, 52, 53, 54] {
        d = d.op(op).i32(70_000);
    }
    d = d.op(75).u16(0xfffe);
    for op in 100..110 {
        d = d.op(op).u16(1).u16(2);
    }
    d = d.op(161).u16(3).u16(1).u16(2).u16(3);
    d = d.op(200).u8(1).u8(2).s("Ground sub");
    d = d.op(201).u8(1).u16(2).u16(3).i32(4).i32(5).s("Conditional");
    d = d.op(202).u8(1).u16(2).u16(3).u16(4).i32(5).i32(6).s("Conditional sub");
    // Params of all three kinds.
    d = d.op(249).u8(3).u8(0).u24(1).i32(7).u8(2).u24(2).i64(8).u8(1).u24(451).s("Teleport");
    d.op(36).s("Rub").op(30).s("Light").name("Amulet of glory(4)").done()
}

/// An NPC definition using every opcode the decoder knows, then Trade and its name.
pub fn every_npc_opcode() -> Vec<u8> {
    let mut d = Def::new();
    for op in [1, 60] {
        d = d.op(op).u8(2).u16(1).u16(2);
    }
    for op in [61, 62] {
        d = d.op(op).u8(2).i32(70_000).i32(70_001);
    }
    d = d.op(12).u8(1);
    for op in [13, 14, 15, 16, 18, 42, 74, 75, 76, 77, 78, 79, 95, 97, 98, 103, 114, 116, 124, 126, 146] {
        d = d.op(op).u16(0x0102);
    }
    for op in [17, 115, 117] {
        d = d.op(op).u16(1).u16(2).u16(3).u16(4);
    }
    for op in [40, 41] {
        d = d.op(op).u8(1).u16(1).u16(2);
    }
    for op in [93, 99, 107, 109, 111, 122, 123, 129, 130, 145, 147] {
        d = d.op(op);
    }
    d = d.op(100).u8(0xff).op(101).u8(0x7f);
    // Head icons: bits 0 and 2 set; a big smart (short, then int form) and a short smart each.
    d = d.op(102).u8(0b101).u16(5).u8(3).i32(0x8001_0000u32 as i32).u16(0x8005);
    // Transforms: two configs (length 1 means 2 entries), then with a default.
    d = d.op(106).u16(0xffff).u16(3).u8(1).u16(10).u16(0xffff);
    d = d.op(118).u16(1).u16(0xffff).u16(7).u8(2).u16(10).u16(11).u16(12);
    d = d.params(&[(1, "x")]);
    d = d.op(251).u8(1).u8(2).s("Sub");
    d = d.op(252).u8(1).u16(2).u16(3).i32(4).i32(5).s("Conditional");
    d = d.op(253).u8(1).u16(2).u16(3).u16(4).i32(5).i32(6).s("Conditional sub");
    d.op(31).s("Trade").name("Shop keeper").done()
}

/// An object definition using every opcode the decoder knows, then Travel, Prune and its name.
pub fn every_object_opcode() -> Vec<u8> {
    let mut d = Def::new();
    d = d.op(1).u8(2).u16(1).u8(10).u16(2).u8(22);
    d = d.op(5).u8(2).u16(1).u16(2);
    d = d.op(6).u8(2).i32(70_000).u8(10).i32(70_001).u8(22);
    d = d.op(7).u8(1).i32(70_000);
    for op in [17, 18, 21, 22, 23, 27, 62, 64, 73, 74, 89, 90, 94] {
        d = d.op(op);
    }
    for op in [14, 15, 19, 28, 29, 39, 69, 75, 81, 91, 95, 96] {
        d = d.op(op).u8(0x81);
    }
    for op in [24, 42, 61, 65, 66, 67, 68, 70, 71, 72, 82] {
        d = d.op(op).u16(0x0102);
    }
    for op in [40, 41] {
        d = d.op(op).u8(1).u16(1).u16(2);
    }
    d = d.op(78).u16(1).u8(2).u8(3);
    d = d.op(79).u16(1).u16(2).u8(3).u8(4).u8(2).u16(5).u16(6);
    // Transforms: two ids (length 1), then with a default.
    d = d.op(77).u16(0xffff).u16(3).u8(1).u16(10).u16(0xffff);
    d = d.op(92).u16(1).u16(0xffff).u16(7).u8(2).u16(10).u16(11).u16(12);
    d = d.op(93).u8(1).u16(2).u8(3).u16(4);
    d = d.op(97).u16(1).u16(2).u8(1).u24(70_000).u24(0xff_ffff);
    d = d.op(98).u16(1).u16(2).u24(5).u8(0).u24(70_000);
    d = d.op(100).u8(1).u8(2).s("Sub");
    d = d.op(101).u8(1).u16(2).u16(3).i32(4).i32(5).s("Conditional");
    d = d.op(102).u8(1).u16(2).u16(3).u16(4).i32(5).i32(6).s("Conditional sub");
    d = d.params(&[(1, "x")]);
    d.op(30).s("Travel").op(34).s("Prune").name("Spirit tree").done()
}
