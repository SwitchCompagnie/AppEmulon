use crate::foundation::string::new_autoreleased;
use crate::objc::{self, msg, msg_class, ClassTemplate, Class, Id, Sel, NIL};
use crate::uikit::{ext, ext_get, ext_take};
use crate::Machine;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct ComposeData {
    delegate: Id,
    fields: Vec<(String, Id)>,
    attachments: Vec<(Id, Id, Id)>,
    finished: bool,
}

fn nav_super(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, "UINavigationController");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

fn no(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    m.ret_bool(false);
}

fn compose_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let vc = msg_class(m, "UIViewController", "alloc", &[]);
    let vc = msg(m, vc, "init", &[]);
    let r = nav_super(m, this, "initWithRootViewController:", &[vc]);
    objc::release(m, vc);
    if r != NIL {
        ext::<ComposeData>(m, r);
    }
    m.ret_u32(r);
}

fn set_field(m: &mut Machine, this: Id, key: &str, v: Id) {
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let d = ext::<ComposeData>(m, this);
    let old = match d.fields.iter().position(|(k, _)| k == key) {
        Some(i) => std::mem::replace(&mut d.fields[i].1, v),
        None => {
            d.fields.push((key.to_string(), v));
            NIL
        }
    };
    objc::release(m, old);
}

macro_rules! field_setter {
    ($f:ident, $key:expr) => {
        fn $f(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            set_field(m, this, $key, v);
        }
    };
}

field_setter!(set_subject, "subject");
field_setter!(set_to, "to");
field_setter!(set_cc, "cc");
field_setter!(set_bcc, "bcc");
field_setter!(set_recipients, "recipients");
field_setter!(set_text_body, "body");

fn set_body(m: &mut Machine) {
    let (this, _sel, body, html): (Id, Sel, Id, bool) = m.args();
    set_field(m, this, "body", body);
    let kind = if html { "text/html" } else { "text/plain" };
    let k = crate::foundation::string::get_or_constant(m, kind);
    set_field(m, this, "bodyType", k);
}

fn add_attachment(m: &mut Machine) {
    let (this, _sel, data, mime, name): (Id, Sel, Id, Id, Id) = m.args();
    let data = objc::retain(m, data);
    let mime = msg(m, mime, "copy", &[]);
    let name = msg(m, name, "copy", &[]);
    ext::<ComposeData>(m, this).attachments.push((data, mime, name));
}

fn body(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<ComposeData>(m, this).and_then(|d| d.fields.iter().find(|(k, _)| k == "body").map(|(_, v)| *v)).unwrap_or(NIL);
    m.ret_u32(r);
}

fn recipients(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<ComposeData>(m, this).and_then(|d| d.fields.iter().find(|(k, _)| k == "recipients").map(|(_, v)| *v)).unwrap_or(NIL);
    m.ret_u32(r);
}

fn delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<ComposeData>(m, this).delegate;
    m.ret_u32(r);
}

fn set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    ext::<ComposeData>(m, this).delegate = d;
}

fn show_unavailable(m: &mut Machine, this: Id, title: &str, body: &str) {
    let a = msg_class(m, "UIAlertView", "alloc", &[]);
    let t = new_autoreleased(m, title);
    let b = new_autoreleased(m, body);
    let ok = new_autoreleased(m, "OK");
    let a = msg(m, a, "initWithTitle:message:delegate:cancelButtonTitle:otherButtonTitles:", &[t, b, this, ok, NIL]);
    msg(m, a, "show", &[]);
    objc::release(m, a);
}

fn mail_did_appear(m: &mut Machine) {
    let (this, _sel, animated): (Id, Sel, bool) = m.args();
    nav_super(m, this, "viewDidAppear:", &[animated as u32]);
    if !ext::<ComposeData>(m, this).finished {
        show_unavailable(m, this, "No Mail Accounts", "Please set up a Mail account in order to send email.");
    }
}

fn text_did_appear(m: &mut Machine) {
    let (this, _sel, animated): (Id, Sel, bool) = m.args();
    nav_super(m, this, "viewDidAppear:", &[animated as u32]);
    if !ext::<ComposeData>(m, this).finished {
        show_unavailable(m, this, "Cannot Send Message", "This device is not configured to send text messages.");
    }
}

fn finish(m: &mut Machine, this: Id, sel: &str, with_error: bool) {
    ext::<ComposeData>(m, this).finished = true;
    let d = ext::<ComposeData>(m, this).delegate;
    if d != NIL && objc::responds_to(m, d, sel) {
        if with_error {
            msg(m, d, sel, &[this, 0, NIL]);
        } else {
            msg(m, d, sel, &[this, 0]);
        }
    } else {
        msg(m, this, "dismissModalViewControllerAnimated:", &[1]);
    }
}

fn mail_alert(m: &mut Machine) {
    let (this, _sel, _alert, _i): (Id, Sel, Id, i32) = m.args();
    finish(m, this, "mailComposeController:didFinishWithResult:error:", true);
}

fn text_alert(m: &mut Machine) {
    let (this, _sel, _alert, _i): (Id, Sel, Id, i32) = m.args();
    finish(m, this, "messageComposeViewController:didFinishWithResult:", false);
}

fn compose_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<ComposeData>(m, this) {
        let mut all: Vec<Id> = d.fields.iter().map(|(_, v)| *v).collect();
        for (a, b, c) in d.attachments {
            all.extend([a, b, c]);
        }
        crate::foundation::util::release_all(m, &all);
    }
    nav_super(m, this, "dealloc", &[]);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "MFMailComposeViewController",
        superclass: Some("UINavigationController"),
        class_methods: &[("canSendMail", no)],
        instance_methods: &[
            ("init", compose_init),
            ("mailComposeDelegate", delegate),
            ("setMailComposeDelegate:", set_delegate),
            ("setSubject:", set_subject),
            ("setToRecipients:", set_to),
            ("setCcRecipients:", set_cc),
            ("setBccRecipients:", set_bcc),
            ("setMessageBody:isHTML:", set_body),
            ("addAttachmentData:mimeType:fileName:", add_attachment),
            ("viewDidAppear:", mail_did_appear),
            ("alertView:clickedButtonAtIndex:", mail_alert),
            ("dealloc", compose_dealloc),
        ],
    },
    ClassTemplate {
        name: "MFMessageComposeViewController",
        superclass: Some("UINavigationController"),
        class_methods: &[("canSendText", no)],
        instance_methods: &[
            ("init", compose_init),
            ("messageComposeDelegate", delegate),
            ("setMessageComposeDelegate:", set_delegate),
            ("setRecipients:", set_recipients),
            ("recipients", recipients),
            ("setBody:", set_text_body),
            ("body", body),
            ("viewDidAppear:", text_did_appear),
            ("alertView:clickedButtonAtIndex:", text_alert),
            ("dealloc", compose_dealloc),
        ],
    },
];
