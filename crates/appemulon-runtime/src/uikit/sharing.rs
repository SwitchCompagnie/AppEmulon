use super::{ext, ext_take};
use crate::foundation::error::new_error;
use crate::objc::{self, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const NOT_AVAILABLE: i32 = 1;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct PrintController {
    info: Id,
    item: Id,
    items: Id,
    formatter: Id,
    renderer: Id,
    delegate: Id,
    shows_range: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct PrintInfo {
    job_name: Id,
    output: i32,
    orientation: i32,
    duplex: i32,
    printer: Id,
}

fn printing_available(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    m.ret_bool(false);
}

fn shared_print_controller(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    m.ret_u32(NIL);
}

fn printable_utis(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let s = crate::foundation::set::new_set(m, &[]);
    let r = objc::autorelease(m, s);
    m.ret_u32(r);
}

fn can_print(m: &mut Machine) {
    let (_cls, _sel, _what): (Class, Sel, Id) = m.args();
    m.ret_bool(false);
}

fn controller(m: &mut Machine, this: Id) -> &mut PrintController {
    ext::<PrintController>(m, this)
}

macro_rules! retained_prop {
    ($get:ident, $set:ident, $field:ident, $copy:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = controller(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = if v == NIL { NIL } else if $copy { msg(m, v, "copy", &[]) } else { objc::retain(m, v) };
            let old = std::mem::replace(&mut controller(m, this).$field, v);
            objc::release(m, old);
        }
    };
}

retained_prop!(print_info, set_print_info, info, true);
retained_prop!(printing_item, set_printing_item, item, false);
retained_prop!(printing_items, set_printing_items, items, true);
retained_prop!(print_formatter, set_print_formatter, formatter, false);
retained_prop!(print_page_renderer, set_print_page_renderer, renderer, false);

fn delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = controller(m, this).delegate;
    m.ret_u32(r);
}

fn set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    controller(m, this).delegate = d;
}

fn shows_page_range(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = controller(m, this).shows_range;
    m.ret_bool(r);
}

fn set_shows_page_range(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    controller(m, this).shows_range = v;
}

fn refuse(m: &mut Machine, this: Id, completion: GuestPtr) {
    if completion != 0 {
        let e = new_error(m, "UIPrintErrorDomain", NOT_AVAILABLE, "Printing is not available");
        crate::foundation::runloop::call_block_later(m, completion, &[this, 0, e]);
    }
    m.ret_bool(false);
}

fn present_animated(m: &mut Machine) {
    let (this, _sel, _animated, completion): (Id, Sel, bool, GuestPtr) = m.args();
    refuse(m, this, completion);
}

fn present_from_rect(m: &mut Machine) {
    let (this, _sel, _rect, _view, _animated, completion): (Id, Sel, super::geometry::Rect, Id, bool, GuestPtr) = m.args();
    refuse(m, this, completion);
}

fn present_from_item(m: &mut Machine) {
    let (this, _sel, _item, _animated, completion): (Id, Sel, Id, bool, GuestPtr) = m.args();
    refuse(m, this, completion);
}

fn dismiss_animated(m: &mut Machine) {
    let (_this, _sel, _animated): (Id, Sel, bool) = m.args();
}

fn controller_dealloc(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<PrintController>(m, this) {
        crate::foundation::util::release_all(m, &[d.info, d.item, d.items, d.formatter, d.renderer]);
    }
    object_dealloc(m, this, sel);
}

fn object_dealloc(m: &mut Machine, this: Id, sel: Sel) {
    let cls = objc::class_named(m, "NSObject");
    let imp = m.objc.lookup_imp(cls, sel).unwrap_or(0);
    objc::call_imp(m, imp, &[this, sel]);
}

fn info(m: &mut Machine, this: Id) -> &mut PrintInfo {
    ext::<PrintInfo>(m, this)
}

fn new_info(m: &mut Machine, cls: Class) -> Id {
    let o = msg(m, cls, "alloc", &[]);
    let o = msg(m, o, "init", &[]);
    let app = super::app::display_name(m);
    let name = crate::foundation::string::new_string(m, &app);
    info(m, o).job_name = name;
    o
}

fn print_info_class(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = new_info(m, cls);
    let r = objc::autorelease(m, o);
    m.ret_u32(r);
}

fn number_for(m: &mut Machine, dict: Id, key: &str) -> Option<i32> {
    let v = crate::foundation::dictionary::get_str(m, dict, key);
    (v != NIL).then(|| msg(m, v, "intValue", &[]) as i32)
}

fn print_info_with_dictionary(m: &mut Machine) {
    let (cls, _sel, dict): (Class, Sel, Id) = m.args();
    let o = new_info(m, cls);
    if dict != NIL {
        let name = crate::foundation::dictionary::get_str(m, dict, "jobName");
        if name != NIL {
            let name = msg(m, name, "copy", &[]);
            let old = std::mem::replace(&mut info(m, o).job_name, name);
            objc::release(m, old);
        }
        let printer = crate::foundation::dictionary::get_str(m, dict, "printerID");
        if printer != NIL {
            info(m, o).printer = msg(m, printer, "copy", &[]);
        }
        let output = number_for(m, dict, "outputType");
        let orientation = number_for(m, dict, "orientation");
        let duplex = number_for(m, dict, "duplex");
        let d = info(m, o);
        d.output = output.unwrap_or(d.output);
        d.orientation = orientation.unwrap_or(d.orientation);
        d.duplex = duplex.unwrap_or(d.duplex);
    }
    let r = objc::autorelease(m, o);
    m.ret_u32(r);
}

fn dictionary_representation(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (name, printer, output, orientation, duplex) = {
        let d = info(m, this);
        (d.job_name, d.printer, d.output, d.orientation, d.duplex)
    };
    let mut pairs = Vec::new();
    for (k, v) in [("outputType", output), ("orientation", orientation), ("duplex", duplex)] {
        let key = crate::foundation::string::get_or_constant(m, k);
        let n = crate::objc::msg_class(m, "NSNumber", "numberWithInt:", &[v as u32]);
        pairs.push((key, n));
    }
    for (k, v) in [("jobName", name), ("printerID", printer)] {
        if v != NIL {
            let key = crate::foundation::string::get_or_constant(m, k);
            pairs.push((key, v));
        }
    }
    let d = crate::foundation::dictionary::new_dict(m, &pairs);
    let r = objc::autorelease(m, d);
    m.ret_u32(r);
}

macro_rules! info_int {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = info(m, this).$field;
            m.ret_i32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, i32) = m.args();
            info(m, this).$field = v;
        }
    };
}

info_int!(output_type, set_output_type, output);
info_int!(orientation, set_orientation, orientation);
info_int!(duplex, set_duplex, duplex);

macro_rules! info_string {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = info(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
            let old = std::mem::replace(&mut info(m, this).$field, v);
            objc::release(m, old);
        }
    };
}

info_string!(job_name, set_job_name, job_name);
info_string!(printer_id, set_printer_id, printer);

fn info_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, Id) = m.args();
    let cls = objc::isa(m, this);
    let o = new_info(m, cls);
    let (name, printer, output, orientation, duplex) = {
        let d = info(m, this);
        (d.job_name, d.printer, d.output, d.orientation, d.duplex)
    };
    let name = objc::retain(m, name);
    let printer = objc::retain(m, printer);
    let d = info(m, o);
    let old = std::mem::replace(&mut d.job_name, name);
    d.printer = printer;
    d.output = output;
    d.orientation = orientation;
    d.duplex = duplex;
    objc::release(m, old);
    m.ret_u32(o);
}

fn info_dealloc(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<PrintInfo>(m, this) {
        crate::foundation::util::release_all(m, &[d.job_name, d.printer]);
    }
    object_dealloc(m, this, sel);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct PrintFormatter {
    view: Id,
    start_page: i32,
    max_height: f32,
    max_width: f32,
    insets: super::geometry::Insets,
}

fn formatter(m: &mut Machine, this: Id) -> &mut PrintFormatter {
    ext::<PrintFormatter>(m, this)
}

fn view_print_formatter(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let cls = objc::class_named(m, "UIViewPrintFormatter");
    let f = msg(m, cls, "alloc", &[]);
    let f = msg(m, f, "init", &[]);
    let view = objc::retain(m, this);
    formatter(m, f).view = view;
    let r = objc::autorelease(m, f);
    m.ret_u32(r);
}

fn formatter_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = formatter(m, this).view;
    m.ret_u32(r);
}

fn formatter_start_page(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = formatter(m, this).start_page;
    m.ret_i32(r);
}

fn formatter_set_start_page(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    formatter(m, this).start_page = v;
}

fn formatter_max_height(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = formatter(m, this).max_height;
    m.ret_f32(r);
}

fn formatter_set_max_height(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    formatter(m, this).max_height = v;
}

fn formatter_max_width(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = formatter(m, this).max_width;
    m.ret_f32(r);
}

fn formatter_set_max_width(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    formatter(m, this).max_width = v;
}

fn formatter_insets(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = formatter(m, this).insets;
    m.ret_struct(dest, r);
}

fn formatter_set_insets(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, super::geometry::Insets) = m.args();
    formatter(m, this).insets = v;
}

fn formatter_renderer(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn formatter_page_count(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_i32(0);
}

fn formatter_remove_from_renderer(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn formatter_dealloc(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<PrintFormatter>(m, this) {
        objc::release(m, d.view);
    }
    object_dealloc(m, this, sel);
}

pub const VIEW_METHODS: &[(&str, crate::HostFn)] = &[("viewPrintFormatter", view_print_formatter)];

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ItemProvider(Id);

fn operation_super(m: &mut Machine, this: Id, sel: &str) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, "NSOperation");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    objc::call_imp(m, imp, &[this, s]).0
}

fn provider_init(m: &mut Machine) {
    let (this, _sel, placeholder): (Id, Sel, Id) = m.args();
    let r = operation_super(m, this, "init");
    if r != NIL {
        let p = objc::retain(m, placeholder);
        let old = std::mem::replace(&mut ext::<ItemProvider>(m, r).0, p);
        objc::release(m, old);
    }
    m.ret_u32(r);
}

fn provider_placeholder(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<ItemProvider>(m, this).0;
    m.ret_u32(r);
}

fn provider_placeholder_for(m: &mut Machine) {
    let (this, _sel, _controller): (Id, Sel, Id) = m.args();
    let r = ext::<ItemProvider>(m, this).0;
    m.ret_u32(r);
}

fn provider_item(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn provider_activity_type(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn provider_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(p) = ext_take::<ItemProvider>(m, this) {
        objc::release(m, p.0);
    }
    operation_super(m, this, "dealloc");
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UIPrintFormatter",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("startPage", formatter_start_page),
            ("setStartPage:", formatter_set_start_page),
            ("maximumContentHeight", formatter_max_height),
            ("setMaximumContentHeight:", formatter_set_max_height),
            ("maximumContentWidth", formatter_max_width),
            ("setMaximumContentWidth:", formatter_set_max_width),
            ("contentInsets", formatter_insets),
            ("setContentInsets:", formatter_set_insets),
            ("perPageContentInsets", formatter_insets),
            ("setPerPageContentInsets:", formatter_set_insets),
            ("printPageRenderer", formatter_renderer),
            ("pageCount", formatter_page_count),
            ("removeFromPrintPageRenderer", formatter_remove_from_renderer),
            ("dealloc", formatter_dealloc),
        ],
    },
    ClassTemplate { name: "UIViewPrintFormatter", superclass: Some("UIPrintFormatter"), class_methods: &[], instance_methods: &[("view", formatter_view)] },
    ClassTemplate {
        name: "UIPrintInteractionController",
        superclass: Some("NSObject"),
        class_methods: &[
            ("isPrintingAvailable", printing_available),
            ("sharedPrintController", shared_print_controller),
            ("printableUTIs", printable_utis),
            ("canPrintURL:", can_print),
            ("canPrintData:", can_print),
        ],
        instance_methods: &[
            ("printInfo", print_info),
            ("setPrintInfo:", set_print_info),
            ("printingItem", printing_item),
            ("setPrintingItem:", set_printing_item),
            ("printingItems", printing_items),
            ("setPrintingItems:", set_printing_items),
            ("printFormatter", print_formatter),
            ("setPrintFormatter:", set_print_formatter),
            ("printPageRenderer", print_page_renderer),
            ("setPrintPageRenderer:", set_print_page_renderer),
            ("delegate", delegate),
            ("setDelegate:", set_delegate),
            ("showsPageRange", shows_page_range),
            ("setShowsPageRange:", set_shows_page_range),
            ("presentAnimated:completionHandler:", present_animated),
            ("presentFromRect:inView:animated:completionHandler:", present_from_rect),
            ("presentFromBarButtonItem:animated:completionHandler:", present_from_item),
            ("dismissAnimated:", dismiss_animated),
            ("dealloc", controller_dealloc),
        ],
    },
    ClassTemplate {
        name: "UIPrintInfo",
        superclass: Some("NSObject"),
        class_methods: &[("printInfo", print_info_class), ("printInfoWithDictionary:", print_info_with_dictionary)],
        instance_methods: &[
            ("jobName", job_name),
            ("setJobName:", set_job_name),
            ("printerID", printer_id),
            ("setPrinterID:", set_printer_id),
            ("outputType", output_type),
            ("setOutputType:", set_output_type),
            ("orientation", orientation),
            ("setOrientation:", set_orientation),
            ("duplex", duplex),
            ("setDuplex:", set_duplex),
            ("dictionaryRepresentation", dictionary_representation),
            ("copyWithZone:", info_copy),
            ("dealloc", info_dealloc),
        ],
    },
    ClassTemplate {
        name: "UIActivityItemProvider",
        superclass: Some("NSOperation"),
        class_methods: &[],
        instance_methods: &[
            ("initWithPlaceholderItem:", provider_init),
            ("placeholderItem", provider_placeholder),
            ("activityViewControllerPlaceholderItem:", provider_placeholder_for),
            ("item", provider_item),
            ("activityType", provider_activity_type),
            ("dealloc", provider_dealloc),
        ],
    },
    ClassTemplate { name: "UIActivity", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UIDocumentInteractionController", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
];
