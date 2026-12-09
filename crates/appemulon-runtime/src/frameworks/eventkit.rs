use crate::foundation::string::{get_or_constant, new_autoreleased, to_rust};
use crate::objc::{self, alloc_object, autorelease, free_object, msg, msg_class, ClassTemplate, Class, Id, Sel, NIL};
use crate::uikit::{ext, ext_get, ext_take};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct EventData {
    title: Id,
    location: Id,
    notes: Id,
    start: Id,
    end: Id,
    all_day: bool,
    calendar: Id,
    identifier: Id,
    alarms: Vec<Id>,
    url: Id,
    rules: Vec<Id>,
    #[serde(default)]
    due: Id,
    #[serde(default)]
    start_components: Id,
    #[serde(default)]
    completed: bool,
    #[serde(default)]
    completion: Id,
    #[serde(default)]
    priority: u32,
    #[serde(default)]
    availability: i32,
    #[serde(default)]
    structured_location: Id,
}

#[derive(Default, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct AlarmData {
    offset: f64,
    date: Id,
    #[serde(default)]
    location: Id,
    #[serde(default)]
    proximity: i32,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct StructuredLocationData {
    title: Id,
    geo: Id,
    radius: f64,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct StoreData {
    events: Vec<Id>,
    calendar: Id,
    #[serde(default)]
    reminders: Id,
    #[serde(default)]
    reminder_items: Vec<Id>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct CalendarData {
    title: Id,
    identifier: Id,
    #[serde(default)]
    entity: u32,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct PredicateData {
    start: f64,
    end: f64,
    calendars: Vec<Id>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    next_id: u32,
}

fn event(m: &mut Machine, this: Id) -> &mut EventData {
    if m.objc.host::<EventData>(this).is_none() {
        m.objc.set_host(this, EventData::default());
    }
    m.objc.host_mut::<EventData>(this).expect("event")
}

fn store(m: &mut Machine, this: Id) -> &mut StoreData {
    if m.objc.host::<StoreData>(this).is_none() {
        m.objc.set_host(this, StoreData::default());
    }
    m.objc.host_mut::<StoreData>(this).expect("event store")
}

fn store_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    store(m, this);
    m.ret_u32(this);
}

const ENTITY_EVENT: u32 = 0;
const ENTITY_REMINDER: u32 = 1;

fn new_calendar(m: &mut Machine, title: &str, ident: &str, entity: u32) -> Id {
    let cls = objc::class_named(m, "EKCalendar");
    let c = alloc_object(m, cls);
    let title = new_autoreleased(m, title);
    let title = objc::retain(m, title);
    let ident = new_autoreleased(m, ident);
    let ident = objc::retain(m, ident);
    m.objc.set_host(c, CalendarData { title, identifier: ident, entity });
    c
}

fn default_calendar(m: &mut Machine, this: Id) -> Id {
    if store(m, this).calendar == NIL {
        let c = new_calendar(m, "Calendar", "A1B2C3D4-CA1E-4DA2-8000-00000000CA1E", ENTITY_EVENT);
        store(m, this).calendar = c;
    }
    store(m, this).calendar
}

fn reminders_calendar(m: &mut Machine, this: Id) -> Id {
    if store(m, this).reminders == NIL {
        let c = new_calendar(m, "Reminders", "A1B2C3D4-CA1E-4DA2-8000-0000000E3A1D", ENTITY_REMINDER);
        store(m, this).reminders = c;
    }
    store(m, this).reminders
}

fn store_default_reminders_calendar(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = reminders_calendar(m, this);
    m.ret_u32(r);
}

fn store_calendars_for_entity(m: &mut Machine) {
    let (this, _sel, kind): (Id, Sel, u32) = m.args();
    let list = match kind {
        ENTITY_EVENT => vec![default_calendar(m, this)],
        ENTITY_REMINDER => vec![reminders_calendar(m, this)],
        _ => Vec::new(),
    };
    let r = crate::foundation::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn store_calendar_with_identifier(m: &mut Machine) {
    let (this, _sel, ident): (Id, Sel, Id) = m.args();
    if ident == NIL {
        m.ret_u32(NIL);
        return;
    }
    let want = to_rust(m, ident);
    let all = [default_calendar(m, this), reminders_calendar(m, this)];
    let mut r = NIL;
    for c in all {
        let id = m.objc.host::<CalendarData>(c).map(|d| d.identifier).unwrap_or(NIL);
        if id != NIL && to_rust(m, id) == want {
            r = c;
            break;
        }
    }
    m.ret_u32(r);
}

fn store_default_calendar(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = default_calendar(m, this);
    m.ret_u32(r);
}

fn store_calendars(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = default_calendar(m, this);
    let r = crate::foundation::array::new_array_autoreleased(m, &[c]);
    m.ret_u32(r);
}

fn store_save(m: &mut Machine) {
    let (this, _sel, ev, _span, err): (Id, Sel, Id, i32, GuestPtr) = m.args();
    let (start, end) = (event(m, ev).start, event(m, ev).end);
    if start == NIL || end == NIL {
        if err != 0 {
            let e = crate::foundation::error::new_error(m, "EKErrorDomain", 3, "The event has no start or end date.");
            m.mem_mut().write_u32(err, e);
        }
        m.ret_bool(false);
        return;
    }
    if event(m, ev).calendar == NIL {
        let c = default_calendar(m, this);
        event(m, ev).calendar = objc::retain(m, c);
    }
    if event(m, ev).identifier == NIL {
        m.fw.eventkit.next_id += 1;
        let n = m.fw.eventkit.next_id;
        let s = new_autoreleased(m, &format!("A1B2C3D4-CA1E-4DA2-8000-{n:012X}:{n:08X}"));
        event(m, ev).identifier = objc::retain(m, s);
    }
    if !store(m, this).events.contains(&ev) {
        let e = objc::retain(m, ev);
        store(m, this).events.push(e);
    }
    m.ret_bool(true);
}

fn store_save_commit(m: &mut Machine) {
    let (this, _sel, ev, span, _commit, err): (Id, Sel, Id, i32, bool, GuestPtr) = m.args();
    let r = msg(m, this, "saveEvent:span:error:", &[ev, span as u32, err]) & 0xff != 0;
    m.ret_bool(r);
}

fn store_remove_commit(m: &mut Machine) {
    let (this, _sel, ev, span, _commit, err): (Id, Sel, Id, i32, bool, GuestPtr) = m.args();
    let r = msg(m, this, "removeEvent:span:error:", &[ev, span as u32, err]) & 0xff != 0;
    m.ret_bool(r);
}

fn store_commit(m: &mut Machine) {
    let (_this, _sel, _err): (Id, Sel, GuestPtr) = m.args();
    m.ret_bool(true);
}

fn set_error(m: &mut Machine, err: GuestPtr, code: i32, desc: &str) {
    if err != 0 {
        let e = crate::foundation::error::new_error(m, "EKErrorDomain", code, desc);
        m.mem_mut().write_u32(err, e);
    }
}

fn assign_identifier(m: &mut Machine, item: Id) {
    if event(m, item).identifier == NIL {
        m.fw.eventkit.next_id += 1;
        let n = m.fw.eventkit.next_id;
        let s = new_autoreleased(m, &format!("A1B2C3D4-CA1E-4DA2-8000-{n:012X}"));
        event(m, item).identifier = objc::retain(m, s);
    }
}

fn store_save_reminder(m: &mut Machine) {
    let (this, _sel, rem, _commit, err): (Id, Sel, Id, bool, GuestPtr) = m.args();
    let cal = event(m, rem).calendar;
    if cal == NIL {
        set_error(m, err, 1, "No calendar has been set.");
        m.ret_bool(false);
        return;
    }
    let entity = m.objc.host::<CalendarData>(cal).map(|c| c.entity).unwrap_or(ENTITY_EVENT);
    if entity != ENTITY_REMINDER {
        set_error(m, err, 22, "This calendar does not allow reminders.");
        m.ret_bool(false);
        return;
    }
    if !event(m, rem).rules.is_empty() && event(m, rem).due == NIL {
        set_error(m, err, 17, "A repeating reminder must have a due date.");
        m.ret_bool(false);
        return;
    }
    assign_identifier(m, rem);
    if !store(m, this).reminder_items.contains(&rem) {
        let r = objc::retain(m, rem);
        store(m, this).reminder_items.push(r);
    }
    m.ret_bool(true);
}

fn store_remove_reminder(m: &mut Machine) {
    let (this, _sel, rem, _commit, err): (Id, Sel, Id, bool, GuestPtr) = m.args();
    if !store(m, this).reminder_items.contains(&rem) {
        set_error(m, err, 11, "The reminder does not belong to this event store.");
        m.ret_bool(false);
        return;
    }
    store(m, this).reminder_items.retain(|x| *x != rem);
    objc::release(m, rem);
    m.ret_bool(true);
}

fn store_item_with_identifier(m: &mut Machine) {
    let (this, _sel, ident): (Id, Sel, Id) = m.args();
    if ident == NIL {
        m.ret_u32(NIL);
        return;
    }
    let want = to_rust(m, ident);
    let mut list = store(m, this).events.clone();
    list.extend(store(m, this).reminder_items.iter().copied());
    for e in list {
        let id = event(m, e).identifier;
        if id != NIL && to_rust(m, id) == want {
            m.ret_u32(e);
            return;
        }
    }
    m.ret_u32(NIL);
}

fn store_remove(m: &mut Machine) {
    let (this, _sel, ev, _span, err): (Id, Sel, Id, i32, GuestPtr) = m.args();
    let had = store(m, this).events.contains(&ev);
    if !had {
        if err != 0 {
            let e = crate::foundation::error::new_error(m, "EKErrorDomain", 11, "The event does not belong to this event store.");
            m.mem_mut().write_u32(err, e);
        }
        m.ret_bool(false);
        return;
    }
    store(m, this).events.retain(|x| *x != ev);
    objc::release(m, ev);
    m.ret_bool(true);
}

fn store_event_with_id(m: &mut Machine) {
    let (this, _sel, ident): (Id, Sel, Id) = m.args();
    let want = to_rust(m, ident);
    let list = store(m, this).events.clone();
    for e in list {
        let id = event(m, e).identifier;
        if id != NIL && to_rust(m, id) == want {
            m.ret_u32(e);
            return;
        }
    }
    m.ret_u32(NIL);
}

fn store_predicate(m: &mut Machine) {
    let (_this, _sel, start, end, cals): (Id, Sel, Id, Id, Id) = m.args();
    let s = crate::foundation::date::interval_of(m, start);
    let e = crate::foundation::date::interval_of(m, end);
    let calendars = if cals == NIL { Vec::new() } else { crate::foundation::array::items_of(m, cals) };
    let calendars: Vec<Id> = calendars.into_iter().map(|c| objc::retain(m, c)).collect();
    let cls = objc::class_named(m, "EKEventPredicate");
    let p = alloc_object(m, cls);
    m.objc.set_host(p, PredicateData { start: s, end: e, calendars });
    let r = autorelease(m, p);
    m.ret_u32(r);
}

fn store_matching(m: &mut Machine) {
    let (this, _sel, pred): (Id, Sel, Id) = m.args();
    let Some((s, e, cals)) = m.objc.host::<PredicateData>(pred).map(|p| (p.start, p.end, p.calendars.clone())) else {
        m.ret_u32(NIL);
        return;
    };
    let list = store(m, this).events.clone();
    let mut out = Vec::new();
    for ev in list {
        let (st, en, cal) = (event(m, ev).start, event(m, ev).end, event(m, ev).calendar);
        let a = crate::foundation::date::interval_of(m, st);
        let b = crate::foundation::date::interval_of(m, en);
        if b >= s && a <= e && (cals.is_empty() || cals.contains(&cal)) {
            out.push(ev);
        }
    }
    let r = crate::foundation::array::new_array_autoreleased(m, &out);
    m.ret_u32(r);
}

fn store_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<StoreData>(this) {
        let mut all = d.events.clone();
        all.extend(d.reminder_items.iter().copied());
        all.push(d.calendar);
        all.push(d.reminders);
        crate::foundation::util::release_all(m, &all);
    }
    free_object(m, this);
}

fn event_with_store(m: &mut Machine) {
    let (cls, _sel, _st): (Class, Sel, Id) = m.args();
    let o = alloc_object(m, cls);
    event(m, o);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

macro_rules! obj_prop {
    ($get:ident, $set:ident, $field:ident, $copy:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = event(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = if v == NIL { NIL } else if $copy { msg(m, v, "copy", &[]) } else { objc::retain(m, v) };
            let old = std::mem::replace(&mut event(m, this).$field, v);
            objc::release(m, old);
        }
    };
}

obj_prop!(ev_title, ev_set_title, title, true);
obj_prop!(ev_location, ev_set_location, location, true);
obj_prop!(ev_notes, ev_set_notes, notes, true);
obj_prop!(ev_start, ev_set_start, start, true);
obj_prop!(ev_end, ev_set_end, end, true);
obj_prop!(ev_calendar, ev_set_calendar, calendar, false);
obj_prop!(ev_url, ev_set_url, url, true);
obj_prop!(rem_due, rem_set_due, due, false);
obj_prop!(ev_structured_location, ev_set_structured_location, structured_location, true);
obj_prop!(rem_start_components, rem_set_start_components, start_components, false);

fn rem_completed(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = event(m, this).completed;
    m.ret_bool(r);
}

fn rem_set_completed(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    let date = if v { crate::foundation::date::new_date(m, crate::foundation::date::now_reference()) } else { NIL };
    let e = event(m, this);
    e.completed = v;
    let old = std::mem::replace(&mut e.completion, date);
    objc::release(m, old);
}

fn rem_completion(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = event(m, this).completion;
    m.ret_u32(r);
}

fn rem_set_completion(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let e = event(m, this);
    e.completed = v != NIL;
    let old = std::mem::replace(&mut e.completion, v);
    objc::release(m, old);
}

fn rem_priority(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = event(m, this).priority;
    m.ret_u32(r);
}

fn rem_set_priority(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    event(m, this).priority = v.min(9);
}

fn ev_availability(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = event(m, this).availability;
    m.ret_i32(r);
}

fn ev_set_availability(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    event(m, this).availability = v;
}

fn ev_identifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = event(m, this).identifier;
    m.ret_u32(r);
}

fn ev_all_day(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = event(m, this).all_day;
    m.ret_bool(r);
}

fn ev_set_all_day(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    event(m, this).all_day = v;
}

fn ev_alarms(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let list = event(m, this).alarms.clone();
    let r = if list.is_empty() { NIL } else { crate::foundation::array::new_array_autoreleased(m, &list) };
    m.ret_u32(r);
}

fn ev_set_alarms(m: &mut Machine) {
    let (this, _sel, arr): (Id, Sel, Id) = m.args();
    let old = std::mem::take(&mut event(m, this).alarms);
    crate::foundation::util::release_all(m, &old);
    let items = if arr == NIL { Vec::new() } else { crate::foundation::array::items_of(m, arr) };
    let items: Vec<Id> = items.into_iter().map(|a| objc::retain(m, a)).collect();
    event(m, this).alarms = items;
}

fn ev_add_alarm(m: &mut Machine) {
    let (this, _sel, a): (Id, Sel, Id) = m.args();
    let a = objc::retain(m, a);
    event(m, this).alarms.push(a);
}

fn ev_remove_alarm(m: &mut Machine) {
    let (this, _sel, a): (Id, Sel, Id) = m.args();
    let had = event(m, this).alarms.contains(&a);
    if had {
        event(m, this).alarms.retain(|x| *x != a);
        objc::release(m, a);
    }
}

fn ev_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<EventData>(this) {
        let mut all = vec![d.title, d.location, d.notes, d.start, d.end, d.calendar, d.identifier, d.url, d.due, d.start_components, d.completion, d.structured_location];
        all.extend(d.alarms.iter().copied());
        all.extend(d.rules.iter().copied());
        crate::foundation::util::release_all(m, &all);
    }
    free_object(m, this);
}

fn alarm_relative(m: &mut Machine) {
    let (cls, _sel, off): (Class, Sel, f64) = m.args();
    let o = alloc_object(m, cls);
    m.objc.set_host(o, AlarmData { offset: off, date: NIL, location: NIL, proximity: 0 });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn alarm_absolute(m: &mut Machine) {
    let (cls, _sel, date): (Class, Sel, Id) = m.args();
    let o = alloc_object(m, cls);
    let date = msg(m, date, "copy", &[]);
    m.objc.set_host(o, AlarmData { offset: 0.0, date, location: NIL, proximity: 0 });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn alarm_offset(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<AlarmData>(this).map(|a| a.offset).unwrap_or(0.0);
    m.ret_f64(r);
}

fn alarm_date(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<AlarmData>(this).map(|a| a.date).unwrap_or(NIL);
    m.ret_u32(r);
}

fn alarm_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<AlarmData>(this).copied() {
        crate::foundation::util::release_all(m, &[d.date, d.location]);
    }
    free_object(m, this);
}

fn alarm(m: &mut Machine, this: Id) -> &mut AlarmData {
    if m.objc.host::<AlarmData>(this).is_none() {
        m.objc.set_host(this, AlarmData::default());
    }
    m.objc.host_mut::<AlarmData>(this).expect("alarm")
}

fn alarm_location(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = alarm(m, this).location;
    m.ret_u32(r);
}

fn alarm_set_location(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let old = std::mem::replace(&mut alarm(m, this).location, v);
    objc::release(m, old);
}

fn alarm_proximity(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = alarm(m, this).proximity;
    m.ret_i32(r);
}

fn alarm_set_proximity(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    alarm(m, this).proximity = v;
}

fn alarm_set_offset(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f64) = m.args();
    let a = alarm(m, this);
    a.offset = v;
    let old = std::mem::replace(&mut a.date, NIL);
    objc::release(m, old);
}

fn alarm_set_date(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let a = alarm(m, this);
    if v != NIL {
        a.offset = 0.0;
    }
    let old = std::mem::replace(&mut a.date, v);
    objc::release(m, old);
}

fn location_data(m: &mut Machine, this: Id) -> &mut StructuredLocationData {
    if m.objc.host::<StructuredLocationData>(this).is_none() {
        m.objc.set_host(this, StructuredLocationData::default());
    }
    m.objc.host_mut::<StructuredLocationData>(this).expect("structured location")
}

fn location_with_title(m: &mut Machine) {
    let (cls, _sel, title): (Class, Sel, Id) = m.args();
    let o = alloc_object(m, cls);
    let title = if title == NIL { NIL } else { msg(m, title, "copy", &[]) };
    location_data(m, o).title = title;
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn location_title(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = location_data(m, this).title;
    m.ret_u32(r);
}

fn location_set_title(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let old = std::mem::replace(&mut location_data(m, this).title, v);
    objc::release(m, old);
}

fn location_geo(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = location_data(m, this).geo;
    m.ret_u32(r);
}

fn location_set_geo(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = objc::retain(m, v);
    let old = std::mem::replace(&mut location_data(m, this).geo, v);
    objc::release(m, old);
}

fn location_radius(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = location_data(m, this).radius;
    m.ret_f64(r);
}

fn location_set_radius(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f64) = m.args();
    location_data(m, this).radius = v;
}

fn location_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, GuestPtr) = m.args();
    let (title, geo, radius) = {
        let d = location_data(m, this);
        (d.title, d.geo, d.radius)
    };
    let cls = objc::isa(m, this);
    let o = alloc_object(m, cls);
    let title = objc::retain(m, title);
    let geo = objc::retain(m, geo);
    m.objc.set_host(o, StructuredLocationData { title, geo, radius });
    m.ret_u32(o);
}

fn location_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<StructuredLocationData>(this) {
        let all = [d.title, d.geo];
        crate::foundation::util::release_all(m, &all);
    }
    free_object(m, this);
}

fn cal_title(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<CalendarData>(this).map(|c| c.title).unwrap_or(NIL);
    m.ret_u32(r);
}

fn cal_identifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<CalendarData>(this).map(|c| c.identifier).unwrap_or(NIL);
    m.ret_u32(r);
}

fn cal_type(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_i32(0);
}

fn cal_entity_types(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let entity = m.objc.host::<CalendarData>(this).map(|c| c.entity).unwrap_or(ENTITY_EVENT);
    m.ret_u32(1 << entity);
}

fn cal_modifiable(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(true);
}

fn cal_color(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let c = msg_class(m, "UIColor", "colorWithRed:green:blue:alpha:", &[0.42f32.to_bits(), 0.71f32.to_bits(), 0.96f32.to_bits(), 1.0f32.to_bits()]);
    let r = msg(m, c, "CGColor", &[]);
    m.ret_u32(r);
}

fn pred_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(c) = m.objc.host::<PredicateData>(this).map(|p| p.calendars.clone()) {
        crate::foundation::util::release_all(m, &c);
    }
    free_object(m, this);
}

pub fn error_domain(m: &mut Machine) -> GuestPtr {
    let s = get_or_constant(m, "EKErrorDomain");
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, s);
    c
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct RecurrenceRule {
    frequency: u32,
    interval: u32,
    days_of_week: Id,
    days_of_month: Id,
    months: Id,
    weeks: Id,
    days_of_year: Id,
    positions: Id,
    end: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct RecurrenceEnd {
    date: Id,
    count: u32,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct DayOfWeek {
    day: u32,
    week: i32,
}

fn rule_init_full(m: &mut Machine) {
    let (this, _sel, frequency, interval, dw, dm, my, wy, dy, sp, end): (Id, Sel, u32, u32, Id, Id, Id, Id, Id, Id, Id) = m.args();
    if frequency > 3 {
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("EKRecurrenceRule: invalid frequency {frequency}"));
    }
    let copies: Vec<Id> = [dw, dm, my, wy, dy, sp].iter().map(|x| if *x == NIL { NIL } else { msg(m, *x, "copy", &[]) }).collect();
    let end = objc::retain(m, end);
    m.objc.set_host(this, RecurrenceRule { frequency, interval: interval.max(1), days_of_week: copies[0], days_of_month: copies[1], months: copies[2], weeks: copies[3], days_of_year: copies[4], positions: copies[5], end });
    m.ret_u32(this);
}

fn rule_init(m: &mut Machine) {
    let (this, _sel, frequency, interval, end): (Id, Sel, u32, u32, Id) = m.args();
    if frequency > 3 {
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("EKRecurrenceRule: invalid frequency {frequency}"));
    }
    let end = objc::retain(m, end);
    m.objc.set_host(this, RecurrenceRule { frequency, interval: interval.max(1), days_of_week: NIL, days_of_month: NIL, months: NIL, weeks: NIL, days_of_year: NIL, positions: NIL, end });
    m.ret_u32(this);
}

macro_rules! rule_get {
    ($f:ident, $field:ident) => {
        fn $f(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = m.objc.host::<RecurrenceRule>(this).map(|d| d.$field).unwrap_or(0);
            m.ret_u32(r);
        }
    };
}

rule_get!(rule_frequency, frequency);
rule_get!(rule_interval, interval);
rule_get!(rule_days_of_week, days_of_week);
rule_get!(rule_days_of_month, days_of_month);
rule_get!(rule_months, months);
rule_get!(rule_weeks, weeks);
rule_get!(rule_days_of_year, days_of_year);
rule_get!(rule_positions, positions);
rule_get!(rule_end, end);

fn rule_set_end(m: &mut Machine) {
    let (this, _sel, end): (Id, Sel, Id) = m.args();
    let end = objc::retain(m, end);
    let old = m.objc.host_mut::<RecurrenceRule>(this).map(|d| std::mem::replace(&mut d.end, end));
    if let Some(o) = old {
        objc::release(m, o);
    }
}

fn rule_copy(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

fn rule_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<RecurrenceRule>(this) {
        let all = [d.days_of_week, d.days_of_month, d.months, d.weeks, d.days_of_year, d.positions, d.end];
        crate::foundation::util::release_all(m, &all);
    }
    free_object(m, this);
}

fn end_with_date(m: &mut Machine) {
    let (cls, _sel, date): (Class, Sel, Id) = m.args();
    let o = alloc_object(m, cls);
    let date = objc::retain(m, date);
    m.objc.set_host(o, RecurrenceEnd { date, count: 0 });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn end_with_count(m: &mut Machine) {
    let (cls, _sel, count): (Class, Sel, u32) = m.args();
    let o = alloc_object(m, cls);
    m.objc.set_host(o, RecurrenceEnd { date: NIL, count });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn end_date(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<RecurrenceEnd>(this).map(|d| d.date).unwrap_or(NIL);
    m.ret_u32(r);
}

fn end_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<RecurrenceEnd>(this).map(|d| d.count).unwrap_or(0);
    m.ret_u32(r);
}

fn end_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<RecurrenceEnd>(this).map(|d| d.date) {
        objc::release(m, d);
    }
    free_object(m, this);
}

fn day_of_week(m: &mut Machine) {
    let (cls, _sel, day): (Class, Sel, u32) = m.args();
    if !(1..=7).contains(&day) {
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("EKRecurrenceDayOfWeek: invalid day {day}"));
    }
    let o = alloc_object(m, cls);
    m.objc.set_host(o, DayOfWeek { day, week: 0 });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn day_of_week_number(m: &mut Machine) {
    let (cls, _sel, day, week): (Class, Sel, u32, i32) = m.args();
    if !(1..=7).contains(&day) {
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("EKRecurrenceDayOfWeek: invalid day {day}"));
    }
    let o = alloc_object(m, cls);
    m.objc.set_host(o, DayOfWeek { day, week });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn dow_day(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<DayOfWeek>(this).map(|d| d.day).unwrap_or(0);
    m.ret_u32(r);
}

fn dow_week(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<DayOfWeek>(this).map(|d| d.week).unwrap_or(0);
    m.ret_i32(r);
}

fn ev_add_rule(m: &mut Machine) {
    let (this, _sel, rule): (Id, Sel, Id) = m.args();
    if rule == NIL {
        return;
    }
    let rule = objc::retain(m, rule);
    event(m, this).rules.push(rule);
}

fn ev_remove_rule(m: &mut Machine) {
    let (this, _sel, rule): (Id, Sel, Id) = m.args();
    let rules = &mut event(m, this).rules;
    if let Some(i) = rules.iter().position(|r| *r == rule) {
        rules.remove(i);
        objc::release(m, rule);
    }
}

fn ev_rules(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let rules = event(m, this).rules.clone();
    let r = if rules.is_empty() { NIL } else { crate::foundation::array::new_array_autoreleased(m, &rules) };
    m.ret_u32(r);
}

fn ev_set_rules(m: &mut Machine) {
    let (this, _sel, arr): (Id, Sel, Id) = m.args();
    let items = if arr == NIL { Vec::new() } else { crate::foundation::array::items_of(m, arr) };
    crate::foundation::util::retain_all(m, &items);
    let old = std::mem::replace(&mut event(m, this).rules, items);
    crate::foundation::util::release_all(m, &old);
}

fn ev_has_rules(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = !event(m, this).rules.is_empty();
    m.ret_bool(r);
}

fn store_request_access(m: &mut Machine) {
    let (_this, _sel, kind, block): (Id, Sel, u32, GuestPtr) = m.args();
    if kind > 1 {
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("-[EKEventStore requestAccessToEntityType:completion:] invalid entity type {kind}"));
    }
    crate::foundation::runloop::call_block_later_raw(m, block, &[1, NIL], &[]);
}

fn store_authorization(m: &mut Machine) {
    m.ret_u32(3);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct EditData {
    delegate: Id,
    store: Id,
    event: Id,
    label: Id,
    add: Id,
}

fn nav_super(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, "UINavigationController");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

fn edit_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let vc = msg_class(m, "UIViewController", "alloc", &[]);
    let vc = msg(m, vc, "init", &[]);
    let b = crate::uikit::screen_bounds();
    let v = msg_class(m, "UIView", "alloc", &[]);
    let v = msg(m, v, "initWithFrame:", &[0, 0, b.w.to_bits(), b.h.to_bits()]);
    let bg = msg_class(m, "UIColor", "groupTableViewBackgroundColor", &[]);
    msg(m, v, "setBackgroundColor:", &[bg]);
    let l = msg_class(m, "UILabel", "alloc", &[]);
    let l = msg(m, l, "initWithFrame:", &[20f32.to_bits(), 80f32.to_bits(), (b.w - 40.0).to_bits(), 200f32.to_bits()]);
    msg(m, l, "setNumberOfLines:", &[0]);
    let clear = msg_class(m, "UIColor", "clearColor", &[]);
    msg(m, l, "setBackgroundColor:", &[clear]);
    msg(m, v, "addSubview:", &[l]);
    objc::release(m, l);
    msg(m, vc, "setView:", &[v]);
    objc::release(m, v);
    let t = new_autoreleased(m, "New Event");
    msg(m, vc, "setTitle:", &[t]);
    let item = msg(m, vc, "navigationItem", &[]);
    let cancel = msg_class(m, "UIBarButtonItem", "alloc", &[]);
    let s = objc::sel(m, "_appemulonCancel:");
    let cancel = msg(m, cancel, "initWithBarButtonSystemItem:target:action:", &[1, this, s]);
    msg(m, item, "setLeftBarButtonItem:", &[cancel]);
    objc::release(m, cancel);
    let add = msg_class(m, "UIBarButtonItem", "alloc", &[]);
    let s = objc::sel(m, "_appemulonAdd:");
    let title = new_autoreleased(m, "Add");
    let add = msg(m, add, "initWithTitle:style:target:action:", &[title, 2, this, s]);
    msg(m, item, "setRightBarButtonItem:", &[add]);
    objc::release(m, add);
    let r = nav_super(m, this, "initWithRootViewController:", &[vc]);
    objc::release(m, vc);
    if r != NIL {
        let d = ext::<EditData>(m, r);
        d.label = l;
        d.add = add;
    }
    m.ret_u32(r);
}

fn format_date(m: &mut Machine, d: Id) -> String {
    let s = msg_class(m, "NSDateFormatter", "localizedStringFromDate:dateStyle:timeStyle:", &[d, 2, 1]);
    if s == NIL { String::new() } else { to_rust(m, s) }
}

fn edit_ensure_event(m: &mut Machine, this: Id) -> Id {
    let d = ext::<EditData>(m, this);
    let (st, ev) = (d.store, d.event);
    if ev != NIL || st == NIL {
        return ev;
    }
    let ev = msg_class(m, "EKEvent", "eventWithEventStore:", &[st]);
    let ev = objc::retain(m, ev);
    let now = crate::foundation::date::now_reference();
    let start = (now / 3600.0).ceil() * 3600.0;
    let s = crate::foundation::date::new_date(m, start);
    let e = crate::foundation::date::new_date(m, start + 3600.0);
    let cal = default_calendar(m, st);
    let cal = objc::retain(m, cal);
    let data = event(m, ev);
    data.start = s;
    data.end = e;
    data.calendar = cal;
    ext::<EditData>(m, this).event = ev;
    ev
}

fn edit_refresh(m: &mut Machine, this: Id) {
    let ev = edit_ensure_event(m, this);
    let d = ext::<EditData>(m, this);
    let (label, add, st) = (d.label, d.add, d.store);
    let mut lines = Vec::new();
    let mut existing = false;
    if ev != NIL {
        let e = event(m, ev);
        let (title, location, start, end, all_day, ident) = (e.title, e.location, e.start, e.end, e.all_day, e.identifier);
        existing = ident != NIL;
        lines.push(if title == NIL { "Title".to_string() } else { to_rust(m, title) });
        if location != NIL {
            lines.push(to_rust(m, location));
        }
        if all_day {
            lines.push("All-day".to_string());
        }
        if start != NIL {
            let s = format_date(m, start);
            lines.push(format!("Starts: {s}"));
        }
        if end != NIL {
            let s = format_date(m, end);
            lines.push(format!("Ends: {s}"));
        }
    }
    let text = new_autoreleased(m, &lines.join("\n"));
    msg(m, label, "setText:", &[text]);
    msg(m, add, "setEnabled:", &[(st != NIL) as u32]);
    let title = new_autoreleased(m, if existing { "Done" } else { "Add" });
    msg(m, add, "setTitle:", &[title]);
    let root = msg(m, this, "topViewController", &[]);
    let t = new_autoreleased(m, if existing { "Edit Event" } else { "New Event" });
    msg(m, root, "setTitle:", &[t]);
}

fn edit_will_appear(m: &mut Machine) {
    let (this, _sel, animated): (Id, Sel, bool) = m.args();
    nav_super(m, this, "viewWillAppear:", &[animated as u32]);
    edit_refresh(m, this);
}

fn edit_complete(m: &mut Machine, this: Id, action: u32) {
    let d = ext_get::<EditData>(m, this).map(|d| d.delegate).unwrap_or(NIL);
    if d != NIL && objc::responds_to(m, d, "eventEditViewController:didCompleteWithAction:") {
        msg(m, d, "eventEditViewController:didCompleteWithAction:", &[this, action]);
    } else {
        msg(m, this, "dismissModalViewControllerAnimated:", &[1]);
    }
}

fn edit_cancel(m: &mut Machine) {
    let (this, _sel, _sender): (Id, Sel, Id) = m.args();
    edit_complete(m, this, 0);
}

fn edit_add(m: &mut Machine) {
    let (this, _sel, _sender): (Id, Sel, Id) = m.args();
    let ev = edit_ensure_event(m, this);
    let st = ext::<EditData>(m, this).store;
    if ev == NIL || st == NIL {
        return;
    }
    if event(m, ev).title == NIL {
        let t = new_autoreleased(m, "New Event");
        event(m, ev).title = objc::retain(m, t);
    }
    let err = m.heap.alloc(4);
    m.mem_mut().write_u32(err, NIL);
    let ok = msg(m, st, "saveEvent:span:error:", &[ev, 0, err]) & 0xff != 0;
    let e = m.mem().read_u32(err);
    m.heap.free(err);
    if ok {
        edit_complete(m, this, 1);
        return;
    }
    let title = new_autoreleased(m, "Cannot Save Event");
    let body = if e == NIL { NIL } else { msg(m, e, "localizedDescription", &[]) };
    let ok_title = new_autoreleased(m, "OK");
    let a = msg_class(m, "UIAlertView", "alloc", &[]);
    let a = msg(m, a, "initWithTitle:message:delegate:cancelButtonTitle:otherButtonTitles:", &[title, body, NIL, ok_title, NIL]);
    msg(m, a, "show", &[]);
    objc::release(m, a);
}

fn edit_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<EditData>(m, this).delegate;
    m.ret_u32(r);
}

fn edit_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    ext::<EditData>(m, this).delegate = d;
}

fn edit_store(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<EditData>(m, this).store;
    m.ret_u32(r);
}

fn edit_set_store(m: &mut Machine) {
    let (this, _sel, st): (Id, Sel, Id) = m.args();
    let st = objc::retain(m, st);
    let old = std::mem::replace(&mut ext::<EditData>(m, this).store, st);
    objc::release(m, old);
    let add = ext::<EditData>(m, this).add;
    msg(m, add, "setEnabled:", &[(st != NIL) as u32]);
}

fn edit_event(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<EditData>(m, this).event;
    m.ret_u32(r);
}

fn edit_set_event(m: &mut Machine) {
    let (this, _sel, ev): (Id, Sel, Id) = m.args();
    let ev = objc::retain(m, ev);
    let old = std::mem::replace(&mut ext::<EditData>(m, this).event, ev);
    objc::release(m, old);
}

fn edit_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<EditData>(m, this) {
        crate::foundation::util::release_all(m, &[d.store, d.event]);
    }
    nav_super(m, this, "dealloc", &[]);
}

pub const DATA: &[(&str, crate::frameworks::DataFn)] = &[("_EKErrorDomain", error_domain)];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "EKEventStore",
        superclass: Some("NSObject"),
        class_methods: &[("authorizationStatusForEntityType:", store_authorization)],
        instance_methods: &[
            ("init", store_init),
            ("defaultCalendarForNewEvents", store_default_calendar),
            ("defaultCalendarForNewReminders", store_default_reminders_calendar),
            ("calendarsForEntityType:", store_calendars_for_entity),
            ("calendarWithIdentifier:", store_calendar_with_identifier),
            ("calendars", store_calendars),
            ("saveEvent:span:error:", store_save),
            ("removeEvent:span:error:", store_remove),
            ("saveEvent:span:commit:error:", store_save_commit),
            ("removeEvent:span:commit:error:", store_remove_commit),
            ("commit:", store_commit),
            ("saveReminder:commit:error:", store_save_reminder),
            ("removeReminder:commit:error:", store_remove_reminder),
            ("calendarItemWithIdentifier:", store_item_with_identifier),
            ("eventWithIdentifier:", store_event_with_id),
            ("predicateForEventsWithStartDate:endDate:calendars:", store_predicate),
            ("eventsMatchingPredicate:", store_matching),
            ("requestAccessToEntityType:completion:", store_request_access),
            ("dealloc", store_dealloc),
        ],
    },
    ClassTemplate {
        name: "EKCalendarItem",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("title", ev_title),
            ("setTitle:", ev_set_title),
            ("location", ev_location),
            ("setLocation:", ev_set_location),
            ("notes", ev_notes),
            ("setNotes:", ev_set_notes),
            ("calendar", ev_calendar),
            ("setCalendar:", ev_set_calendar),
            ("URL", ev_url),
            ("setURL:", ev_set_url),
            ("calendarItemIdentifier", ev_identifier),
            ("alarms", ev_alarms),
            ("setAlarms:", ev_set_alarms),
            ("addAlarm:", ev_add_alarm),
            ("removeAlarm:", ev_remove_alarm),
            ("addRecurrenceRule:", ev_add_rule),
            ("removeRecurrenceRule:", ev_remove_rule),
            ("recurrenceRules", ev_rules),
            ("setRecurrenceRules:", ev_set_rules),
            ("hasRecurrenceRules", ev_has_rules),
            ("dealloc", ev_dealloc),
        ],
    },
    ClassTemplate {
        name: "EKEvent",
        superclass: Some("EKCalendarItem"),
        class_methods: &[("eventWithEventStore:", event_with_store)],
        instance_methods: &[
            ("startDate", ev_start),
            ("setStartDate:", ev_set_start),
            ("endDate", ev_end),
            ("setEndDate:", ev_set_end),
            ("isAllDay", ev_all_day),
            ("setAllDay:", ev_set_all_day),
            ("eventIdentifier", ev_identifier),
            ("availability", ev_availability),
            ("setAvailability:", ev_set_availability),
            ("structuredLocation", ev_structured_location),
            ("setStructuredLocation:", ev_set_structured_location),
        ],
    },
    ClassTemplate {
        name: "EKReminder",
        superclass: Some("EKCalendarItem"),
        class_methods: &[("reminderWithEventStore:", event_with_store)],
        instance_methods: &[
            ("dueDateComponents", rem_due),
            ("setDueDateComponents:", rem_set_due),
            ("startDateComponents", rem_start_components),
            ("setStartDateComponents:", rem_set_start_components),
            ("isCompleted", rem_completed),
            ("setCompleted:", rem_set_completed),
            ("completionDate", rem_completion),
            ("setCompletionDate:", rem_set_completion),
            ("priority", rem_priority),
            ("setPriority:", rem_set_priority),
        ],
    },
    ClassTemplate {
        name: "EKAlarm",
        superclass: Some("NSObject"),
        class_methods: &[("alarmWithRelativeOffset:", alarm_relative), ("alarmWithAbsoluteDate:", alarm_absolute)],
        instance_methods: &[
            ("relativeOffset", alarm_offset),
            ("setRelativeOffset:", alarm_set_offset),
            ("absoluteDate", alarm_date),
            ("setAbsoluteDate:", alarm_set_date),
            ("structuredLocation", alarm_location),
            ("setStructuredLocation:", alarm_set_location),
            ("proximity", alarm_proximity),
            ("setProximity:", alarm_set_proximity),
            ("dealloc", alarm_dealloc),
        ],
    },
    ClassTemplate {
        name: "EKStructuredLocation",
        superclass: Some("NSObject"),
        class_methods: &[("locationWithTitle:", location_with_title)],
        instance_methods: &[
            ("title", location_title),
            ("setTitle:", location_set_title),
            ("geoLocation", location_geo),
            ("setGeoLocation:", location_set_geo),
            ("radius", location_radius),
            ("setRadius:", location_set_radius),
            ("copyWithZone:", location_copy),
            ("dealloc", location_dealloc),
        ],
    },
    ClassTemplate {
        name: "EKCalendar",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("title", cal_title),
            ("calendarIdentifier", cal_identifier),
            ("type", cal_type),
            ("allowsContentModifications", cal_modifiable),
            ("allowedEntityTypes", cal_entity_types),
            ("CGColor", cal_color),
        ],
    },
    ClassTemplate { name: "EKEventPredicate", superclass: Some("NSPredicate"), class_methods: &[], instance_methods: &[("dealloc", pred_dealloc)] },
    ClassTemplate {
        name: "EKRecurrenceRule",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("initRecurrenceWithFrequency:interval:end:", rule_init),
            ("initRecurrenceWithFrequency:interval:daysOfTheWeek:daysOfTheMonth:monthsOfTheYear:weeksOfTheYear:daysOfTheYear:setPositions:end:", rule_init_full),
            ("frequency", rule_frequency),
            ("interval", rule_interval),
            ("daysOfTheWeek", rule_days_of_week),
            ("daysOfTheMonth", rule_days_of_month),
            ("monthsOfTheYear", rule_months),
            ("weeksOfTheYear", rule_weeks),
            ("daysOfTheYear", rule_days_of_year),
            ("setPositions", rule_positions),
            ("recurrenceEnd", rule_end),
            ("setRecurrenceEnd:", rule_set_end),
            ("copyWithZone:", rule_copy),
            ("dealloc", rule_dealloc),
        ],
    },
    ClassTemplate {
        name: "EKRecurrenceEnd",
        superclass: Some("NSObject"),
        class_methods: &[("recurrenceEndWithEndDate:", end_with_date), ("recurrenceEndWithOccurrenceCount:", end_with_count)],
        instance_methods: &[("endDate", end_date), ("occurrenceCount", end_count), ("copyWithZone:", rule_copy), ("dealloc", end_dealloc)],
    },
    ClassTemplate {
        name: "EKRecurrenceDayOfWeek",
        superclass: Some("NSObject"),
        class_methods: &[("dayOfWeek:", day_of_week), ("dayOfWeek:weekNumber:", day_of_week_number)],
        instance_methods: &[("dayOfTheWeek", dow_day), ("weekNumber", dow_week), ("copyWithZone:", rule_copy)],
    },
    ClassTemplate {
        name: "EKEventEditViewController",
        superclass: Some("UINavigationController"),
        class_methods: &[],
        instance_methods: &[
            ("init", edit_init),
            ("viewWillAppear:", edit_will_appear),
            ("editViewDelegate", edit_delegate),
            ("setEditViewDelegate:", edit_set_delegate),
            ("eventStore", edit_store),
            ("setEventStore:", edit_set_store),
            ("event", edit_event),
            ("setEvent:", edit_set_event),
            ("_appemulonCancel:", edit_cancel),
            ("_appemulonAdd:", edit_add),
            ("dealloc", edit_dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn reminders_need_a_reminder_calendar() {
        let mut b = Bench::new();
        let st = b.class_msg("EKEventStore", "alloc", &[]);
        let st = b.msg(st, "init", &[]);
        let r = b.class_msg("EKReminder", "reminderWithEventStore:", &[st]);
        let t = b.string("Buy milk");
        b.msg(r, "setTitle:", &[t]);
        let comps = b.class_msg("NSDateComponents", "alloc", &[]);
        let comps = b.msg(comps, "init", &[]);
        b.msg(r, "setDueDateComponents:", &[comps]);
        assert_ne!(b.msg(r, "dueDateComponents", &[]), 0);
        let err = b.alloc(4);
        assert_eq!(b.msg(st, "saveReminder:commit:error:", &[r, 1, err]) & 0xff, 0);
        let e = b.read_u32(err);
        assert_eq!(b.msg(e, "code", &[]), 1);
        let cal = b.msg(st, "defaultCalendarForNewEvents", &[]);
        b.msg(r, "setCalendar:", &[cal]);
        assert_eq!(b.msg(st, "saveReminder:commit:error:", &[r, 1, err]) & 0xff, 0);
        assert_eq!(b.msg(b.read_u32(err), "code", &[]), 22);
        let cal = b.msg(st, "defaultCalendarForNewReminders", &[]);
        b.msg(r, "setCalendar:", &[cal]);
        assert_eq!(b.msg(st, "saveReminder:commit:error:", &[r, 1, err]) & 0xff, 1);
        let ident = b.msg(r, "calendarItemIdentifier", &[]);
        assert_eq!(b.msg(st, "calendarItemWithIdentifier:", &[ident]), r);
        b.msg(r, "setCompleted:", &[1]);
        assert_ne!(b.msg(r, "completionDate", &[]), 0);
        b.msg(r, "setCompleted:", &[0]);
        assert_eq!(b.msg(r, "completionDate", &[]), 0);
        assert_eq!(b.msg(st, "removeReminder:commit:error:", &[r, 1, err]) & 0xff, 1);
        assert_eq!(b.msg(st, "calendarItemWithIdentifier:", &[ident]), 0);
    }

    #[test]
    fn structured_locations_on_alarms() {
        let mut b = Bench::new();
        let t = b.string("Stadium");
        let loc = b.class_msg("EKStructuredLocation", "locationWithTitle:", &[t]);
        let got = b.msg(loc, "title", &[]);
        assert_eq!(b.to_string(got).as_deref(), Some("Stadium"));
        let a = b.class_msg("EKAlarm", "alarmWithRelativeOffset:", &[0, 0]);
        b.msg(a, "setStructuredLocation:", &[loc]);
        b.msg(a, "setProximity:", &[1]);
        let copy = b.msg(a, "structuredLocation", &[]);
        assert_ne!(copy, 0);
        let got = b.msg(copy, "title", &[]);
        assert_eq!(b.to_string(got).as_deref(), Some("Stadium"));
        assert_eq!(b.msg(a, "proximity", &[]), 1);
    }

    #[test]
    fn edit_controller_saves_into_its_store() {
        let mut b = Bench::new();
        let st = b.class_msg("EKEventStore", "alloc", &[]);
        let st = b.msg(st, "init", &[]);
        let vc = b.class_msg("EKEventEditViewController", "alloc", &[]);
        let vc = b.msg(vc, "init", &[]);
        assert_eq!(b.msg(vc, "event", &[]), 0);
        b.msg(vc, "setEventStore:", &[st]);
        assert_eq!(b.msg(vc, "eventStore", &[]), st);
        let ev = b.class_msg("EKEvent", "eventWithEventStore:", &[st]);
        let t = b.string("Match");
        b.msg(ev, "setTitle:", &[t]);
        let now = b.class_msg("NSDate", "date", &[]);
        b.msg(ev, "setStartDate:", &[now]);
        b.msg(ev, "setEndDate:", &[now]);
        b.msg(vc, "setEvent:", &[ev]);
        b.msg(vc, "viewWillAppear:", &[0]);
        b.msg(vc, "_appemulonAdd:", &[0]);
        let ident = b.msg(ev, "eventIdentifier", &[]);
        assert_ne!(ident, 0);
        assert_eq!(b.msg(st, "eventWithIdentifier:", &[ident]), ev);
    }
}
