use crate::foundation::error::new_error;
use crate::foundation::runloop::call_block_later;
use crate::objc::{alloc_object, ClassTemplate, Class, Id, Sel, NIL};
use crate::uikit::{ext, ext_get};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const DOMAIN: &str = "com.apple.ReplayKit.RPRecordingErrorDomain";
const RECORDING_DISABLED: i32 = -5802;
const RECORDING_FAILED: i32 = -5804;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Shared(Id);

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Recorder {
    microphone: bool,
    camera: bool,
    delegate: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Preview {
    delegate: Id,
}

fn shared_recorder(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let mut o = ext_get::<Shared>(m, cls).map(|s| s.0).unwrap_or(NIL);
    if o == NIL {
        o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        ext::<Shared>(m, cls).0 = o;
    }
    m.ret_u32(o);
}

fn no(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn microphone_enabled(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<Recorder>(m, this).is_some_and(|r| r.microphone);
    m.ret_bool(r);
}

fn set_microphone_enabled(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    ext::<Recorder>(m, this).microphone = v;
}

fn camera_enabled(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<Recorder>(m, this).is_some_and(|r| r.camera);
    m.ret_bool(r);
}

fn set_camera_enabled(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    ext::<Recorder>(m, this).camera = v;
}

fn recorder_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<Recorder>(m, this).map(|r| r.delegate).unwrap_or(NIL);
    m.ret_u32(r);
}

fn recorder_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    ext::<Recorder>(m, this).delegate = d;
}

fn refuse_start(m: &mut Machine, handler: GuestPtr) {
    let e = new_error(m, DOMAIN, RECORDING_DISABLED, "Screen recording is not available on this device.");
    call_block_later(m, handler, &[e]);
}

fn start_recording(m: &mut Machine) {
    let (_this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    refuse_start(m, handler);
}

fn start_recording_microphone(m: &mut Machine) {
    let (this, _sel, microphone, handler): (Id, Sel, bool, GuestPtr) = m.args();
    ext::<Recorder>(m, this).microphone = microphone;
    refuse_start(m, handler);
}

fn stop_recording(m: &mut Machine) {
    let (_this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    let e = new_error(m, DOMAIN, RECORDING_FAILED, "There is no recording in progress.");
    call_block_later(m, handler, &[NIL, e]);
}

fn discard_recording(m: &mut Machine) {
    let (_this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    call_block_later(m, handler, &[]);
}

fn preview_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<Preview>(m, this).map(|p| p.delegate).unwrap_or(NIL);
    m.ret_u32(r);
}

fn preview_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    ext::<Preview>(m, this).delegate = d;
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "RPScreenRecorder",
        superclass: Some("NSObject"),
        class_methods: &[("sharedRecorder", shared_recorder)],
        instance_methods: &[
            ("isAvailable", no),
            ("isRecording", no),
            ("isMicrophoneEnabled", microphone_enabled),
            ("setMicrophoneEnabled:", set_microphone_enabled),
            ("isCameraEnabled", camera_enabled),
            ("setCameraEnabled:", set_camera_enabled),
            ("delegate", recorder_delegate),
            ("setDelegate:", recorder_set_delegate),
            ("startRecordingWithHandler:", start_recording),
            ("startRecordingWithMicrophoneEnabled:handler:", start_recording_microphone),
            ("stopRecordingWithHandler:", stop_recording),
            ("discardRecordingWithHandler:", discard_recording),
        ],
    },
    ClassTemplate {
        name: "RPPreviewViewController",
        superclass: Some("UIViewController"),
        class_methods: &[],
        instance_methods: &[("previewControllerDelegate", preview_delegate), ("setPreviewControllerDelegate:", preview_set_delegate)],
    },
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn the_shared_recorder_is_unavailable_but_keeps_its_settings() {
        let mut b = Bench::new();
        let r = b.class_msg("RPScreenRecorder", "sharedRecorder", &[]);
        assert_eq!(b.class_msg("RPScreenRecorder", "sharedRecorder", &[]), r);
        assert_eq!(b.msg(r, "isAvailable", &[]) & 0xff, 0);
        assert_eq!(b.msg(r, "isMicrophoneEnabled", &[]) & 0xff, 0);
        b.msg(r, "setMicrophoneEnabled:", &[1]);
        assert_eq!(b.msg(r, "isMicrophoneEnabled", &[]) & 0xff, 1);
    }
}
