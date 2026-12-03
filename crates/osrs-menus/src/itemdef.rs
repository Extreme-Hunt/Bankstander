//! Item definitions (index 2, group 10; one file per item id).
//!
//! The opcode table follows RuneLite `cache/.../definitions/loaders/ItemLoader.java`
//! (BSD-2-Clause) at commit 87616aa15bd7640c6593f927a879967b3550ef02 (2026-09-23), with
//! `EntityOpsLoader.java` for ground ops (30-34, 200-202) and `io/InputStream.java`
//! (`readParams`, `readString`). Every opcode is read in full so the stream stays in
//! step; only the name, the ground and inventory options, the inventory sub-ops
//! (opcode 43), the template links and the params are kept. An opcode RuneLite does not
//! know fails this definition only.

use std::collections::BTreeMap;

use osrs_js5::{format_err, Reader};

use crate::MenuError;

/// A param value (opcode 249).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Param {
    Int(i32),
    Long(i64),
    Str(String),
}

/// The worn-equipment options are string params 451..=458 (worn op 1..8), as the
/// client's equipment interface reads them.
pub const WORN_PARAMS: std::ops::RangeInclusive<u32> = 451..=458;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemDef {
    pub id: u32,
    /// "null" when the definition has none, as in the client.
    pub name: String,
    /// Inventory options 1..5 (opcodes 35..39); option 5 defaults to "Drop".
    pub inventory: [Option<String>; 5],
    /// Sub-options of inventory options 1..5 (opcode 43, `ItemLoader`'s
    /// `subops[opId][subopId]`, `opId` < 5 and `subopId` < 20), in sub id order: e.g.
    /// the destinations under a "Rub" or "Teleport" option.
    pub sub_ops: [Vec<String>; 5],
    /// Ground options 1..5 (opcodes 30..34); option 3 defaults to "Take".
    pub ground: [Option<String>; 5],
    pub params: BTreeMap<u32, Param>,
    /// Opcode 98: a noted copy of another item.
    pub noted_template: Option<u32>,
    /// Opcode 149: a bank placeholder.
    pub placeholder_template: Option<u32>,
    /// Opcode 140: a "bought" copy (Trouble Brewing and the like).
    pub bought_template: Option<u32>,
}

impl ItemDef {
    /// Linked to a template: its menus are another item's, so it has none of its own.
    pub fn is_template_copy(&self) -> bool {
        self.noted_template.is_some() || self.placeholder_template.is_some() || self.bought_template.is_some()
    }

    /// Worn options 1..8 (string params 451..=458), `None` where unset.
    pub fn worn_slots(&self) -> [Option<String>; 8] {
        let mut out: [Option<String>; 8] = Default::default();
        for (slot, p) in out.iter_mut().zip(WORN_PARAMS) {
            if let Some(Param::Str(s)) = self.params.get(&p) {
                *slot = Some(s.clone());
            }
        }
        out
    }

    /// The worn options that are set, in order.
    pub fn worn(&self) -> Vec<String> {
        self.worn_slots().into_iter().flatten().collect()
    }
}

/// Opcode 249 (`InputStream.readParams`): a count, then per param a type byte, a u24
/// id and the value (1 string, 2 long, else int).
pub(crate) fn read_params(r: &mut Reader) -> Result<BTreeMap<u32, Param>, MenuError> {
    let mut out = BTreeMap::new();
    for _ in 0..r.u8()? {
        let kind = r.u8()?;
        let id = r.u24()?;
        let v = match kind {
            1 => Param::Str(r.string()?),
            2 => Param::Long(r.i64()?),
            _ => Param::Int(r.i32()?),
        };
        out.insert(id, v);
    }
    Ok(out)
}

/// An op name as the client keeps it: "Hidden" (any case) means no option.
pub(crate) fn op_text(r: &mut Reader) -> Result<Option<String>, MenuError> {
    let s = r.string()?;
    Ok((!s.eq_ignore_ascii_case("hidden")).then_some(s))
}

/// `EntityOpsLoader.decodeSubOp` (ground 200, NPC 251): op index, sub id, text.
pub(crate) fn skip_sub_op(r: &mut Reader) -> Result<(), MenuError> {
    r.skip(2)?;
    r.string().map(drop)
}

/// `decodeConditionalOp` (ground 201, NPC 252): index, varp, varbit, min, max, text.
pub(crate) fn skip_conditional_op(r: &mut Reader) -> Result<(), MenuError> {
    r.skip(1 + 2 + 2 + 4 + 4)?;
    r.string().map(drop)
}

/// `decodeConditionalSubOp` (ground 202, NPC 253): index, sub id (u16), varp, varbit,
/// min, max, text.
pub(crate) fn skip_conditional_sub_op(r: &mut Reader) -> Result<(), MenuError> {
    r.skip(1 + 2 + 2 + 2 + 4 + 4)?;
    r.string().map(drop)
}

pub fn decode_item(id: u32, b: &[u8]) -> Result<ItemDef, MenuError> {
    let what = format!("item {id}");
    let mut r = Reader::new(b, &what);
    let mut d = ItemDef {
        id,
        name: "null".into(),
        inventory: [None, None, None, None, Some("Drop".into())],
        sub_ops: Default::default(),
        ground: [None, None, Some("Take".into()), None, None],
        params: BTreeMap::new(),
        noted_template: None,
        placeholder_template: None,
        bought_template: None,
    };
    loop {
        let op = r.u8()?;
        match op {
            0 => return Ok(d),
            2 => d.name = r.string()?,
            30..=34 => d.ground[op as usize - 30] = op_text(&mut r)?,
            35..=39 => d.inventory[op as usize - 35] = op_text(&mut r)?,
            98 => d.noted_template = Some(r.u16()?),
            140 => d.bought_template = Some(r.u16()?),
            149 => d.placeholder_template = Some(r.u16()?),
            249 => d.params = read_params(&mut r)?,
            // Models, 2D view, prices, recolours and other fields nothing here uses.
            1 | 4 | 5 | 6 | 7 | 8 | 24 | 26 | 75 | 78 | 79 | 90 | 91 | 92 | 93 | 94 | 95 | 97 | 99 | 110 | 111 | 112
            | 139 | 148 => r.skip(2)?,
            3 | 9 => r.string().map(drop)?,
            11 | 15 | 16 | 65 | 160 | 251 => {}
            12 | 44 | 46 | 47 | 49 | 50 | 51 | 52 | 53 | 54 => r.skip(4)?,
            13 | 14 | 27 | 42 | 113 | 114 | 115 => r.skip(1)?,
            23 | 25 => r.skip(3)?,
            45 | 48 => r.skip(5)?,
            40 | 41 => {
                let n = r.u8()? as usize;
                r.skip(n * 4)?;
            }
            // Sub-ops: an op index, then (sub id + 1, text) pairs up to a 0. As in
            // ItemLoader, an op index of 5 or more, or a sub id of 20 or more, is read
            // and dropped.
            43 => {
                let op = r.u8()? as usize;
                let mut subs: BTreeMap<u8, String> = BTreeMap::new();
                loop {
                    let sub = r.u8()?;
                    if sub == 0 {
                        break;
                    }
                    let text = r.string()?;
                    if sub <= 20 {
                        subs.insert(sub - 1, text);
                    }
                }
                if let Some(slot) = d.sub_ops.get_mut(op) {
                    let shown = subs.into_values().filter(|t| !t.trim().is_empty() && !t.eq_ignore_ascii_case("hidden"));
                    for t in shown {
                        if !slot.contains(&t) {
                            slot.push(t);
                        }
                    }
                }
            }
            100..=109 => r.skip(4)?,
            161 => {
                let n = r.u16()? as usize;
                r.skip(n * 2)?;
            }
            200 => skip_sub_op(&mut r)?,
            201 => skip_conditional_op(&mut r)?,
            202 => skip_conditional_sub_op(&mut r)?,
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
    fn decode_item_names_and_options() {
        let b = Def::new()
            .name("Ardougne cloak 3")
            .op(35).s("Wear")
            .op(31).s("Hidden")
            .params(&[(451, "Monastery Teleport"), (452, "Farm Teleport"), (12, "not an option")])
            .done();
        let d = decode_item(13123, &b).unwrap();
        assert_eq!(d.id, 13123);
        assert_eq!(d.name, "Ardougne cloak 3");
        assert_eq!(d.inventory, [opt("Wear"), None, None, None, opt("Drop")], "option 5 defaults to Drop");
        assert_eq!(d.ground, [None, None, opt("Take"), None, None], "Hidden is no option");
        assert_eq!(d.worn(), ["Monastery Teleport", "Farm Teleport"]);
        assert!(!d.is_template_copy());

        // Option 5 overridden, and a default definition.
        let d = decode_item(1, &Def::new().op(39).s("Destroy").op(32).s("Pick-up").done()).unwrap();
        assert_eq!(d.inventory[4], opt("Destroy"));
        assert_eq!(d.ground[2], opt("Pick-up"));
        let d = decode_item(2, &[0]).unwrap();
        assert_eq!(d.name, "null");
        assert!(decode_item(3, &Def::new().name("Cut").0).is_err(), "no terminating 0");

        // Template copies.
        let noted = decode_item(4, &Def::new().op(97).u16(1).op(98).u16(799).done()).unwrap();
        assert_eq!(noted.noted_template, Some(799));
        assert!(noted.is_template_copy());
        let ph = decode_item(5, &Def::new().op(148).u16(1).op(149).u16(14401).done()).unwrap();
        assert!(ph.is_template_copy());
        let bought = decode_item(6, &Def::new().op(139).u16(1).op(140).u16(2).done()).unwrap();
        assert!(bought.is_template_copy());
    }

    /// Every opcode RuneLite's ItemLoader knows, with its payload, then the name and
    /// options: those come out right only if every payload was read in full.
    #[test]
    fn decode_item_skips_all_known_opcodes() {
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
        let b = d.op(36).s("Rub").op(30).s("Light").name("Amulet of glory(4)").done();
        let def = decode_item(1712, &b).unwrap();
        assert_eq!(def.name, "Amulet of glory(4)");
        assert_eq!(def.inventory[1], opt("Rub"));
        assert_eq!(def.ground[0], opt("Light"));
        assert_eq!(def.params.get(&1), Some(&Param::Int(7)));
        assert_eq!(def.params.get(&2), Some(&Param::Long(8)));
        assert_eq!(def.worn(), ["Teleport"]);
        assert_eq!(def.sub_ops[0], ["Sub A", "Sub B"]);
    }

    /// A teleport item with destinations under its "Rub" option (op 2), by sub id.
    #[test]
    fn decode_item_keeps_sub_ops() {
        let b = Def::new()
            .name("Teleport ring")
            .op(36)
            .s("Rub")
            .op(43)
            .u8(1)
            .u8(2)
            .s("Castle")
            .u8(1)
            .s("Village")
            .u8(3)
            .s("Hidden")
            .u8(0)
            // An op index out of range is read and dropped.
            .op(43)
            .u8(9)
            .u8(1)
            .s("Nowhere")
            .u8(0)
            .done();
        let d = decode_item(9, &b).unwrap();
        assert_eq!(d.inventory[1], opt("Rub"));
        assert_eq!(d.sub_ops[1], ["Village", "Castle"], "sub id order, Hidden left out");
        assert!(d.sub_ops.iter().enumerate().all(|(i, s)| i == 1 || s.is_empty()));
    }

    #[test]
    fn unknown_opcode_fails_the_item() {
        let e = decode_item(77, &Def::new().name("Odd").op(10).done()).unwrap_err();
        assert!(e.to_string().contains("item 77") && e.to_string().contains("opcode 10"), "{e}");
    }
}
