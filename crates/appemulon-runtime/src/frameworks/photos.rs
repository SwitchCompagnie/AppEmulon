use super::photolibrary::{self as lib, Asset, Request, RequestKind};
use crate::foundation::array::{items_of, new_array_autoreleased};
use crate::foundation::number::{new_number_autoreleased, NumberData};
use crate::foundation::string::get_or_constant;
use crate::foundation::util::{release_all, retain_all};
use crate::frameworks::DataFn;
use crate::objc::{self, alloc_object, autorelease, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const AUTHORIZED: i32 = 3;
const MEDIA_IMAGE: i32 = 1;
const MEDIA_VIDEO: i32 = 2;
const SOURCE_USER_LIBRARY: u32 = 1;
const COLLECTION_SMART_ALBUM: i32 = 2;
const SUBTYPE_VIDEOS: i32 = 202;
const SUBTYPE_USER_LIBRARY: i32 = 209;
const SUBTYPE_ANY: i32 = 0x7fff_ffff;
const NOT_FOUND: u32 = 0x7fff_ffff;
const ENUMERATION_REVERSE: u32 = 2;
const CONTENT_MODE_FILL: i32 = 1;
const RESIZE_NONE: i32 = 0;
const RESIZE_EXACT: i32 = 2;
const SMART_ALBUMS: &[(i32, &str)] = &[(SUBTYPE_USER_LIBRARY, lib::CAMERA_ROLL), (SUBTYPE_VIDEOS, "Videos")];

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct PhAsset(Asset);

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
struct Collection {
    subtype: i32,
}

impl Collection {
    fn title(&self) -> &'static str {
        SMART_ALBUMS.iter().find(|(s, _)| *s == self.subtype).map(|(_, t)| *t).unwrap_or(lib::CAMERA_ROLL)
    }

    fn identifier(&self) -> String {
        format!("{}/L0/040", lib::uuid_for(self.title()))
    }

    fn holds(&self, a: &Asset) -> bool {
        self.subtype != SUBTYPE_VIDEOS || a.video
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
enum Query {
    Assets { media: i32, ids: Option<Vec<String>>, collection: Option<i32>, options: Id },
    Collections { kind: i32, subtype: i32, ids: Option<Vec<String>>, options: Id },
}

impl Query {
    fn options(&self) -> Id {
        match self {
            Query::Assets { options, .. } | Query::Collections { options, .. } => *options,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct FetchData {
    items: Vec<Id>,
    query: Query,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct FetchOptions {
    predicate: Id,
    sort: Id,
    limit: u32,
    hidden: bool,
    bursts: bool,
    sources: u32,
    incremental: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ChangeData {
    after: Vec<Asset>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct FetchChangeDetails {
    before: Id,
    after: Id,
    removed: Vec<u32>,
    inserted: Vec<u32>,
    changed: Vec<u32>,
    incremental: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ObjectChangeDetails {
    before: Id,
    after: Id,
    content_changed: bool,
    deleted: bool,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct VideoOptions {
    version: i32,
    delivery_mode: i32,
    network: bool,
}

fn media_type(a: &Asset) -> i32 {
    if a.video { MEDIA_VIDEO } else { MEDIA_IMAGE }
}

fn new_asset(m: &mut Machine, a: Asset) -> Id {
    let cls = objc::class_named(m, "PHAsset");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, PhAsset(a));
    o
}

fn new_collection(m: &mut Machine, c: Collection) -> Id {
    let cls = objc::class_named(m, "PHAssetCollection");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, c);
    o
}

fn snapshot(m: &Machine, o: Id) -> Option<Asset> {
    m.objc.host::<PhAsset>(o).map(|d| d.0.clone())
}

fn asset(m: &mut Machine, o: Id) -> Asset {
    match snapshot(m, o) {
        Some(a) => a,
        None => m.crash(&format!("PHAsset method sent to {o:#x}, which is not a PHAsset")),
    }
}

fn collection(m: &mut Machine, o: Id) -> Collection {
    match m.objc.host::<Collection>(o) {
        Some(c) => *c,
        None => m.crash(&format!("PHAssetCollection method sent to {o:#x}, which is not an asset collection")),
    }
}

fn object_id(m: &Machine, o: Id) -> Option<String> {
    if let Some(a) = m.objc.host::<PhAsset>(o) {
        return Some(a.0.local_identifier());
    }
    m.objc.host::<Collection>(o).map(|c| c.identifier())
}

fn fetch_options(m: &mut Machine, o: Id) -> &mut FetchOptions {
    if m.objc.host::<FetchOptions>(o).is_none() {
        m.objc.set_host(o, FetchOptions { predicate: NIL, sort: NIL, limit: 0, hidden: false, bursts: false, sources: 0, incremental: true });
    }
    m.objc.host_mut::<FetchOptions>(o).expect("fetch options")
}

fn apply_options(m: &mut Machine, items: Vec<Id>, options: Id) -> Vec<Id> {
    if options == NIL {
        return items;
    }
    let o = fetch_options(m, options).clone();
    let mut items = items;
    if o.predicate != NIL || o.sort != NIL {
        let mut a = new_array_autoreleased(m, &items);
        release_all(m, &items);
        if o.predicate != NIL {
            a = msg(m, a, "filteredArrayUsingPredicate:", &[o.predicate]);
        }
        if o.sort != NIL {
            a = msg(m, a, "sortedArrayUsingDescriptors:", &[o.sort]);
        }
        items = items_of(m, a);
        retain_all(m, &items);
    }
    if o.limit > 0 && items.len() > o.limit as usize {
        let extra = items.split_off(o.limit as usize);
        release_all(m, &extra);
    }
    items
}

fn run_query(m: &mut Machine, q: &Query, assets: &[Asset]) -> Vec<Id> {
    let mut items = Vec::new();
    match q {
        Query::Assets { media, ids, collection, options } => {
            let sources = if *options == NIL { 0 } else { fetch_options(m, *options).sources };
            if sources != 0 && sources & SOURCE_USER_LIBRARY == 0 {
                return items;
            }
            for a in assets {
                let wanted = (*media == 0 || media_type(a) == *media)
                    && ids.as_ref().is_none_or(|ids| ids.contains(&a.uuid))
                    && collection.is_none_or(|subtype| Collection { subtype }.holds(a));
                if wanted {
                    items.push(new_asset(m, a.clone()));
                }
            }
        }
        Query::Collections { kind, subtype, ids, .. } => {
            for (s, _) in SMART_ALBUMS {
                let c = Collection { subtype: *s };
                let wanted = *kind == COLLECTION_SMART_ALBUM && (*subtype == SUBTYPE_ANY || *subtype == *s) && ids.as_ref().is_none_or(|ids| ids.contains(&c.identifier()));
                if wanted {
                    items.push(new_collection(m, c));
                }
            }
        }
    }
    apply_options(m, items, q.options())
}

fn new_fetch_result(m: &mut Machine, items: Vec<Id>, query: Query) -> Id {
    objc::retain(m, query.options());
    let cls = objc::class_named(m, "PHFetchResult");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, FetchData { items, query });
    o
}

fn fetch(m: &mut Machine, query: Query) -> Id {
    let assets = lib::assets(m);
    let items = run_query(m, &query, &assets);
    let r = new_fetch_result(m, items, query.clone());
    objc::release(m, query.options());
    autorelease(m, r)
}

fn copied_options(m: &mut Machine, options: Id) -> Id {
    if options == NIL { NIL } else { msg(m, options, "copy", &[]) }
}

fn string_list(m: &mut Machine, list: Id) -> Vec<String> {
    if list == NIL {
        return Vec::new();
    }
    items_of(m, list).into_iter().map(|s| crate::foundation::string::to_rust(m, s)).collect()
}

fn fetch_assets_with_options(m: &mut Machine) {
    let (_cls, _sel, options): (Class, Sel, Id) = m.args();
    let options = copied_options(m, options);
    let r = fetch(m, Query::Assets { media: 0, ids: None, collection: None, options });
    m.ret_u32(r);
}

fn fetch_assets_with_media_type(m: &mut Machine) {
    let (_cls, _sel, media, options): (Class, Sel, i32, Id) = m.args();
    let options = copied_options(m, options);
    let r = fetch(m, Query::Assets { media: media.max(0), ids: None, collection: None, options });
    m.ret_u32(r);
}

fn fetch_assets_with_local_identifiers(m: &mut Machine) {
    let (_cls, _sel, ids, options): (Class, Sel, Id, Id) = m.args();
    let ids = string_list(m, ids).into_iter().map(|s| s.split('/').next().unwrap_or("").to_string()).collect();
    let options = copied_options(m, options);
    let r = fetch(m, Query::Assets { media: 0, ids: Some(ids), collection: None, options });
    m.ret_u32(r);
}

fn fetch_assets_with_al_asset_urls(m: &mut Machine) {
    let (_cls, _sel, urls, options): (Class, Sel, Id, Id) = m.args();
    let list = if urls == NIL { Vec::new() } else { items_of(m, urls) };
    let mut ids = Vec::new();
    for u in list {
        let s = msg(m, u, "absoluteString", &[]);
        let text = if s == NIL { String::new() } else { crate::foundation::string::to_rust(m, s) };
        ids.extend(lib::uuid_in_url(&text));
    }
    let options = copied_options(m, options);
    let r = fetch(m, Query::Assets { media: 0, ids: Some(ids), collection: None, options });
    m.ret_u32(r);
}

fn fetch_assets_in_collection(m: &mut Machine) {
    let (_cls, _sel, coll, options): (Class, Sel, Id, Id) = m.args();
    let c = collection(m, coll);
    let options = copied_options(m, options);
    let r = fetch(m, Query::Assets { media: 0, ids: None, collection: Some(c.subtype), options });
    m.ret_u32(r);
}

fn fetch_collections(m: &mut Machine) {
    let (_cls, _sel, kind, subtype, options): (Class, Sel, i32, i32, Id) = m.args();
    let options = copied_options(m, options);
    let r = fetch(m, Query::Collections { kind, subtype, ids: None, options });
    m.ret_u32(r);
}

fn fetch_collections_with_local_identifiers(m: &mut Machine) {
    let (_cls, _sel, ids, options): (Class, Sel, Id, Id) = m.args();
    let ids = string_list(m, ids);
    let options = copied_options(m, options);
    let r = fetch(m, Query::Collections { kind: COLLECTION_SMART_ALBUM, subtype: SUBTYPE_ANY, ids: Some(ids), options });
    m.ret_u32(r);
}

fn fetch_data(m: &mut Machine, o: Id) -> &mut FetchData {
    if m.objc.host::<FetchData>(o).is_none() {
        m.crash(&format!("PHFetchResult method sent to {o:#x}, which is not a fetch result"));
    }
    m.objc.host_mut::<FetchData>(o).expect("fetch result")
}

fn fetched(m: &mut Machine, o: Id) -> Vec<Id> {
    fetch_data(m, o).items.clone()
}

fn fetch_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let n = fetch_data(m, this).items.len();
    m.ret_u32(n as u32);
}

fn fetch_first(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = fetched(m, this).first().copied().unwrap_or(NIL);
    m.ret_u32(r);
}

fn fetch_last(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = fetched(m, this).last().copied().unwrap_or(NIL);
    m.ret_u32(r);
}

fn fetch_object_at(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let items = fetched(m, this);
    match items.get(i as usize) {
        Some(o) => m.ret_u32(*o),
        None => crate::objc::raise_exception(m, "NSRangeException", &format!("-[PHFetchResult objectAtIndex:]: index {i} beyond bounds [0 .. {}]", items.len() as i64 - 1)),
    }
}

fn index_of(m: &mut Machine, items: &[Id], o: Id) -> Option<usize> {
    let id = object_id(m, o)?;
    items.iter().position(|x| object_id(m, *x).as_deref() == Some(id.as_str()))
}

fn fetch_contains(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let items = fetched(m, this);
    let r = index_of(m, &items, o).is_some();
    m.ret_bool(r);
}

fn fetch_index_of(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let items = fetched(m, this);
    let r = index_of(m, &items, o).map(|i| i as u32).unwrap_or(NOT_FOUND);
    m.ret_u32(r);
}

fn fetch_count_of_media(m: &mut Machine) {
    let (this, _sel, media): (Id, Sel, i32) = m.args();
    let items = fetched(m, this);
    let n = items.iter().filter(|o| snapshot(m, **o).is_some_and(|a| media_type(&a) == media)).count();
    m.ret_u32(n as u32);
}

fn fetch_objects_at(m: &mut Machine) {
    let (this, _sel, indexes): (Id, Sel, Id) = m.args();
    let items = fetched(m, this);
    let wanted = if indexes == NIL { Default::default() } else { crate::foundation::util::indexes(m, indexes) };
    if wanted.iter().any(|i| *i as usize >= items.len()) {
        crate::objc::raise_exception(m, "NSRangeException", "-[PHFetchResult objectsAtIndexes:]: index beyond bounds");
    }
    let list: Vec<Id> = wanted.iter().map(|i| items[*i as usize]).collect();
    let r = new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn enumerate(m: &mut Machine, items: &[Id], order: Vec<u32>, block: GuestPtr) {
    let stop = m.heap.alloc(4);
    m.mem_mut().write_u32(stop, 0);
    let invoke = m.mem().read_u32(block + 12);
    for i in order {
        m.call_guest(invoke, &[block, items[i as usize], i, stop]);
        if m.mem().read_u8(stop) != 0 {
            break;
        }
    }
    m.heap.free(stop);
}

fn fetch_enumerate(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let items = fetched(m, this);
    let order = (0..items.len() as u32).collect();
    enumerate(m, &items, order, block);
}

fn fetch_enumerate_options(m: &mut Machine) {
    let (this, _sel, options, block): (Id, Sel, u32, GuestPtr) = m.args();
    let items = fetched(m, this);
    let mut order: Vec<u32> = (0..items.len() as u32).collect();
    if options & ENUMERATION_REVERSE != 0 {
        order.reverse();
    }
    enumerate(m, &items, order, block);
}

fn fetch_enumerate_at_indexes(m: &mut Machine) {
    let (this, _sel, indexes, options, block): (Id, Sel, Id, u32, GuestPtr) = m.args();
    let items = fetched(m, this);
    let mut order: Vec<u32> = if indexes == NIL { Vec::new() } else { crate::foundation::util::indexes(m, indexes).into_iter().filter(|i| (*i as usize) < items.len()).collect() };
    if options & ENUMERATION_REVERSE != 0 {
        order.reverse();
    }
    enumerate(m, &items, order, block);
}

fn fetch_fast_enumerate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = fetched(m, this);
    crate::foundation::array::fast_enumerate(m, this, &items, 0);
}

fn fetch_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, u32) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

fn fetch_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((items, options)) = m.objc.host::<FetchData>(this).map(|d| (d.items.clone(), d.query.options())) {
        release_all(m, &items);
        objc::release(m, options);
    }
    objc::free_object(m, this);
}

macro_rules! fetch_options_accessors {
    ($($get:ident, $set:ident, $field:ident, $ty:ty, $ret:ident;)*) => {
        $(
            fn $get(m: &mut Machine) {
                let (this, _sel): (Id, Sel) = m.args();
                let v = fetch_options(m, this).$field;
                m.$ret(v);
            }

            fn $set(m: &mut Machine) {
                let (this, _sel, v): (Id, Sel, $ty) = m.args();
                fetch_options(m, this).$field = v;
            }
        )*
    };
}

fetch_options_accessors! {
    options_limit, options_set_limit, limit, u32, ret_u32;
    options_hidden, options_set_hidden, hidden, bool, ret_bool;
    options_bursts, options_set_bursts, bursts, bool, ret_bool;
    options_sources, options_set_sources, sources, u32, ret_u32;
    options_incremental, options_set_incremental, incremental, bool, ret_bool;
}

fn options_predicate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = fetch_options(m, this).predicate;
    m.ret_u32(r);
}

fn options_set_predicate(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = copied_options(m, v);
    let old = std::mem::replace(&mut fetch_options(m, this).predicate, v);
    objc::release(m, old);
}

fn options_sort(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = fetch_options(m, this).sort;
    m.ret_u32(r);
}

fn options_set_sort(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = copied_options(m, v);
    let old = std::mem::replace(&mut fetch_options(m, this).sort, v);
    objc::release(m, old);
}

fn fetch_options_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, u32) = m.args();
    let d = fetch_options(m, this).clone();
    objc::retain(m, d.predicate);
    objc::retain(m, d.sort);
    let cls = objc::isa(m, this);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, d);
    m.ret_u32(o);
}

fn fetch_options_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<FetchOptions>(this).cloned() {
        objc::release(m, d.predicate);
        objc::release(m, d.sort);
    }
    objc::free_object(m, this);
}

fn asset_local_identifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = asset(m, this);
    let r = crate::foundation::string::new_autoreleased(m, &a.local_identifier());
    m.ret_u32(r);
}

fn asset_media_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = asset(m, this);
    m.ret_i32(media_type(&a));
}

fn asset_media_subtypes(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    asset(m, this);
    m.ret_u32(0);
}

fn asset_pixel_width(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = asset(m, this);
    m.ret_u32(a.upright_size().0);
}

fn asset_pixel_height(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = asset(m, this);
    m.ret_u32(a.upright_size().1);
}

fn asset_date(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = asset(m, this);
    let d = crate::foundation::date::new_date(m, a.date);
    let r = autorelease(m, d);
    m.ret_u32(r);
}

fn asset_duration(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = asset(m, this);
    m.ret_f64(a.duration);
}

fn asset_nil_property(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    asset(m, this);
    m.ret_u32(NIL);
}

fn asset_no(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    asset(m, this);
    m.ret_bool(false);
}

fn asset_source_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    asset(m, this);
    m.ret_u32(SOURCE_USER_LIBRARY);
}

fn object_is_equal(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let same = this == other || (other != NIL && objc::isa(m, this) == objc::isa(m, other) && object_id(m, this).is_some() && object_id(m, this) == object_id(m, other));
    m.ret_bool(same);
}

fn object_hash(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = object_id(m, this).map(|s| crate::foundation::string::hash_str(&s)).unwrap_or(this);
    m.ret_u32(r);
}

fn collection_local_identifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = collection(m, this);
    let r = crate::foundation::string::new_autoreleased(m, &c.identifier());
    m.ret_u32(r);
}

fn collection_title(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = collection(m, this);
    let r = get_or_constant(m, c.title());
    m.ret_u32(r);
}

fn collection_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    collection(m, this);
    m.ret_i32(COLLECTION_SMART_ALBUM);
}

fn collection_subtype(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = collection(m, this);
    m.ret_i32(c.subtype);
}

fn collection_estimated_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    collection(m, this);
    m.ret_u32(NOT_FOUND);
}

fn collection_nil_property(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    collection(m, this);
    m.ret_u32(NIL);
}

fn collection_can_contain_assets(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    collection(m, this);
    m.ret_bool(true);
}

pub fn library_changed(m: &mut Machine, _before: &[Asset], after: &[Asset]) {
    let observers = m.fw.photos.observers.clone();
    if observers.is_empty() {
        return;
    }
    let cls = objc::class_named(m, "PHChange");
    let change = alloc_object(m, cls);
    m.objc.set_host(change, ChangeData { after: after.to_vec() });
    for o in observers {
        crate::foundation::runloop::send_later(m, o, "photoLibraryDidChange:", &[change], &[change]);
    }
    objc::release(m, change);
}

fn change_after(m: &mut Machine, o: Id) -> Vec<Asset> {
    match m.objc.host::<ChangeData>(o) {
        Some(d) => d.after.clone(),
        None => m.crash(&format!("PHChange method sent to {o:#x}, which is not a change")),
    }
}

fn change_details_for_fetch_result(m: &mut Machine) {
    let (this, _sel, fr): (Id, Sel, Id) = m.args();
    let after = change_after(m, this);
    let Some((old_items, query)) = m.objc.host::<FetchData>(fr).map(|d| (d.items.clone(), d.query.clone())) else {
        m.ret_u32(NIL);
        return;
    };
    let new_items = run_query(m, &query, &after);
    let before_ids: Vec<String> = old_items.iter().map(|o| object_id(m, *o).unwrap_or_default()).collect();
    let after_ids: Vec<String> = new_items.iter().map(|o| object_id(m, *o).unwrap_or_default()).collect();
    let removed: Vec<u32> = (0..before_ids.len()).filter(|i| !after_ids.contains(&before_ids[*i])).map(|i| i as u32).collect();
    let inserted: Vec<u32> = (0..after_ids.len()).filter(|j| !before_ids.contains(&after_ids[*j])).map(|j| j as u32).collect();
    let mut changed = Vec::new();
    for (j, id) in after_ids.iter().enumerate() {
        if let Some(i) = before_ids.iter().position(|b| b == id) {
            if snapshot(m, old_items[i]) != snapshot(m, new_items[j]) {
                changed.push(j as u32);
            }
        }
    }
    let kept_before: Vec<&String> = before_ids.iter().filter(|b| after_ids.contains(b)).collect();
    let kept_after: Vec<&String> = after_ids.iter().filter(|a| before_ids.contains(a)).collect();
    let moved = kept_before != kept_after;
    if removed.is_empty() && inserted.is_empty() && changed.is_empty() && !moved {
        release_all(m, &new_items);
        m.ret_u32(NIL);
        return;
    }
    let wants = query.options() == NIL || fetch_options(m, query.options()).incremental;
    let after_fr = new_fetch_result(m, new_items, query);
    let before = objc::retain(m, fr);
    let cls = objc::class_named(m, "PHFetchResultChangeDetails");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, FetchChangeDetails { before, after: after_fr, removed, inserted, changed, incremental: wants && !moved });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn change_details_for_object(m: &mut Machine) {
    let (this, _sel, obj): (Id, Sel, Id) = m.args();
    let after = change_after(m, this);
    let Some(old) = snapshot(m, obj) else {
        m.ret_u32(NIL);
        return;
    };
    let now = after.into_iter().find(|a| a.uuid == old.uuid);
    let (new_obj, content_changed, deleted) = match now {
        None => (NIL, false, true),
        Some(n) if n != old => {
            let content = !n.same_content(&old);
            (new_asset(m, n), content, false)
        }
        Some(_) => {
            m.ret_u32(NIL);
            return;
        }
    };
    let before = objc::retain(m, obj);
    let cls = objc::class_named(m, "PHObjectChangeDetails");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, ObjectChangeDetails { before, after: new_obj, content_changed, deleted });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn details(m: &mut Machine, o: Id) -> &FetchChangeDetails {
    if m.objc.host::<FetchChangeDetails>(o).is_none() {
        m.crash(&format!("PHFetchResultChangeDetails method sent to {o:#x}, which is not change details"));
    }
    m.objc.host::<FetchChangeDetails>(o).expect("fetch result change details")
}

fn details_before(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = details(m, this).before;
    m.ret_u32(r);
}

fn details_after(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = details(m, this).after;
    m.ret_u32(r);
}

fn details_incremental(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = details(m, this).incremental;
    m.ret_bool(r);
}

fn details_has_moves(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    details(m, this);
    m.ret_bool(false);
}

fn details_enumerate_moves(m: &mut Machine) {
    let (this, _sel, _block): (Id, Sel, GuestPtr) = m.args();
    details(m, this);
}

#[derive(Clone, Copy)]
enum Part {
    Removed,
    Inserted,
    Changed,
}

fn details_part(m: &mut Machine, o: Id, part: Part) -> Option<(Vec<u32>, Vec<Id>)> {
    let d = details(m, o);
    if !d.incremental {
        return None;
    }
    let (list, source) = match part {
        Part::Removed => (d.removed.clone(), d.before),
        Part::Inserted => (d.inserted.clone(), d.after),
        Part::Changed => (d.changed.clone(), d.after),
    };
    Some((list, fetched(m, source)))
}

fn part_indexes(m: &mut Machine, this: Id, part: Part) {
    let r = match details_part(m, this, part) {
        Some((list, _)) => {
            let cls = objc::class_named(m, "NSIndexSet");
            let s = crate::foundation::indexset::new_index_set(m, cls, list.into_iter().collect());
            autorelease(m, s)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn part_objects(m: &mut Machine, this: Id, part: Part) {
    let r = match details_part(m, this, part) {
        Some((list, items)) => {
            let objs: Vec<Id> = list.iter().map(|i| items[*i as usize]).collect();
            new_array_autoreleased(m, &objs)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

macro_rules! parts {
    ($($indexes:ident, $objects:ident, $part:expr;)*) => {
        $(
            fn $indexes(m: &mut Machine) {
                let (this, _sel): (Id, Sel) = m.args();
                part_indexes(m, this, $part);
            }

            fn $objects(m: &mut Machine) {
                let (this, _sel): (Id, Sel) = m.args();
                part_objects(m, this, $part);
            }
        )*
    };
}

parts! {
    removed_indexes, removed_objects, Part::Removed;
    inserted_indexes, inserted_objects, Part::Inserted;
    changed_indexes, changed_objects, Part::Changed;
}

fn details_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((b, a)) = m.objc.host::<FetchChangeDetails>(this).map(|d| (d.before, d.after)) {
        objc::release(m, b);
        objc::release(m, a);
    }
    objc::free_object(m, this);
}

fn object_details(m: &mut Machine, o: Id) -> &ObjectChangeDetails {
    if m.objc.host::<ObjectChangeDetails>(o).is_none() {
        m.crash(&format!("PHObjectChangeDetails method sent to {o:#x}, which is not change details"));
    }
    m.objc.host::<ObjectChangeDetails>(o).expect("object change details")
}

fn object_before(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = object_details(m, this).before;
    m.ret_u32(r);
}

fn object_after(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = object_details(m, this).after;
    m.ret_u32(r);
}

fn object_content_changed(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = object_details(m, this).content_changed;
    m.ret_bool(r);
}

fn object_deleted(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = object_details(m, this).deleted;
    m.ret_bool(r);
}

fn object_details_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((b, a)) = m.objc.host::<ObjectChangeDetails>(this).map(|d| (d.before, d.after)) {
        objc::release(m, b);
        objc::release(m, a);
    }
    objc::free_object(m, this);
}

fn next_request(m: &mut Machine) -> i32 {
    m.fw.photos.next_request += 1;
    m.fw.photos.next_request
}

fn start_request(m: &mut Machine, asset: Id, handler: GuestPtr, kind: RequestKind, synchronous: bool) -> i32 {
    if snapshot(m, asset).is_none() {
        crate::objc::raise_exception(m, "NSInvalidArgumentException", "Photos request made without a valid PHAsset");
    }
    let id = next_request(m);
    if handler == 0 {
        return id;
    }
    let asset = objc::retain(m, asset);
    let handler = crate::libc::blocks::copy_block(m, handler);
    let r = Request { asset, handler, kind };
    if synchronous {
        deliver(m, id, r);
    } else {
        m.fw.photos.requests.insert(id, r);
        lib::deliver_later(m, id);
    }
    id
}

fn info_dict(m: &mut Machine, id: i32, error: Id) -> Id {
    let mut pairs = Vec::new();
    for (k, v) in [("PHImageResultIsInCloudKey", false), ("PHImageResultIsDegradedKey", false)] {
        let key = get_or_constant(m, k);
        let n = new_number_autoreleased(m, NumberData::Bool(v));
        pairs.push((key, n));
    }
    let key = get_or_constant(m, "PHImageResultRequestIDKey");
    let n = new_number_autoreleased(m, NumberData::Int(id as i64));
    pairs.push((key, n));
    if error != NIL {
        let key = get_or_constant(m, "PHImageErrorKey");
        pairs.push((key, error));
    }
    let d = crate::foundation::dictionary::new_dict(m, &pairs);
    autorelease(m, d)
}

fn read_error(m: &mut Machine, a: &Asset) -> Id {
    let missing = !lib::host_file(m, a).is_file();
    let (code, what) = if missing { (260, "The file doesn't exist.") } else { (256, "The file couldn't be read.") };
    crate::foundation::error::new_error(m, "NSCocoaErrorDomain", code, &format!("{}: {what}", a.name))
}

fn render(m: &mut Machine, a: &Asset, w: f32, h: f32, content_mode: i32, resize_mode: i32, crop: [f32; 4]) -> Option<Id> {
    let d = lib::upright_pixels(m, a)?;
    let (iw, ih) = (d.width as f64, d.height as f64);
    let (tw, th) = (w as f64, h as f64);
    let mut region = [0.0, 0.0, iw, ih];
    if resize_mode == RESIZE_EXACT && crop[2] > 0.0 && crop[3] > 0.0 {
        let x = (crop[0] as f64).clamp(0.0, 1.0) * iw;
        let y = (crop[1] as f64).clamp(0.0, 1.0) * ih;
        region = [x, y, ((crop[2] as f64) * iw).min(iw - x).max(1.0), ((crop[3] as f64) * ih).min(ih - y).max(1.0)];
    }
    let (rw, rh) = (region[2], region[3]);
    let out = if tw <= 0.0 || th <= 0.0 || resize_mode == RESIZE_NONE {
        (rw, rh)
    } else {
        let s = if content_mode == CONTENT_MODE_FILL { (tw / rw).max(th / rh) } else { (tw / rw).min(th / rh) }.min(1.0);
        if resize_mode == RESIZE_EXACT && content_mode == CONTENT_MODE_FILL {
            let (ow, oh) = ((rw * s).min(tw), (rh * s).min(th));
            let (sw, sh) = (ow / s, oh / s);
            region = [region[0] + (rw - sw) / 2.0, region[1] + (rh - sh) / 2.0, sw, sh];
            (ow, oh)
        } else {
            (rw * s, rh * s)
        }
    };
    let x = (region[0].round() as u32).min(d.width - 1);
    let y = (region[1].round() as u32).min(d.height - 1);
    let crop_px = [x, y, (region[2].round() as u32).clamp(1, d.width - x), (region[3].round() as u32).clamp(1, d.height - y)];
    let scaled = lib::resample(&d, crop_px, (out.0.round() as u32).max(1), (out.1.round() as u32).max(1));
    let cg = lib::new_cg(m, scaled);
    Some(objc::msg_class(m, "UIImage", "imageWithCGImage:", &[cg]))
}

pub fn deliver(m: &mut Machine, id: i32, r: Request) {
    let a = asset(m, r.asset);
    let invoke = m.mem().read_u32(r.handler + 12);
    match r.kind {
        RequestKind::Image { width, height, content_mode, resize_mode, crop } => {
            let img = render(m, &a, width, height, content_mode, resize_mode, crop);
            let err = if img.is_none() { read_error(m, &a) } else { NIL };
            let info = info_dict(m, id, err);
            m.call_guest(invoke, &[r.handler, img.unwrap_or(NIL), info]);
        }
        RequestKind::Data => {
            let bytes = if a.video { None } else { std::fs::read(lib::host_file(m, &a)).ok() };
            let err = if bytes.is_none() && !a.video { read_error(m, &a) } else { NIL };
            let info = info_dict(m, id, err);
            let (data, uti) = match bytes {
                Some(b) => (crate::foundation::data::new_data_autoreleased(m, &b), get_or_constant(m, a.uti())),
                None => (NIL, NIL),
            };
            m.call_guest(invoke, &[r.handler, data, uti, a.ui_orientation(), info]);
        }
        RequestKind::Video => {
            let info = info_dict(m, id, NIL);
            let av = if a.video {
                let url = crate::foundation::url::new_file_url(m, &a.guest_path());
                objc::msg_class(m, "AVURLAsset", "URLAssetWithURL:options:", &[url, NIL])
            } else {
                NIL
            };
            m.call_guest(invoke, &[r.handler, av, NIL, info]);
        }
    }
    crate::libc::blocks::release_block(m, r.handler);
    objc::release(m, r.asset);
}

fn request_image(m: &mut Machine) {
    let (_this, _sel, asset, w, h, content_mode, opts, handler): (Id, Sel, Id, f32, f32, i32, Id, GuestPtr) = m.args();
    let o = if opts == NIL { None } else { Some(*options(m, opts)) };
    let (resize_mode, crop, synchronous) = o.map(|o| (o.resize_mode, o.crop, o.synchronous)).unwrap_or((RESIZE_MODE_FAST, [0.0; 4], false));
    let kind = RequestKind::Image { width: w, height: h, content_mode, resize_mode, crop };
    let id = start_request(m, asset, handler, kind, synchronous);
    m.ret_i32(id);
}

fn request_image_data(m: &mut Machine) {
    let (_this, _sel, asset, opts, handler): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let synchronous = opts != NIL && options(m, opts).synchronous;
    let id = start_request(m, asset, handler, RequestKind::Data, synchronous);
    m.ret_i32(id);
}

fn request_video(m: &mut Machine) {
    let (_this, _sel, asset, _opts, handler): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let id = start_request(m, asset, handler, RequestKind::Video, false);
    m.ret_i32(id);
}

fn cancel_request(m: &mut Machine) {
    let (_this, _sel, id): (Id, Sel, i32) = m.args();
    lib::cancel(m, id);
}

fn video_options(m: &mut Machine, o: Id) -> &mut VideoOptions {
    if m.objc.host::<VideoOptions>(o).is_none() {
        m.objc.set_host(o, VideoOptions { version: 0, delivery_mode: 0, network: false });
    }
    m.objc.host_mut::<VideoOptions>(o).expect("video request options")
}

fn video_version(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = video_options(m, this).version;
    m.ret_i32(r);
}

fn video_set_version(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    video_options(m, this).version = v;
}

fn video_delivery_mode(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = video_options(m, this).delivery_mode;
    m.ret_i32(r);
}

fn video_set_delivery_mode(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    video_options(m, this).delivery_mode = v;
}

fn video_network(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = video_options(m, this).network;
    m.ret_bool(r);
}

fn video_set_network(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    video_options(m, this).network = v;
}

fn photo_library_shared(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.photos.library == NIL {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.photos.library = o;
    }
    let r = m.fw.photos.library;
    m.ret_u32(r);
}

fn photo_authorization_status(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    m.ret_i32(AUTHORIZED);
}

fn photo_request_authorization(m: &mut Machine) {
    let (_cls, _sel, handler): (Class, Sel, GuestPtr) = m.args();
    if handler != 0 {
        crate::foundation::ops::enqueue_block_call(m, NIL, handler, &[AUTHORIZED as u32], &[]);
    }
}

fn photo_register_observer(m: &mut Machine) {
    let (_this, _sel, o): (Id, Sel, Id) = m.args();
    lib::sync(m);
    if o != NIL && !m.fw.photos.observers.contains(&o) {
        m.fw.photos.observers.push(o);
    }
}

fn photo_unregister_observer(m: &mut Machine) {
    let (_this, _sel, o): (Id, Sel, Id) = m.args();
    m.fw.photos.observers.retain(|x| *x != o);
}

macro_rules! strings {
    ($($f:ident => $v:expr),* $(,)?) => {
        $(fn $f(m: &mut Machine) -> GuestPtr { super::coremedia::string_cell(m, $v) })*
    };
}

strings! {
    s_in_cloud => "PHImageResultIsInCloudKey",
    s_degraded => "PHImageResultIsDegradedKey",
    s_cancelled => "PHImageCancelledKey",
    s_error => "PHImageErrorKey",
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_PHImageResultIsInCloudKey", s_in_cloud),
    ("_PHImageResultIsDegradedKey", s_degraded),
    ("_PHImageCancelledKey", s_cancelled),
    ("_PHImageErrorKey", s_error),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "PHPhotoLibrary",
        superclass: Some("NSObject"),
        class_methods: &[
            ("sharedPhotoLibrary", photo_library_shared),
            ("authorizationStatus", photo_authorization_status),
            ("requestAuthorization:", photo_request_authorization),
        ],
        instance_methods: &[
            ("registerChangeObserver:", photo_register_observer),
            ("unregisterChangeObserver:", photo_unregister_observer),
        ],
    },
    ClassTemplate {
        name: "PHFetchOptions",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("predicate", options_predicate),
            ("setPredicate:", options_set_predicate),
            ("sortDescriptors", options_sort),
            ("setSortDescriptors:", options_set_sort),
            ("fetchLimit", options_limit),
            ("setFetchLimit:", options_set_limit),
            ("includeHiddenAssets", options_hidden),
            ("setIncludeHiddenAssets:", options_set_hidden),
            ("includeAllBurstAssets", options_bursts),
            ("setIncludeAllBurstAssets:", options_set_bursts),
            ("includeAssetSourceTypes", options_sources),
            ("setIncludeAssetSourceTypes:", options_set_sources),
            ("wantsIncrementalChangeDetails", options_incremental),
            ("setWantsIncrementalChangeDetails:", options_set_incremental),
            ("copyWithZone:", fetch_options_copy),
            ("dealloc", fetch_options_dealloc),
        ],
    },
    ClassTemplate {
        name: "PHFetchResult",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("count", fetch_count),
            ("firstObject", fetch_first),
            ("lastObject", fetch_last),
            ("objectAtIndex:", fetch_object_at),
            ("objectAtIndexedSubscript:", fetch_object_at),
            ("containsObject:", fetch_contains),
            ("indexOfObject:", fetch_index_of),
            ("countOfAssetsWithMediaType:", fetch_count_of_media),
            ("objectsAtIndexes:", fetch_objects_at),
            ("enumerateObjectsUsingBlock:", fetch_enumerate),
            ("enumerateObjectsWithOptions:usingBlock:", fetch_enumerate_options),
            ("enumerateObjectsAtIndexes:options:usingBlock:", fetch_enumerate_at_indexes),
            ("countByEnumeratingWithState:objects:count:", fetch_fast_enumerate),
            ("copyWithZone:", fetch_copy),
            ("dealloc", fetch_dealloc),
        ],
    },
    ClassTemplate {
        name: "PHObject",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("isEqual:", object_is_equal), ("hash", object_hash)],
    },
    ClassTemplate {
        name: "PHAsset",
        superclass: Some("PHObject"),
        class_methods: &[
            ("fetchAssetsWithOptions:", fetch_assets_with_options),
            ("fetchAssetsWithMediaType:options:", fetch_assets_with_media_type),
            ("fetchAssetsWithLocalIdentifiers:options:", fetch_assets_with_local_identifiers),
            ("fetchAssetsInAssetCollection:options:", fetch_assets_in_collection),
            ("fetchAssetsWithALAssetURLs:options:", fetch_assets_with_al_asset_urls),
        ],
        instance_methods: &[
            ("localIdentifier", asset_local_identifier),
            ("mediaType", asset_media_type),
            ("mediaSubtypes", asset_media_subtypes),
            ("pixelWidth", asset_pixel_width),
            ("pixelHeight", asset_pixel_height),
            ("creationDate", asset_date),
            ("modificationDate", asset_date),
            ("duration", asset_duration),
            ("location", asset_nil_property),
            ("burstIdentifier", asset_nil_property),
            ("isFavorite", asset_no),
            ("isHidden", asset_no),
            ("representsBurst", asset_no),
            ("sourceType", asset_source_type),
        ],
    },
    ClassTemplate { name: "PHCollection", superclass: Some("PHObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate {
        name: "PHAssetCollection",
        superclass: Some("PHCollection"),
        class_methods: &[
            ("fetchAssetCollectionsWithType:subtype:options:", fetch_collections),
            ("fetchAssetCollectionsWithLocalIdentifiers:options:", fetch_collections_with_local_identifiers),
        ],
        instance_methods: &[
            ("localIdentifier", collection_local_identifier),
            ("localizedTitle", collection_title),
            ("assetCollectionType", collection_type),
            ("assetCollectionSubtype", collection_subtype),
            ("estimatedAssetCount", collection_estimated_count),
            ("startDate", collection_nil_property),
            ("endDate", collection_nil_property),
            ("approximateLocation", collection_nil_property),
            ("canContainAssets", collection_can_contain_assets),
        ],
    },
    ClassTemplate {
        name: "PHChange",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("changeDetailsForFetchResult:", change_details_for_fetch_result), ("changeDetailsForObject:", change_details_for_object)],
    },
    ClassTemplate {
        name: "PHFetchResultChangeDetails",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("fetchResultBeforeChanges", details_before),
            ("fetchResultAfterChanges", details_after),
            ("hasIncrementalChanges", details_incremental),
            ("removedIndexes", removed_indexes),
            ("removedObjects", removed_objects),
            ("insertedIndexes", inserted_indexes),
            ("insertedObjects", inserted_objects),
            ("changedIndexes", changed_indexes),
            ("changedObjects", changed_objects),
            ("hasMoves", details_has_moves),
            ("enumerateMovesWithBlock:", details_enumerate_moves),
            ("dealloc", details_dealloc),
        ],
    },
    ClassTemplate {
        name: "PHObjectChangeDetails",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("objectBeforeChanges", object_before),
            ("objectAfterChanges", object_after),
            ("assetContentChanged", object_content_changed),
            ("objectWasDeleted", object_deleted),
            ("dealloc", object_details_dealloc),
        ],
    },
    ClassTemplate {
        name: "PHImageRequestOptions",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("version", options_version),
            ("setVersion:", options_set_version),
            ("deliveryMode", options_delivery_mode),
            ("setDeliveryMode:", options_set_delivery_mode),
            ("resizeMode", options_resize_mode),
            ("setResizeMode:", options_set_resize_mode),
            ("normalizedCropRect", options_crop),
            ("setNormalizedCropRect:", options_set_crop),
            ("isNetworkAccessAllowed", options_network),
            ("setNetworkAccessAllowed:", options_set_network),
            ("isSynchronous", options_synchronous),
            ("setSynchronous:", options_set_synchronous),
            ("progressHandler", options_progress),
            ("setProgressHandler:", options_set_progress),
            ("copyWithZone:", options_copy),
            ("dealloc", options_dealloc),
        ],
    },
    ClassTemplate {
        name: "PHVideoRequestOptions",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("version", video_version),
            ("setVersion:", video_set_version),
            ("deliveryMode", video_delivery_mode),
            ("setDeliveryMode:", video_set_delivery_mode),
            ("isNetworkAccessAllowed", video_network),
            ("setNetworkAccessAllowed:", video_set_network),
        ],
    },
    ClassTemplate {
        name: "PHImageManager",
        superclass: Some("NSObject"),
        class_methods: &[("defaultManager", image_manager_default)],
        instance_methods: &[
            ("requestImageForAsset:targetSize:contentMode:options:resultHandler:", request_image),
            ("requestImageDataForAsset:options:resultHandler:", request_image_data),
            ("requestAVAssetForVideo:options:resultHandler:", request_video),
            ("cancelImageRequest:", cancel_request),
        ],
    },
    ClassTemplate {
        name: "PHCachingImageManager",
        superclass: Some("PHImageManager"),
        class_methods: &[],
        instance_methods: &[
            ("allowsCachingHighQualityImages", caching_allows_high_quality),
            ("setAllowsCachingHighQualityImages:", caching_set_allows_high_quality),
            ("startCachingImagesForAssets:targetSize:contentMode:options:", caching_start),
            ("stopCachingImagesForAssets:targetSize:contentMode:options:", caching_stop),
            ("stopCachingImagesForAllAssets", caching_stop_all),
            ("dealloc", caching_dealloc),
        ],
    },
];

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct RequestOptions {
    version: i32,
    delivery_mode: i32,
    resize_mode: i32,
    crop: [f32; 4],
    network: bool,
    synchronous: bool,
    progress: GuestPtr,
}

const RESIZE_MODE_FAST: i32 = 1;

fn options(m: &mut Machine, o: Id) -> &mut RequestOptions {
    if m.objc.host::<RequestOptions>(o).is_none() {
        m.objc.set_host(o, RequestOptions { version: 0, delivery_mode: 0, resize_mode: RESIZE_MODE_FAST, crop: [0.0; 4], network: false, synchronous: false, progress: 0 });
    }
    m.objc.host_mut::<RequestOptions>(o).expect("image request options")
}

fn options_version(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = options(m, this).version;
    m.ret_i32(r);
}

fn options_set_version(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    options(m, this).version = v;
}

fn options_delivery_mode(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = options(m, this).delivery_mode;
    m.ret_i32(r);
}

fn options_set_delivery_mode(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    options(m, this).delivery_mode = v;
}

fn options_resize_mode(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = options(m, this).resize_mode;
    m.ret_i32(r);
}

fn options_set_resize_mode(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    options(m, this).resize_mode = v;
}

fn options_crop(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let c = options(m, this).crop;
    for (i, v) in c.iter().enumerate() {
        m.mem_mut().write_u32(dest + i as u32 * 4, v.to_bits());
    }
}

fn options_set_crop(m: &mut Machine) {
    let (this, _sel, x, y, w, h): (Id, Sel, f32, f32, f32, f32) = m.args();
    options(m, this).crop = [x, y, w, h];
}

fn options_network(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = options(m, this).network;
    m.ret_bool(r);
}

fn options_set_network(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    options(m, this).network = v;
}

fn options_synchronous(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = options(m, this).synchronous;
    m.ret_bool(r);
}

fn options_set_synchronous(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    options(m, this).synchronous = v;
}

fn options_progress(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = options(m, this).progress;
    m.ret_u32(r);
}

fn options_set_progress(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let b = if block == 0 { 0 } else { crate::libc::blocks::copy_block(m, block) };
    let old = std::mem::replace(&mut options(m, this).progress, b);
    if old != 0 {
        crate::libc::blocks::release_block(m, old);
    }
}

fn options_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, u32) = m.args();
    let mut d = *options(m, this);
    if d.progress != 0 {
        d.progress = crate::libc::blocks::copy_block(m, d.progress);
    }
    let cls = crate::objc::class_named(m, "PHImageRequestOptions");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, d);
    m.ret_u32(o);
}

fn options_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(b) = m.objc.host::<RequestOptions>(this).map(|d| d.progress).filter(|b| *b != 0) {
        crate::libc::blocks::release_block(m, b);
    }
    crate::objc::free_object(m, this);
}

fn image_manager_default(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    if m.fw.photos.image_manager == NIL {
        let cls = crate::objc::class_named(m, "PHImageManager");
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.photos.image_manager = o;
    }
    let r = m.fw.photos.image_manager;
    m.ret_u32(r);
}

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
struct CacheKey {
    asset: Id,
    width: u32,
    height: u32,
    content_mode: i32,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ImageCache {
    high_quality: bool,
    keys: Vec<CacheKey>,
}

fn image_cache(m: &mut Machine, o: Id) -> &mut ImageCache {
    if m.objc.host::<ImageCache>(o).is_none() {
        m.objc.set_host(o, ImageCache { high_quality: true, keys: Vec::new() });
    }
    m.objc.host_mut::<ImageCache>(o).expect("caching image manager")
}

fn caching_allows_high_quality(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = image_cache(m, this).high_quality;
    m.ret_bool(r);
}

fn caching_set_allows_high_quality(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    image_cache(m, this).high_quality = v;
}

fn cache_keys(m: &mut Machine, assets: Id, w: f32, h: f32, content_mode: i32) -> Vec<CacheKey> {
    let items = if assets == NIL { Vec::new() } else { crate::foundation::array::items_of(m, assets) };
    let (width, height) = (w.max(0.0).round() as u32, h.max(0.0).round() as u32);
    items.into_iter().map(|asset| CacheKey { asset, width, height, content_mode }).collect()
}

fn caching_start(m: &mut Machine) {
    let (this, _sel, assets, w, h, content_mode, _options): (Id, Sel, Id, f32, f32, i32, Id) = m.args();
    let keys = cache_keys(m, assets, w, h, content_mode);
    for k in keys {
        if image_cache(m, this).keys.contains(&k) {
            continue;
        }
        crate::objc::retain(m, k.asset);
        image_cache(m, this).keys.push(k);
    }
}

fn caching_stop(m: &mut Machine) {
    let (this, _sel, assets, w, h, content_mode, _options): (Id, Sel, Id, f32, f32, i32, Id) = m.args();
    let keys = cache_keys(m, assets, w, h, content_mode);
    let cache = image_cache(m, this);
    let removed: Vec<Id> = cache.keys.iter().filter(|k| keys.contains(k)).map(|k| k.asset).collect();
    cache.keys.retain(|k| !keys.contains(k));
    crate::foundation::util::release_all(m, &removed);
}

fn caching_stop_all(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let removed: Vec<Id> = image_cache(m, this).keys.drain(..).map(|k| k.asset).collect();
    crate::foundation::util::release_all(m, &removed);
}

fn caching_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(removed) = m.objc.host::<ImageCache>(this).map(|c| c.keys.iter().map(|k| k.asset).collect::<Vec<Id>>()) {
        crate::foundation::util::release_all(m, &removed);
    }
    crate::objc::free_object(m, this);
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::frameworks::photolibrary::tests::{jpeg, png};
    use crate::testbench::Bench;
    use std::cell::RefCell;

    thread_local! {
        static CALLS: RefCell<Vec<[u32; 4]>> = const { RefCell::new(Vec::new()) };
    }

    fn record(m: &mut Machine) {
        let (_block, a, b, c, d): (u32, u32, u32, u32, u32) = m.args();
        CALLS.with(|v| v.borrow_mut().push([a, b, c, d]));
    }

    fn block(b: &mut Bench) -> GuestPtr {
        let invoke = crate::dyld::host_fn_trampoline(&mut b.m, "<test photos block>", record);
        let desc = b.alloc(8);
        b.write(desc, &[0, 0, 0, 0, 20, 0, 0, 0]);
        let blk = b.alloc(20);
        let words = [0u32, 1 << 28, 0, invoke, desc];
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        b.write(blk, &bytes);
        blk
    }

    fn calls() -> Vec<[u32; 4]> {
        CALLS.with(|v| std::mem::take(&mut *v.borrow_mut()))
    }

    fn drain(b: &mut Bench) {
        for _ in 0..4 {
            crate::foundation::runloop::run_due(&mut b.m);
        }
    }

    fn library_dir(b: &Bench) -> std::path::PathBuf {
        let d = lib::photos_dir(&b.m);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn cg_size(b: &Bench, img: Id) -> (u32, u32) {
        let cg = b.m.objc.host::<crate::uikit::image::UIImageData>(img).map(|d| d.cg).unwrap_or(img);
        let i = crate::frameworks::cg::image_of(&b.m, cg).expect("image pixels");
        (i.width, i.height)
    }

    fn al_group(b: &mut Bench, blk: GuestPtr) -> Id {
        let l = b.class_msg("ALAssetsLibrary", "new", &[]);
        b.msg(l, "enumerateGroupsWithTypes:usingBlock:failureBlock:", &[0xffff_ffff, blk, 0]);
        drain(b);
        let got = calls();
        assert_eq!(got.len(), 2);
        assert_eq!(got[1][0], NIL);
        got[0][0]
    }

    #[test]
    fn empty_library_has_an_empty_camera_roll() {
        let mut b = Bench::new();
        calls();
        assert_eq!(b.class_msg("PHPhotoLibrary", "authorizationStatus", &[]), 3);
        assert_eq!(b.class_msg("ALAssetsLibrary", "authorizationStatus", &[]), 3);
        let r = b.class_msg("PHAsset", "fetchAssetsWithOptions:", &[NIL]);
        assert_eq!(b.msg(r, "count", &[]), 0);
        let c = b.class_msg("PHAssetCollection", "fetchAssetCollectionsWithType:subtype:options:", &[2, 209, NIL]);
        assert_eq!(b.msg(c, "count", &[]), 1);
        let roll = b.msg(c, "firstObject", &[]);
        let title = b.msg(roll, "localizedTitle", &[]);
        assert_eq!(b.string_of(title).as_deref(), Some("Camera Roll"));
        let blk = block(&mut b);
        let g = al_group(&mut b, blk);
        assert_ne!(g, NIL);
        assert_eq!(b.msg(g, "numberOfAssets", &[]), 0);
        assert_eq!(b.msg(g, "posterImage", &[]), NIL);
        b.msg(g, "enumerateAssetsUsingBlock:", &[blk]);
        let got = calls();
        assert_eq!(got.len(), 1);
        assert_eq!((got[0][0], got[0][1]), (NIL, NOT_FOUND));
    }

    #[test]
    fn host_folder_files_become_assets() {
        let mut b = Bench::new();
        calls();
        let dir = library_dir(&b);
        let shot = png(6, 4);
        std::fs::write(dir.join("a.png"), &shot).unwrap();
        std::fs::write(dir.join("b.jpg"), jpeg(16, 8, 6)).unwrap();
        std::fs::write(dir.join("notes.txt"), b"not a photo").unwrap();
        let r = b.class_msg("PHAsset", "fetchAssetsWithMediaType:options:", &[1, NIL]);
        assert_eq!(b.msg(r, "count", &[]), 2);
        let v = b.class_msg("PHAsset", "fetchAssetsWithMediaType:options:", &[2, NIL]);
        assert_eq!(b.msg(v, "count", &[]), 0);
        let mut rotated = NIL;
        for i in 0..2 {
            let a = b.msg(r, "objectAtIndex:", &[i]);
            if b.msg(a, "pixelWidth", &[]) == 8 {
                rotated = a;
            }
        }
        assert_ne!(rotated, NIL);
        assert_eq!(b.msg(rotated, "pixelHeight", &[]), 16);
        assert_eq!(b.msg(rotated, "mediaType", &[]), 1);
        let ident = b.msg(rotated, "localIdentifier", &[]);
        let ids = b.class_msg("NSArray", "arrayWithObject:", &[ident]);
        let again = b.class_msg("PHAsset", "fetchAssetsWithLocalIdentifiers:options:", &[ids, NIL]);
        assert_eq!(b.msg(again, "count", &[]), 1);
        let same = b.msg(again, "firstObject", &[]);
        assert_eq!(b.msg(same, "isEqual:", &[rotated]) & 0xff, 1);
        assert_eq!(b.msg(r, "indexOfObject:", &[same]), b.msg(r, "indexOfObject:", &[rotated]));

        let opts = b.class_msg("PHImageRequestOptions", "new", &[]);
        b.msg(opts, "setSynchronous:", &[1]);
        b.msg(opts, "setResizeMode:", &[2]);
        let blk = block(&mut b);
        let mgr = b.class_msg("PHImageManager", "defaultManager", &[]);
        b.msg(mgr, "requestImageForAsset:targetSize:contentMode:options:resultHandler:", &[rotated, 4f32.to_bits(), 4f32.to_bits(), 1, opts, blk]);
        let got = calls();
        assert_eq!(got.len(), 1);
        assert_eq!(cg_size(&b, got[0][0]), (4, 4));
        let degraded = b.string("PHImageResultIsDegradedKey");
        let v = b.msg(got[0][1], "objectForKey:", &[degraded]);
        assert_eq!(b.msg(v, "boolValue", &[]) & 0xff, 0);
        b.msg(mgr, "requestImageForAsset:targetSize:contentMode:options:resultHandler:", &[rotated, 4f32.to_bits(), 4f32.to_bits(), 0, opts, blk]);
        assert_eq!(cg_size(&b, calls()[0][0]), (2, 4));
        b.msg(mgr, "requestImageForAsset:targetSize:contentMode:options:resultHandler:", &[rotated, (-1f32).to_bits(), (-1f32).to_bits(), 0, NIL, blk]);
        assert!(calls().is_empty());
        drain(&mut b);
        assert_eq!(cg_size(&b, calls()[0][0]), (8, 16));
        let pending = b.msg(mgr, "requestImageForAsset:targetSize:contentMode:options:resultHandler:", &[rotated, 4f32.to_bits(), 4f32.to_bits(), 0, NIL, blk]);
        b.msg(mgr, "cancelImageRequest:", &[pending]);
        drain(&mut b);
        assert!(calls().is_empty());

        let first = b.msg(r, "firstObject", &[]);
        let first_png = b.msg(first, "pixelWidth", &[]) == 6;
        let png_asset = if first_png { first } else { b.msg(r, "lastObject", &[]) };
        b.msg(mgr, "requestImageDataForAsset:options:resultHandler:", &[png_asset, opts, blk]);
        let got = calls();
        assert_eq!(b.data_bytes(got[0][0]), Some(shot.clone()));
        assert_eq!(b.string_of(got[0][1]).as_deref(), Some("public.png"));

        let g = al_group(&mut b, blk);
        assert_eq!(b.msg(g, "numberOfAssets", &[]), 2);
        let videos = b.class_msg("ALAssetsFilter", "allVideos", &[]);
        b.msg(g, "setAssetsFilter:", &[videos]);
        assert_eq!(b.msg(g, "numberOfAssets", &[]), 0);
        let photos = b.class_msg("ALAssetsFilter", "allPhotos", &[]);
        b.msg(g, "setAssetsFilter:", &[photos]);
        assert_ne!(b.msg(g, "posterImage", &[]), NIL);
        b.msg(g, "enumerateAssetsWithOptions:usingBlock:", &[2, blk]);
        let got = calls();
        assert_eq!(got.len(), 3);
        assert_eq!((got[0][1], got[1][1], got[2][0], got[2][1]), (1, 0, NIL, NOT_FOUND));
        let jpg = if first_png { got[0][0] } else { got[1][0] };
        assert_eq!({ let i = b.msg(jpg, "thumbnail", &[]); cg_size(&b, i) }, (8, 8));
        let rep = b.msg(jpg, "defaultRepresentation", &[]);
        assert_eq!(b.msg(rep, "orientation", &[]), 3);
        let size = b.msg(rep, "size", &[]);
        let file = std::fs::read(dir.join("b.jpg")).unwrap();
        assert_eq!(size as usize, file.len());
        let buf = b.alloc(16);
        let n = b.msg(rep, "getBytes:fromOffset:length:error:", &[buf, 2, 0, 16, 0]);
        assert_eq!(n, 16);
        assert_eq!(b.read(buf, 16), file[2..18].to_vec());
        assert_eq!({ let i = b.msg(rep, "fullResolutionImage", &[]); cg_size(&b, i) }, (16, 8));
        assert_eq!({ let i = b.msg(rep, "fullScreenImage", &[]); cg_size(&b, i) }, (8, 16));
        let uti = b.msg(rep, "UTI", &[]);
        assert_eq!(b.string_of(uti).as_deref(), Some("public.jpeg"));
        let key = b.string("ALAssetPropertyAssetURL");
        let url = b.msg(jpg, "valueForProperty:", &[key]);
        let l = b.class_msg("ALAssetsLibrary", "new", &[]);
        b.msg(l, "assetForURL:resultBlock:failureBlock:", &[url, blk, 0]);
        drain(&mut b);
        let found = calls()[0][0];
        let found_rep = b.msg(found, "defaultRepresentation", &[]);
        let name = b.msg(found_rep, "filename", &[]);
        assert_eq!(b.string_of(name).as_deref(), Some("b.jpg"));
        let urls = b.class_msg("NSArray", "arrayWithObject:", &[url]);
        let via_url = b.class_msg("PHAsset", "fetchAssetsWithALAssetURLs:options:", &[urls, NIL]);
        assert_eq!(b.msg(via_url, "count", &[]), 1);
    }

    #[test]
    fn folder_changes_reach_change_details() {
        let mut b = Bench::new();
        let dir = library_dir(&b);
        std::fs::write(dir.join("a.png"), png(2, 2)).unwrap();
        std::fs::write(dir.join("c.png"), png(3, 3)).unwrap();
        let r = b.class_msg("PHAsset", "fetchAssetsWithOptions:", &[NIL]);
        assert_eq!(b.msg(r, "count", &[]), 2);
        let kept = b.msg(r, "objectAtIndex:", &[0]);
        let gone = b.msg(r, "objectAtIndex:", &[1]);
        let gone_is_c = b.msg(gone, "pixelWidth", &[]) == 3;
        let (kept, gone) = if gone_is_c { (kept, gone) } else { (gone, kept) };
        std::fs::remove_file(dir.join("c.png")).unwrap();
        std::fs::write(dir.join("d.png"), png(4, 4)).unwrap();
        std::fs::write(dir.join("a.png"), png(5, 5)).unwrap();
        let after = lib::assets(&mut b.m);
        let cls = objc::class_named(&b.m, "PHChange");
        let change = alloc_object(&mut b.m, cls);
        b.m.objc.set_host(change, ChangeData { after });
        let d = b.msg(change, "changeDetailsForFetchResult:", &[r]);
        assert_ne!(d, NIL);
        let next = b.msg(d, "fetchResultAfterChanges", &[]);
        assert_eq!(b.msg(next, "count", &[]), 2);
        assert_eq!(b.msg(d, "fetchResultBeforeChanges", &[]), r);
        let removed = b.msg(d, "removedObjects", &[]);
        assert_eq!(b.msg(removed, "count", &[]), 1);
        let inserted = b.msg(d, "insertedIndexes", &[]);
        assert_eq!(b.msg(inserted, "count", &[]), 1);
        let gone_details = b.msg(change, "changeDetailsForObject:", &[gone]);
        assert_eq!(b.msg(gone_details, "objectWasDeleted", &[]) & 0xff, 1);
        assert_eq!(b.msg(gone_details, "objectAfterChanges", &[]), NIL);
        let kept_details = b.msg(change, "changeDetailsForObject:", &[kept]);
        assert_eq!(b.msg(kept_details, "assetContentChanged", &[]) & 0xff, 1);
        let now = b.msg(kept_details, "objectAfterChanges", &[]);
        assert_eq!(b.msg(now, "pixelWidth", &[]), 5);
        let fresh = b.class_msg("PHAsset", "fetchAssetsWithOptions:", &[NIL]);
        assert_eq!(b.msg(change, "changeDetailsForFetchResult:", &[fresh]), NIL);
    }

    #[test]
    fn written_images_land_in_the_library() {
        let mut b = Bench::new();
        calls();
        let d = crate::uikit::png::Decoded { width: 3, height: 2, rgba: vec![200; 24], has_alpha: false, gray: false };
        let cg = crate::frameworks::cg::new_image(&mut b.m, d);
        let l = b.class_msg("ALAssetsLibrary", "new", &[]);
        let blk = block(&mut b);
        b.msg(l, "writeImageToSavedPhotosAlbum:orientation:completionBlock:", &[cg, 3, blk]);
        drain(&mut b);
        let got = calls();
        assert_eq!(got[0][1], NIL);
        let url = b.m.objc.host::<crate::foundation::url::UrlData>(got[0][0]).map(|u| u.s.clone()).unwrap();
        assert!(url.starts_with("assets-library://asset/asset.JPG?id="));
        let assets = lib::assets(&mut b.m);
        assert_eq!(assets.len(), 1);
        assert_eq!((assets[0].name.as_str(), assets[0].orientation, assets[0].upright_size()), ("IMG_0001.JPG", 6, (2, 3)));
    }

    #[test]
    fn image_request_options_keep_their_settings_through_copies() {
        let mut b = Bench::new();
        let o = b.class_msg("PHImageRequestOptions", "new", &[]);
        assert_eq!(b.msg(o, "resizeMode", &[]) as i32, RESIZE_MODE_FAST);
        assert_eq!(b.msg(o, "deliveryMode", &[]), 0);
        assert_eq!(b.msg(o, "isSynchronous", &[]) & 0xff, 0);
        b.msg(o, "setDeliveryMode:", &[1]);
        b.msg(o, "setSynchronous:", &[1]);
        b.msg(o, "setNetworkAccessAllowed:", &[1]);
        b.msg(o, "setResizeMode:", &[2]);
        let c = b.msg(o, "copy", &[]);
        assert_ne!(c, o);
        assert_eq!(b.msg(c, "deliveryMode", &[]), 1);
        assert_eq!(b.msg(c, "resizeMode", &[]), 2);
        assert_eq!(b.msg(c, "isSynchronous", &[]) & 0xff, 1);
        assert_eq!(b.msg(c, "isNetworkAccessAllowed", &[]) & 0xff, 1);
    }

    #[test]
    fn caching_image_manager_tracks_cached_requests() {
        let mut b = Bench::new();
        let d = b.class_msg("PHImageManager", "defaultManager", &[]);
        assert_eq!(b.class_msg("PHImageManager", "defaultManager", &[]), d);
        let cm = b.class_msg("PHCachingImageManager", "new", &[]);
        assert_eq!(b.msg(cm, "allowsCachingHighQualityImages", &[]) & 0xff, 1);
        let asset = b.class_msg("NSObject", "new", &[]);
        let list = b.class_msg("NSArray", "arrayWithObject:", &[asset]);
        let args = [list, 100f32.to_bits(), 50f32.to_bits(), 0, NIL];
        b.msg(cm, "startCachingImagesForAssets:targetSize:contentMode:options:", &args);
        b.msg(cm, "startCachingImagesForAssets:targetSize:contentMode:options:", &args);
        assert_eq!(b.m.objc.host::<ImageCache>(cm).unwrap().keys.len(), 1);
        b.msg(cm, "stopCachingImagesForAssets:targetSize:contentMode:options:", &args);
        assert!(b.m.objc.host::<ImageCache>(cm).unwrap().keys.is_empty());
        b.msg(cm, "startCachingImagesForAssets:targetSize:contentMode:options:", &args);
        b.msg(cm, "stopCachingImagesForAllAssets", &[]);
        assert!(b.m.objc.host::<ImageCache>(cm).unwrap().keys.is_empty());
    }
}
