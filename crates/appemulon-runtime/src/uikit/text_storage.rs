use super::{ext, ext_get, ext_take};
use crate::foundation::string::get_or_constant;
use crate::objc::{self, msg, responds_to, ClassTemplate, Id, Sel, NIL};
use crate::Machine;

const NOT_FOUND: u32 = 0x7fff_ffff;

pub const EDITED_ATTRIBUTES: u32 = 1;
pub const EDITED_CHARACTERS: u32 = 2;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct StorageData {
    managers: Vec<Id>,
    delegate: Id,
    editing: u32,
    mask: u32,
    range: (u32, u32),
    delta: i32,
}

fn storage(m: &mut Machine, this: Id) -> &mut StorageData {
    ext::<StorageData>(m, this)
}

pub fn layout_managers(m: &Machine, this: Id) -> Vec<Id> {
    ext_get::<StorageData>(m, this).map(|s| s.managers.clone()).unwrap_or_default()
}

fn length(m: &mut Machine, this: Id) -> u32 {
    msg(m, this, "length", &[])
}

fn call_super(m: &mut Machine, this: Id, sel: Sel, args: &[u32]) {
    let cls = objc::class_named(m, "NSMutableAttributedString");
    let Some(imp) = m.objc.lookup_imp(cls, sel) else { return };
    let mut all = vec![this, sel];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all);
}

pub fn merge_edit(prev: Option<(u32, u32)>, loc: u32, len: u32, delta: i32) -> (u32, u32) {
    let (start, end) = match prev {
        Some((ploc, plen)) => (ploc.min(loc), (ploc + plen).max(loc + len)),
        None => (loc, loc + len),
    };
    let len = ((end - start) as i64 + delta as i64).max(0) as u32;
    (start, len)
}

fn edited(m: &mut Machine, this: Id, mask: u32, loc: u32, len: u32, delta: i32) {
    let s = storage(m, this);
    let prev = (s.mask != 0).then_some(s.range);
    s.range = merge_edit(prev, loc, len, delta);
    s.mask |= mask;
    s.delta += delta;
    if s.editing == 0 {
        msg(m, this, "processEditing", &[]);
    }
}

fn i_edited(m: &mut Machine) {
    let (this, _sel, mask, loc, len, delta): (Id, Sel, u32, u32, u32, i32) = m.args();
    edited(m, this, mask, loc, len, delta);
}

fn post(m: &mut Machine, name: &str, obj: Id) {
    let n = get_or_constant(m, name);
    let note = crate::foundation::notification::new_notification(m, n, obj, NIL);
    crate::foundation::notification::post(m, note);
}

fn i_process_editing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (mask, (loc, len), delta, delegate) = {
        let s = storage(m, this);
        (s.mask, s.range, s.delta, s.delegate)
    };
    post(m, "NSTextStorageWillProcessEditingNotification", this);
    if delegate != NIL && responds_to(m, delegate, "textStorage:willProcessEditing:range:changeInLength:") {
        msg(m, delegate, "textStorage:willProcessEditing:range:changeInLength:", &[this, mask, loc, len, delta as u32]);
    }
    post(m, "NSTextStorageDidProcessEditingNotification", this);
    if delegate != NIL && responds_to(m, delegate, "textStorage:didProcessEditing:range:changeInLength:") {
        msg(m, delegate, "textStorage:didProcessEditing:range:changeInLength:", &[this, mask, loc, len, delta as u32]);
    }
    let (mask, (loc, len), delta) = {
        let s = storage(m, this);
        (s.mask, s.range, s.delta)
    };
    for lm in layout_managers(m, this) {
        msg(m, lm, "processEditingForTextStorage:edited:range:changeInLength:invalidatedRange:", &[this, mask, loc, len, delta as u32, loc, len]);
    }
    let s = storage(m, this);
    s.mask = 0;
    s.range = (0, 0);
    s.delta = 0;
}

fn i_begin_editing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    storage(m, this).editing += 1;
}

fn i_end_editing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = storage(m, this);
    s.editing = s.editing.saturating_sub(1);
    if s.editing == 0 && s.mask != 0 {
        msg(m, this, "processEditing", &[]);
    }
}

fn i_edited_mask(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = storage(m, this).mask;
    m.ret_u32(r);
}

fn i_edited_range(m: &mut Machine) {
    let (dest, (this, _sel)): (appemulon_cpu::GuestPtr, (Id, Sel)) = m.args_stret();
    let s = storage(m, this);
    let r = if s.mask == 0 { [NOT_FOUND, 0] } else { [s.range.0, s.range.1] };
    m.ret_words(dest, &r);
}

fn i_change_in_length(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = storage(m, this).delta;
    m.ret_i32(r);
}

fn i_replace_characters(m: &mut Machine) {
    let (this, sel, loc, len, s): (Id, Sel, u32, u32, Id) = m.args();
    let before = length(m, this);
    call_super(m, this, sel, &[loc, len, s]);
    let delta = length(m, this) as i32 - before as i32;
    edited(m, this, EDITED_CHARACTERS, loc, len, delta);
}

fn i_replace_attributed(m: &mut Machine) {
    let (this, sel, loc, len, s): (Id, Sel, u32, u32, Id) = m.args();
    let before = length(m, this);
    call_super(m, this, sel, &[loc, len, s]);
    let delta = length(m, this) as i32 - before as i32;
    edited(m, this, EDITED_CHARACTERS | EDITED_ATTRIBUTES, loc, len, delta);
}

fn i_set_attributes(m: &mut Machine) {
    let (this, sel, attrs, loc, len): (Id, Sel, Id, u32, u32) = m.args();
    call_super(m, this, sel, &[attrs, loc, len]);
    edited(m, this, EDITED_ATTRIBUTES, loc, len, 0);
}

fn i_add_attribute(m: &mut Machine) {
    let (this, sel, name, value, loc, len): (Id, Sel, Id, Id, u32, u32) = m.args();
    call_super(m, this, sel, &[name, value, loc, len]);
    edited(m, this, EDITED_ATTRIBUTES, loc, len, 0);
}

fn i_append(m: &mut Machine) {
    let (this, sel, other): (Id, Sel, Id) = m.args();
    let before = length(m, this);
    call_super(m, this, sel, &[other]);
    let delta = length(m, this) as i32 - before as i32;
    edited(m, this, EDITED_CHARACTERS | EDITED_ATTRIBUTES, before, 0, delta);
}

fn i_insert(m: &mut Machine) {
    let (this, sel, other, at): (Id, Sel, Id, u32) = m.args();
    let before = length(m, this);
    call_super(m, this, sel, &[other, at]);
    let delta = length(m, this) as i32 - before as i32;
    edited(m, this, EDITED_CHARACTERS | EDITED_ATTRIBUTES, at, 0, delta);
}

fn i_delete(m: &mut Machine) {
    let (this, sel, loc, len): (Id, Sel, u32, u32) = m.args();
    let before = length(m, this);
    call_super(m, this, sel, &[loc, len]);
    let delta = length(m, this) as i32 - before as i32;
    edited(m, this, EDITED_CHARACTERS, loc, len, delta);
}

fn i_set_attributed(m: &mut Machine) {
    let (this, sel, other): (Id, Sel, Id) = m.args();
    let before = length(m, this);
    call_super(m, this, sel, &[other]);
    let delta = length(m, this) as i32 - before as i32;
    edited(m, this, EDITED_CHARACTERS | EDITED_ATTRIBUTES, 0, before, delta);
}

fn i_layout_managers(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let list = layout_managers(m, this);
    let r = crate::foundation::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn i_add_layout_manager(m: &mut Machine) {
    let (this, _sel, lm): (Id, Sel, Id) = m.args();
    if lm == NIL || storage(m, this).managers.contains(&lm) {
        return;
    }
    objc::retain(m, lm);
    storage(m, this).managers.push(lm);
    msg(m, lm, "setTextStorage:", &[this]);
}

fn i_remove_layout_manager(m: &mut Machine) {
    let (this, _sel, lm): (Id, Sel, Id) = m.args();
    let s = storage(m, this);
    let Some(i) = s.managers.iter().position(|x| *x == lm) else { return };
    s.managers.remove(i);
    msg(m, lm, "setTextStorage:", &[NIL]);
    objc::release(m, lm);
}

fn i_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = storage(m, this).delegate;
    m.ret_u32(r);
}

fn i_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    storage(m, this).delegate = d;
}

fn i_dealloc(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    if let Some(s) = ext_take::<StorageData>(m, this) {
        for lm in s.managers {
            msg(m, lm, "setTextStorage:", &[NIL]);
            objc::release(m, lm);
        }
    }
    call_super(m, this, sel, &[]);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSTextStorage",
    superclass: Some("NSMutableAttributedString"),
    class_methods: &[],
    instance_methods: &[
        ("edited:range:changeInLength:", i_edited),
        ("processEditing", i_process_editing),
        ("beginEditing", i_begin_editing),
        ("endEditing", i_end_editing),
        ("editedMask", i_edited_mask),
        ("editedRange", i_edited_range),
        ("changeInLength", i_change_in_length),
        ("replaceCharactersInRange:withString:", i_replace_characters),
        ("replaceCharactersInRange:withAttributedString:", i_replace_attributed),
        ("setAttributes:range:", i_set_attributes),
        ("addAttributes:range:", i_set_attributes),
        ("removeAttribute:range:", i_set_attributes),
        ("addAttribute:value:range:", i_add_attribute),
        ("appendAttributedString:", i_append),
        ("insertAttributedString:atIndex:", i_insert),
        ("deleteCharactersInRange:", i_delete),
        ("setAttributedString:", i_set_attributed),
        ("layoutManagers", i_layout_managers),
        ("addLayoutManager:", i_add_layout_manager),
        ("removeLayoutManager:", i_remove_layout_manager),
        ("delegate", i_delegate),
        ("setDelegate:", i_set_delegate),
        ("dealloc", i_dealloc),
    ],
}];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    #[test]
    fn edits_merge_into_one_range() {
        assert_eq!(merge_edit(None, 3, 2, 4), (3, 6));
        assert_eq!(merge_edit(Some((3, 6)), 0, 1, 0), (0, 9));
        assert_eq!(merge_edit(Some((0, 4)), 2, 2, -2), (0, 2));
    }

    fn edited_range(b: &mut Bench, s: Id) -> (u32, u32) {
        let out = b.alloc(8);
        let sel = objc::sel(&mut b.m, "editedRange");
        objc::msg_send_stret(&mut b.m, out, s, sel, &[]);
        (b.read_u32(out), b.read_u32(out + 4))
    }

    #[test]
    fn editing_batches_until_the_outermost_end() {
        let mut b = Bench::new();
        let text = b.string("hello");
        let s = b.class_msg("NSTextStorage", "alloc", &[]);
        let s = b.msg(s, "initWithString:", &[text]);
        b.msg(s, "beginEditing", &[]);
        let j = b.string("Jy");
        b.msg(s, "replaceCharactersInRange:withString:", &[0, 1, j]);
        let font = b.class_msg("UIFont", "systemFontOfSize:", &[12f32.to_bits()]);
        let key = b.string("NSFont");
        b.msg(s, "addAttribute:value:range:", &[key, font, 3, 2]);
        assert_eq!(b.msg(s, "editedMask", &[]), EDITED_ATTRIBUTES | EDITED_CHARACTERS);
        assert_eq!(edited_range(&mut b, s), (0, 5));
        assert_eq!(b.msg(s, "changeInLength", &[]) as i32, 1);
        b.msg(s, "endEditing", &[]);
        assert_eq!(b.msg(s, "editedMask", &[]), 0);
        assert_eq!(edited_range(&mut b, s).0, NOT_FOUND);
        let r = b.msg(s, "string", &[]);
        assert_eq!(b.to_string(r).as_deref(), Some("Jyello"));
    }
}
