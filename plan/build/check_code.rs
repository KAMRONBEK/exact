//! Generates `Plan::check_code` for bytecode framing and index-operand validation.

use std::fmt::Write as _;

pub(super) fn write_check_code(
    w: &mut String,
    all_enums: &[(String, Vec<String>)],
    table_names: &[&str],
) {
    w.push_str(
        r#"
    /// Validate one body, including its operands and final return.
    pub fn check_code(&self, c: Code) -> Result<(), CodeError> {
        self.check_code_in(&mut self.code.reader(), c)
    }
    pub(crate) fn check_code_in(&self, code: &mut crate::code_pool::CodeReader<'_>, c: Code) -> Result<(), CodeError> {
        self.check_code_admitted_in::<{ table_id::ALL_MASK }>(code, c, &mut Default::default())
    }
    fn check_code_admitted_in<const ADMITTED: u128>(&self, code: &mut crate::code_pool::CodeReader<'_>, c: Code, scratch: &mut JumpChecks) -> Result<(), CodeError> {
        // Only pages and send keys change the instruction checks. Specializing
        // on the full mask would duplicate the loop for every table selection.
        match (ADMITTED & table_id::PAGINATED_MASK != 0, ADMITTED & table_id::SEND_KEY_MASK != 0) {
            (false, false) => self.check_instructions_in::<false, false>(code, c, scratch),
            (true, false) => self.check_instructions_in::<true, false>(code, c, scratch),
            (false, true) => self.check_instructions_in::<false, true>(code, c, scratch),
            (true, true) => self.check_instructions_in::<true, true>(code, c, scratch),
        }
    }
    fn check_instructions_in<const PAGES: bool, const KEYS: bool>(&self, code: &mut crate::code_pool::CodeReader<'_>, c: Code, scratch: &mut JumpChecks) -> Result<(), CodeError> {
        let bytes = code.get(c).ok_or(CodeError::Truncated { pc: 0 })?;
        let bytes = bytes.as_slice();
        if bytes.is_empty() { return Err(CodeError::Empty); }
        match *bytes {
            [op, ret]
                if ret == Opcode::Return as u8
                    && (op == Opcode::Unit as u8 || op == Opcode::None as u8) =>
            {
                return Ok(());
            }
            [op, _, ret] if ret == Opcode::Return as u8 && op == Opcode::Bool as u8 => {
                return Ok(());
            }
            [op, _, _, ret]
                if ret == Opcode::Return as u8
                    && (op == Opcode::LoadParam as u8
                        || op == Opcode::LoadItem as u8
                        || op == Opcode::LoadLocal as u8
                        || op == Opcode::LoadIndex as u8) =>
            {
                return Ok(());
            }
            [op, a, b, c0, d, ret] if ret == Opcode::Return as u8 => {
                if op == Opcode::Str as u8 {
                    let v = u32::from_le_bytes([a, b, c0, d]);
                    return if (v as usize) < self.strings.len() {
                        Ok(())
                    } else {
                        Err(CodeError::BadIndex { pc: 0, table: "strings", index: v })
                    };
                }
                if op == Opcode::LoadSlot as u8 {
                    let v = u32::from_le_bytes([a, b, c0, d]);
                    return if (v as usize) < self.slots.len() {
                        Ok(())
                    } else {
                        Err(CodeError::BadIndex { pc: 0, table: "slots", index: v })
                    };
                }
                if op == Opcode::LoadDerive as u8 {
                    let v = u32::from_le_bytes([a, b, c0, d]);
                    return if (v as usize) < self.derives.len() {
                        Ok(())
                    } else {
                        Err(CodeError::BadIndex { pc: 0, table: "derives", index: v })
                    };
                }
            }
            [op, b0, b1, b2, b3, b4, b5, b6, b7, ret]
                if ret == Opcode::Return as u8 && op == Opcode::Number as u8 =>
            {
                return if f64::from_le_bytes([b0, b1, b2, b3, b4, b5, b6, b7]).is_finite() {
                    Ok(())
                } else {
                    Err(CodeError::NonFinite { pc: 0 })
                };
            }
            _ => {}
        }
        let key = (u64::from(c.offset) << 32) | u64::from(c.len);
        let slot = (key.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 55) as usize;
        if scratch.validated[slot] == key {
            return Ok(());
        }
        let mut r = Reader::new(bytes);
        let mut last = None;
        #[cfg(exact_send_keys)]
        let mut keyed = None;
        let JumpChecks { boundaries, jumps, bodies, validated } = scratch;
        jumps.clear();
        bodies.clear();
        boundaries.clear();
        while !r.is_empty() {
            let pc = r.position();
            let b = r.u8().map_err(|_| CodeError::Truncated { pc })?;
            let op = Opcode::from_wire_for::<KEYS>(b).ok_or(CodeError::UnknownOpcode { pc, byte: b })?;
            #[cfg(exact_count_scalars)]
            if op == Opcode::CountScalars && self.scalar_counts.is_empty() {
                return Err(CodeError::BadIndex { pc, table: "scalar_counts", index: 0 });
            }
            #[cfg(exact_send_keys)]
            if let Some(index) = keyed {
                if op != Opcode::Send {
                    return Err(CodeError::BadIndex { pc, table: "send_keys", index });
                }
            }
            for operand in op.operands() { match operand {
                Operand::U8 => { r.u8().map_err(|_| CodeError::Truncated { pc })?; }
"#,
    );
    let _ = writeln!(w, "                Operand::U16 => {{ r.u16().map_err(|_| CodeError::Truncated {{ pc }})?; }}");
    let _ = writeln!(w, "                Operand::U32 => {{ let v = r.u32().map_err(|_| CodeError::Truncated {{ pc }})?; if matches!(op, Opcode::Jump | Opcode::JumpIfFalse | Opcode::JumpIfNone | Opcode::Map | Opcode::Filter) {{ jumps.push((pc, v)); }} if matches!(op, Opcode::Map | Opcode::Filter) {{ bodies.push((pc, v as usize)); }} }}");
    let _ = writeln!(w, "                Operand::F64 => {{ let v = r.f64().map_err(|_| CodeError::Truncated {{ pc }})?; if !v.is_finite() {{ return Err(CodeError::NonFinite {{ pc }}); }} }}");
    let _ = writeln!(w, "                Operand::Str => {{ let v = r.u32().map_err(|_| CodeError::Truncated {{ pc }})?; if v as usize >= self.strings.len() {{ return Err(CodeError::BadIndex {{ pc, table: \"strings\", index: v }}); }} }}");
    let _ = writeln!(w, "                Operand::Enum(name) => {{ let v = r.u8().map_err(|_| CodeError::Truncated {{ pc }})?; let ok = match *name {{");
    for (name, _) in all_enums {
        let _ = writeln!(
            w,
            "                    \"{name}\" => {name}::from_wire(v).is_some(),"
        );
    }
    let _ = writeln!(w, "                    _ => false }}; if !ok {{ return Err(CodeError::BadEnum {{ pc, name, value: v }}); }} }}");
    let _ = writeln!(w, "                Operand::Idx(table) => {{ let v = r.u32().map_err(|_| CodeError::Truncated {{ pc }})?; let len = match *table {{");
    for name in table_names {
        let _ = writeln!(w, "                    \"{name}\" => self.{name}.len(),");
    }
    w.push_str(
        r#"
                    _ => 0 };
                    if v as usize >= len { return Err(CodeError::BadIndex { pc, table, index: v }); }
                    if op == Opcode::CallActionProp
                        && (self.component_use_actions.is_empty() || self.component_action_prop(ActionsId(v)).is_none())
                    {
                        return Err(CodeError::BadIndex { pc, table: "component_use_actions", index: v });
                    }
                    #[cfg(exact_send_keys)]
                    if KEYS && matches!(op, Opcode::SendKey | Opcode::PendingKey | Opcode::Send) {
                        let needed = self.send_key_type(MutationsId(v)).map(|_| v);
                        if op == Opcode::Send {
                            if keyed.take() != needed {
                                return Err(CodeError::BadIndex { pc, table: "send_keys", index: v });
                            }
                        } else if needed.is_none() {
                            return Err(CodeError::BadIndex { pc, table: "send_keys", index: v });
                        } else if op == Opcode::SendKey {
                            keyed = needed;
                        }
                    }
                    if op.requires_pages() && (!PAGES || self.pagination(ResourcesId(v)).is_none()) {
                        return Err(CodeError::BadIndex { pc, table: "resource_pages", index: v });
                    }
                }
            } }
            // A forward jump can only target instruction ends from here on.
            // A branch must not enter the send after skipping its key.
            #[cfg(exact_send_keys)]
            if keyed.is_some() {
                last = Some(op);
                continue;
            }
            if !jumps.is_empty() {
                if boundaries.is_empty() { boundaries.resize(bytes.len() / 64 + 1, 0); }
                let end = r.position();
                boundaries[end / 64] |= 1 << (end % 64);
            }
            last = Some(op);
        }
        if last != Some(Opcode::Return) { return Err(CodeError::NoReturn); }
"#,
    );
    let _ = writeln!(w, "        for &(pc, target) in jumps.iter() {{ let t = target as usize; if t <= pc || t > bytes.len() || boundaries[t / 64] & (1 << (t % 64)) == 0 {{ return Err(CodeError::BadJump {{ pc, target }}); }} }}");
    // @ref LLP 1017.003 D5: a `Map`/`Filter` callback body runs from its
    // opcode to its end once per item. No jump leaves a body, none lands
    // inside one from outside (its end is fine: a branch around it), and
    // bodies nest, so each run ends at its end.
    let _ = writeln!(w, "        for &(b, end) in bodies.iter() {{ for &(pc, target) in jumps.iter() {{ let t = target as usize; let inside = b < pc && pc < end; if (inside && t > end) || (!inside && b < t && t < end) {{ return Err(CodeError::BadJump {{ pc, target }}); }} }} }}");
    w.push_str("        validated[slot] = key;\n        Ok(())\n    }\n");
}
