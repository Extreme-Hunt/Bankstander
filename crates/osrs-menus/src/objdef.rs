//! Object (loc) definitions (index 2, group 6; one file per object id).
//!
//! The opcode table follows RuneLite `cache/.../definitions/loaders/ObjectLoader.java`
//! (BSD-2-Clause) at commit b21c4f3889b6386edb26a2d491e7fd2bd47444b5 (2026-10-21), for a
//! current cache: the rev-220 sound data (an extra "retain" byte in opcodes 78 and 79,
//! for object archive revisions 1673 and later). `EntityOpsLoader.java` reads the ops
//! (30-34, 100-102). Every opcode is read in full; only the name and actions 1..5 are
//! kept. An opcode RuneLite does not know fails this definition only.

use osrs_js5::{format_err, Reader};

use crate::itemdef::{op_text, read_params, skip_conditional_op, skip_conditional_sub_op, skip_sub_op};
use crate::MenuError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectDef {
    pub id: u32,
    /// "null" when the definition has none, as in the client.
    pub name: String,
    /// Actions 1..5 (opcodes 30..34); "Hidden" is no action.
    pub actions: [Option<String>; 5],
}

pub fn decode_object(id: u32, b: &[u8]) -> Result<ObjectDef, MenuError> {
    let what = format!("object {id}");
    let mut r = Reader::new(b, &what);
    let mut d = ObjectDef { id, name: "null".into(), actions: Default::default() };
    loop {
        let op = r.u8()?;
        match op {
            0 => return Ok(d),
            2 => d.name = r.string()?,
            30..=34 => d.actions[op as usize - 30] = op_text(&mut r)?,
            // Models: per entry a u16 (1) or i32 (6) model id and a type byte; 5 and 7
            // without the type.
            1 | 5 | 6 | 7 => {
                let n = r.u8()? as usize;
                let model = if op == 1 || op == 5 { 2 } else { 4 };
                let kind = if op == 1 || op == 6 { 1 } else { 0 };
                r.skip(n * (model + kind))?;
            }
            17 | 18 | 21 | 22 | 23 | 27 | 62 | 64 | 73 | 74 | 89 | 90 | 94 => {}
            14 | 15 | 19 | 28 | 29 | 39 | 69 | 75 | 81 | 91 | 95 | 96 => r.skip(1)?,
            24 | 42 | 61 | 65 | 66 | 67 | 68 | 70 | 71 | 72 | 82 => r.skip(2)?,
            // Recolours and retextures: pairs of shorts.
            40 | 41 => {
                let n = r.u8()? as usize;
                r.skip(n * 4)?;
            }
            // Ambient sound: id, distance, retain.
            78 => r.skip(2 + 1 + 1)?,
            // Random ambient sounds: ticks min and max, distance, retain, then ids.
            79 => {
                r.skip(2 + 2 + 1 + 1)?;
                let n = r.u8()? as usize;
                r.skip(n * 2)?;
            }
            // Transforms: varbit, varp, (92: a default), then length + 1 ids (u16).
            77 | 92 => {
                r.skip(if op == 92 { 6 } else { 4 })?;
                let n = r.u8()? as usize;
                r.skip((n + 1) * 2)?;
            }
            // Sound fade: curve, duration, curve, duration.
            93 => r.skip(1 + 2 + 1 + 2)?,
            // Transforms with 24-bit ids: varbit, varp, (98: a default), then length + 1.
            97 | 98 => {
                r.skip(if op == 98 { 4 + 3 } else { 4 })?;
                let n = r.u8()? as usize;
                r.skip((n + 1) * 3)?;
            }
            100 => skip_sub_op(&mut r)?,
            101 => skip_conditional_op(&mut r)?,
            102 => skip_conditional_sub_op(&mut r)?,
            249 => {
                read_params(&mut r)?;
            }
            _ => return Err(format_err(format!("{what}: unknown opcode {op}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::Def;

    fn opt(s: &str) -> Option<String> {
        Some(s.to_string())
    }

    #[test]
    fn decode_object_actions() {
        let b = Def::new().name("Bank booth").op(31).s("Bank").op(32).s("Collect").op(33).s("Hidden").done();
        let d = decode_object(10583, &b).unwrap();
        assert_eq!(d.id, 10583);
        assert_eq!(d.name, "Bank booth");
        assert_eq!(d.actions, [None, opt("Bank"), opt("Collect"), None, None]);
        assert_eq!(decode_object(1, &[0]).unwrap().name, "null");
    }

    /// Every opcode RuneLite's ObjectLoader knows, with its payload, then the name and
    /// actions: those come out right only if every payload was read in full.
    #[test]
    fn decode_object_skips_all_known_opcodes() {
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
        let b = d.op(30).s("Travel").op(34).s("Prune").name("Spirit tree").done();
        let def = decode_object(26263, &b).unwrap();
        assert_eq!(def.name, "Spirit tree");
        assert_eq!(def.actions, [opt("Travel"), None, None, None, opt("Prune")]);
    }

    #[test]
    fn unknown_opcode_fails_the_object() {
        let e = decode_object(9, &Def::new().name("Odd").op(3).done()).unwrap_err();
        assert!(e.to_string().contains("object 9") && e.to_string().contains("opcode 3"), "{e}");
    }
}
