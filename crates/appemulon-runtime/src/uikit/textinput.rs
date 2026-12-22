use super::geometry::{Rect, Size};
use super::view::{bounds_of, set_needs_display};
use super::{ext, ext_get, ext_take};
use crate::foundation::coder;
use crate::foundation::string::{get_or_constant, new_autoreleased, to_rust};
use crate::objc::{self, msg, msg_class, responds_to, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use appemulon_host::HostKey;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct TextData {
    text: String,
    placeholder: Option<String>,
    font: Id,
    color: Id,
    align: i32,
    border: i32,
    delegate: Id,
    editing: bool,
    secure: bool,
    clear_mode: i32,
    keyboard_type: i32,
    return_key: i32,
    autocap: i32,
    autocorrect: i32,
    appearance: i32,
    return_auto: bool,
    clears_on_begin: bool,
    background: Id,
    editable: bool,
    adjusts: bool,
    min_font: f32,
    input_view: Id,
    accessory: Id,
    is_view: bool,
    caret: u32,
    left_view: Id,
    right_view: Id,
    left_mode: i32,
    right_mode: i32,
    #[serde(default)]
    selection: u32,
    #[serde(default)]
    spell_checking: i32,
    #[serde(default)]
    clears_on_insertion: bool,
    #[serde(default)]
    clear_pending: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Keyboard {
    pub visible: bool,
    pub shift: bool,
    pub symbols: bool,
    pub pressed: Option<usize>,
}

#[derive(Clone)]
pub struct Key {
    pub label: String,
    pub kind: KeyKind,
    pub rect: (f32, f32, f32, f32),
}

#[derive(Clone, PartialEq)]
pub enum KeyKind {
    Char(String),
    Shift,
    Backspace,
    Mode,
    Space,
    Return,
}

fn data(m: &mut Machine, v: Id) -> &mut TextData {
    ext::<TextData>(m, v)
}

pub fn is_text_input(m: &Machine, v: Id) -> bool {
    v != NIL && ext_get::<TextData>(m, v).is_some()
}

fn keyboard_height(m: &Machine) -> f32 {
    if super::is_landscape(m) {
        162.0
    } else {
        216.0
    }
}

pub fn keyboard_display_rect(m: &Machine) -> Rect {
    let (w, h) = super::display_size(m);
    let kh = keyboard_height(m);
    Rect::new(0.0, h - kh, w, kh)
}

fn keyboard_screen_rect(m: &Machine) -> Rect {
    let r = keyboard_display_rect(m);
    let (x0, y0) = super::display_to_screen(m, r.x, r.y);
    let (x1, y1) = super::display_to_screen(m, r.x + r.w, r.y + r.h);
    Rect::new(x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs())
}

pub fn keyboard_keys(m: &Machine) -> Vec<Key> {
    let kb = &m.fw.uikit.keyboard;
    let r = keyboard_display_rect(m);
    let rows: [&str; 3] = if kb.symbols { ["1234567890", "-/:;()$&@\"", ".,?!'"] } else { ["qwertyuiop", "asdfghjkl", "zxcvbnm"] };
    let row_h = r.h / 4.0;
    let unit = r.w / 10.0;
    let mut keys = Vec::new();
    for (ri, row) in rows.iter().enumerate() {
        let chars: Vec<char> = row.chars().collect();
        let width = if ri == 2 { (r.w - 3.0 * unit) / chars.len() as f32 } else { unit };
        let total = width * chars.len() as f32;
        let mut x = r.x + (r.w - total) / 2.0;
        let y = r.y + ri as f32 * row_h;
        if ri == 2 {
            keys.push(Key { label: if kb.symbols { "#".into() } else { "\u{21e7}".into() }, kind: KeyKind::Shift, rect: (r.x, y, unit * 1.4, row_h) });
        }
        for c in chars {
            let s = if kb.shift && !kb.symbols { c.to_uppercase().to_string() } else { c.to_string() };
            keys.push(Key { label: s.clone(), kind: KeyKind::Char(s), rect: (x, y, width, row_h) });
            x += width;
        }
        if ri == 2 {
            keys.push(Key { label: "\u{232b}".into(), kind: KeyKind::Backspace, rect: (r.x + r.w - unit * 1.4, y, unit * 1.4, row_h) });
        }
    }
    let y = r.y + 3.0 * row_h;
    keys.push(Key { label: if kb.symbols { "ABC".into() } else { "123".into() }, kind: KeyKind::Mode, rect: (r.x, y, unit * 2.0, row_h) });
    keys.push(Key { label: "space".into(), kind: KeyKind::Space, rect: (r.x + unit * 2.0, y, unit * 5.5, row_h) });
    keys.push(Key { label: "return".into(), kind: KeyKind::Return, rect: (r.x + unit * 7.5, y, unit * 2.5, row_h) });
    keys
}

pub fn keyboard_touch(m: &mut Machine, phase: appemulon_host::TouchPhase, x: f32, y: f32) -> bool {
    if !m.fw.uikit.keyboard.visible {
        return false;
    }
    let r = keyboard_display_rect(m);
    let inside = x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h;
    if !inside && m.fw.uikit.keyboard.pressed.is_none() {
        return false;
    }
    let keys = keyboard_keys(m);
    let hit = keys.iter().position(|k| x >= k.rect.0 && x < k.rect.0 + k.rect.2 && y >= k.rect.1 && y < k.rect.1 + k.rect.3);
    match phase {
        appemulon_host::TouchPhase::Began => {
            m.fw.uikit.keyboard.pressed = hit;
            m.fw.uikit.overlay.dirty = true;
        }
        appemulon_host::TouchPhase::Moved => {
            if m.fw.uikit.keyboard.pressed != hit {
                m.fw.uikit.keyboard.pressed = hit;
                m.fw.uikit.overlay.dirty = true;
            }
        }
        appemulon_host::TouchPhase::Ended => {
            let pressed = m.fw.uikit.keyboard.pressed.take();
            m.fw.uikit.overlay.dirty = true;
            if let (Some(p), Some(h)) = (pressed, hit) {
                if p == h {
                    press(m, &keys[h].kind);
                }
            }
        }
    }
    true
}

fn press(m: &mut Machine, k: &KeyKind) {
    match k {
        KeyKind::Char(s) => {
            let s = s.clone();
            insert_text(m, &s);
            if m.fw.uikit.keyboard.shift {
                m.fw.uikit.keyboard.shift = false;
            }
        }
        KeyKind::Shift => {
            if m.fw.uikit.keyboard.symbols {
                m.fw.uikit.keyboard.symbols = false;
            } else {
                m.fw.uikit.keyboard.shift = !m.fw.uikit.keyboard.shift;
            }
        }
        KeyKind::Backspace => key(m, HostKey::Backspace),
        KeyKind::Mode => m.fw.uikit.keyboard.symbols = !m.fw.uikit.keyboard.symbols,
        KeyKind::Space => insert_text(m, " "),
        KeyKind::Return => key(m, HostKey::Enter),
    }
    m.fw.uikit.overlay.dirty = true;
}

fn post(m: &mut Machine, name: &str, obj: Id, info: Id) {
    let n = get_or_constant(m, name);
    let note = crate::foundation::notification::new_notification(m, n, obj, info);
    crate::foundation::notification::post(m, note);
}

fn keyboard_info(m: &mut Machine, showing: bool) -> Id {
    let r = keyboard_screen_rect(m);
    let off = if super::is_landscape(m) { Rect::new(r.x - r.w * if m.fw.uikit.device_orientation == 3 { 1.0 } else { -1.0 }, r.y, r.w, r.h) } else { Rect::new(r.x, r.y + r.h, r.w, r.h) };
    let (begin, end) = if showing { (off, r) } else { (r, off) };
    let rect_ty = "{CGRect={CGPoint=ff}{CGSize=ff}}";
    let point_ty = "{CGPoint=ff}";
    let vals = [
        ("UIKeyboardFrameBeginUserInfoKey", crate::foundation::value::new_value(m, &[begin.x, begin.y, begin.w, begin.h], rect_ty)),
        ("UIKeyboardFrameEndUserInfoKey", crate::foundation::value::new_value(m, &[end.x, end.y, end.w, end.h], rect_ty)),
        ("UIKeyboardBoundsUserInfoKey", crate::foundation::value::new_value(m, &[0.0, 0.0, r.w, r.h], rect_ty)),
        ("UIKeyboardCenterBeginUserInfoKey", crate::foundation::value::new_value(m, &[begin.x + begin.w / 2.0, begin.y + begin.h / 2.0], point_ty)),
        ("UIKeyboardCenterEndUserInfoKey", crate::foundation::value::new_value(m, &[end.x + end.w / 2.0, end.y + end.h / 2.0], point_ty)),
        ("UIKeyboardAnimationDurationUserInfoKey", crate::foundation::number::new_number_autoreleased(m, crate::foundation::number::NumberData::Double(0.25))),
        ("UIKeyboardAnimationCurveUserInfoKey", crate::foundation::number::new_number_autoreleased(m, crate::foundation::number::NumberData::Int(0))),
    ];
    let pairs: Vec<(Id, Id)> = vals.iter().map(|(k, v)| (get_or_constant(m, k), *v)).collect();
    let d = crate::foundation::dictionary::new_dict(m, &pairs);
    objc::autorelease(m, d)
}

fn show_keyboard(m: &mut Machine) {
    if m.fw.uikit.keyboard.visible {
        return;
    }
    let info = keyboard_info(m, true);
    post(m, "UIKeyboardWillShowNotification", NIL, info);
    m.fw.uikit.keyboard.visible = true;
    m.fw.uikit.overlay.dirty = true;
    post(m, "UIKeyboardDidShowNotification", NIL, info);
}

fn hide_keyboard(m: &mut Machine) {
    if !m.fw.uikit.keyboard.visible {
        return;
    }
    let info = keyboard_info(m, false);
    post(m, "UIKeyboardWillHideNotification", NIL, info);
    m.fw.uikit.keyboard.visible = false;
    m.fw.uikit.keyboard.pressed = None;
    m.fw.uikit.overlay.dirty = true;
    post(m, "UIKeyboardDidHideNotification", NIL, info);
}

fn ask(m: &mut Machine, v: Id, sel: &str, args: &[u32]) -> bool {
    let d = data(m, v).delegate;
    if d == NIL || !responds_to(m, d, sel) {
        return true;
    }
    let mut all = vec![v];
    all.extend_from_slice(args);
    msg(m, d, sel, &all) & 0xff != 0
}

fn tell(m: &mut Machine, v: Id, sel: &str, args: &[u32]) {
    let d = data(m, v).delegate;
    if d != NIL && responds_to(m, d, sel) {
        let mut all = vec![v];
        all.extend_from_slice(args);
        msg(m, d, sel, &all);
    }
}

fn prefix(m: &mut Machine, v: Id) -> &'static str {
    if data(m, v).is_view {
        "textView"
    } else {
        "textField"
    }
}

pub fn begin_editing(m: &mut Machine, v: Id) -> bool {
    if data(m, v).editing {
        return true;
    }
    if data(m, v).is_view && !data(m, v).editable {
        return false;
    }
    let p = prefix(m, v);
    if !ask(m, v, &format!("{p}ShouldBeginEditing:"), &[]) {
        return false;
    }
    let current = m.fw.uikit.first_responder;
    if current != NIL && current != v {
        let ok = msg(m, current, "resignFirstResponder", &[]) & 0xff != 0;
        if !ok {
            return false;
        }
    }
    m.fw.uikit.first_responder = v;
    data(m, v).editing = true;
    data(m, v).clear_pending = data(m, v).clears_on_insertion;
    layout_side_views(m, v);
    if data(m, v).clears_on_begin {
        data(m, v).text.clear();
    }
    set_needs_display(m, v);
    show_keyboard(m);
    tell(m, v, &format!("{p}DidBeginEditing:"), &[]);
    if p == "textField" {
        super::controls::send_actions(m, v, 1 << 16, NIL);
        post(m, "UITextFieldTextDidBeginEditingNotification", v, NIL);
    } else {
        post(m, "UITextViewTextDidBeginEditingNotification", v, NIL);
    }
    true
}

pub fn end_editing(m: &mut Machine, v: Id, force: bool) -> bool {
    if !data(m, v).editing {
        return true;
    }
    let p = prefix(m, v);
    if !force && !ask(m, v, &format!("{p}ShouldEndEditing:"), &[]) {
        return false;
    }
    data(m, v).editing = false;
    layout_side_views(m, v);
    if m.fw.uikit.first_responder == v {
        m.fw.uikit.first_responder = NIL;
    }
    set_needs_display(m, v);
    hide_keyboard(m);
    tell(m, v, &format!("{p}DidEndEditing:"), &[]);
    if p == "textField" {
        super::controls::send_actions(m, v, 1 << 18, NIL);
        post(m, "UITextFieldTextDidEndEditingNotification", v, NIL);
    } else {
        post(m, "UITextViewTextDidEndEditingNotification", v, NIL);
    }
    true
}

pub fn utf16_len(s: &str) -> u32 {
    s.encode_utf16().count() as u32
}

pub fn is_editable_input(m: &mut Machine, v: Id) -> bool {
    data(m, v).editable
}

pub fn is_secure_input(m: &mut Machine, v: Id) -> bool {
    data(m, v).secure
}

pub fn text_of(m: &mut Machine, v: Id) -> String {
    data(m, v).text.clone()
}

pub fn shown_line(m: &mut Machine, v: Id) -> (String, bool, bool) {
    let d = data(m, v);
    if d.text.is_empty() {
        return (d.placeholder.clone().unwrap_or_default(), true, d.editing);
    }
    let s = if d.secure { "\u{2022}".repeat(d.text.chars().count()) } else { d.text.clone() };
    (s, false, d.editing)
}

pub fn selection(m: &mut Machine, v: Id) -> (u32, u32) {
    let at = caret_of(m, v);
    (at, data(m, v).selection)
}

pub fn set_selection(m: &mut Machine, v: Id, start: u32, len: u32) {
    let total = utf16_len(&data(m, v).text);
    let start = start.min(total);
    let d = data(m, v);
    d.caret = start;
    d.selection = len.min(total - start);
    set_needs_display(m, v);
}

fn replace(m: &mut Machine, v: Id, start: u32, len: u32, with: &str) {
    let p = prefix(m, v);
    let w = new_autoreleased(m, with);
    let ok = if p == "textField" {
        ask(m, v, "textField:shouldChangeCharactersInRange:replacementString:", &[start, len, w])
    } else {
        ask(m, v, "textView:shouldChangeTextInRange:replacementText:", &[start, len, w])
    };
    if !ok {
        return;
    }
    replace_text(m, v, start, len, with);
}

pub fn replace_text(m: &mut Machine, v: Id, start: u32, len: u32, with: &str) {
    let p = prefix(m, v);
    let units: Vec<u16> = data(m, v).text.encode_utf16().collect();
    let s = (start as usize).min(units.len());
    let e = (s + len as usize).min(units.len());
    let mut out: Vec<u16> = units[..s].to_vec();
    out.extend(with.encode_utf16());
    out.extend_from_slice(&units[e..]);
    data(m, v).text = String::from_utf16_lossy(&out);
    data(m, v).caret = (s + with.encode_utf16().count()) as u32;
    data(m, v).selection = 0;
    if data(m, v).is_view {
        super::textkit::view_text_replaced(m, v, s as u32, (e - s) as u32, with);
    }
    set_needs_display(m, v);
    if p == "textField" {
        super::controls::send_actions(m, v, 1 << 17, NIL);
        post(m, "UITextFieldTextDidChangeNotification", v, NIL);
    } else {
        update_content_size(m, v);
        tell(m, v, "textViewDidChange:", &[]);
        post(m, "UITextViewTextDidChangeNotification", v, NIL);
    }
}

fn insertion_range(m: &mut Machine, v: Id) -> (u32, u32) {
    if std::mem::take(&mut data(m, v).clear_pending) {
        (0, utf16_len(&data(m, v).text))
    } else {
        selection(m, v)
    }
}

pub fn insert_text(m: &mut Machine, s: &str) {
    let v = m.fw.uikit.first_responder;
    if !is_text_input(m, v) || !data(m, v).editing {
        return;
    }
    let (at, sel) = insertion_range(m, v);
    replace(m, v, at, sel, s);
}

fn caret_of(m: &mut Machine, v: Id) -> u32 {
    let len = utf16_len(&data(m, v).text);
    let d = data(m, v);
    d.caret = d.caret.min(len);
    d.selection = d.selection.min(len - d.caret);
    d.caret
}

pub fn key(m: &mut Machine, k: HostKey) {
    let v = m.fw.uikit.first_responder;
    if !is_text_input(m, v) || !data(m, v).editing {
        return;
    }
    let is_view = data(m, v).is_view;
    let (sel_start, sel_len) = selection(m, v);
    if sel_len > 0 && matches!(k, HostKey::Backspace | HostKey::Delete) {
        replace(m, v, sel_start, sel_len, "");
        return;
    }
    if sel_len > 0 && matches!(k, HostKey::Left | HostKey::Right) {
        let at = if k == HostKey::Left { sel_start } else { sel_start + sel_len };
        set_selection(m, v, at, 0);
        return;
    }
    data(m, v).selection = 0;
    match k {
        HostKey::Backspace => {
            let at = caret_of(m, v) as usize;
            let units: Vec<u16> = data(m, v).text.encode_utf16().collect();
            if at > 0 {
                let cut = if at >= 2 && (0xDC00..0xE000).contains(&units[at - 1]) { 2 } else { 1 };
                replace(m, v, (at - cut) as u32, cut as u32, "");
            }
        }
        HostKey::Delete => {
            let at = caret_of(m, v) as usize;
            let units: Vec<u16> = data(m, v).text.encode_utf16().collect();
            if at < units.len() {
                let cut = if at + 1 < units.len() && (0xD800..0xDC00).contains(&units[at]) { 2 } else { 1 };
                replace(m, v, at as u32, cut as u32, "");
            }
        }
        HostKey::Left => {
            let at = caret_of(m, v);
            data(m, v).caret = at.saturating_sub(1);
            set_needs_display(m, v);
        }
        HostKey::Right => {
            let at = caret_of(m, v);
            let len = utf16_len(&data(m, v).text);
            data(m, v).caret = (at + 1).min(len);
            set_needs_display(m, v);
        }
        HostKey::Home => {
            data(m, v).caret = 0;
            set_needs_display(m, v);
        }
        HostKey::End => {
            let len = utf16_len(&data(m, v).text);
            data(m, v).caret = len;
            set_needs_display(m, v);
        }
        HostKey::Enter if is_view => insert_text(m, "\n"),
        HostKey::Enter => {
            let ok = ask(m, v, "textFieldShouldReturn:", &[]);
            if ok {
                super::controls::send_actions(m, v, 1 << 19, NIL);
            }
        }
        HostKey::Escape => {
            end_editing(m, v, false);
        }
        HostKey::Tab if is_view => insert_text(m, "\t"),
        _ => {}
    }
}

fn font_or_default(m: &mut Machine, v: Id) -> Id {
    let f = data(m, v).font;
    if f != NIL {
        return f;
    }
    let size = if data(m, v).is_view { 12.0f32 } else { 17.0 };
    msg_class(m, "UIFont", "systemFontOfSize:", &[size.to_bits()])
}

fn displayed(m: &mut Machine, v: Id) -> String {
    let d = data(m, v);
    if d.secure {
        "\u{2022}".repeat(d.text.chars().count())
    } else {
        d.text.clone()
    }
}

fn caret_visible(m: &Machine) -> bool {
    (m.now_seconds() * 2.0) as i64 % 2 == 0
}

fn field_draw(m: &mut Machine) {
    let (this, _sel, _r): (Id, Sel, Rect) = m.args();
    let ctx = m.fw.uikit.graphics_stack.last().copied().unwrap_or(NIL);
    if ctx == NIL {
        return;
    }
    let b = bounds_of(m, this);
    let fill = crate::frameworks::cg::fill_rect_rgba;
    let (border, bg) = {
        let d = data(m, this);
        (d.border, d.background)
    };
    if bg != NIL {
        let s = objc::sel(m, "drawInRect:");
        objc::msg_send(m, bg, s, &[b.x.to_bits(), b.y.to_bits(), b.w.to_bits(), b.h.to_bits()]);
    } else {
        match border {
            1 => {
                fill(m, ctx, b, [0.0, 0.0, 0.0, 1.0]);
                fill(m, ctx, Rect::new(b.x + 1.0, b.y + 1.0, b.w - 2.0, b.h - 2.0), [1.0, 1.0, 1.0, 1.0]);
            }
            2 => {
                fill(m, ctx, b, [0.45, 0.45, 0.45, 1.0]);
                fill(m, ctx, Rect::new(b.x + 2.0, b.y + 2.0, b.w - 3.0, b.h - 3.0), [1.0, 1.0, 1.0, 1.0]);
            }
            3 => {
                fill(m, ctx, Rect::new(b.x + 2.0, b.y, b.w - 4.0, b.h), [0.6, 0.6, 0.62, 1.0]);
                fill(m, ctx, Rect::new(b.x, b.y + 2.0, b.w, b.h - 4.0), [0.6, 0.6, 0.62, 1.0]);
                fill(m, ctx, Rect::new(b.x + 3.0, b.y + 1.0, b.w - 6.0, b.h - 2.0), [1.0, 1.0, 1.0, 1.0]);
                fill(m, ctx, Rect::new(b.x + 1.0, b.y + 3.0, b.w - 2.0, b.h - 6.0), [1.0, 1.0, 1.0, 1.0]);
            }
            _ => {}
        }
    }
    let font = font_or_default(m, this);
    let text = displayed(m, this);
    let (align, editing, placeholder, color) = {
        let d = data(m, this);
        (d.align, d.editing, d.placeholder.clone(), d.color)
    };
    let tr = field_text_rect(m, this);
    if text.is_empty() {
        if let Some(p) = placeholder {
            let custom = ext_get::<AttributedPlaceholder>(m, this).map(|a| a.color).unwrap_or(NIL);
            let pc = if custom != NIL {
                let c = super::color::color_of(m, custom);
                [c.r, c.g, c.b, c.a]
            } else {
                [0.7, 0.7, 0.7, 1.0]
            };
            crate::frameworks::cg::set_fill_rgba(m, ctx, pc);
            super::strings::draw_text_block(m, ctx, &p, font, tr, (align, 1), true);
        }
    } else {
        let c = if color == NIL { super::color::ColorData { r: 0.0, g: 0.0, b: 0.0, a: 1.0 } } else { super::color::color_of(m, color) };
        crate::frameworks::cg::set_fill_rgba(m, ctx, [c.r, c.g, c.b, c.a]);
        let size = super::strings::text_size(m, &text, font);
        let shown = if size.w > tr.w {
            let mut chars: Vec<char> = text.chars().collect();
            while !chars.is_empty() && super::strings::text_size(m, &chars.iter().collect::<String>(), font).w > tr.w - 4.0 {
                chars.remove(0);
            }
            chars.into_iter().collect()
        } else {
            text.clone()
        };
        super::strings::draw_text_block(m, ctx, &shown, font, tr, (if size.w > tr.w { 0 } else { align }, 1), true);
    }
    if editing && caret_visible(m) {
        let at = caret_of(m, this) as usize;
        let x = field_x_at(m, &text, font, tr, align, at);
        let h = super::strings::text_size(m, "Ag", font).h;
        fill(m, ctx, Rect::new(x + 1.0, tr.y + (tr.h - h) / 2.0, 2.0, h), [0.26, 0.42, 0.95, 1.0]);
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct TextOffset(f32, f32);

pub fn set_text_offset(m: &mut Machine, field: Id, dx: f32, dy: f32) {
    *ext::<TextOffset>(m, field) = TextOffset(dx, dy);
    set_needs_display(m, field);
}

pub fn text_offset(m: &Machine, field: Id) -> (f32, f32) {
    ext_get::<TextOffset>(m, field).map(|o| (o.0, o.1)).unwrap_or((0.0, 0.0))
}

fn field_text_rect(m: &mut Machine, this: Id) -> Rect {
    let b = bounds_of(m, this);
    let inset = if data(m, this).border == 0 { 0.0 } else { 7.0 };
    let (left_w, right_w) = side_widths(m, this);
    let lx = if left_w > 0.0 { left_w } else { inset };
    let rx = if right_w > 0.0 { right_w } else { inset };
    let (dx, dy) = text_offset(m, this);
    Rect::new(b.x + lx + dx, b.y + dy, (b.w - lx - rx).max(0.0), b.h)
}

fn field_x_at(m: &Machine, text: &str, font: Id, tr: Rect, align: i32, at: usize) -> f32 {
    let before = String::from_utf16_lossy(&text.encode_utf16().take(at).collect::<Vec<u16>>());
    let full = super::strings::text_size(m, text, font).w;
    let bw = super::strings::text_size(m, &before, font).w;
    let w = if full > tr.w { (tr.w - 2.0) - (full - bw).min(tr.w - 2.0) } else { bw.min(tr.w - 2.0) };
    match align {
        1 if full <= tr.w => tr.x + (tr.w - full) / 2.0 + w,
        2 if full <= tr.w => tr.x + tr.w - full + w,
        _ => tr.x + w,
    }
}

pub fn first_rect(m: &mut Machine, v: Id, start: u32, end: u32) -> Rect {
    let font = font_or_default(m, v);
    let align = data(m, v).align;
    if !data(m, v).is_view {
        let text = displayed(m, v);
        let tr = field_text_rect(m, v);
        let x0 = field_x_at(m, &text, font, tr, align, start as usize);
        let x1 = field_x_at(m, &text, font, tr, align, end as usize);
        let h = super::strings::text_size(m, "Ag", font).h;
        return Rect::new(x0, tr.y + (tr.h - h) / 2.0, (x1 - x0).max(0.0), h);
    }
    let b = bounds_of(m, v);
    let text = data(m, v).text.clone();
    let (size, bold) = super::label::font_metrics(m, font);
    let i = super::textkit::text_insets(m, v).unwrap_or([8.0; 4]);
    let width = (b.w - i[1] - i[3]).max(1.0);
    let lh = super::strings::text_size(m, "Ag", font).h;
    let lines = super::strings::layout(&text, size, bold, width);
    let mut line_start = 0usize;
    let mut row = 0usize;
    for (n, l) in lines.iter().enumerate() {
        let len = l.encode_utf16().count();
        row = n;
        if (start as usize) <= line_start + len || n + 1 == lines.len() {
            break;
        }
        line_start += len + 1;
    }
    let line: Vec<u16> = lines.get(row).map(|l| l.encode_utf16().collect()).unwrap_or_default();
    let col0 = (start as usize).saturating_sub(line_start).min(line.len());
    let col1 = (end as usize).saturating_sub(line_start).clamp(col0, line.len());
    let piece = |a: usize, b: usize| String::from_utf16_lossy(&line[a..b]);
    let lw = super::strings::text_width(&piece(0, line.len()), size, bold);
    let left = match align {
        1 => i[1] + (width - lw) / 2.0,
        2 => i[1] + width - lw,
        _ => i[1],
    };
    let x0 = left + super::strings::text_width(&piece(0, col0), size, bold);
    let w = super::strings::text_width(&piece(col0, col1), size, bold);
    Rect::new(x0, i[0] + row as f32 * lh, w, lh)
}

fn view_draw(m: &mut Machine) {
    let (this, _sel, _r): (Id, Sel, Rect) = m.args();
    let ctx = m.fw.uikit.graphics_stack.last().copied().unwrap_or(NIL);
    if ctx == NIL {
        return;
    }
    let b = bounds_of(m, this);
    let font = font_or_default(m, this);
    let (text, color, align, editing) = {
        let d = data(m, this);
        (d.text.clone(), d.color, d.align, d.editing)
    };
    let c = if color == NIL { super::color::ColorData { r: 0.0, g: 0.0, b: 0.0, a: 1.0 } } else { super::color::color_of(m, color) };
    crate::frameworks::cg::set_fill_rgba(m, ctx, [c.r, c.g, c.b, c.a]);
    let content = super::scroll::data(m, this).content;
    let i = super::textkit::text_insets(m, this).unwrap_or([8.0; 4]);
    let r = Rect::new(i[1], i[0], (b.w - i[1] - i[3]).max(0.0), content.h.max(b.h));
    let shown = if editing && caret_visible(m) {
        let at = caret_of(m, this) as usize;
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut s = String::from_utf16_lossy(&units[..at.min(units.len())]);
        s.push('|');
        s.push_str(&String::from_utf16_lossy(&units[at.min(units.len())..]));
        s
    } else {
        text
    };
    super::strings::draw_text_block(m, ctx, &shown, font, r, (align, 0), false);
}

fn update_content_size(m: &mut Machine, v: Id) {
    let b = bounds_of(m, v);
    let font = font_or_default(m, v);
    let text = data(m, v).text.clone();
    let (size, bold) = super::label::font_metrics(m, font);
    let i = super::textkit::text_insets(m, v).unwrap_or([8.0; 4]);
    let lines = super::strings::layout(&text, size, bold, (b.w - i[1] - i[3]).max(1.0));
    let lh = super::strings::text_size(m, "Ag", font).h;
    let h = lines.len() as f32 * lh + i[0] + i[2];
    super::scroll::data(m, v).content = Size { w: b.w, h };
}

pub fn text_geometry_changed(m: &mut Machine, v: Id) {
    if data(m, v).is_view {
        update_content_size(m, v);
    }
    set_needs_display(m, v);
}

pub fn font_and_color(m: &mut Machine, v: Id) -> (Id, Id) {
    let font = font_or_default(m, v);
    let color = data(m, v).color;
    let color = if color == NIL { msg_class(m, "UIColor", "blackColor", &[]) } else { color };
    (font, color)
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct AttributedPlaceholder {
    text: Id,
    color: Id,
}

fn attributed_placeholder(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let stored = ext_get::<AttributedPlaceholder>(m, this).map(|a| a.text).unwrap_or(NIL);
    let r = if stored != NIL {
        stored
    } else {
        match data(m, this).placeholder.clone() {
            Some(p) => {
                let s = new_autoreleased(m, &p);
                let a = msg_class(m, "NSAttributedString", "alloc", &[]);
                let a = msg(m, a, "initWithString:", &[s]);
                objc::autorelease(m, a)
            }
            None => NIL,
        }
    };
    m.ret_u32(r);
}

fn set_attributed_placeholder(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let copy = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let (text, color) = if copy == NIL {
        (None, NIL)
    } else {
        let s = msg(m, copy, "string", &[]);
        let text = if s == NIL { String::new() } else { to_rust(m, s) };
        let color = if msg(m, copy, "length", &[]) > 0 {
            let attrs = msg(m, copy, "attributesAtIndex:effectiveRange:", &[0, 0]);
            super::text_attributes::color_of(m, attrs)
        } else {
            NIL
        };
        (Some(text), objc::retain(m, color))
    };
    data(m, this).placeholder = text;
    let a = ext::<AttributedPlaceholder>(m, this);
    let old = [std::mem::replace(&mut a.text, copy), std::mem::replace(&mut a.color, color)];
    crate::foundation::util::release_all(m, &old);
    set_needs_display(m, this);
}

fn forget_attributed_placeholder(m: &mut Machine, this: Id) {
    if let Some(a) = ext_take::<AttributedPlaceholder>(m, this) {
        crate::foundation::util::release_all(m, &[a.text, a.color]);
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct CaretBlink {
    shown: Option<bool>,
}

fn edit_tick(m: &mut Machine) {
    let v = m.fw.uikit.first_responder;
    if !is_text_input(m, v) || !data(m, v).editing {
        return;
    }
    let shown = caret_visible(m);
    let last = &mut ext::<CaretBlink>(m, v).shown;
    if *last != Some(shown) {
        *last = Some(shown);
        set_needs_display(m, v);
    }
}

pub fn tick(m: &mut Machine) {
    edit_tick(m);
}

fn touches_ended(m: &mut Machine) {
    let (this, _sel, _t, _e): (Id, Sel, Id, Id) = m.args();
    if data(m, this).is_view && super::scroll::end_drag(m, this) {
        return;
    }
    let enabled = m.objc.host::<super::view::ViewData>(this).is_some_and(|d| d.interaction);
    if enabled {
        begin_editing(m, this);
    }
}

fn touches_began(m: &mut Machine) {
    let (this, _sel, t, _e): (Id, Sel, Id, Id) = m.args();
    if data(m, this).is_view {
        let tt = crate::foundation::set::items_of(m, t).first().copied().unwrap_or(NIL);
        let wp = m.objc.host::<super::touch::TouchData>(tt).map(|d| d.location).unwrap_or_default();
        let p = super::view::from_window(m, this, wp);
        let o = super::scroll::offset(m, this);
        super::scroll::begin_drag(m, this, super::geometry::Point { x: p.x - o.x, y: p.y - o.y });
    }
}

fn touches_moved(m: &mut Machine) {
    let (this, _sel, t, _e): (Id, Sel, Id, Id) = m.args();
    if data(m, this).is_view {
        let tt = crate::foundation::set::items_of(m, t).first().copied().unwrap_or(NIL);
        let wp = m.objc.host::<super::touch::TouchData>(tt).map(|d| d.location).unwrap_or_default();
        let p = super::view::from_window(m, this, wp);
        let o = super::scroll::offset(m, this);
        super::scroll::drag_to(m, this, super::geometry::Point { x: p.x - o.x, y: p.y - o.y });
    }
}

fn become_first_responder(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = begin_editing(m, this);
    m.ret_bool(r);
}

fn resign_first_responder(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = end_editing(m, this, false);
    m.ret_bool(r);
}

fn is_first_responder(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.fw.uikit.first_responder == this;
    m.ret_bool(r);
}

fn yes(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(true);
}

fn is_editing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).editing;
    m.ret_bool(r);
}

fn text(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let t = data(m, this).text.clone();
    let r = new_autoreleased(m, &t);
    m.ret_u32(r);
}

fn set_text(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, Id) = m.args();
    let s = if t == NIL { String::new() } else { to_rust(m, t) };
    let len = utf16_len(&s);
    data(m, this).text = s;
    data(m, this).caret = len;
    data(m, this).selection = 0;
    if data(m, this).is_view {
        super::textkit::view_text_set(m, this);
        update_content_size(m, this);
    }
    set_needs_display(m, this);
}

pub fn adopt_storage_text(m: &mut Machine, v: Id, text: &str) {
    if !is_text_input(m, v) || data(m, v).text == text {
        return;
    }
    let len = utf16_len(text);
    let d = data(m, v);
    d.text = text.to_string();
    d.caret = d.caret.min(len);
    d.selection = d.selection.min(len - d.caret);
    if d.is_view {
        update_content_size(m, v);
    }
    set_needs_display(m, v);
}

fn placeholder(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let p = data(m, this).placeholder.clone();
    let r = match p {
        Some(p) => new_autoreleased(m, &p),
        None => NIL,
    };
    m.ret_u32(r);
}

fn set_placeholder(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, Id) = m.args();
    let s = if t == NIL { None } else { Some(to_rust(m, t)) };
    forget_attributed_placeholder(m, this);
    data(m, this).placeholder = s;
    set_needs_display(m, this);
}

macro_rules! obj_prop {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = data(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = objc::retain(m, v);
            let old = std::mem::replace(&mut data(m, this).$field, v);
            objc::release(m, old);
            set_needs_display(m, this);
        }
    };
}

macro_rules! int_prop {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = data(m, this).$field;
            m.ret_i32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, i32) = m.args();
            data(m, this).$field = v;
            set_needs_display(m, this);
        }
    };
}

macro_rules! bool_prop {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = data(m, this).$field;
            m.ret_bool(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, bool) = m.args();
            data(m, this).$field = v;
            set_needs_display(m, this);
        }
    };
}

obj_prop!(font, set_plain_font, font);
obj_prop!(text_color, set_plain_text_color, color);

fn set_font(m: &mut Machine) {
    let (this, _sel, _v): (Id, Sel, Id) = m.args();
    set_plain_font(m);
    if data(m, this).is_view {
        super::textkit::view_style_changed(m, this);
        update_content_size(m, this);
    }
}

fn set_text_color(m: &mut Machine) {
    let (this, _sel, _v): (Id, Sel, Id) = m.args();
    set_plain_text_color(m);
    if data(m, this).is_view {
        super::textkit::view_style_changed(m, this);
    }
}
obj_prop!(background, set_background, background);
obj_prop!(input_view, set_input_view, input_view);
obj_prop!(accessory, set_accessory, accessory);
int_prop!(alignment, set_alignment, align);
int_prop!(border, set_border, border);
int_prop!(clear_mode, set_clear_mode, clear_mode);
int_prop!(keyboard_type, set_keyboard_type, keyboard_type);
int_prop!(return_key, set_return_key, return_key);
int_prop!(autocap, set_autocap, autocap);
int_prop!(autocorrect, set_autocorrect, autocorrect);
int_prop!(appearance, set_appearance, appearance);
bool_prop!(secure, set_secure, secure);
bool_prop!(return_auto, set_return_auto, return_auto);
bool_prop!(clears_on_begin, set_clears_on_begin, clears_on_begin);
bool_prop!(editable, set_editable, editable);
bool_prop!(adjusts, set_adjusts, adjusts);
int_prop!(spell_checking, set_spell_checking, spell_checking);
bool_prop!(clears_on_insertion, set_clears_on_insertion, clears_on_insertion);

fn text_input_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_u32(this);
}

fn responder_text_input_mode(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = if is_text_input(m, this) {
        let cls = objc::class_named(m, "UITextInputMode");
        current_input_mode_object(m, cls)
    } else {
        NIL
    };
    m.ret_u32(r);
}

fn responder_reload_input_views(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if m.fw.uikit.first_responder == this && m.fw.uikit.keyboard.visible {
        m.fw.uikit.overlay.dirty = true;
    }
}

pub const RESPONDER: &[(&str, crate::HostFn)] = &[("textInputMode", responder_text_input_mode), ("reloadInputViews", responder_reload_input_views)];

fn delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).delegate;
    m.ret_u32(r);
}

fn set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    data(m, this).delegate = d;
    if data(m, this).is_view {
        super::scroll::data(m, this).delegate = d;
    }
}

fn min_font(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).min_font;
    m.ret_f32(r);
}

fn set_min_font(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    data(m, this).min_font = v;
}

fn selected_range(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let (at, len) = selection(m, this);
    m.ret_words(dest, &[at, len]);
}

fn set_selected_range(m: &mut Machine) {
    let (this, _sel, loc, len): (Id, Sel, u32, u32) = m.args();
    set_selection(m, this, loc, len);
}

fn has_text(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = !data(m, this).text.is_empty();
    m.ret_bool(r);
}

fn insert_text_method(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, Id) = m.args();
    let s = to_rust(m, t);
    if data(m, this).editing {
        let (at, len) = insertion_range(m, this);
        replace(m, this, at, len, &s);
    }
}

fn delete_backward(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if m.fw.uikit.first_responder == this {
        key(m, HostKey::Backspace);
    }
}

fn scroll_range(m: &mut Machine) {
    let (this, _sel, loc, _len): (Id, Sel, u32, u32) = m.args();
    let b = bounds_of(m, this);
    let font = font_or_default(m, this);
    let text = data(m, this).text.clone();
    let units: Vec<u16> = text.encode_utf16().collect();
    let before = String::from_utf16_lossy(&units[..(loc as usize).min(units.len())]);
    let (size, bold) = super::label::font_metrics(m, font);
    let lines = super::strings::layout(&before, size, bold, (b.w - 16.0).max(1.0)).len().max(1);
    let lh = super::strings::text_size(m, "Ag", font).h;
    let y = 8.0 + (lines - 1) as f32 * lh;
    let content_h = super::scroll::data(m, this).content.h;
    let target = if y < b.y {
        y
    } else if y + lh > b.y + b.h {
        y + lh - b.h
    } else {
        b.y
    };
    let max = (content_h - b.h).max(0.0);
    super::scroll::set_offset(m, this, super::geometry::Point { x: b.x, y: target.clamp(0.0, max) });
}

fn call_super(m: &mut Machine, class: &str, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, class);
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

fn field_init_with_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, super::geometry::Rect) = m.args();
    let r = call_super(m, "UIControl", this, "initWithFrame:", &[f.x.to_bits(), f.y.to_bits(), f.w.to_bits(), f.h.to_bits()]);
    data(m, r).editable = true;
    m.ret_u32(r);
}

fn decode_text_common(m: &mut Machine, this: Id, c: Id) {
    let text = coder::decode_string(m, c, "UIText").unwrap_or_default();
    let placeholder = coder::decode_string(m, c, "UIPlaceholder");
    let font = coder::decode_object(m, c, "UIFont");
    let font = objc::retain(m, font);
    let color = coder::decode_object(m, c, "UITextColor");
    let color = objc::retain(m, color);
    let align = coder::decode_int(m, c, "UITextAlignment") as i32;
    let border = coder::decode_int(m, c, "UIBorderStyle") as i32;
    let secure = coder::decode_bool(m, c, "UISecureTextEntry");
    let kt = coder::decode_int(m, c, "UIKeyboardType") as i32;
    let rk = coder::decode_int(m, c, "UIReturnKeyType") as i32;
    let cm = coder::decode_int(m, c, "UIClearButtonMode") as i32;
    let editable = coder::value(m, c, "UIEditable").is_none() || coder::decode_bool(m, c, "UIEditable");
    let delegate = coder::decode_object(m, c, "UIDelegate");
    let d = data(m, this);
    d.text = text;
    d.placeholder = placeholder;
    d.font = font;
    d.color = color;
    d.align = align;
    d.border = border;
    d.secure = secure;
    d.keyboard_type = kt;
    d.return_key = rk;
    d.clear_mode = cm;
    d.editable = editable;
    d.delegate = delegate;
}

fn field_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    super::nib::decode_view(m, this, c);
    decode_text_common(m, this, c);
    m.ret_u32(this);
}

fn view_init_with_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, super::geometry::Rect) = m.args();
    let r = call_super(m, "UIScrollView", this, "initWithFrame:", &[f.x.to_bits(), f.y.to_bits(), f.w.to_bits(), f.h.to_bits()]);
    let d = data(m, r);
    d.is_view = true;
    d.editable = true;
    let white = super::color::new_color(m, super::color::ColorData { r: 1.0, g: 1.0, b: 1.0, a: 1.0 });
    if let Some(v) = m.objc.host_mut::<super::view::ViewData>(r) {
        v.background = white;
        v.content_mode = 3;
    }
    m.ret_u32(r);
}

fn view_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    super::nib::decode_view(m, this, c);
    super::scroll::decode_scroll(m, this, c);
    decode_text_common(m, this, c);
    data(m, this).is_view = true;
    if let Some(v) = m.objc.host_mut::<super::view::ViewData>(this) {
        v.content_mode = 3;
    }
    update_content_size(m, this);
    m.ret_u32(this);
}

fn release_text(m: &mut Machine, this: Id) {
    if m.fw.uikit.first_responder == this {
        m.fw.uikit.first_responder = NIL;
        hide_keyboard(m);
    }
    if let Some(d) = ext_take::<TextData>(m, this) {
        crate::foundation::util::release_all(m, &[d.font, d.color, d.background, d.input_view, d.accessory, d.left_view, d.right_view]);
    }
}

fn side_visible(mode: i32, editing: bool) -> bool {
    match mode {
        1 => editing,
        2 => !editing,
        3 => true,
        _ => false,
    }
}

fn side_widths(m: &mut Machine, this: Id) -> (f32, f32) {
    let (l, r, lm, rm, editing) = {
        let d = data(m, this);
        (d.left_view, d.right_view, d.left_mode, d.right_mode, d.editing)
    };
    let width = |m: &Machine, v: Id, mode: i32| if v != NIL && side_visible(mode, editing) { super::view::frame_of(m, v).w } else { 0.0 };
    (width(m, l, lm), width(m, r, rm))
}

fn layout_side_views(m: &mut Machine, this: Id) {
    let (l, r, lm, rm, editing) = {
        let d = data(m, this);
        (d.left_view, d.right_view, d.left_mode, d.right_mode, d.editing)
    };
    let b = bounds_of(m, this);
    for (v, mode, left) in [(l, lm, true), (r, rm, false)] {
        if v == NIL {
            continue;
        }
        let f = super::view::frame_of(m, v);
        let x = if left { b.x } else { b.x + b.w - f.w };
        let y = b.y + ((b.h - f.h) / 2.0).floor();
        super::view::set_frame(m, v, Rect::new(x, y, f.w, f.h));
        if let Some(vd) = m.objc.host_mut::<super::view::ViewData>(v) {
            vd.hidden = !side_visible(mode, editing);
        }
    }
    set_needs_display(m, this);
}

fn set_side_view(m: &mut Machine, this: Id, v: Id, left: bool) {
    let v = objc::retain(m, v);
    let old = {
        let d = data(m, this);
        std::mem::replace(if left { &mut d.left_view } else { &mut d.right_view }, v)
    };
    if old != NIL && old != v {
        super::view::remove_from_superview(m, old);
    }
    objc::release(m, old);
    if v != NIL {
        super::view::add_subview(m, this, v);
    }
    layout_side_views(m, this);
}

fn left_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).left_view;
    m.ret_u32(r);
}

fn set_left_view(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    set_side_view(m, this, v, true);
}

fn right_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).right_view;
    m.ret_u32(r);
}

fn set_right_view(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    set_side_view(m, this, v, false);
}

fn left_mode(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).left_mode;
    m.ret_i32(r);
}

fn set_left_mode(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    data(m, this).left_mode = v;
    layout_side_views(m, this);
}

fn right_mode(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).right_mode;
    m.ret_i32(r);
}

fn set_right_mode(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    data(m, this).right_mode = v;
    layout_side_views(m, this);
}

fn field_layout_subviews(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    call_super(m, "UIControl", this, "layoutSubviews", &[]);
    layout_side_views(m, this);
}

fn field_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    forget_attributed_placeholder(m, this);
    release_text(m, this);
    call_super(m, "UIControl", this, "dealloc", &[]);
}

fn text_view_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    super::textkit::forget(m, this);
    release_text(m, this);
    call_super(m, "UIScrollView", this, "dealloc", &[]);
}

fn end_editing_view(m: &mut Machine) {
    let (this, _sel, force): (Id, Sel, bool) = m.args();
    let fr = m.fw.uikit.first_responder;
    let mut cur = fr;
    while cur != NIL {
        if cur == this {
            break;
        }
        cur = m.objc.host::<super::view::ViewData>(cur).map(|d| d.superview).unwrap_or(NIL);
    }
    let r = if cur == this && fr != NIL {
        if is_text_input(m, fr) {
            end_editing(m, fr, force)
        } else {
            msg(m, fr, "resignFirstResponder", &[]) & 0xff != 0
        }
    } else {
        true
    };
    m.ret_bool(r);
}

pub const VIEW_CATEGORY: &[(&str, crate::HostFn)] = &[("endEditing:", end_editing_view)];

const COMMON: &[(&str, crate::HostFn)] = &[
    ("text", text),
    ("setText:", set_text),
    ("font", font),
    ("setFont:", set_font),
    ("textColor", text_color),
    ("setTextColor:", set_text_color),
    ("textAlignment", alignment),
    ("setTextAlignment:", set_alignment),
    ("delegate", delegate),
    ("setDelegate:", set_delegate),
    ("isEditing", is_editing),
    ("canBecomeFirstResponder", yes),
    ("becomeFirstResponder", become_first_responder),
    ("resignFirstResponder", resign_first_responder),
    ("isFirstResponder", is_first_responder),
    ("isSecureTextEntry", secure),
    ("setSecureTextEntry:", set_secure),
    ("keyboardType", keyboard_type),
    ("setKeyboardType:", set_keyboard_type),
    ("returnKeyType", return_key),
    ("setReturnKeyType:", set_return_key),
    ("autocapitalizationType", autocap),
    ("setAutocapitalizationType:", set_autocap),
    ("autocorrectionType", autocorrect),
    ("setAutocorrectionType:", set_autocorrect),
    ("spellCheckingType", spell_checking),
    ("setSpellCheckingType:", set_spell_checking),
    ("clearsOnInsertion", clears_on_insertion),
    ("setClearsOnInsertion:", set_clears_on_insertion),
    ("textInputView", text_input_view),
    ("keyboardAppearance", appearance),
    ("setKeyboardAppearance:", set_appearance),
    ("enablesReturnKeyAutomatically", return_auto),
    ("setEnablesReturnKeyAutomatically:", set_return_auto),
    ("inputView", input_view),
    ("setInputView:", set_input_view),
    ("inputAccessoryView", accessory),
    ("setInputAccessoryView:", set_accessory),
    ("hasText", has_text),
    ("insertText:", insert_text_method),
    ("deleteBackward", delete_backward),
    ("touchesBegan:withEvent:", touches_began),
    ("touchesMoved:withEvent:", touches_moved),
    ("touchesEnded:withEvent:", touches_ended),
];

const FIELD: &[(&str, crate::HostFn)] = &[
    ("initWithFrame:", field_init_with_frame),
    ("initWithCoder:", field_init_with_coder),
    ("placeholder", placeholder),
    ("setPlaceholder:", set_placeholder),
    ("attributedPlaceholder", attributed_placeholder),
    ("setAttributedPlaceholder:", set_attributed_placeholder),
    ("borderStyle", border),
    ("setBorderStyle:", set_border),
    ("clearButtonMode", clear_mode),
    ("setClearButtonMode:", set_clear_mode),
    ("clearsOnBeginEditing", clears_on_begin),
    ("setClearsOnBeginEditing:", set_clears_on_begin),
    ("background", background),
    ("setBackground:", set_background),
    ("adjustsFontSizeToFitWidth", adjusts),
    ("setAdjustsFontSizeToFitWidth:", set_adjusts),
    ("minimumFontSize", min_font),
    ("setMinimumFontSize:", set_min_font),
    ("leftView", left_view),
    ("setLeftView:", set_left_view),
    ("rightView", right_view),
    ("setRightView:", set_right_view),
    ("leftViewMode", left_mode),
    ("setLeftViewMode:", set_left_mode),
    ("rightViewMode", right_mode),
    ("setRightViewMode:", set_right_mode),
    ("layoutSubviews", field_layout_subviews),
    ("drawRect:", field_draw),
    ("dealloc", field_dealloc),
];

const VIEW: &[(&str, crate::HostFn)] = &[
    ("initWithFrame:", view_init_with_frame),
    ("initWithCoder:", view_init_with_coder),
    ("isEditable", editable),
    ("setEditable:", set_editable),
    ("selectedRange", selected_range),
    ("setSelectedRange:", set_selected_range),
    ("scrollRangeToVisible:", scroll_range),
    ("drawRect:", view_draw),
    ("dealloc", text_view_dealloc),
];

fn current_input_mode_object(m: &mut Machine, cls: objc::Class) -> Id {
    if m.fw.uikit.input_mode == NIL {
        let o = objc::alloc_object(m, cls);
        m.fw.uikit.input_mode = o;
    }
    m.fw.uikit.input_mode
}

fn current_input_mode(m: &mut Machine) {
    let (cls, _sel): (objc::Class, Sel) = m.args();
    let r = current_input_mode_object(m, cls);
    m.ret_u32(r);
}

fn active_input_modes(m: &mut Machine) {
    let (cls, _sel): (objc::Class, Sel) = m.args();
    let mode = current_input_mode_object(m, cls);
    let r = crate::foundation::array::new_array_autoreleased(m, &[mode]);
    m.ret_u32(r);
}

fn input_mode_primary_language(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let tag = crate::foundation::locale::locale_id(m).replace('_', "-");
    let r = new_autoreleased(m, &tag);
    m.ret_u32(r);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate { name: "UITextField", superclass: Some("UIControl"), class_methods: &[], instance_methods: FIELD },
    ClassTemplate { name: "UITextView", superclass: Some("UIScrollView"), class_methods: &[], instance_methods: VIEW },
    ClassTemplate {
        name: "UITextInputMode",
        superclass: Some("NSObject"),
        class_methods: &[("currentInputMode", current_input_mode), ("activeInputModes", active_input_modes)],
        instance_methods: &[("primaryLanguage", input_mode_primary_language)],
    },
    ClassTemplate { name: "UITextPosition", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UITextInputStringTokenizer", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("initWithTextInput:", tokenizer_init)] },
];

pub const CATEGORIES: &[objc::CategoryTemplate] = &[
    objc::CategoryTemplate { class: "UITextField", class_methods: &[], instance_methods: COMMON },
    objc::CategoryTemplate { class: "UITextView", class_methods: &[], instance_methods: COMMON },
    objc::CategoryTemplate { class: "UITextField", class_methods: &[], instance_methods: super::textrange::TEXT_INPUT },
    objc::CategoryTemplate { class: "UITextView", class_methods: &[], instance_methods: super::textrange::TEXT_INPUT },
    objc::CategoryTemplate { class: "UIResponder", class_methods: &[], instance_methods: RESPONDER },
];

fn tokenizer_init(m: &mut Machine) {
    let (this, _sel, _input): (Id, Sel, Id) = m.args();
    m.ret_u32(this);
}
