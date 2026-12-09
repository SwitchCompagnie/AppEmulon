use crate::foundation::string::{get_or_constant, new_autoreleased, to_rust};
use crate::objc::{self, alloc_object, autorelease, free_object, msg, msg_class, ClassTemplate, Class, Id, Sel, NIL};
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
}

#[derive(Default, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct AlarmData {
    offset: f64,
    date: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct StoreData {
    events: Vec<Id>,
    calendar: Id,
    #[serde(default)]
    reminders: Id,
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
        let mut all = vec![d.title, d.location, d.notes, d.start, d.end, d.calendar, d.identifier, d.url];
        all.extend(d.alarms.iter().copied());
        all.extend(d.rules.iter().copied());
        crate::foundation::util::release_all(m, &all);
    }
    free_object(m, this);
}

fn alarm_relative(m: &mut Machine) {
    let (cls, _sel, off): (Class, Sel, f64) = m.args();
    let o = alloc_object(m, cls);
    m.objc.set_host(o, AlarmData { offset: off, date: NIL });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn alarm_absolute(m: &mut Machine) {
    let (cls, _sel, date): (Class, Sel, Id) = m.args();
    let o = alloc_object(m, cls);
    let date = msg(m, date, "copy", &[]);
    m.objc.set_host(o, AlarmData { offset: 0.0, date });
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
    if let Some(d) = m.objc.host::<AlarmData>(this).map(|a| a.date) {
        objc::release(m, d);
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
            ("eventWithIdentifier:", store_event_with_id),
            ("predicateForEventsWithStartDate:endDate:calendars:", store_predicate),
            ("eventsMatchingPredicate:", store_matching),
            ("requestAccessToEntityType:completion:", store_request_access),
            ("dealloc", store_dealloc),
        ],
    },
    ClassTemplate { name: "EKCalendarItem", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate {
        name: "EKEvent",
        superclass: Some("EKCalendarItem"),
        class_methods: &[("eventWithEventStore:", event_with_store)],
        instance_methods: &[
            ("title", ev_title),
            ("setTitle:", ev_set_title),
            ("location", ev_location),
            ("setLocation:", ev_set_location),
            ("notes", ev_notes),
            ("setNotes:", ev_set_notes),
            ("startDate", ev_start),
            ("setStartDate:", ev_set_start),
            ("endDate", ev_end),
            ("setEndDate:", ev_set_end),
            ("calendar", ev_calendar),
            ("setCalendar:", ev_set_calendar),
            ("URL", ev_url),
            ("setURL:", ev_set_url),
            ("isAllDay", ev_all_day),
            ("setAllDay:", ev_set_all_day),
            ("eventIdentifier", ev_identifier),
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
        name: "EKAlarm",
        superclass: Some("NSObject"),
        class_methods: &[("alarmWithRelativeOffset:", alarm_relative), ("alarmWithAbsoluteDate:", alarm_absolute)],
        instance_methods: &[("relativeOffset", alarm_offset), ("absoluteDate", alarm_date), ("dealloc", alarm_dealloc)],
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
    ClassTemplate { name: "EKEventEditViewController", superclass: Some("UINavigationController"), class_methods: &[], instance_methods: &[] },
];
