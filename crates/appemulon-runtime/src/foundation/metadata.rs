use crate::frameworks::DataFn;
use crate::objc::{self, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

fn query_did_start_gathering_notification(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "NSMetadataQueryDidStartGatheringNotification")
}

fn query_gathering_progress_notification(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "NSMetadataQueryGatheringProgressNotification")
}

fn query_did_finish_gathering_notification(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "NSMetadataQueryDidFinishGatheringNotification")
}

fn query_did_update_notification(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "NSMetadataQueryDidUpdateNotification")
}

fn query_ubiquitous_documents_scope(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "NSMetadataQueryUbiquitousDocumentsScope")
}

fn query_ubiquitous_data_scope(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "NSMetadataQueryUbiquitousDataScope")
}

fn item_f_s_name_key(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "kMDItemFSName")
}

fn item_display_name_key(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "kMDItemDisplayName")
}

fn item_u_r_l_key(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "kMDItemURL")
}

fn item_path_key(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "kMDItemPath")
}

fn item_f_s_size_key(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "kMDItemFSSize")
}

fn item_f_s_creation_date_key(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "kMDItemFSCreationDate")
}

fn item_f_s_content_change_date_key(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "kMDItemFSContentChangeDate")
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_NSMetadataQueryDidStartGatheringNotification", query_did_start_gathering_notification),
    ("_NSMetadataQueryGatheringProgressNotification", query_gathering_progress_notification),
    ("_NSMetadataQueryDidFinishGatheringNotification", query_did_finish_gathering_notification),
    ("_NSMetadataQueryDidUpdateNotification", query_did_update_notification),
    ("_NSMetadataQueryUbiquitousDocumentsScope", query_ubiquitous_documents_scope),
    ("_NSMetadataQueryUbiquitousDataScope", query_ubiquitous_data_scope),
    ("_NSMetadataItemFSNameKey", item_f_s_name_key),
    ("_NSMetadataItemDisplayNameKey", item_display_name_key),
    ("_NSMetadataItemURLKey", item_u_r_l_key),
    ("_NSMetadataItemPathKey", item_path_key),
    ("_NSMetadataItemFSSizeKey", item_f_s_size_key),
    ("_NSMetadataItemFSCreationDateKey", item_f_s_creation_date_key),
    ("_NSMetadataItemFSContentChangeDateKey", item_f_s_content_change_date_key),
];

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Query {
    predicate: Id,
    scopes: Id,
    sort: Id,
    delegate: Id,
    interval: f64,
    started: bool,
    gathering: bool,
    stopped: bool,
    disabled: u32,
}

fn query(m: &mut Machine, this: Id) -> &mut Query {
    if m.objc.host::<Query>(this).is_none() {
        m.objc.set_host(this, Query { interval: 1.0, ..Default::default() });
    }
    m.objc.host_mut::<Query>(this).expect("metadata query")
}

fn q_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    query(m, this);
    m.ret_u32(this);
}

macro_rules! q_object {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = query(m, this).$field;
            m.ret_u32(r);
        }

        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = if v == NIL { NIL } else { objc::msg(m, v, "copy", &[]) };
            let old = std::mem::replace(&mut query(m, this).$field, v);
            objc::release(m, old);
        }
    };
}

q_object!(q_predicate, q_set_predicate, predicate);
q_object!(q_scopes, q_set_scopes, scopes);
q_object!(q_sort, q_set_sort, sort);

fn q_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = query(m, this).delegate;
    m.ret_u32(r);
}

fn q_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    query(m, this).delegate = d;
}

fn q_interval(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = query(m, this).interval;
    m.ret_f64(r);
}

fn q_set_interval(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f64) = m.args();
    query(m, this).interval = v;
}

fn q_start(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let q = query(m, this);
    if q.started {
        m.ret_bool(false);
        return;
    }
    q.started = true;
    q.gathering = true;
    q.stopped = false;
    let s = objc::sel(m, "_appemulonGather");
    crate::foundation::runloop::schedule_perform_current(m, this, s, NIL, 0.0);
    m.ret_bool(true);
}

fn q_post(m: &mut Machine, this: Id, name: &str) {
    let center = objc::msg_class(m, "NSNotificationCenter", "defaultCenter", &[]);
    let n = crate::foundation::string::new_autoreleased(m, name);
    objc::msg(m, center, "postNotificationName:object:", &[n, this]);
}

fn q_tell(m: &mut Machine, this: Id, sel: &str) {
    let d = query(m, this).delegate;
    if d != NIL && objc::responds_to(m, d, sel) {
        objc::msg(m, d, sel, &[this]);
    }
}

fn q_gather(m: &mut Machine) {
    let (this, _sel, _arg): (Id, Sel, Id) = m.args();
    let q = query(m, this);
    if q.stopped || !q.gathering {
        return;
    }
    q_tell(m, this, "metadataQueryDidStartGathering:");
    q_post(m, this, "NSMetadataQueryDidStartGatheringNotification");
    query(m, this).gathering = false;
    q_tell(m, this, "metadataQueryDidFinishGathering:");
    q_post(m, this, "NSMetadataQueryDidFinishGatheringNotification");
}

fn q_stop(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let q = query(m, this);
    if q.started {
        q.stopped = true;
        q.gathering = false;
    }
}

fn q_flag(m: &mut Machine, f: fn(&Query) -> bool) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = f(query(m, this));
    m.ret_bool(r);
}

fn q_is_started(m: &mut Machine) {
    q_flag(m, |q| q.started)
}

fn q_is_gathering(m: &mut Machine) {
    q_flag(m, |q| q.gathering)
}

fn q_is_stopped(m: &mut Machine) {
    q_flag(m, |q| q.stopped)
}

fn q_disable(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    query(m, this).disabled += 1;
}

fn q_enable(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let q = query(m, this);
    q.disabled = q.disabled.saturating_sub(1);
}

fn q_result_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    query(m, this);
    m.ret_u32(0);
}

fn q_out_of_range(m: &mut Machine, index: u32, what: &str) -> ! {
    objc::raise_exception(m, "NSRangeException", &format!("*** -[NSMetadataQuery {what}]: index ({index}) beyond bounds (0)"))
}

fn q_result_at(m: &mut Machine) {
    let (_this, _sel, index): (Id, Sel, u32) = m.args();
    q_out_of_range(m, index, "resultAtIndex:")
}

fn q_value_at(m: &mut Machine) {
    let (_this, _sel, _attr, index): (Id, Sel, Id, u32) = m.args();
    q_out_of_range(m, index, "valueOfAttribute:forResultAtIndex:")
}

fn q_results(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = crate::foundation::array::new_array_autoreleased(m, &[]);
    m.ret_u32(r);
}

fn q_index_of(m: &mut Machine) {
    let (_this, _sel, _result): (Id, Sel, Id) = m.args();
    m.ret_u32(0x7fff_ffff);
}

fn q_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(q) = m.objc.host::<Query>(this) {
        let objs = [q.predicate, q.scopes, q.sort];
        crate::foundation::util::release_all(m, &objs);
    }
    objc::free_object(m, this);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Item {
    attributes: Id,
}

fn item_attributes(m: &mut Machine, this: Id) -> Id {
    if let Some(d) = m.objc.host::<Item>(this).map(|i| i.attributes).filter(|d| *d != NIL) {
        return d;
    }
    let d = crate::foundation::dictionary::new_dict(m, &[]);
    m.objc.set_host(this, Item { attributes: d });
    d
}

fn i_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    item_attributes(m, this);
    m.ret_u32(this);
}

fn i_value(m: &mut Machine) {
    let (this, _sel, attr): (Id, Sel, Id) = m.args();
    let d = item_attributes(m, this);
    let r = if attr == NIL { NIL } else { crate::foundation::dictionary::get(m, d, attr) };
    m.ret_u32(r);
}

fn i_values(m: &mut Machine) {
    let (this, _sel, attrs): (Id, Sel, Id) = m.args();
    let d = item_attributes(m, this);
    let keys = if attrs == NIL { Vec::new() } else { crate::foundation::array::items_of(m, attrs) };
    let mut pairs = Vec::new();
    for k in keys {
        let v = crate::foundation::dictionary::get(m, d, k);
        if v != NIL {
            pairs.push((k, v));
        }
    }
    let r = crate::foundation::dictionary::new_dict(m, &pairs);
    let r = objc::autorelease(m, r);
    m.ret_u32(r);
}

fn i_attributes(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = item_attributes(m, this);
    let r = objc::msg(m, d, "allKeys", &[]);
    m.ret_u32(r);
}

fn i_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<Item>(this).map(|i| i.attributes) {
        objc::release(m, d);
    }
    objc::free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSMetadataItem",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[
        ("init", i_init),
        ("valueForAttribute:", i_value),
        ("valuesForAttributes:", i_values),
        ("attributes", i_attributes),
        ("dealloc", i_dealloc),
    ],
}, ClassTemplate {
    name: "NSMetadataQuery",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[
        ("init", q_init),
        ("predicate", q_predicate),
        ("setPredicate:", q_set_predicate),
        ("searchScopes", q_scopes),
        ("setSearchScopes:", q_set_scopes),
        ("sortDescriptors", q_sort),
        ("setSortDescriptors:", q_set_sort),
        ("delegate", q_delegate),
        ("setDelegate:", q_set_delegate),
        ("notificationBatchingInterval", q_interval),
        ("setNotificationBatchingInterval:", q_set_interval),
        ("startQuery", q_start),
        ("stopQuery", q_stop),
        ("isStarted", q_is_started),
        ("isGathering", q_is_gathering),
        ("isStopped", q_is_stopped),
        ("disableUpdates", q_disable),
        ("enableUpdates", q_enable),
        ("resultCount", q_result_count),
        ("resultAtIndex:", q_result_at),
        ("valueOfAttribute:forResultAtIndex:", q_value_at),
        ("results", q_results),
        ("indexOfResult:", q_index_of),
        ("_appemulonGather", q_gather),
        ("dealloc", q_dealloc),
    ],
}];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn query_without_icloud_gathers_nothing() {
        let mut b = Bench::new();
        let q = b.class_msg("NSMetadataQuery", "new", &[]);
        assert_eq!(b.msg(q, "isStarted", &[]) & 0xff, 0);
        assert_eq!(b.msg(q, "startQuery", &[]) & 0xff, 1);
        assert_eq!(b.msg(q, "startQuery", &[]) & 0xff, 0);
        assert_eq!(b.msg(q, "isGathering", &[]) & 0xff, 1);
        b.msg(q, "_appemulonGather", &[0]);
        assert_eq!(b.msg(q, "isGathering", &[]) & 0xff, 0);
        assert_eq!(b.msg(q, "resultCount", &[]), 0);
        b.msg(q, "stopQuery", &[]);
        assert_eq!(b.msg(q, "isStopped", &[]) & 0xff, 1);
    }

    #[test]
    fn metadata_item_answers_from_its_attributes() {
        let mut b = Bench::new();
        let item = b.class_msg("NSMetadataItem", "new", &[]);
        let attrs = b.msg(item, "attributes", &[]);
        assert_eq!(b.msg(attrs, "count", &[]), 0);
        let key = b.string("kMDItemFSName");
        assert_eq!(b.msg(item, "valueForAttribute:", &[key]), 0);
        assert_eq!(b.msg(item, "valueForAttribute:", &[0]), 0);
        let wanted = crate::foundation::array::new_array(&mut b.m, &[key]);
        let found = b.msg(item, "valuesForAttributes:", &[wanted]);
        assert_eq!(b.msg(found, "count", &[]), 0);
        let name = b.string("save.dat");
        let d = super::item_attributes(&mut b.m, item);
        let filled = crate::foundation::dictionary::new_dict(&mut b.m, &[(key, name)]);
        b.m.objc.set_host(item, super::Item { attributes: filled });
        crate::objc::release(&mut b.m, d);
        assert_eq!(b.msg(item, "valueForAttribute:", &[key]), name);
        let found = b.msg(item, "valuesForAttributes:", &[wanted]);
        assert_eq!(b.msg(found, "objectForKey:", &[key]), name);
        let attrs = b.msg(item, "attributes", &[]);
        assert_eq!(b.msg(attrs, "count", &[]), 1);
        b.msg(item, "release", &[]);
    }
}
