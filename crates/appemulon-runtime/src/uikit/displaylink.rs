use crate::objc;
use crate::objc::alloc_object;
use crate::objc::autorelease;
use crate::objc::free_object;
use crate::objc::msg_send;
use crate::objc::ClassTemplate;
use crate::objc::Class;
use crate::objc::Id;
use crate::objc::Sel;
use crate::objc::NIL;
use crate::Machine;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct DisplayLinkData {
    pub target: Id,
    pub selector: Sel,
    pub frame_interval: i32,
    pub paused: bool,
    pub scheduled: bool,
    pub last: f64,
    pub timestamp: f64,
}

fn display_link_with_target(m: &mut Machine) {
    let (cls, _sel, target, s): (Class, Sel, Id, Sel) = m.args();
    let o = alloc_object(m, cls);
    let target = objc::retain(m, target);
    m.objc.set_host(o, DisplayLinkData { target, selector: s, frame_interval: 1, paused: false, scheduled: false, last: 0.0, timestamp: 0.0 });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn dl_add_to_run_loop(m: &mut Machine) {
    let (this, _sel, _rl, _mode): (Id, Sel, Id, Id) = m.args();
    let fresh = m.objc.host_mut::<DisplayLinkData>(this).map(|d| !std::mem::replace(&mut d.scheduled, true)).unwrap_or(false);
    if fresh {
        objc::retain(m, this);
        m.fw.uikit.display_links.push(this);
    }
}

fn dl_remove(m: &mut Machine, this: Id) {
    let was = m.objc.host_mut::<DisplayLinkData>(this).map(|d| std::mem::replace(&mut d.scheduled, false)).unwrap_or(false);
    if was {
        m.fw.uikit.display_links.retain(|x| *x != this);
        objc::release(m, this);
    }
}

fn dl_remove_from_run_loop(m: &mut Machine) {
    let (this, _sel, _rl, _mode): (Id, Sel, Id, Id) = m.args();
    dl_remove(m, this);
}

fn dl_invalidate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let target = m.objc.host_mut::<DisplayLinkData>(this).map(|d| std::mem::replace(&mut d.target, NIL));
    dl_remove(m, this);
    if let Some(t) = target {
        objc::release(m, t);
    }
}

fn dl_set_frame_interval(m: &mut Machine) {
    let (this, _sel, n): (Id, Sel, i32) = m.args();
    if let Some(d) = m.objc.host_mut::<DisplayLinkData>(this) {
        d.frame_interval = n.max(1);
    }
}

fn dl_frame_interval(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<DisplayLinkData>(this).map(|d| d.frame_interval).unwrap_or(1);
    m.ret_i32(r);
}

fn dl_set_paused(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, bool) = m.args();
    if let Some(d) = m.objc.host_mut::<DisplayLinkData>(this) {
        d.paused = p;
    }
}

fn dl_is_paused(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<DisplayLinkData>(this).is_some_and(|d| d.paused);
    m.ret_bool(r);
}

fn dl_timestamp(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<DisplayLinkData>(this).map(|d| d.timestamp).unwrap_or(0.0);
    m.ret_f64(r);
}

fn dl_duration(m: &mut Machine) {
    m.ret_f64(1.0 / 60.0);
}

fn dl_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(t) = m.objc.host::<DisplayLinkData>(this).map(|d| d.target) {
        objc::release(m, t);
    }
    free_object(m, this);
}

pub fn fire_display_links(m: &mut Machine) {
    let links = m.fw.uikit.display_links.clone();
    let now = m.now_seconds();
    for l in links {
        let Some((target, s, interval, paused, last)) = m
            .objc
            .host::<DisplayLinkData>(l)
            .map(|d| (d.target, d.selector, d.frame_interval, d.paused, d.last))
        else {
            continue;
        };
        let period = interval as f64 / 60.0;
        if paused || target == NIL || now - last < period - 0.002 {
            continue;
        }
        if let Some(d) = m.objc.host_mut::<DisplayLinkData>(l) {
            d.last = if now - last > period * 3.0 { now } else { last + period };
            d.timestamp = now;
        }
        objc::retain(m, l);
        msg_send(m, target, s, &[l]);
        objc::release(m, l);
    }
}

pub fn next_display_link_time(m: &Machine) -> Option<f64> {
    m.fw
        .uikit
        .display_links
        .iter()
        .filter_map(|l| m.objc.host::<DisplayLinkData>(*l))
        .filter(|d| !d.paused && d.target != NIL)
        .map(|d| d.last + d.frame_interval as f64 / 60.0)
        .fold(None, |a: Option<f64>, b| Some(a.map_or(b, |x| x.min(b))))
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "CADisplayLink",
        superclass: Some("NSObject"),
        class_methods: &[("displayLinkWithTarget:selector:", display_link_with_target)],
        instance_methods: &[
            ("addToRunLoop:forMode:", dl_add_to_run_loop),
            ("removeFromRunLoop:forMode:", dl_remove_from_run_loop),
            ("invalidate", dl_invalidate),
            ("setFrameInterval:", dl_set_frame_interval),
            ("frameInterval", dl_frame_interval),
            ("setPaused:", dl_set_paused),
            ("isPaused", dl_is_paused),
            ("timestamp", dl_timestamp),
            ("duration", dl_duration),
            ("dealloc", dl_dealloc),
        ],
    },
];
