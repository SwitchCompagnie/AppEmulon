use super::photolibrary::{self as lib, Asset};
use crate::foundation::number::{new_number_autoreleased, NumberData};
use crate::foundation::runloop::{call_block_later, call_block_later_raw};
use crate::foundation::string::{get_or_constant, to_rust};
use crate::frameworks::DataFn;
use crate::objc::{self, alloc_object, autorelease, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const AUTHORIZED: i32 = 3;
const GROUP_SAVED_PHOTOS: u32 = 1 << 4;
const NOT_FOUND: u32 = 0x7fff_ffff;
const ENUMERATION_REVERSE: u32 = 2;
const THUMBNAIL_SIDE: u32 = 150;
const ASPECT_THUMBNAIL_SIDE: u32 = 160;
const FILTER_PHOTOS: usize = 0;
const FILTER_VIDEOS: usize = 1;
const FILTER_ALL: usize = 2;
const WRITE_FAILED: i32 = -3300;
const WRITE_INVALID_DATA: i32 = -3302;
const WRITE_INCOMPATIBLE_DATA: i32 = -3303;
const DATA_UNAVAILABLE: i32 = -3310;

#[derive(serde::Serialize, serde::Deserialize)]
struct GroupData {
    filter: usize,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct AssetData(Asset);

#[derive(serde::Serialize, serde::Deserialize)]
struct RepresentationData(Asset);

fn error(m: &mut Machine, code: i32, desc: &str) -> Id {
    crate::foundation::error::new_error(m, "ALAssetsLibraryErrorDomain", code, desc)
}

fn authorization_status(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    m.ret_i32(AUTHORIZED);
}

fn filter(m: &mut Machine, cls: Class, kind: usize) -> Id {
    if m.fw.photos.filters[kind] == NIL {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.photos.filters[kind] = o;
    }
    m.fw.photos.filters[kind]
}

fn all_photos(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = filter(m, cls, FILTER_PHOTOS);
    m.ret_u32(r);
}

fn all_videos(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = filter(m, cls, FILTER_VIDEOS);
    m.ret_u32(r);
}

fn all_assets(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = filter(m, cls, FILTER_ALL);
    m.ret_u32(r);
}

fn passes(filter: usize, a: &Asset) -> bool {
    match filter {
        FILTER_PHOTOS => !a.video,
        FILTER_VIDEOS => a.video,
        _ => true,
    }
}

fn group_url() -> String {
    format!("assets-library://group/?id={}", lib::group_uuid())
}

fn new_group(m: &mut Machine) -> Id {
    let cls = objc::class_named(m, "ALAssetsGroup");
    let g = alloc_object(m, cls);
    m.objc.set_host(g, GroupData { filter: FILTER_ALL });
    autorelease(m, g)
}

fn new_asset(m: &mut Machine, a: Asset) -> Id {
    let cls = objc::class_named(m, "ALAsset");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, AssetData(a));
    autorelease(m, o)
}

fn library_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.fw.photos.assets_library_used = true;
    lib::sync(m);
    m.ret_u32(this);
}

fn enumerate_groups(m: &mut Machine) {
    let (_this, _sel, types, block, _failure): (Id, Sel, u32, GuestPtr, GuestPtr) = m.args();
    m.fw.photos.assets_library_used = true;
    lib::sync(m);
    let stop = lib::stop_cell(m);
    if types & GROUP_SAVED_PHOTOS != 0 {
        let g = new_group(m);
        call_block_later_raw(m, block, &[g, stop], &[g]);
    }
    call_block_later_raw(m, block, &[NIL, stop], &[]);
}

fn url_text(m: &mut Machine, url: Id) -> String {
    if url == NIL {
        return String::new();
    }
    let s = msg(m, url, "absoluteString", &[]);
    if s == NIL { String::new() } else { to_rust(m, s) }
}

fn asset_for_url(m: &mut Machine) {
    let (_this, _sel, url, result, _failure): (Id, Sel, Id, GuestPtr, GuestPtr) = m.args();
    m.fw.photos.assets_library_used = true;
    let text = url_text(m, url);
    let found = lib::uuid_in_url(&text).filter(|_| text.starts_with("assets-library://asset/")).and_then(|id| lib::find(m, &id));
    let o = match found {
        Some(a) => new_asset(m, a),
        None => NIL,
    };
    call_block_later(m, result, &[o]);
}

fn group_for_url(m: &mut Machine) {
    let (_this, _sel, url, result, _failure): (Id, Sel, Id, GuestPtr, GuestPtr) = m.args();
    m.fw.photos.assets_library_used = true;
    lib::sync(m);
    let text = url_text(m, url);
    let g = if text.starts_with("assets-library://group/") && lib::uuid_in_url(&text) == Some(lib::group_uuid()) { new_group(m) } else { NIL };
    call_block_later(m, result, &[g]);
}

fn complete_write(m: &mut Machine, completion: GuestPtr, saved: Result<Asset, (i32, String)>) {
    let (url, err) = match saved {
        Ok(a) => (crate::foundation::url::new_url(m, &a.url()), NIL),
        Err((code, e)) => (NIL, error(m, code, &e)),
    };
    call_block_later(m, completion, &[url, err]);
}

fn cg_pixels(m: &Machine, cg: Id) -> Option<crate::uikit::png::Decoded> {
    super::cg::image_of(m, cg).map(|i| crate::uikit::png::Decoded { width: i.width, height: i.height, rgba: i.rgba.clone(), has_alpha: i.has_alpha, gray: i.gray })
}

fn write_cg(m: &mut Machine, cg: Id, exif: u32) -> Result<Asset, (i32, String)> {
    let d = cg_pixels(m, cg).ok_or((WRITE_INVALID_DATA, "The image is not a valid CGImage.".to_string()))?;
    lib::save_pixels(m, &d, exif).map_err(|e| (WRITE_FAILED, e))
}

fn write_image_orientation(m: &mut Machine) {
    let (_this, _sel, image, orientation, completion): (Id, Sel, Id, u32, GuestPtr) = m.args();
    let saved = write_cg(m, image, lib::exif_orientation(orientation));
    complete_write(m, completion, saved);
}

fn metadata_orientation(m: &mut Machine, metadata: Id) -> u32 {
    if metadata == NIL {
        return 1;
    }
    let v = crate::foundation::dictionary::get_str(m, metadata, "Orientation");
    crate::foundation::number::number_of(m, v).map(|n| n.as_i64() as u32).filter(|o| (1..=8).contains(o)).unwrap_or(1)
}

fn write_image_metadata(m: &mut Machine) {
    let (_this, _sel, image, metadata, completion): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let exif = metadata_orientation(m, metadata);
    let saved = write_cg(m, image, exif);
    complete_write(m, completion, saved);
}

fn write_image_data(m: &mut Machine) {
    let (_this, _sel, data, _metadata, completion): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let bytes = if data == NIL { Vec::new() } else { crate::foundation::data::bytes_of(m, data) };
    let saved = match lib::probe_image(&bytes) {
        Some(_) => {
            let ext = if bytes.starts_with(b"\x89PNG") { "PNG" } else { "JPG" };
            lib::save(m, ext, &bytes).map_err(|e| (WRITE_FAILED, e))
        }
        None => Err((WRITE_INVALID_DATA, "The image data is not a JPEG or PNG image.".to_string())),
    };
    complete_write(m, completion, saved);
}

fn video_host_path(m: &mut Machine, url: Id) -> Option<std::path::PathBuf> {
    if url == NIL {
        return None;
    }
    let p = msg(m, url, "path", &[]);
    if p == NIL {
        return None;
    }
    let path = to_rust(m, p);
    m.fs.resolve(&path).map(|h| h.host).filter(|h| h.is_file())
}

fn movie_has_video(path: &std::path::Path) -> bool {
    let bytes = std::fs::read(path).unwrap_or_default();
    super::movie::parse(&bytes).is_ok_and(|t| t.iter().any(|t| &t.handler == b"vide" && !t.samples.is_empty()))
}

fn write_video(m: &mut Machine) {
    let (_this, _sel, url, completion): (Id, Sel, Id, GuestPtr) = m.args();
    let saved = match video_host_path(m, url).filter(|p| movie_has_video(p)) {
        Some(src) => lib::save_video(m, &src).map_err(|e| (WRITE_FAILED, e)),
        None => Err((WRITE_INCOMPATIBLE_DATA, "The video is not compatible with the saved photos album.".to_string())),
    };
    complete_write(m, completion, saved);
}

fn video_compatible(m: &mut Machine) {
    let (_this, _sel, url): (Id, Sel, Id) = m.args();
    let ok = video_host_path(m, url).is_some_and(|p| movie_has_video(&p));
    m.ret_bool(ok);
}

fn group(m: &mut Machine, g: Id) -> usize {
    match m.objc.host::<GroupData>(g) {
        Some(d) => d.filter,
        None => m.crash(&format!("ALAssetsGroup method sent to {g:#x}, which is not an assets group")),
    }
}

fn group_assets(m: &mut Machine, g: Id) -> Vec<Asset> {
    let f = group(m, g);
    lib::assets(m).into_iter().filter(|a| passes(f, a)).collect()
}

fn invalid_property(m: &mut Machine) -> Id {
    get_or_constant(m, "ALErrorInvalidProperty")
}

fn group_value_for_property(m: &mut Machine) {
    let (this, _sel, prop): (Id, Sel, Id) = m.args();
    group(m, this);
    let p = if prop == NIL { String::new() } else { to_rust(m, prop) };
    let r = match p.as_str() {
        "ALAssetsGroupPropertyName" => get_or_constant(m, lib::CAMERA_ROLL),
        "ALAssetsGroupPropertyType" => new_number_autoreleased(m, NumberData::UInt(GROUP_SAVED_PHOTOS as u64)),
        "ALAssetsGroupPropertyPersistentID" => crate::foundation::string::new_autoreleased(m, &lib::group_uuid()),
        "ALAssetsGroupPropertyURL" => crate::foundation::url::new_url(m, &group_url()),
        _ => invalid_property(m),
    };
    m.ret_u32(r);
}

fn number_of_assets(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let n = group_assets(m, this).len();
    m.ret_u32(n as u32);
}

fn set_assets_filter(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Id) = m.args();
    let kind = m.fw.photos.filters.iter().position(|x| *x == f && f != NIL).unwrap_or(FILTER_ALL);
    group(m, this);
    if let Some(d) = m.objc.host_mut::<GroupData>(this) {
        d.filter = kind;
    }
}

fn poster_image(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let last = group_assets(m, this).pop();
    let r = match last.and_then(|a| lib::upright_pixels(m, &a)) {
        Some(d) => {
            let t = lib::square_thumbnail(&d, THUMBNAIL_SIDE);
            lib::new_cg(m, t)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn group_is_editable(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    group(m, this);
    m.ret_bool(false);
}

fn group_add_asset(m: &mut Machine) {
    let (this, _sel, _asset): (Id, Sel, Id) = m.args();
    group(m, this);
    m.ret_bool(false);
}

fn enumerate_indexes(m: &mut Machine, g: Id, indexes: Vec<usize>, reverse: bool, block: GuestPtr) {
    let assets = group_assets(m, g);
    let mut order: Vec<usize> = indexes.into_iter().filter(|i| *i < assets.len()).collect();
    if reverse {
        order.reverse();
    }
    let stop = m.heap.alloc(4);
    m.mem_mut().write_u32(stop, 0);
    let invoke = m.mem().read_u32(block + 12);
    for i in order {
        let o = new_asset(m, assets[i].clone());
        m.call_guest(invoke, &[block, o, i as u32, stop]);
        if m.mem().read_u8(stop) != 0 {
            break;
        }
    }
    m.call_guest(invoke, &[block, NIL, NOT_FOUND, stop]);
    m.heap.free(stop);
}

fn enumerate_assets(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let n = group_assets(m, this).len();
    enumerate_indexes(m, this, (0..n).collect(), false, block);
}

fn enumerate_assets_options(m: &mut Machine) {
    let (this, _sel, options, block): (Id, Sel, u32, GuestPtr) = m.args();
    let n = group_assets(m, this).len();
    enumerate_indexes(m, this, (0..n).collect(), options & ENUMERATION_REVERSE != 0, block);
}

fn enumerate_assets_at_indexes(m: &mut Machine) {
    let (this, _sel, indexes, options, block): (Id, Sel, Id, u32, GuestPtr) = m.args();
    let list: Vec<u32> = if indexes == NIL { Vec::new() } else { crate::foundation::util::indexes(m, indexes).into_iter().collect() };
    enumerate_indexes(m, this, list.into_iter().map(|i| i as usize).collect(), options & ENUMERATION_REVERSE != 0, block);
}

fn asset(m: &mut Machine, o: Id) -> Asset {
    match m.objc.host::<AssetData>(o) {
        Some(d) => d.0.clone(),
        None => m.crash(&format!("ALAsset method sent to {o:#x}, which is not an asset")),
    }
}

fn asset_value_for_property(m: &mut Machine) {
    let (this, _sel, prop): (Id, Sel, Id) = m.args();
    let a = asset(m, this);
    let p = if prop == NIL { String::new() } else { to_rust(m, prop) };
    let r = match p.as_str() {
        "ALAssetPropertyType" => get_or_constant(m, if a.video { "ALAssetTypeVideo" } else { "ALAssetTypePhoto" }),
        "ALAssetPropertyLocation" => NIL,
        "ALAssetPropertyDuration" if a.video => new_number_autoreleased(m, NumberData::Double(a.duration)),
        "ALAssetPropertyOrientation" => new_number_autoreleased(m, NumberData::Int(a.ui_orientation() as i64)),
        "ALAssetPropertyDate" => {
            let d = crate::foundation::date::new_date(m, a.date);
            autorelease(m, d)
        }
        "ALAssetPropertyRepresentations" => {
            let u = get_or_constant(m, a.uti());
            crate::foundation::array::new_array_autoreleased(m, &[u])
        }
        "ALAssetPropertyURLs" => {
            let u = get_or_constant(m, a.uti());
            let url = crate::foundation::url::new_url(m, &a.url());
            let d = crate::foundation::dictionary::new_dict(m, &[(u, url)]);
            autorelease(m, d)
        }
        "ALAssetPropertyAssetURL" => crate::foundation::url::new_url(m, &a.url()),
        _ => invalid_property(m),
    };
    m.ret_u32(r);
}

fn new_representation(m: &mut Machine, a: Asset) -> Id {
    let cls = objc::class_named(m, "ALAssetRepresentation");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, RepresentationData(a));
    autorelease(m, o)
}

fn default_representation(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = asset(m, this);
    let r = new_representation(m, a);
    m.ret_u32(r);
}

fn representation_for_uti(m: &mut Machine) {
    let (this, _sel, uti): (Id, Sel, Id) = m.args();
    let a = asset(m, this);
    let wanted = if uti == NIL { String::new() } else { to_rust(m, uti) };
    let r = if wanted == a.uti() { new_representation(m, a) } else { NIL };
    m.ret_u32(r);
}

fn thumbnail(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = asset(m, this);
    let r = match lib::upright_pixels(m, &a) {
        Some(d) => {
            let t = lib::square_thumbnail(&d, THUMBNAIL_SIDE);
            lib::new_cg(m, t)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn aspect_ratio_thumbnail(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = asset(m, this);
    let r = match lib::upright_pixels(m, &a) {
        Some(d) => {
            let t = lib::fitted(&d, ASPECT_THUMBNAIL_SIDE, ASPECT_THUMBNAIL_SIDE);
            lib::new_cg(m, t)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn asset_is_editable(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    asset(m, this);
    m.ret_bool(false);
}

fn original_asset(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    asset(m, this);
    m.ret_u32(NIL);
}

fn rep(m: &mut Machine, o: Id) -> Asset {
    match m.objc.host::<RepresentationData>(o) {
        Some(d) => d.0.clone(),
        None => m.crash(&format!("ALAssetRepresentation method sent to {o:#x}, which is not a representation")),
    }
}

fn rep_uti(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = rep(m, this);
    let r = get_or_constant(m, a.uti());
    m.ret_u32(r);
}

fn rep_size(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = rep(m, this);
    m.ret_u64(a.size);
}

fn rep_get_bytes(m: &mut Machine) {
    let (this, _sel, buffer, offset, length, err): (Id, Sel, GuestPtr, i64, u32, GuestPtr) = m.args();
    let a = rep(m, this);
    let path = lib::host_file(m, &a);
    let read = std::fs::File::open(&path).and_then(|mut f| {
        use std::io::{Read, Seek, SeekFrom};
        f.seek(SeekFrom::Start(offset.max(0) as u64))?;
        let mut out = Vec::with_capacity(length as usize);
        f.take(length as u64).read_to_end(&mut out)?;
        Ok(out)
    });
    match read {
        Ok(bytes) => {
            if !bytes.is_empty() {
                m.mem_mut().write_bytes(buffer, &bytes);
            }
            m.ret_u32(bytes.len() as u32);
        }
        Err(e) => {
            if err != 0 {
                let ne = error(m, DATA_UNAVAILABLE, &format!("{}: {e}", a.name));
                m.mem_mut().write_u32(err, ne);
            }
            m.ret_u32(0);
        }
    }
}

fn rep_full_resolution(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = rep(m, this);
    let r = match lib::pixels(m, &a) {
        Some(d) => lib::new_cg(m, d),
        None => NIL,
    };
    m.ret_u32(r);
}

fn rep_full_screen(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = rep(m, this);
    let b = crate::uikit::screen_bounds();
    let side = (b.w.max(b.h) * crate::uikit::screen_scale()).round() as u32;
    let r = match lib::upright_pixels(m, &a) {
        Some(d) => {
            let t = lib::fitted(&d, side, side);
            lib::new_cg(m, t)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn rep_url(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = rep(m, this);
    let r = crate::foundation::url::new_url(m, &a.url());
    m.ret_u32(r);
}

fn rep_filename(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = rep(m, this);
    let r = crate::foundation::string::new_autoreleased(m, &a.name);
    m.ret_u32(r);
}

fn rep_dimensions(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let a = rep(m, this);
    m.ret_words(dest, &[(a.width as f32).to_bits(), (a.height as f32).to_bits()]);
}

fn rep_orientation(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = rep(m, this);
    m.ret_u32(a.ui_orientation());
}

fn rep_scale(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    rep(m, this);
    m.ret_f32(1.0);
}

fn rep_metadata(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = rep(m, this);
    let mut pairs = Vec::new();
    for (k, v) in [("PixelWidth", a.width as i64), ("PixelHeight", a.height as i64)] {
        let key = get_or_constant(m, k);
        let n = new_number_autoreleased(m, NumberData::Int(v));
        pairs.push((key, n));
    }
    if !a.video {
        let key = get_or_constant(m, "Orientation");
        let n = new_number_autoreleased(m, NumberData::Int(a.orientation as i64));
        pairs.push((key, n));
    }
    let d = crate::foundation::dictionary::new_dict(m, &pairs);
    let r = autorelease(m, d);
    m.ret_u32(r);
}

pub fn library_changed(m: &mut Machine, before: &[Asset], after: &[Asset]) {
    if !m.fw.photos.assets_library_used {
        return;
    }
    let mut updated = Vec::new();
    for a in after {
        if before.iter().any(|b| b.uuid == a.uuid && b != a) {
            updated.push(crate::foundation::url::new_url(m, &a.url()));
        }
    }
    let assets_key = get_or_constant(m, "ALAssetLibraryUpdatedAssetsKey");
    let groups_key = get_or_constant(m, "ALAssetLibraryUpdatedAssetGroupsKey");
    let assets = crate::foundation::set::new_set(m, &updated);
    let group = crate::foundation::url::new_url(m, &group_url());
    let groups = crate::foundation::set::new_set(m, &[group]);
    let info = crate::foundation::dictionary::new_dict(m, &[(assets_key, assets), (groups_key, groups)]);
    objc::release(m, assets);
    objc::release(m, groups);
    let name = get_or_constant(m, "ALAssetsLibraryChangedNotification");
    let center = objc::msg_class(m, "NSNotificationCenter", "defaultCenter", &[]);
    crate::foundation::runloop::send_later(m, center, "postNotificationName:object:userInfo:", &[name, NIL, info], &[info]);
    objc::release(m, info);
}

macro_rules! strings {
    ($($f:ident => $v:expr),* $(,)?) => {
        $(fn $f(m: &mut Machine) -> GuestPtr { super::coremedia::string_cell(m, $v) })*
    };
}

strings! {
    s_property_type => "ALAssetPropertyType",
    s_property_location => "ALAssetPropertyLocation",
    s_property_duration => "ALAssetPropertyDuration",
    s_property_orientation => "ALAssetPropertyOrientation",
    s_property_date => "ALAssetPropertyDate",
    s_property_representations => "ALAssetPropertyRepresentations",
    s_property_urls => "ALAssetPropertyURLs",
    s_property_asset_url => "ALAssetPropertyAssetURL",
    s_type_photo => "ALAssetTypePhoto",
    s_type_video => "ALAssetTypeVideo",
    s_type_unknown => "ALAssetTypeUnknown",
    s_group_name => "ALAssetsGroupPropertyName",
    s_group_type => "ALAssetsGroupPropertyType",
    s_group_persistent_id => "ALAssetsGroupPropertyPersistentID",
    s_group_url => "ALAssetsGroupPropertyURL",
    s_changed => "ALAssetsLibraryChangedNotification",
    s_updated_assets => "ALAssetLibraryUpdatedAssetsKey",
    s_inserted_groups => "ALAssetLibraryInsertedAssetGroupsKey",
    s_updated_groups => "ALAssetLibraryUpdatedAssetGroupsKey",
    s_deleted_groups => "ALAssetLibraryDeletedAssetGroupsKey",
    s_error_domain => "ALAssetsLibraryErrorDomain",
    s_invalid_property => "ALErrorInvalidProperty",
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_ALAssetPropertyType", s_property_type),
    ("_ALAssetPropertyLocation", s_property_location),
    ("_ALAssetPropertyDuration", s_property_duration),
    ("_ALAssetPropertyOrientation", s_property_orientation),
    ("_ALAssetPropertyDate", s_property_date),
    ("_ALAssetPropertyRepresentations", s_property_representations),
    ("_ALAssetPropertyURLs", s_property_urls),
    ("_ALAssetPropertyAssetURL", s_property_asset_url),
    ("_ALAssetTypePhoto", s_type_photo),
    ("_ALAssetTypeVideo", s_type_video),
    ("_ALAssetTypeUnknown", s_type_unknown),
    ("_ALAssetsGroupPropertyName", s_group_name),
    ("_ALAssetsGroupPropertyType", s_group_type),
    ("_ALAssetsGroupPropertyPersistentID", s_group_persistent_id),
    ("_ALAssetsGroupPropertyURL", s_group_url),
    ("_ALAssetsLibraryChangedNotification", s_changed),
    ("_ALAssetLibraryUpdatedAssetsKey", s_updated_assets),
    ("_ALAssetLibraryInsertedAssetGroupsKey", s_inserted_groups),
    ("_ALAssetLibraryUpdatedAssetGroupsKey", s_updated_groups),
    ("_ALAssetLibraryDeletedAssetGroupsKey", s_deleted_groups),
    ("_ALAssetsLibraryErrorDomain", s_error_domain),
    ("_ALErrorInvalidProperty", s_invalid_property),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "ALAssetsLibrary",
        superclass: Some("NSObject"),
        class_methods: &[("authorizationStatus", authorization_status)],
        instance_methods: &[
            ("init", library_init),
            ("enumerateGroupsWithTypes:usingBlock:failureBlock:", enumerate_groups),
            ("assetForURL:resultBlock:failureBlock:", asset_for_url),
            ("groupForURL:resultBlock:failureBlock:", group_for_url),
            ("writeImageToSavedPhotosAlbum:orientation:completionBlock:", write_image_orientation),
            ("writeImageToSavedPhotosAlbum:metadata:completionBlock:", write_image_metadata),
            ("writeImageDataToSavedPhotosAlbum:metadata:completionBlock:", write_image_data),
            ("writeVideoAtPathToSavedPhotosAlbum:completionBlock:", write_video),
            ("videoAtPathIsCompatibleWithSavedPhotosAlbum:", video_compatible),
        ],
    },
    ClassTemplate {
        name: "ALAssetsFilter",
        superclass: Some("NSObject"),
        class_methods: &[("allPhotos", all_photos), ("allVideos", all_videos), ("allAssets", all_assets)],
        instance_methods: &[],
    },
    ClassTemplate {
        name: "ALAssetsGroup",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("valueForProperty:", group_value_for_property),
            ("numberOfAssets", number_of_assets),
            ("setAssetsFilter:", set_assets_filter),
            ("posterImage", poster_image),
            ("isEditable", group_is_editable),
            ("addAsset:", group_add_asset),
            ("enumerateAssetsUsingBlock:", enumerate_assets),
            ("enumerateAssetsWithOptions:usingBlock:", enumerate_assets_options),
            ("enumerateAssetsAtIndexes:options:usingBlock:", enumerate_assets_at_indexes),
        ],
    },
    ClassTemplate {
        name: "ALAsset",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("valueForProperty:", asset_value_for_property),
            ("defaultRepresentation", default_representation),
            ("representationForUTI:", representation_for_uti),
            ("thumbnail", thumbnail),
            ("aspectRatioThumbnail", aspect_ratio_thumbnail),
            ("isEditable", asset_is_editable),
            ("originalAsset", original_asset),
        ],
    },
    ClassTemplate {
        name: "ALAssetRepresentation",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("UTI", rep_uti),
            ("size", rep_size),
            ("getBytes:fromOffset:length:error:", rep_get_bytes),
            ("fullResolutionImage", rep_full_resolution),
            ("fullScreenImage", rep_full_screen),
            ("url", rep_url),
            ("filename", rep_filename),
            ("dimensions", rep_dimensions),
            ("orientation", rep_orientation),
            ("scale", rep_scale),
            ("metadata", rep_metadata),
        ],
    },
];
