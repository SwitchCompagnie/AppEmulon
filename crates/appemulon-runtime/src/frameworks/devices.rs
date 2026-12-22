use crate::foundation::string::new_autoreleased;
use crate::frameworks::DataFn;
use crate::libc::blocks::{copy_block, release_block};
use crate::objc::{self, alloc_object, autorelease, free_object, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const DENIED: i32 = 2;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct ManagerData {
    delegate: Id,
    accuracy: f64,
    distance: f64,
    heading_filter: f64,
    purpose: Id,
    updating: bool,
}

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct LocationData {
    lat: f64,
    lon: f64,
    altitude: f64,
    h_acc: f64,
    v_acc: f64,
    course: f64,
    speed: f64,
    time: f64,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct MotionData {
    acc_interval: f64,
    gyro_interval: f64,
    acc_active: bool,
    gyro_active: bool,
    acc_handler: GuestPtr,
    gyro_handler: GuestPtr,
    acc_next: f64,
    gyro_next: f64,
    motion_interval: f64,
    motion_active: bool,
    motion_handler: GuestPtr,
    motion_next: f64,
    #[serde(default)]
    mag_interval: f64,
    #[serde(default)]
    reference_frame: u32,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct DeviceMotionData {
    attitude: Id,
    gravity: (f64, f64, f64),
    rate: (f64, f64, f64),
    t: f64,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct AttitudeData {
    q: [f64; 4],
}

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct Vec3Data {
    x: f64,
    y: f64,
    z: f64,
    t: f64,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    managers: Vec<Id>,
    pending_fail: Vec<Id>,
    motion: Vec<Id>,
}

fn manager(m: &mut Machine, this: Id) -> &mut ManagerData {
    if m.objc.host::<ManagerData>(this).is_none() {
        m.objc.set_host(this, ManagerData { accuracy: -1.0, distance: -1.0, heading_filter: 1.0, ..Default::default() });
    }
    m.objc.host_mut::<ManagerData>(this).expect("location manager")
}

fn lm_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    manager(m, this);
    m.fw.devices.managers.push(this);
    m.ret_u32(this);
}

fn lm_services_enabled(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    m.ret_bool(true);
}

fn lm_authorization(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    m.ret_i32(DENIED);
}

fn lm_no(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    m.ret_bool(false);
}

fn lm_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = manager(m, this).delegate;
    m.ret_u32(r);
}

fn lm_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    manager(m, this).delegate = d;
}

macro_rules! f64_prop {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = manager(m, this).$field;
            m.ret_f64(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, f64) = m.args();
            manager(m, this).$field = v;
        }
    };
}

f64_prop!(lm_accuracy, lm_set_accuracy, accuracy);
f64_prop!(lm_distance, lm_set_distance, distance);
f64_prop!(lm_heading_filter, lm_set_heading_filter, heading_filter);

fn lm_purpose(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = manager(m, this).purpose;
    m.ret_u32(r);
}

fn lm_set_purpose(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Id) = m.args();
    let p = if p == NIL { NIL } else { msg(m, p, "copy", &[]) };
    let old = std::mem::replace(&mut manager(m, this).purpose, p);
    objc::release(m, old);
}

fn lm_nil(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn lm_start(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    manager(m, this).updating = true;
    if !m.fw.devices.pending_fail.contains(&this) {
        m.fw.devices.pending_fail.push(this);
    }
}

fn lm_stop(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    manager(m, this).updating = false;
    m.fw.devices.pending_fail.retain(|x| *x != this);
}

fn lm_start_heading(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn lm_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.fw.devices.managers.retain(|x| *x != this);
    m.fw.devices.pending_fail.retain(|x| *x != this);
    let p = manager(m, this).purpose;
    objc::release(m, p);
    free_object(m, this);
}

pub fn pump(m: &mut Machine) {
    let pending = std::mem::take(&mut m.fw.devices.pending_fail);
    for lm in pending {
        let delegate = manager(m, lm).delegate;
        if delegate == NIL {
            continue;
        }
        if objc::responds_to(m, delegate, "locationManager:didChangeAuthorizationStatus:") {
            msg(m, delegate, "locationManager:didChangeAuthorizationStatus:", &[lm, DENIED as u32]);
        }
        if objc::responds_to(m, delegate, "locationManager:didFailWithError:") {
            let e = crate::foundation::error::new_error(m, "kCLErrorDomain", 1, "The operation couldn’t be completed. (kCLErrorDomain error 1.)");
            msg(m, delegate, "locationManager:didFailWithError:", &[lm, e]);
        }
    }
    let now = m.now_seconds();
    let list = m.fw.devices.motion.clone();
    for mm in list {
        let Some((acc_on, acc_h, acc_next, acc_iv, gyro_on, gyro_h, gyro_next, gyro_iv)) =
            m.objc.host::<MotionData>(mm).map(|d| (d.acc_active, d.acc_handler, d.acc_next, d.acc_interval, d.gyro_active, d.gyro_handler, d.gyro_next, d.gyro_interval))
        else {
            continue;
        };
        if acc_on && acc_h != 0 && now >= acc_next {
            if let Some(d) = m.objc.host_mut::<MotionData>(mm) {
                d.acc_next = now + acc_iv.max(0.01);
            }
            let data = new_vec3(m, "CMAccelerometerData", true);
            let b = copy_block(m, acc_h);
            let data = objc::retain(m, data);
            crate::foundation::runloop::call_block_later(m, b, &[data, NIL]);
        }
        if gyro_on && gyro_h != 0 && now >= gyro_next {
            if let Some(d) = m.objc.host_mut::<MotionData>(mm) {
                d.gyro_next = now + gyro_iv.max(0.01);
            }
            let data = new_vec3(m, "CMGyroData", false);
            let b = copy_block(m, gyro_h);
            let data = objc::retain(m, data);
            crate::foundation::runloop::call_block_later(m, b, &[data, NIL]);
        }
        let Some((on, h, next, iv)) = m.objc.host::<MotionData>(mm).map(|d| (d.motion_active, d.motion_handler, d.motion_next, d.motion_interval)) else {
            continue;
        };
        if on && h != 0 && now >= next {
            if let Some(d) = m.objc.host_mut::<MotionData>(mm) {
                d.motion_next = now + iv.max(0.01);
            }
            let data = new_device_motion(m);
            let b = copy_block(m, h);
            let data = objc::retain(m, data);
            crate::foundation::runloop::call_block_later(m, b, &[data, NIL]);
        }
    }
}

fn quat_mul(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [
        a[0] * b[0] - a[1] * b[1] - a[2] * b[2] - a[3] * b[3],
        a[0] * b[1] + a[1] * b[0] + a[2] * b[3] - a[3] * b[2],
        a[0] * b[2] - a[1] * b[3] + a[2] * b[0] + a[3] * b[1],
        a[0] * b[3] + a[1] * b[2] - a[2] * b[1] + a[3] * b[0],
    ]
}

fn quat_from_gravity(g: (f64, f64, f64)) -> [f64; 4] {
    let len = (g.0 * g.0 + g.1 * g.1 + g.2 * g.2).sqrt();
    let (x, y, z) = if len > 0.0 { (g.0 / len, g.1 / len, g.2 / len) } else { (0.0, 0.0, -1.0) };
    let roll = x.atan2(-z);
    let pitch = (-y).clamp(-1.0, 1.0).asin();
    let qx = [(pitch / 2.0).cos(), (pitch / 2.0).sin(), 0.0, 0.0];
    let qy = [(roll / 2.0).cos(), 0.0, (roll / 2.0).sin(), 0.0];
    quat_mul(qx, qy)
}

fn quat_matrix(q: [f64; 4]) -> [[f64; 3]; 3] {
    let [w, x, y, z] = q;
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - w * z), 2.0 * (x * z + w * y)],
        [2.0 * (x * y + w * z), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - w * x)],
        [2.0 * (x * z - w * y), 2.0 * (y * z + w * x), 1.0 - 2.0 * (x * x + y * y)],
    ]
}

fn new_attitude(m: &mut Machine, q: [f64; 4]) -> Id {
    let cls = objc::class_named(m, "CMAttitude");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, AttitudeData { q });
    o
}

fn new_device_motion(m: &mut Machine) -> Id {
    let gravity = gravity(m);
    let rate = m.fw.uikit.phone_rotation;
    let attitude = new_attitude(m, quat_from_gravity(gravity));
    let cls = objc::class_named(m, "CMDeviceMotion");
    let o = alloc_object(m, cls);
    let t = 3600.0 + m.now_seconds();
    m.objc.set_host(o, DeviceMotionData { attitude, gravity, rate, t });
    autorelease(m, o)
}

type Vec3 = (f64, f64, f64);

fn motion_data(m: &Machine, this: Id) -> (Id, Vec3, Vec3, f64) {
    match m.objc.host::<DeviceMotionData>(this) {
        Some(d) => (d.attitude, d.gravity, d.rate, d.t),
        None => m.crash("CMDeviceMotion without motion data"),
    }
}

fn write_vec3(m: &mut Machine, dest: GuestPtr, v: (f64, f64, f64)) {
    m.mem_mut().write_f64(dest, v.0);
    m.mem_mut().write_f64(dest + 8, v.1);
    m.mem_mut().write_f64(dest + 16, v.2);
}

fn dm_attitude(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = motion_data(m, this).0;
    m.ret_u32(r);
}

fn dm_gravity(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let g = motion_data(m, this).1;
    write_vec3(m, dest, g);
}

fn dm_rotation_rate(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = motion_data(m, this).2;
    write_vec3(m, dest, r);
}

fn dm_user_acceleration(m: &mut Machine) {
    let (dest, (_this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    write_vec3(m, dest, (0.0, 0.0, 0.0));
}

fn dm_timestamp(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let t = motion_data(m, this).3;
    m.ret_f64(t);
}

fn dm_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = motion_data(m, this).0;
    objc::release(m, a);
    free_object(m, this);
}

fn attitude_q(m: &Machine, this: Id) -> [f64; 4] {
    match m.objc.host::<AttitudeData>(this) {
        Some(a) => a.q,
        None => m.crash("CMAttitude without attitude data"),
    }
}

fn att_roll(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = quat_matrix(attitude_q(m, this));
    m.ret_f64((-r[2][0]).atan2(r[2][2]));
}

fn att_pitch(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = quat_matrix(attitude_q(m, this));
    m.ret_f64(r[2][1].clamp(-1.0, 1.0).asin());
}

fn att_yaw(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = quat_matrix(attitude_q(m, this));
    m.ret_f64((-r[0][1]).atan2(r[1][1]));
}

fn att_quaternion(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let [w, x, y, z] = attitude_q(m, this);
    for (i, v) in [x, y, z, w].into_iter().enumerate() {
        m.mem_mut().write_f64(dest + i as u32 * 8, v);
    }
}

fn att_rotation_matrix(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = quat_matrix(attitude_q(m, this));
    for (col, column) in r.iter().enumerate() {
        for (row, v) in column.iter().enumerate() {
            m.mem_mut().write_f64(dest + (row * 3 + col) as u32 * 8, *v);
        }
    }
}

fn att_multiply_by_inverse(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    if other == NIL {
        return;
    }
    let [w, x, y, z] = attitude_q(m, other);
    let q = quat_mul([w, -x, -y, -z], attitude_q(m, this));
    if let Some(a) = m.objc.host_mut::<AttitudeData>(this) {
        a.q = q;
    }
}

fn att_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, GuestPtr) = m.args();
    let q = attitude_q(m, this);
    let r = new_attitude(m, q);
    m.ret_u32(r);
}

fn location(m: &Machine, this: Id) -> LocationData {
    m.objc.host::<LocationData>(this).copied().unwrap_or_default()
}

fn loc_init_coords(m: &mut Machine) {
    let (this, _sel, lat, lon): (Id, Sel, f64, f64) = m.args();
    let t = crate::foundation::date::now_reference();
    m.objc.set_host(this, LocationData { lat, lon, h_acc: 0.0, v_acc: -1.0, course: -1.0, speed: -1.0, time: t, altitude: 0.0 });
    m.ret_u32(this);
}

fn loc_init_full(m: &mut Machine) {
    let (this, _sel, lat, lon, altitude, h_acc, v_acc, date): (Id, Sel, f64, f64, f64, f64, f64, Id) = m.args();
    let time = if date == NIL { crate::foundation::date::now_reference() } else { crate::foundation::date::interval_of(m, date) };
    m.objc.set_host(this, LocationData { lat, lon, altitude, h_acc, v_acc, course: -1.0, speed: -1.0, time });
    m.ret_u32(this);
}

fn loc_coordinate(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let l = location(m, this);
    m.mem_mut().write_f64(dest, l.lat);
    m.mem_mut().write_f64(dest + 8, l.lon);
}

macro_rules! loc_f64 {
    ($f:ident, $field:ident) => {
        fn $f(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = location(m, this).$field;
            m.ret_f64(r);
        }
    };
}

loc_f64!(loc_altitude, altitude);
loc_f64!(loc_h_acc, h_acc);
loc_f64!(loc_v_acc, v_acc);
loc_f64!(loc_course, course);
loc_f64!(loc_speed, speed);

fn loc_timestamp(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let t = location(m, this).time;
    let d = crate::foundation::date::new_date(m, t);
    let r = autorelease(m, d);
    m.ret_u32(r);
}

fn loc_distance(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let a = location(m, this);
    let b = location(m, other);
    let r = great_circle_distance(a.lat, a.lon, b.lat, b.lon);
    m.ret_f64(r);
}

fn great_circle_distance(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let dp = (lat2 - lat1).to_radians();
    let dl = (lon2 - lon1).to_radians();
    let h = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    2.0 * 6_371_000.0 * h.sqrt().atan2((1.0 - h).sqrt())
}

const CL_ERROR_REGION_MONITORING_DENIED: i32 = 4;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct RegionData {
    lat: f64,
    lon: f64,
    radius: f64,
    identifier: Id,
    notify_entry: bool,
    notify_exit: bool,
    #[serde(default)]
    beacon: Option<Beacon>,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Beacon {
    uuid: Id,
    major: Option<u16>,
    minor: Option<u16>,
    notify_display: bool,
}

fn beacon_init(m: &mut Machine, this: Id, uuid: Id, major: Option<u16>, minor: Option<u16>, identifier: Id) {
    if uuid == NIL || identifier == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[CLBeaconRegion initWithProximityUUID:identifier:]: Invalid parameter not satisfying: proximityUUID != nil && identifier != nil");
    }
    let uuid = msg(m, uuid, "copy", &[]);
    let identifier = msg(m, identifier, "copy", &[]);
    let beacon = Beacon { uuid, major, minor, notify_display: false };
    m.objc.set_host(this, RegionData { identifier, notify_entry: true, notify_exit: true, beacon: Some(beacon), ..Default::default() });
}

fn beacon_init_uuid(m: &mut Machine) {
    let (this, _sel, uuid, identifier): (Id, Sel, Id, Id) = m.args();
    beacon_init(m, this, uuid, None, None, identifier);
    m.ret_u32(this);
}

fn beacon_init_major(m: &mut Machine) {
    let (this, _sel, uuid, major, identifier): (Id, Sel, Id, u32, Id) = m.args();
    beacon_init(m, this, uuid, Some(major as u16), None, identifier);
    m.ret_u32(this);
}

fn beacon_init_minor(m: &mut Machine) {
    let (this, _sel, uuid, major, minor, identifier): (Id, Sel, Id, u32, u32, Id) = m.args();
    beacon_init(m, this, uuid, Some(major as u16), Some(minor as u16), identifier);
    m.ret_u32(this);
}

fn beacon(m: &mut Machine, this: Id) -> Option<Beacon> {
    region(m, this).beacon
}

fn beacon_uuid(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = beacon(m, this).map(|b| b.uuid).unwrap_or(NIL);
    m.ret_u32(r);
}

fn beacon_number(m: &mut Machine, v: Option<u16>) {
    let r = match v {
        Some(n) => crate::foundation::number::new_number_autoreleased(m, crate::foundation::number::NumberData::UInt(n as u64)),
        None => NIL,
    };
    m.ret_u32(r);
}

fn beacon_major(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = beacon(m, this).and_then(|b| b.major);
    beacon_number(m, v);
}

fn beacon_minor(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = beacon(m, this).and_then(|b| b.minor);
    beacon_number(m, v);
}

fn beacon_notify_display(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = beacon(m, this).is_some_and(|b| b.notify_display);
    m.ret_bool(r);
}

fn beacon_set_notify_display(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    if let Some(b) = region(m, this).beacon.as_mut() {
        b.notify_display = v;
    }
}

fn beacon_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (id, b) = {
        let r = region(m, this);
        (r.identifier, r.beacon)
    };
    let Some(b) = b else {
        region_description(m);
        return;
    };
    let name = if id == NIL { String::from("(null)") } else { crate::foundation::string::to_rust(m, id) };
    let uuid = msg(m, b.uuid, "UUIDString", &[]);
    let uuid = crate::foundation::string::to_rust(m, uuid);
    let num = |v: Option<u16>| v.map(|n| n.to_string()).unwrap_or_else(|| "(null)".into());
    let s = format!("CLBeaconRegion (identifier:'{name}', uuid:{uuid}, major:{}, minor:{})", num(b.major), num(b.minor));
    let r = new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn region(m: &mut Machine, this: Id) -> &mut RegionData {
    if m.objc.host::<RegionData>(this).is_none() {
        m.objc.set_host(this, RegionData { notify_entry: true, notify_exit: true, ..Default::default() });
    }
    m.objc.host_mut::<RegionData>(this).expect("region")
}

fn region_init(m: &mut Machine) {
    let (this, _sel, lat, lon, radius, identifier): (Id, Sel, f64, f64, f64, Id) = m.args();
    let identifier = if identifier == NIL { NIL } else { msg(m, identifier, "copy", &[]) };
    m.objc.set_host(this, RegionData { lat, lon, radius, identifier, notify_entry: true, notify_exit: true, beacon: None });
    m.ret_u32(this);
}

fn region_center(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let (lat, lon) = {
        let r = region(m, this);
        (r.lat, r.lon)
    };
    m.mem_mut().write_f64(dest, lat);
    m.mem_mut().write_f64(dest + 8, lon);
}

fn region_radius(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = region(m, this).radius;
    m.ret_f64(r);
}

fn region_identifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = region(m, this).identifier;
    m.ret_u32(r);
}

fn region_contains(m: &mut Machine) {
    let (this, _sel, lat, lon): (Id, Sel, f64, f64) = m.args();
    let (clat, clon, radius) = {
        let r = region(m, this);
        (r.lat, r.lon, r.radius)
    };
    let inside = great_circle_distance(clat, clon, lat, lon) <= radius;
    m.ret_bool(inside);
}

fn region_notify_entry(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = region(m, this).notify_entry;
    m.ret_bool(r);
}

fn region_set_notify_entry(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    region(m, this).notify_entry = v;
}

fn region_notify_exit(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = region(m, this).notify_exit;
    m.ret_bool(r);
}

fn region_set_notify_exit(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    region(m, this).notify_exit = v;
}

fn region_is_equal(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let r = if this == other {
        true
    } else if other == NIL || m.objc.host::<RegionData>(other).is_none() {
        false
    } else {
        let a = region(m, this).identifier;
        let b = region(m, other).identifier;
        a != NIL && b != NIL && msg(m, a, "isEqualToString:", &[b]) & 0xff != 0
    };
    m.ret_bool(r);
}

fn region_hash(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let id = region(m, this).identifier;
    let r = if id == NIL { this } else { msg(m, id, "hash", &[]) };
    m.ret_u32(r);
}

fn region_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (lat, lon, radius, id) = {
        let r = region(m, this);
        (r.lat, r.lon, r.radius, r.identifier)
    };
    let name = if id == NIL { String::from("(null)") } else { crate::foundation::string::to_rust(m, id) };
    let cls = { let c = objc::class_of_receiver(m, this); m.objc.class_name(c).to_string() };
    let s = format!("{cls} \"{name}\" <{lat:+.8},{lon:+.8}> radius {radius:.2}m");
    let r = new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn region_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, GuestPtr) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

fn region_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (id, b) = {
        let r = region(m, this);
        (r.identifier, r.beacon)
    };
    objc::release(m, id);
    if let Some(b) = b {
        objc::release(m, b.uuid);
    }
    free_object(m, this);
}

fn lm_start_monitoring_region(m: &mut Machine) {
    let (this, _sel, r): (Id, Sel, Id) = m.args();
    let delegate = manager(m, this).delegate;
    if delegate != NIL && objc::responds_to(m, delegate, "locationManager:monitoringDidFailForRegion:withError:") {
        let e = crate::foundation::error::new_error(m, "kCLErrorDomain", CL_ERROR_REGION_MONITORING_DENIED, "The operation couldn’t be completed. (kCLErrorDomain error 4.)");
        crate::foundation::runloop::send_later(m, delegate, "locationManager:monitoringDidFailForRegion:withError:", &[this, r, e], &[r, e]);
    }
}

fn lm_stop_monitoring_region(m: &mut Machine) {
    let (_this, _sel, _r): (Id, Sel, Id) = m.args();
}

fn lm_monitored_regions(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let s = crate::foundation::set::new_set(m, &[]);
    let r = autorelease(m, s);
    m.ret_u32(r);
}

fn lm_max_region_distance(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_f64(-1.0);
}

fn lm_monitoring_available_for_class(m: &mut Machine) {
    let (_cls, _sel, _c): (Class, Sel, Class) = m.args();
    m.ret_bool(false);
}

fn loc_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let l = location(m, this);
    let s = format!("<{:+.8}, {:+.8}> +/- {:.2}m (speed {:.2} mps / course {:.2})", l.lat, l.lon, l.h_acc, l.speed, l.course);
    let r = new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn loc_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, GuestPtr) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

pub fn gravity(m: &Machine) -> (f64, f64, f64) {
    if let Some(g) = m.fw.uikit.phone_gravity {
        return g;
    }
    let max = if m.fw.uikit.tilt_angle > 0.0 { m.fw.uikit.tilt_angle } else { 30.0 }.to_radians();
    let roll = m.fw.uikit.lean.0.clamp(-1.0, 1.0) as f64 * max;
    let pitch = m.fw.uikit.lean.1.clamp(-1.0, 1.0) as f64 * max;
    tilted(resting_gravity(m), roll, pitch)
}

fn tilted(d: (f64, f64, f64), roll: f64, pitch: f64) -> (f64, f64, f64) {
    let (r, f) = if d.2 == 0.0 { ((-d.1, d.0, 0.0), (0.0, 0.0, 1.0)) } else { ((1.0, 0.0, 0.0), (0.0, d.2, 0.0)) };
    let (sr, cr) = roll.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    (
        cp * (d.0 * cr + r.0 * sr) - f.0 * sp,
        cp * (d.1 * cr + r.1 * sr) - f.1 * sp,
        cp * (d.2 * cr + r.2 * sr) - f.2 * sp,
    )
}

fn resting_gravity(m: &Machine) -> (f64, f64, f64) {
    match m.fw.uikit.device_orientation {
        2 => (0.0, 1.0, 0.0),
        3 => (-1.0, 0.0, 0.0),
        4 => (1.0, 0.0, 0.0),
        5 => (0.0, 0.0, -1.0),
        6 => (0.0, 0.0, 1.0),
        _ => (0.0, -1.0, 0.0),
    }
}

fn new_vec3(m: &mut Machine, class: &str, accel: bool) -> Id {
    let cls = objc::class_named(m, class);
    let o = alloc_object(m, cls);
    let (x, y, z) = if accel { gravity(m) } else { m.fw.uikit.phone_rotation };
    let t = 3600.0 + m.now_seconds();
    m.objc.set_host(o, Vec3Data { x, y, z, t });
    autorelease(m, o)
}

fn vec3_get(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let v = m.objc.host::<Vec3Data>(this).copied().unwrap_or_default();
    m.mem_mut().write_f64(dest, v.x);
    m.mem_mut().write_f64(dest + 8, v.y);
    m.mem_mut().write_f64(dest + 16, v.z);
}

fn vec3_timestamp(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<Vec3Data>(this).map(|v| v.t).unwrap_or(0.0);
    m.ret_f64(r);
}

fn motion(m: &mut Machine, this: Id) -> &mut MotionData {
    if m.objc.host::<MotionData>(this).is_none() {
        m.objc.set_host(this, MotionData { acc_interval: 0.01, gyro_interval: 0.01, motion_interval: 0.01, ..Default::default() });
    }
    m.objc.host_mut::<MotionData>(this).expect("motion manager")
}

fn mm_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    motion(m, this);
    m.fw.devices.motion.push(this);
    m.ret_u32(this);
}

fn mm_yes(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(true);
}

fn mm_no(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn mm_acc_interval(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = motion(m, this).acc_interval;
    m.ret_f64(r);
}

fn mm_set_acc_interval(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f64) = m.args();
    motion(m, this).acc_interval = v;
}

fn mm_gyro_interval(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = motion(m, this).gyro_interval;
    m.ret_f64(r);
}

fn mm_set_gyro_interval(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f64) = m.args();
    motion(m, this).gyro_interval = v;
}

fn set_handler(m: &mut Machine, this: Id, accel: bool, h: GuestPtr) {
    let nb = if h == 0 { 0 } else { copy_block(m, h) };
    let d = motion(m, this);
    let old = if accel {
        d.acc_active = true;
        std::mem::replace(&mut d.acc_handler, nb)
    } else {
        d.gyro_active = true;
        std::mem::replace(&mut d.gyro_handler, nb)
    };
    if old != 0 {
        release_block(m, old);
    }
}

fn mm_start_acc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    motion(m, this).acc_active = true;
}

fn mm_start_acc_queue(m: &mut Machine) {
    let (this, _sel, _queue, h): (Id, Sel, Id, GuestPtr) = m.args();
    set_handler(m, this, true, h);
}

fn mm_stop_acc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = motion(m, this);
    d.acc_active = false;
    let h = std::mem::replace(&mut d.acc_handler, 0);
    if h != 0 {
        release_block(m, h);
    }
}

fn mm_start_gyro(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    motion(m, this).gyro_active = true;
}

fn mm_start_gyro_queue(m: &mut Machine) {
    let (this, _sel, _queue, h): (Id, Sel, Id, GuestPtr) = m.args();
    set_handler(m, this, false, h);
}

fn mm_stop_gyro(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = motion(m, this);
    d.gyro_active = false;
    let h = std::mem::replace(&mut d.gyro_handler, 0);
    if h != 0 {
        release_block(m, h);
    }
}

fn mm_acc_active(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = motion(m, this).acc_active;
    m.ret_bool(r);
}

fn mm_gyro_active(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = motion(m, this).gyro_active;
    m.ret_bool(r);
}

fn mm_acc_data(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = if motion(m, this).acc_active { new_vec3(m, "CMAccelerometerData", true) } else { NIL };
    m.ret_u32(r);
}

fn mm_gyro_data(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = if motion(m, this).gyro_active { new_vec3(m, "CMGyroData", false) } else { NIL };
    m.ret_u32(r);
}

fn mm_motion_interval(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = motion(m, this).motion_interval;
    m.ret_f64(r);
}

fn mm_set_motion_interval(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f64) = m.args();
    motion(m, this).motion_interval = v;
}

fn mm_start_motion(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    motion(m, this).motion_active = true;
}

fn mm_start_motion_queue(m: &mut Machine) {
    let (this, _sel, _queue, h): (Id, Sel, Id, GuestPtr) = m.args();
    let nb = if h == 0 { 0 } else { copy_block(m, h) };
    let d = motion(m, this);
    d.motion_active = true;
    let old = std::mem::replace(&mut d.motion_handler, nb);
    if old != 0 {
        release_block(m, old);
    }
}

fn mm_stop_motion(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = motion(m, this);
    d.motion_active = false;
    let h = std::mem::replace(&mut d.motion_handler, 0);
    if h != 0 {
        release_block(m, h);
    }
}

fn mm_motion_active(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = motion(m, this).motion_active;
    m.ret_bool(r);
}

fn mm_device_motion(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = if motion(m, this).motion_active { new_device_motion(m) } else { NIL };
    m.ret_u32(r);
}

const FRAME_ARBITRARY_Z_VERTICAL: u32 = 1;
const FRAME_ARBITRARY_CORRECTED_Z_VERTICAL: u32 = 2;
const AVAILABLE_FRAMES: u32 = FRAME_ARBITRARY_Z_VERTICAL | FRAME_ARBITRARY_CORRECTED_Z_VERTICAL;

fn frame_available(frame: u32) -> bool {
    frame.count_ones() == 1 && frame & AVAILABLE_FRAMES != 0
}

fn mm_available_frames(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    m.ret_u32(AVAILABLE_FRAMES);
}

fn mm_reference_frame(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let f = motion(m, this).reference_frame;
    m.ret_u32(if f == 0 { FRAME_ARBITRARY_Z_VERTICAL } else { f });
}

fn mm_start_motion_frame(m: &mut Machine) {
    let (this, _sel, frame): (Id, Sel, u32) = m.args();
    if frame_available(frame) {
        let d = motion(m, this);
        d.reference_frame = frame;
        d.motion_active = true;
    }
}

fn mm_start_motion_frame_queue(m: &mut Machine) {
    let (this, _sel, frame, _queue, h): (Id, Sel, u32, Id, GuestPtr) = m.args();
    if !frame_available(frame) {
        return;
    }
    let nb = if h == 0 { 0 } else { copy_block(m, h) };
    let d = motion(m, this);
    d.reference_frame = frame;
    d.motion_active = true;
    let old = std::mem::replace(&mut d.motion_handler, nb);
    if old != 0 {
        release_block(m, old);
    }
}

fn mm_mag_interval(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = motion(m, this).mag_interval;
    m.ret_f64(r);
}

fn mm_set_mag_interval(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f64) = m.args();
    motion(m, this).mag_interval = v;
}

fn mm_mag_idle(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn mm_start_mag_queue(m: &mut Machine) {
    let (_this, _sel, _queue, _h): (Id, Sel, Id, GuestPtr) = m.args();
}

fn mm_mag_data(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn dm_magnetic_field(m: &mut Machine) {
    let (dest, (_this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    write_vec3(m, dest, (0.0, 0.0, 0.0));
    m.mem_mut().write_u32(dest + 24, (-1i32) as u32);
}

fn mm_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.fw.devices.motion.retain(|x| *x != this);
    let (a, g, d) = {
        let d = motion(m, this);
        (d.acc_handler, d.gyro_handler, d.motion_handler)
    };
    for b in [a, g, d] {
        if b != 0 {
            release_block(m, b);
        }
    }
    free_object(m, this);
}

fn f64_cell(m: &mut Machine, v: f64) -> GuestPtr {
    let p = m.alloc_static(8);
    m.mem_mut().write_f64(p, v);
    p
}

fn acc_best_nav(m: &mut Machine) -> GuestPtr {
    f64_cell(m, -2.0)
}

fn acc_best(m: &mut Machine) -> GuestPtr {
    f64_cell(m, -1.0)
}

fn acc_10(m: &mut Machine) -> GuestPtr {
    f64_cell(m, 10.0)
}

fn acc_100(m: &mut Machine) -> GuestPtr {
    f64_cell(m, 100.0)
}

fn acc_1k(m: &mut Machine) -> GuestPtr {
    f64_cell(m, 1000.0)
}

fn acc_3k(m: &mut Machine) -> GuestPtr {
    f64_cell(m, 3000.0)
}

fn distance_none(m: &mut Machine) -> GuestPtr {
    f64_cell(m, -1.0)
}

fn error_domain(m: &mut Machine) -> GuestPtr {
    let s = crate::foundation::string::get_or_constant(m, "kCLErrorDomain");
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, s);
    c
}

fn coordinate_is_valid(m: &mut Machine) {
    let (lat, lon): (f64, f64) = m.args();
    let ok = (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon);
    m.ret_bool(ok);
}

fn coordinate_make(m: &mut Machine) {
    let (dest, (lat, lon)): (GuestPtr, (f64, f64)) = m.args_stret();
    m.mem_mut().write_bytes(dest, &lat.to_le_bytes());
    m.mem_mut().write_bytes(dest + 8, &lon.to_le_bytes());
}

pub const FUNCTIONS: &[(&str, crate::HostFn)] = &[("_CLLocationCoordinate2DIsValid", coordinate_is_valid), ("_CLLocationCoordinate2DMake", coordinate_make)];

pub const DATA: &[(&str, DataFn)] = &[
    ("_kCLLocationAccuracyBestForNavigation", acc_best_nav),
    ("_kCLLocationAccuracyBest", acc_best),
    ("_kCLLocationAccuracyNearestTenMeters", acc_10),
    ("_kCLLocationAccuracyHundredMeters", acc_100),
    ("_kCLLocationAccuracyKilometer", acc_1k),
    ("_kCLLocationAccuracyThreeKilometers", acc_3k),
    ("_kCLDistanceFilterNone", distance_none),
    ("_kCLHeadingFilterNone", distance_none),
    ("_kCLErrorDomain", error_domain),
];

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ManagerExtras {
    pauses: Option<bool>,
    activity: i32,
    background: bool,
}

fn lm_set_pauses(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    crate::uikit::ext::<ManagerExtras>(m, this).pauses = Some(v);
}

fn lm_pauses(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = crate::uikit::ext_get::<ManagerExtras>(m, this).and_then(|e| e.pauses).unwrap_or(true);
    m.ret_bool(r);
}

fn lm_set_activity(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    crate::uikit::ext::<ManagerExtras>(m, this).activity = v;
}

fn lm_activity(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = crate::uikit::ext_get::<ManagerExtras>(m, this).map(|e| e.activity).unwrap_or(1);
    m.ret_i32(if r == 0 { 1 } else { r });
}

fn lm_set_background(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    crate::uikit::ext::<ManagerExtras>(m, this).background = v;
}

fn lm_background(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = crate::uikit::ext_get::<ManagerExtras>(m, this).is_some_and(|e| e.background);
    m.ret_bool(r);
}

fn lm_request_authorization(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

const CL_ERROR_NETWORK: i32 = 2;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct GeocoderData {
    pending: u32,
}

fn geocoder_fail(m: &mut Machine, this: Id, handler: GuestPtr) {
    let e = crate::foundation::error::new_error(m, "kCLErrorDomain", CL_ERROR_NETWORK, "The geocoding service is not available on this device.");
    if m.objc.host::<GeocoderData>(this).is_none() {
        m.objc.set_host(this, GeocoderData::default());
    }
    if handler != 0 {
        crate::foundation::runloop::call_block_later_raw(m, handler, &[NIL, e], &[e]);
    }
}

fn geocoder_reverse(m: &mut Machine) {
    let (this, _sel, _loc, handler): (Id, Sel, Id, GuestPtr) = m.args();
    geocoder_fail(m, this, handler);
}

fn geocoder_forward(m: &mut Machine) {
    let (this, _sel, _addr, handler): (Id, Sel, Id, GuestPtr) = m.args();
    geocoder_fail(m, this, handler);
}

fn geocoder_forward_region(m: &mut Machine) {
    let (this, _sel, _addr, _region, handler): (Id, Sel, Id, Id, GuestPtr) = m.args();
    geocoder_fail(m, this, handler);
}

fn geocoder_cancel(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host_mut::<GeocoderData>(this) {
        d.pending = 0;
    }
}

fn geocoder_is_geocoding(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<GeocoderData>(this).is_some_and(|d| d.pending > 0);
    m.ret_bool(r);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct HeadingData {
    pub magnetic: f64,
    pub true_heading: f64,
    pub accuracy: f64,
    pub raw: [f64; 3],
    pub timestamp: f64,
}

fn heading(m: &Machine, this: Id) -> HeadingData {
    m.objc.host::<HeadingData>(this).map(|h| HeadingData { raw: h.raw, ..*h }).unwrap_or(HeadingData { accuracy: -1.0, true_heading: -1.0, ..HeadingData::default() })
}

fn heading_magnetic(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = heading(m, this).magnetic;
    m.ret_f64(r);
}

fn heading_true(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = heading(m, this).true_heading;
    m.ret_f64(r);
}

fn heading_accuracy(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = heading(m, this).accuracy;
    m.ret_f64(r);
}

fn heading_x(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = heading(m, this).raw[0];
    m.ret_f64(r);
}

fn heading_y(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = heading(m, this).raw[1];
    m.ret_f64(r);
}

fn heading_z(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = heading(m, this).raw[2];
    m.ret_f64(r);
}

fn heading_timestamp(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let t = heading(m, this).timestamp;
    let d = crate::foundation::date::new_date(m, t);
    let r = autorelease(m, d);
    m.ret_u32(r);
}

fn heading_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, u32) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "CLHeading",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("magneticHeading", heading_magnetic),
            ("trueHeading", heading_true),
            ("headingAccuracy", heading_accuracy),
            ("x", heading_x),
            ("y", heading_y),
            ("z", heading_z),
            ("timestamp", heading_timestamp),
            ("copyWithZone:", heading_copy),
        ],
    },
    ClassTemplate {
        name: "CLGeocoder",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("reverseGeocodeLocation:completionHandler:", geocoder_reverse),
            ("geocodeAddressString:completionHandler:", geocoder_forward),
            ("geocodeAddressString:inRegion:completionHandler:", geocoder_forward_region),
            ("cancelGeocode", geocoder_cancel),
            ("isGeocoding", geocoder_is_geocoding),
        ],
    },
    ClassTemplate {
        name: "CLLocationManager",
        superclass: Some("NSObject"),
        class_methods: &[
            ("locationServicesEnabled", lm_services_enabled),
            ("authorizationStatus", lm_authorization),
            ("headingAvailable", lm_no),
            ("significantLocationChangeMonitoringAvailable", lm_no),
            ("regionMonitoringAvailable", lm_no),
            ("regionMonitoringEnabled", lm_no),
            ("isMonitoringAvailableForClass:", lm_monitoring_available_for_class),
            ("deferredLocationUpdatesAvailable", lm_no),
            ("isRangingAvailable", lm_no),
        ],
        instance_methods: &[
            ("init", lm_init),
            ("delegate", lm_delegate),
            ("setDelegate:", lm_set_delegate),
            ("desiredAccuracy", lm_accuracy),
            ("setDesiredAccuracy:", lm_set_accuracy),
            ("distanceFilter", lm_distance),
            ("setDistanceFilter:", lm_set_distance),
            ("headingFilter", lm_heading_filter),
            ("setHeadingFilter:", lm_set_heading_filter),
            ("purpose", lm_purpose),
            ("setPurpose:", lm_set_purpose),
            ("location", lm_nil),
            ("heading", lm_nil),
            ("headingAvailable", lm_no),
            ("locationServicesEnabled", lm_services_enabled),
            ("startUpdatingLocation", lm_start),
            ("stopUpdatingLocation", lm_stop),
            ("startMonitoringSignificantLocationChanges", lm_start),
            ("stopMonitoringSignificantLocationChanges", lm_stop),
            ("startUpdatingHeading", lm_start_heading),
            ("stopUpdatingHeading", lm_start_heading),
            ("setPausesLocationUpdatesAutomatically:", lm_set_pauses),
            ("pausesLocationUpdatesAutomatically", lm_pauses),
            ("setActivityType:", lm_set_activity),
            ("activityType", lm_activity),
            ("setAllowsBackgroundLocationUpdates:", lm_set_background),
            ("allowsBackgroundLocationUpdates", lm_background),
            ("startMonitoringForRegion:", lm_start_monitoring_region),
            ("startMonitoringForRegion:desiredAccuracy:", lm_start_monitoring_region),
            ("requestStateForRegion:", lm_start_monitoring_region),
            ("stopMonitoringForRegion:", lm_stop_monitoring_region),
            ("monitoredRegions", lm_monitored_regions),
            ("maximumRegionMonitoringDistance", lm_max_region_distance),
            ("requestWhenInUseAuthorization", lm_request_authorization),
            ("requestAlwaysAuthorization", lm_request_authorization),
            ("dealloc", lm_dealloc),
        ],
    },
    ClassTemplate {
        name: "CLRegion",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("initCircularRegionWithCenter:radius:identifier:", region_init),
            ("center", region_center),
            ("radius", region_radius),
            ("identifier", region_identifier),
            ("containsCoordinate:", region_contains),
            ("notifyOnEntry", region_notify_entry),
            ("setNotifyOnEntry:", region_set_notify_entry),
            ("notifyOnExit", region_notify_exit),
            ("setNotifyOnExit:", region_set_notify_exit),
            ("isEqual:", region_is_equal),
            ("hash", region_hash),
            ("description", region_description),
            ("copyWithZone:", region_copy),
            ("dealloc", region_dealloc),
        ],
    },
    ClassTemplate {
        name: "CLCircularRegion",
        superclass: Some("CLRegion"),
        class_methods: &[],
        instance_methods: &[("initWithCenter:radius:identifier:", region_init)],
    },
    ClassTemplate {
        name: "CLBeaconRegion",
        superclass: Some("CLRegion"),
        class_methods: &[],
        instance_methods: &[
            ("initWithProximityUUID:identifier:", beacon_init_uuid),
            ("initWithProximityUUID:major:identifier:", beacon_init_major),
            ("initWithProximityUUID:major:minor:identifier:", beacon_init_minor),
            ("initWithUUID:identifier:", beacon_init_uuid),
            ("initWithUUID:major:identifier:", beacon_init_major),
            ("initWithUUID:major:minor:identifier:", beacon_init_minor),
            ("proximityUUID", beacon_uuid),
            ("UUID", beacon_uuid),
            ("major", beacon_major),
            ("minor", beacon_minor),
            ("notifyEntryStateOnDisplay", beacon_notify_display),
            ("setNotifyEntryStateOnDisplay:", beacon_set_notify_display),
            ("description", beacon_description),
        ],
    },
    ClassTemplate {
        name: "CLLocation",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("initWithLatitude:longitude:", loc_init_coords),
            ("initWithCoordinate:altitude:horizontalAccuracy:verticalAccuracy:timestamp:", loc_init_full),
            ("coordinate", loc_coordinate),
            ("altitude", loc_altitude),
            ("horizontalAccuracy", loc_h_acc),
            ("verticalAccuracy", loc_v_acc),
            ("course", loc_course),
            ("speed", loc_speed),
            ("timestamp", loc_timestamp),
            ("distanceFromLocation:", loc_distance),
            ("getDistanceFrom:", loc_distance),
            ("description", loc_description),
            ("copyWithZone:", loc_copy),
        ],
    },
    ClassTemplate {
        name: "CMMotionManager",
        superclass: Some("NSObject"),
        class_methods: &[("availableAttitudeReferenceFrames", mm_available_frames)],
        instance_methods: &[
            ("init", mm_init),
            ("isAccelerometerAvailable", mm_yes),
            ("isGyroAvailable", mm_yes),
            ("isDeviceMotionAvailable", mm_yes),
            ("isMagnetometerAvailable", mm_no),
            ("accelerometerUpdateInterval", mm_acc_interval),
            ("setAccelerometerUpdateInterval:", mm_set_acc_interval),
            ("gyroUpdateInterval", mm_gyro_interval),
            ("setGyroUpdateInterval:", mm_set_gyro_interval),
            ("startAccelerometerUpdates", mm_start_acc),
            ("startAccelerometerUpdatesToQueue:withHandler:", mm_start_acc_queue),
            ("stopAccelerometerUpdates", mm_stop_acc),
            ("isAccelerometerActive", mm_acc_active),
            ("accelerometerData", mm_acc_data),
            ("startGyroUpdates", mm_start_gyro),
            ("startGyroUpdatesToQueue:withHandler:", mm_start_gyro_queue),
            ("stopGyroUpdates", mm_stop_gyro),
            ("isGyroActive", mm_gyro_active),
            ("gyroData", mm_gyro_data),
            ("deviceMotionUpdateInterval", mm_motion_interval),
            ("setDeviceMotionUpdateInterval:", mm_set_motion_interval),
            ("startDeviceMotionUpdates", mm_start_motion),
            ("startDeviceMotionUpdatesToQueue:withHandler:", mm_start_motion_queue),
            ("stopDeviceMotionUpdates", mm_stop_motion),
            ("isDeviceMotionActive", mm_motion_active),
            ("deviceMotion", mm_device_motion),
            ("attitudeReferenceFrame", mm_reference_frame),
            ("startDeviceMotionUpdatesUsingReferenceFrame:", mm_start_motion_frame),
            ("startDeviceMotionUpdatesUsingReferenceFrame:toQueue:withHandler:", mm_start_motion_frame_queue),
            ("magnetometerUpdateInterval", mm_mag_interval),
            ("setMagnetometerUpdateInterval:", mm_set_mag_interval),
            ("startMagnetometerUpdates", mm_mag_idle),
            ("startMagnetometerUpdatesToQueue:withHandler:", mm_start_mag_queue),
            ("stopMagnetometerUpdates", mm_mag_idle),
            ("isMagnetometerActive", mm_no),
            ("magnetometerData", mm_mag_data),
            ("dealloc", mm_dealloc),
        ],
    },
    ClassTemplate {
        name: "CMDeviceMotion",
        superclass: Some("CMLogItem"),
        class_methods: &[],
        instance_methods: &[
            ("attitude", dm_attitude),
            ("gravity", dm_gravity),
            ("rotationRate", dm_rotation_rate),
            ("userAcceleration", dm_user_acceleration),
            ("timestamp", dm_timestamp),
            ("magneticField", dm_magnetic_field),
            ("dealloc", dm_dealloc),
        ],
    },
    ClassTemplate {
        name: "CMAttitude",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("roll", att_roll),
            ("pitch", att_pitch),
            ("yaw", att_yaw),
            ("quaternion", att_quaternion),
            ("rotationMatrix", att_rotation_matrix),
            ("multiplyByInverseOfAttitude:", att_multiply_by_inverse),
            ("copyWithZone:", att_copy),
        ],
    },
    ClassTemplate {
        name: "CMLogItem",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("timestamp", vec3_timestamp)],
    },
    ClassTemplate { name: "CMAccelerometerData", superclass: Some("CMLogItem"), class_methods: &[], instance_methods: &[("acceleration", vec3_get)] },
    ClassTemplate { name: "CMGyroData", superclass: Some("CMLogItem"), class_methods: &[], instance_methods: &[("rotationRate", vec3_get)] },
];

#[cfg(test)]
mod tests {
    use super::tilted;

    fn close(a: (f64, f64, f64), b: (f64, f64, f64)) -> bool {
        (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9 && (a.2 - b.2).abs() < 1e-9
    }

    #[test]
    fn roll_matches_the_arrow_key_rotation() {
        let a: f64 = 0.4;
        for (x, y) in [(0.0, -1.0), (0.0, 1.0), (-1.0, 0.0), (1.0, 0.0)] {
            let (s, c) = a.sin_cos();
            assert!(close(tilted((x, y, 0.0), a, 0.0), (x * c - y * s, x * s + y * c, 0.0)));
        }
    }

    #[test]
    fn pitch_tilts_the_top_away() {
        let p: f64 = 0.5;
        assert!(close(tilted((0.0, -1.0, 0.0), 0.0, p), (0.0, -p.cos(), -p.sin())));
        assert!(close(tilted((1.0, 0.0, 0.0), 0.0, p), (p.cos(), 0.0, -p.sin())));
    }

    #[test]
    fn beacon_regions_keep_their_identity() {
        let mut b = crate::testbench::Bench::new();
        let text = b.string("E2C56DB5-DFFB-48D2-B060-D0F5A71096E0");
        let uuid = b.class_msg("NSUUID", "alloc", &[]);
        let uuid = b.msg(uuid, "initWithUUIDString:", &[text]);
        let ident = b.string("beacons");
        let r = b.class_msg("CLBeaconRegion", "alloc", &[]);
        let r = b.msg(r, "initWithProximityUUID:major:identifier:", &[uuid, 7, ident]);
        let got = b.msg(r, "proximityUUID", &[]);
        assert_eq!(b.msg(got, "isEqual:", &[uuid]) & 0xff, 1);
        let major = b.msg(r, "major", &[]);
        assert_eq!(b.msg(major, "intValue", &[]), 7);
        assert_eq!(b.msg(r, "minor", &[]), 0);
        assert_eq!(b.msg(r, "notifyEntryStateOnDisplay", &[]) & 0xff, 0);
        b.msg(r, "setNotifyEntryStateOnDisplay:", &[1]);
        assert_eq!(b.msg(r, "notifyEntryStateOnDisplay", &[]) & 0xff, 1);
        let d = b.msg(r, "description", &[]);
        assert_eq!(b.string_of(d).as_deref(), Some("CLBeaconRegion (identifier:'beacons', uuid:E2C56DB5-DFFB-48D2-B060-D0F5A71096E0, major:7, minor:(null))"));
    }

    #[test]
    fn gravity_stays_unit_length() {
        for d in [(0.0, -1.0, 0.0), (-1.0, 0.0, 0.0), (0.0, 0.0, -1.0)] {
            let g = tilted(d, 0.3, -0.7);
            assert!(((g.0 * g.0 + g.1 * g.1 + g.2 * g.2) - 1.0).abs() < 1e-9);
        }
    }
}
