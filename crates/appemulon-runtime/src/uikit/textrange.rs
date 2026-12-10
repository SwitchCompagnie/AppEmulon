use super::textinput::{replace_text, selection, set_selection, text_of, utf16_len};
use crate::foundation::string::{new_autoreleased, to_rust};
use crate::objc::{self, alloc_object, msg, ClassTemplate, Id, Sel, NIL};
use crate::Machine;

#[derive(serde::Serialize, serde::Deserialize)]
struct Position(u32);

#[derive(serde::Serialize, serde::Deserialize)]
struct Span(u32, u32);

const LEFT: i32 = 3;
const UP: i32 = 4;
const DOWN: i32 = 5;

fn new_position(m: &mut Machine, at: u32) -> Id {
    let cls = objc::class_named(m, "UITextPosition");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, Position(at));
    objc::autorelease(m, o)
}

fn new_range(m: &mut Machine, a: u32, b: u32) -> Id {
    let cls = objc::class_named(m, "UITextRange");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, Span(a.min(b), a.max(b)));
    objc::autorelease(m, o)
}

fn position(m: &Machine, p: Id) -> Option<u32> {
    m.objc.host::<Position>(p).map(|p| p.0)
}

fn span(m: &Machine, r: Id) -> Option<(u32, u32)> {
    m.objc.host::<Span>(r).map(|s| (s.0, s.1))
}

fn first_rect_for_range(m: &mut Machine) {
    let (dest, (this, _sel, range)): (appemulon_cpu::GuestPtr, (Id, Sel, Id)) = m.args_stret();
    let r = match span(m, range) {
        Some((a, b)) => {
            let len = utf16_len(&text_of(m, this));
            super::textinput::first_rect(m, this, a.min(len), b.min(len))
        }
        None => super::geometry::Rect::new(f32::INFINITY, f32::INFINITY, 0.0, 0.0),
    };
    m.ret_struct(dest, r);
}

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

pub fn line_bounds(text: &[u16], at: usize) -> (usize, usize) {
    let at = at.min(text.len());
    let start = text[..at].iter().rposition(|c| *c == u16::from(b'\n')).map(|i| i + 1).unwrap_or(0);
    let end = text[at..].iter().position(|c| *c == u16::from(b'\n')).map(|i| at + i).unwrap_or(text.len());
    (start, end)
}

pub fn moved(text: &[u16], at: u32, direction: i32, offset: i32) -> Option<u32> {
    let len = text.len() as i64;
    match direction {
        UP | DOWN => {
            let mut cur = (at as usize).min(text.len());
            let (start, _) = line_bounds(text, cur);
            let column = cur - start;
            let steps = if direction == UP { -(offset as i64) } else { offset as i64 };
            for _ in 0..steps.unsigned_abs() {
                let (s, e) = line_bounds(text, cur);
                if steps < 0 {
                    if s == 0 {
                        return None;
                    }
                    let (ps, pe) = line_bounds(text, s - 1);
                    cur = (ps + column).min(pe);
                } else {
                    if e >= text.len() {
                        return None;
                    }
                    let (ns, ne) = line_bounds(text, e + 1);
                    cur = (ns + column).min(ne);
                }
            }
            Some(cur as u32)
        }
        _ => {
            let delta = if direction == LEFT { -(offset as i64) } else { offset as i64 };
            let to = at as i64 + delta;
            (0..=len).contains(&to).then_some(to as u32)
        }
    }
}

fn beginning(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = new_position(m, 0);
    m.ret_u32(r);
}

fn end(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let len = utf16_len(&text_of(m, this));
    let r = new_position(m, len);
    m.ret_u32(r);
}

fn selected_text_range(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (at, len) = selection(m, this);
    let r = new_range(m, at, at + len);
    m.ret_u32(r);
}

fn set_selected_text_range(m: &mut Machine) {
    let (this, _sel, r): (Id, Sel, Id) = m.args();
    let Some((a, b)) = span(m, r) else { return };
    set_selection(m, this, a, b - a);
}

fn marked_text_range(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn text_in_range(m: &mut Machine) {
    let (this, _sel, r): (Id, Sel, Id) = m.args();
    let Some((a, b)) = span(m, r) else {
        m.ret_u32(NIL);
        return;
    };
    let u = units(&text_of(m, this));
    let a = (a as usize).min(u.len());
    let b = (b as usize).clamp(a, u.len());
    let out = new_autoreleased(m, &String::from_utf16_lossy(&u[a..b]));
    m.ret_u32(out);
}

fn replace_range(m: &mut Machine) {
    let (this, _sel, r, t): (Id, Sel, Id, Id) = m.args();
    let Some((a, b)) = span(m, r) else { return };
    let with = if t == NIL { String::new() } else { to_rust(m, t) };
    let len = utf16_len(&text_of(m, this));
    let a = a.min(len);
    replace_text(m, this, a, b.min(len).saturating_sub(a), &with);
}

fn position_from_offset(m: &mut Machine) {
    let (this, _sel, p, off): (Id, Sel, Id, i32) = m.args();
    let u = units(&text_of(m, this));
    let r = match position(m, p).and_then(|at| moved(&u, at, 2, off)) {
        Some(at) => new_position(m, at),
        None => NIL,
    };
    m.ret_u32(r);
}

fn position_in_direction(m: &mut Machine) {
    let (this, _sel, p, direction, off): (Id, Sel, Id, i32, i32) = m.args();
    let u = units(&text_of(m, this));
    let r = match position(m, p).and_then(|at| moved(&u, at, direction, off)) {
        Some(at) => new_position(m, at),
        None => NIL,
    };
    m.ret_u32(r);
}

fn offset_between(m: &mut Machine) {
    let (_this, _sel, a, b): (Id, Sel, Id, Id) = m.args();
    let r = match (position(m, a), position(m, b)) {
        (Some(a), Some(b)) => b as i32 - a as i32,
        _ => 0,
    };
    m.ret_i32(r);
}

fn compare_positions(m: &mut Machine) {
    let (_this, _sel, a, b): (Id, Sel, Id, Id) = m.args();
    let r = match (position(m, a), position(m, b)) {
        (Some(a), Some(b)) => match a.cmp(&b) {
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1,
        },
        _ => 0,
    };
    m.ret_i32(r);
}

fn range_between(m: &mut Machine) {
    let (_this, _sel, a, b): (Id, Sel, Id, Id) = m.args();
    let r = match (position(m, a), position(m, b)) {
        (Some(a), Some(b)) => new_range(m, a, b),
        _ => NIL,
    };
    m.ret_u32(r);
}

fn farthest_in_range(m: &mut Machine) {
    let (_this, _sel, r, direction): (Id, Sel, Id, i32) = m.args();
    let out = match span(m, r) {
        Some((a, b)) => new_position(m, if direction == LEFT || direction == UP { a } else { b }),
        None => NIL,
    };
    m.ret_u32(out);
}

fn extend_position(m: &mut Machine) {
    let (this, _sel, p, direction): (Id, Sel, Id, i32) = m.args();
    let u = units(&text_of(m, this));
    let out = match position(m, p) {
        Some(at) => {
            let (s, e) = line_bounds(&u, at as usize);
            let at = at as usize;
            match direction {
                LEFT | UP => new_range(m, s as u32, at as u32),
                _ => new_range(m, at as u32, e as u32),
            }
        }
        None => NIL,
    };
    m.ret_u32(out);
}

fn tokenizer(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let cls = objc::class_named(m, "UITextInputStringTokenizer");
    let t = msg(m, cls, "alloc", &[]);
    let t = msg(m, t, "initWithTextInput:", &[this]);
    let r = objc::autorelease(m, t);
    m.ret_u32(r);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct InputDelegate(Id);

fn input_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<InputDelegate>(m, this).map(|d| d.0).unwrap_or(NIL);
    m.ret_u32(r);
}

fn set_input_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    super::ext::<InputDelegate>(m, this).0 = d;
}

fn selected_string(m: &mut Machine, v: Id) -> String {
    let (at, len) = selection(m, v);
    let u = units(&text_of(m, v));
    let a = (at as usize).min(u.len());
    let b = (a + len as usize).min(u.len());
    String::from_utf16_lossy(&u[a..b])
}

fn copy(m: &mut Machine) {
    let (this, _sel, _sender): (Id, Sel, Id) = m.args();
    let s = selected_string(m, this);
    if s.is_empty() {
        return;
    }
    let board = super::pasteboard::general(m);
    super::pasteboard::copy_string(m, board, &s);
}

fn cut(m: &mut Machine) {
    let (this, _sel, _sender): (Id, Sel, Id) = m.args();
    let s = selected_string(m, this);
    if s.is_empty() {
        return;
    }
    let board = super::pasteboard::general(m);
    super::pasteboard::copy_string(m, board, &s);
    let (at, len) = selection(m, this);
    replace_text(m, this, at, len, "");
}

fn paste(m: &mut Machine) {
    let (this, _sel, _sender): (Id, Sel, Id) = m.args();
    let board = super::pasteboard::general(m);
    let s = msg(m, board, "string", &[]);
    if s == NIL {
        return;
    }
    let s = to_rust(m, s);
    let (at, len) = selection(m, this);
    replace_text(m, this, at, len, &s);
}

fn select_all(m: &mut Machine) {
    let (this, _sel, _sender): (Id, Sel, Id) = m.args();
    let len = utf16_len(&text_of(m, this));
    set_selection(m, this, 0, len);
}

fn range_start(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match span(m, this) {
        Some((a, _)) => new_position(m, a),
        None => NIL,
    };
    m.ret_u32(r);
}

fn range_end(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match span(m, this) {
        Some((_, b)) => new_position(m, b),
        None => NIL,
    };
    m.ret_u32(r);
}

fn range_is_empty(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = span(m, this).map_or(true, |(a, b)| a == b);
    m.ret_bool(r);
}

pub const TEXT_INPUT: &[(&str, crate::HostFn)] = &[
    ("beginningOfDocument", beginning),
    ("endOfDocument", end),
    ("selectedTextRange", selected_text_range),
    ("setSelectedTextRange:", set_selected_text_range),
    ("markedTextRange", marked_text_range),
    ("textInRange:", text_in_range),
    ("replaceRange:withText:", replace_range),
    ("positionFromPosition:offset:", position_from_offset),
    ("positionFromPosition:inDirection:offset:", position_in_direction),
    ("offsetFromPosition:toPosition:", offset_between),
    ("comparePosition:toPosition:", compare_positions),
    ("textRangeFromPosition:toPosition:", range_between),
    ("positionWithinRange:farthestInDirection:", farthest_in_range),
    ("characterRangeByExtendingPosition:inDirection:", extend_position),
    ("tokenizer", tokenizer),
    ("firstRectForRange:", first_rect_for_range),
    ("inputDelegate", input_delegate),
    ("setInputDelegate:", set_input_delegate),
    ("copy:", copy),
    ("cut:", cut),
    ("paste:", paste),
    ("selectAll:", select_all),
];

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "UITextRange",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[("start", range_start), ("end", range_end), ("isEmpty", range_is_empty)],
}];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horizontal_moves_stay_in_the_text() {
        let t = units("hello");
        assert_eq!(moved(&t, 1, 2, 3), Some(4));
        assert_eq!(moved(&t, 1, LEFT, 1), Some(0));
        assert_eq!(moved(&t, 1, LEFT, 2), None);
        assert_eq!(moved(&t, 4, 2, 2), None);
        assert_eq!(moved(&t, 5, 2, -5), Some(0));
    }

    #[test]
    fn vertical_moves_keep_the_column() {
        let t = units("abcd\nef\nghij");
        assert_eq!(moved(&t, 3, DOWN, 1), Some(7));
        assert_eq!(moved(&t, 3, DOWN, 2), Some(11));
        assert_eq!(moved(&t, 9, UP, 2), Some(1));
        assert_eq!(moved(&t, 1, UP, 1), None);
        assert_eq!(moved(&t, 9, DOWN, 1), None);
    }

    #[test]
    fn lines_around_a_position() {
        let t = units("ab\ncd");
        assert_eq!(line_bounds(&t, 1), (0, 2));
        assert_eq!(line_bounds(&t, 3), (3, 5));
        assert_eq!(line_bounds(&t, 5), (3, 5));
    }

    fn rect_of(b: &mut crate::testbench::Bench, input: Id, from: u32, to: u32) -> crate::uikit::geometry::Rect {
        let range = new_range(&mut b.m, from, to);
        let out = b.alloc(16);
        let sel = objc::sel(&mut b.m, "firstRectForRange:");
        objc::msg_send_stret(&mut b.m, out, input, sel, &[range]);
        let f = |o: u32| f32::from_bits(b.read_u32(out + o));
        crate::uikit::geometry::Rect::new(f(0), f(4), f(8), f(12))
    }

    #[test]
    fn first_rects_follow_the_laid_out_text() {
        let mut b = crate::testbench::Bench::new();
        let field = b.class_msg("UITextField", "alloc", &[]);
        let field = b.msg(field, "initWithFrame:", &[0, 0, 200f32.to_bits(), 30f32.to_bits()]);
        let text = b.string("abcdef");
        b.msg(field, "setText:", &[text]);
        assert_eq!(b.msg(field, "textInputView", &[]), field);
        let whole = rect_of(&mut b, field, 0, 6);
        let head = rect_of(&mut b, field, 0, 3);
        let tail = rect_of(&mut b, field, 3, 6);
        assert_eq!(whole.x, 0.0);
        assert!(head.w > 0.0 && (head.w + tail.w - whole.w).abs() < 1e-3);
        assert_eq!(tail.x, head.x + head.w);
        assert_eq!(head.y, (30.0 - head.h) / 2.0);
        crate::uikit::textinput::set_text_offset(&mut b.m, field, 5.0, 2.0);
        let moved_head = rect_of(&mut b, field, 0, 3);
        assert_eq!((moved_head.x, moved_head.y), (head.x + 5.0, head.y + 2.0));
        let view = b.class_msg("UITextView", "alloc", &[]);
        let view = b.msg(view, "initWithFrame:", &[0, 0, 200f32.to_bits(), 200f32.to_bits()]);
        let text = b.string("one
two");
        b.msg(view, "setText:", &[text]);
        let first = rect_of(&mut b, view, 0, 3);
        let second = rect_of(&mut b, view, 4, 7);
        assert_eq!(first.x, second.x);
        assert_eq!(second.y, first.y + first.h);
        assert!(second.w > 0.0);
    }
}
