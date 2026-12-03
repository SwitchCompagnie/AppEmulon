use crate::objc;
use crate::objc::alloc_object;
use crate::objc::autorelease;
use crate::objc::msg;
use crate::objc::ClassTemplate;
use crate::objc::Class;
use crate::objc::Id;
use crate::objc::Sel;
use crate::objc::NIL;
use crate::Machine;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct AccelerometerData {
    pub delegate: Id,
    pub interval: f64,
    pub next: f64,
}

fn shared_accelerometer(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.uikit.accelerometer == NIL {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.objc.set_host(o, AccelerometerData { delegate: NIL, interval: 0.1, next: 0.0 });
        m.fw.uikit.accelerometer = o;
    }
    let r = m.fw.uikit.accelerometer;
    m.ret_u32(r);
}

fn accel_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    if let Some(a) = m.objc.host_mut::<AccelerometerData>(this) {
        a.delegate = d;
    }
}

fn accel_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<AccelerometerData>(this).map(|a| a.delegate).unwrap_or(NIL);
    m.ret_u32(r);
}

fn accel_set_interval(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, f64) = m.args();
    if let Some(a) = m.objc.host_mut::<AccelerometerData>(this) {
        a.interval = i.max(0.01);
    }
}

fn accel_interval(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<AccelerometerData>(this).map(|a| a.interval).unwrap_or(0.1);
    m.ret_f64(r);
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct AccelerationData {
    x: f64,
    y: f64,
    z: f64,
    t: f64,
}

pub fn deliver_accelerometer(m: &mut Machine) {
    let acc = m.fw.uikit.accelerometer;
    if acc == NIL {
        return;
    }
    let now = m.now_seconds();
    let Some((delegate, interval, next)) = m.objc.host::<AccelerometerData>(acc).map(|a| (a.delegate, a.interval, a.next)) else {
        return;
    };
    if delegate == NIL || now < next || !objc::responds_to(m, delegate, "accelerometer:didAccelerate:") {
        return;
    }
    if let Some(a) = m.objc.host_mut::<AccelerometerData>(acc) {
        a.next = now + interval;
    }
    let cls = objc::class_named(m, "UIAcceleration");
    let o = alloc_object(m, cls);
    let (x, y, z) = crate::frameworks::devices::gravity(m);
    m.objc.set_host(o, AccelerationData { x, y, z, t: now });
    let o = autorelease(m, o);
    msg(m, delegate, "accelerometer:didAccelerate:", &[acc, o]);
}

fn acceleration_component(m: &mut Machine, f: fn(&AccelerationData) -> f64) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<AccelerationData>(this).map(f).unwrap_or(0.0);
    m.ret_f64(r);
}

fn acc_x(m: &mut Machine) {
    acceleration_component(m, |a| a.x)
}

fn acc_y(m: &mut Machine) {
    acceleration_component(m, |a| a.y)
}

fn acc_z(m: &mut Machine) {
    acceleration_component(m, |a| a.z)
}

fn acc_t(m: &mut Machine) {
    acceleration_component(m, |a| a.t)
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UIAccelerometer",
        superclass: Some("NSObject"),
        class_methods: &[("sharedAccelerometer", shared_accelerometer)],
        instance_methods: &[
            ("setDelegate:", accel_set_delegate),
            ("delegate", accel_delegate),
            ("setUpdateInterval:", accel_set_interval),
            ("updateInterval", accel_interval),
        ],
    },
    ClassTemplate {
        name: "UIAcceleration",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("x", acc_x), ("y", acc_y), ("z", acc_z), ("timestamp", acc_t)],
    },
];
