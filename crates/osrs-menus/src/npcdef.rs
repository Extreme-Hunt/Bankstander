//! NPC definitions (index 2, group 9; one file per NPC id).
//!
//! The opcode table follows RuneLite `cache/.../definitions/loaders/NpcLoader.java`
//! (BSD-2-Clause) at commit 87616aa15bd7640c6593f927a879967b3550ef02 (2026-09-23), for a
//! current cache: head icons in the rev-210 form (opcode 102) and opcode 111 without a
//! payload (rev 233). `EntityOpsLoader.java` reads the ops (30-34, 251-253). Every
//! opcode is read in full; only the name and options 1..5 are kept. An opcode RuneLite
//! does not know fails this definition only.

use osrs_js5::{format_err, Reader};

use crate::itemdef::{op_text, read_params, skip_conditional_op, skip_conditional_sub_op, skip_sub_op};
use crate::MenuError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NpcDef {
    pub id: u32,
    /// "null" when the definition has none, as in the client.
    pub name: String,
    /// Options 1..5 (opcodes 30..34).
    pub options: [Option<String>; 5],
}

pub fn decode_npc(id: u32, b: &[u8]) -> Result<NpcDef, MenuError> {
    let what = format!("NPC {id}");
    let mut r = Reader::new(b, &what);
    let mut d = NpcDef { id, name: "null".into(), options: Default::default() };
    loop {
        let op = r.u8()?;
        match op {
            0 => return Ok(d),
            2 => d.name = r.string()?,
            30..=34 => d.options[op as usize - 30] = op_text(&mut r)?,
            // Models, animations, stats, recolours and other fields nothing here uses.
            1 | 60 => {
                let n = r.u8()? as usize;
                r.skip(n * 2)?;
            }
            61 | 62 => {
                let n = r.u8()? as usize;
                r.skip(n * 4)?;
            }
            12 | 100 | 101 => r.skip(1)?,
            13 | 14 | 15 | 16 | 18 | 42 | 74 | 75 | 76 | 77 | 78 | 79 | 95 | 97 | 98 | 103 | 114 | 116 | 124 | 126
            | 146 => r.skip(2)?,
            17 | 115 | 117 => r.skip(8)?,
            40 | 41 => {
                let n = r.u8()? as usize;
                r.skip(n * 4)?;
            }
            93 | 99 | 107 | 109 | 111 | 122 | 123 | 129 | 130 | 145 | 147 => {}
            // Head icons (rev 210+): a bit field, then per set bit a big smart archive id
            // and a short-smart sprite index.
            102 => {
                let bits = r.u8()?;
                for _ in 0..bits.count_ones() {
                    r.big_smart()?;
                    r.short_smart_minus_one()?;
                }
            }
            // Transforms: varbit, varp, (118: a default), then length + 1 NPC ids.
            106 | 118 => {
                r.skip(if op == 118 { 6 } else { 4 })?;
                let n = r.u8()? as usize;
                r.skip((n + 1) * 2)?;
            }
            249 => {
                read_params(&mut r)?;
            }
            251 => skip_sub_op(&mut r)?,
            252 => skip_conditional_op(&mut r)?,
            253 => skip_conditional_sub_op(&mut r)?,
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
    fn decode_npc_options() {
        let b = Def::new().name("Banker").op(30).s("Talk-to").op(32).s("Bank").op(33).s("Collect").op(34).s("hidden").done();
        let d = decode_npc(1613, &b).unwrap();
        assert_eq!(d.id, 1613);
        assert_eq!(d.name, "Banker");
        assert_eq!(d.options, [opt("Talk-to"), None, opt("Bank"), opt("Collect"), None]);
        assert_eq!(decode_npc(1, &[0]).unwrap().name, "null");
    }

    /// Every opcode RuneLite's NpcLoader knows, with its payload, then the name and
    /// options: those come out right only if every payload was read in full.
    #[test]
    fn decode_npc_skips_all_known_opcodes() {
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
        let b = d.op(31).s("Trade").name("Shop keeper").done();
        let def = decode_npc(2813, &b).unwrap();
        assert_eq!(def.name, "Shop keeper");
        assert_eq!(def.options[1], opt("Trade"));
    }

    #[test]
    fn unknown_opcode_fails_the_npc() {
        let e = decode_npc(9, &Def::new().name("Odd").op(3).done()).unwrap_err();
        assert!(e.to_string().contains("NPC 9") && e.to_string().contains("opcode 3"), "{e}");
    }
}
