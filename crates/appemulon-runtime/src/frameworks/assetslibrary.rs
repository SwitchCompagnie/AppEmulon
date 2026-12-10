use crate::foundation::runloop::call_block_later;
use crate::frameworks::DataFn;
use crate::objc::{ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use crate::objc::alloc_object;

const AUTHORIZATION_NOT_DETERMINED: i32 = 0;
const AUTHORIZATION_DENIED: i32 = 2;
const ACCESS_USER_DENIED: i32 = -3311;

fn status(m: &Machine) -> i32 {
    if m.fw.misc.photo_access_answered {
        AUTHORIZATION_DENIED
    } else {
        AUTHORIZATION_NOT_DETERMINED
    }
}

fn denied_error(m: &mut Machine) -> Id {
    m.fw.misc.photo_access_answered = true;
    crate::foundation::error::new_error(m, "ALAssetsLibraryErrorDomain", ACCESS_USER_DENIED, "User denied access")
}

fn authorization_status(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let r = status(m);
    m.ret_i32(r);
}

fn filter(m: &mut Machine, cls: Class, kind: usize) -> Id {
    if m.fw.misc.asset_filters[kind] == NIL {
        let o = crate::objc::alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.misc.asset_filters[kind] = o;
    }
    m.fw.misc.asset_filters[kind]
}

fn all_photos(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = filter(m, cls, 0);
    m.ret_u32(r);
}

fn all_videos(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = filter(m, cls, 1);
    m.ret_u32(r);
}

fn all_assets(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = filter(m, cls, 2);
    m.ret_u32(r);
}

fn enumerate_groups(m: &mut Machine) {
    let (_this, _sel, _types, _block, failure): (Id, Sel, u32, GuestPtr, GuestPtr) = m.args();
    let e = denied_error(m);
    call_block_later(m, failure, &[e]);
}

fn lookup_by_url(m: &mut Machine) {
    let (_this, _sel, _url, _result, failure): (Id, Sel, Id, GuestPtr, GuestPtr) = m.args();
    let e = denied_error(m);
    call_block_later(m, failure, &[e]);
}

fn add_album(m: &mut Machine) {
    let (_this, _sel, _name, _result, failure): (Id, Sel, Id, GuestPtr, GuestPtr) = m.args();
    let e = denied_error(m);
    call_block_later(m, failure, &[e]);
}

fn write_image_orientation(m: &mut Machine) {
    let (_this, _sel, _image, _orientation, completion): (Id, Sel, Id, i32, GuestPtr) = m.args();
    let e = denied_error(m);
    call_block_later(m, completion, &[NIL, e]);
}

fn write_with_metadata(m: &mut Machine) {
    let (_this, _sel, _data, _metadata, completion): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let e = denied_error(m);
    call_block_later(m, completion, &[NIL, e]);
}

fn write_video(m: &mut Machine) {
    let (_this, _sel, _path, completion): (Id, Sel, Id, GuestPtr) = m.args();
    let e = denied_error(m);
    call_block_later(m, completion, &[NIL, e]);
}

fn video_compatible(m: &mut Machine) {
    let (_this, _sel, path): (Id, Sel, Id) = m.args();
    let p = if path == NIL { String::new() } else { crate::foundation::string::to_rust(m, path) };
    let bytes = m.fs.resolve(&p).and_then(|h| std::fs::read(h.host).ok()).unwrap_or_default();
    let ok = super::movie::parse(&bytes).is_ok_and(|t| t.iter().any(|t| &t.handler == b"vide" && !t.samples.is_empty()));
    m.ret_bool(ok);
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
            ("enumerateGroupsWithTypes:usingBlock:failureBlock:", enumerate_groups),
            ("assetForURL:resultBlock:failureBlock:", lookup_by_url),
            ("groupForURL:resultBlock:failureBlock:", lookup_by_url),
            ("addAssetsGroupAlbumWithName:resultBlock:failureBlock:", add_album),
            ("writeImageToSavedPhotosAlbum:orientation:completionBlock:", write_image_orientation),
            ("writeImageToSavedPhotosAlbum:metadata:completionBlock:", write_with_metadata),
            ("writeImageDataToSavedPhotosAlbum:metadata:completionBlock:", write_with_metadata),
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
    ClassTemplate { name: "ALAssetsGroup", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "ALAsset", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "ALAssetRepresentation", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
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
        name: "PHFetchResult",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("count", fetch_zero),
            ("firstObject", fetch_nil),
            ("lastObject", fetch_nil),
            ("objectAtIndex:", fetch_object_at),
            ("objectAtIndexedSubscript:", fetch_object_at),
            ("containsObject:", fetch_zero_arg),
            ("indexOfObject:", fetch_not_found),
            ("countOfAssetsWithMediaType:", fetch_zero_arg),
            ("objectsAtIndexes:", fetch_objects_at),
            ("enumerateObjectsUsingBlock:", fetch_ignore_arg),
            ("enumerateObjectsWithOptions:usingBlock:", fetch_ignore_two),
        ],
    },
    ClassTemplate { name: "PHObject", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate {
        name: "PHAsset",
        superclass: Some("PHObject"),
        class_methods: &[
            ("fetchAssetsWithOptions:", fetch_assets_one),
            ("fetchAssetsWithMediaType:options:", fetch_assets_two),
            ("fetchAssetsWithLocalIdentifiers:options:", fetch_assets_two),
            ("fetchAssetsInAssetCollection:options:", fetch_assets_two),
            ("fetchAssetsWithALAssetURLs:options:", fetch_assets_two),
        ],
        instance_methods: &[],
    },
    ClassTemplate {
        name: "PHAssetCollection",
        superclass: Some("PHObject"),
        class_methods: &[("fetchAssetCollectionsWithType:subtype:options:", fetch_collections)],
        instance_methods: &[],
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
    ClassTemplate { name: "PHImageManager", superclass: Some("NSObject"), class_methods: &[("defaultManager", image_manager_default)], instance_methods: &[] },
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
    if m.fw.misc.image_manager == NIL {
        let cls = crate::objc::class_named(m, "PHImageManager");
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.misc.image_manager = o;
    }
    let r = m.fw.misc.image_manager;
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

fn empty_fetch_result(m: &mut Machine) -> Id {
    m.fw.misc.photo_access_answered = true;
    let cls = crate::objc::class_named(m, "PHFetchResult");
    let o = alloc_object(m, cls);
    crate::objc::autorelease(m, o)
}

fn fetch_assets_one(m: &mut Machine) {
    let (_cls, _sel, _options): (Class, Sel, Id) = m.args();
    let r = empty_fetch_result(m);
    m.ret_u32(r);
}

fn fetch_assets_two(m: &mut Machine) {
    let (_cls, _sel, _what, _options): (Class, Sel, Id, Id) = m.args();
    let r = empty_fetch_result(m);
    m.ret_u32(r);
}

fn fetch_collections(m: &mut Machine) {
    let (_cls, _sel, _kind, _subtype, _options): (Class, Sel, i32, i32, Id) = m.args();
    let r = empty_fetch_result(m);
    m.ret_u32(r);
}

fn fetch_zero(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(0);
}

fn fetch_nil(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn fetch_zero_arg(m: &mut Machine) {
    let (_this, _sel, _arg): (Id, Sel, u32) = m.args();
    m.ret_u32(0);
}

fn fetch_not_found(m: &mut Machine) {
    let (_this, _sel, _arg): (Id, Sel, Id) = m.args();
    m.ret_u32(0x7fff_ffff);
}

fn fetch_object_at(m: &mut Machine) {
    let (_this, _sel, i): (Id, Sel, u32) = m.args();
    crate::objc::raise_exception(m, "NSRangeException", &format!("-[PHFetchResult objectAtIndex:]: index {i} beyond bounds for empty fetch result"));
}

fn fetch_objects_at(m: &mut Machine) {
    let (_this, _sel, indexes): (Id, Sel, Id) = m.args();
    if indexes != NIL && crate::objc::msg(m, indexes, "count", &[]) != 0 {
        crate::objc::raise_exception(m, "NSRangeException", "-[PHFetchResult objectsAtIndexes:]: indexes beyond bounds for empty fetch result");
    }
    let r = crate::foundation::array::new_array_autoreleased(m, &[]);
    m.ret_u32(r);
}

fn fetch_ignore_arg(m: &mut Machine) {
    let (_this, _sel, _block): (Id, Sel, GuestPtr) = m.args();
}

fn fetch_ignore_two(m: &mut Machine) {
    let (_this, _sel, _options, _block): (Id, Sel, u32, GuestPtr) = m.args();
}

const PHOTOS_NOT_DETERMINED: i32 = 0;

const PHOTOS_DENIED: i32 = 2;

fn photo_library_shared(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.misc.photo_library == NIL {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.misc.photo_library = o;
    }
    let r = m.fw.misc.photo_library;
    m.ret_u32(r);
}

fn photo_authorization_status(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let r = if m.fw.misc.photo_access_answered { PHOTOS_DENIED } else { PHOTOS_NOT_DETERMINED };
    m.ret_i32(r);
}

fn photo_request_authorization(m: &mut Machine) {
    let (_cls, _sel, handler): (Class, Sel, GuestPtr) = m.args();
    m.fw.misc.photo_access_answered = true;
    if handler != 0 {
        crate::foundation::ops::enqueue_block_call(m, NIL, handler, &[PHOTOS_DENIED as u32], &[]);
    }
}

fn photo_register_observer(m: &mut Machine) {
    let (_this, _sel, o): (Id, Sel, Id) = m.args();
    if o != NIL && !m.fw.misc.photo_observers.contains(&o) {
        m.fw.misc.photo_observers.push(o);
    }
}

fn photo_unregister_observer(m: &mut Machine) {
    let (_this, _sel, o): (Id, Sel, Id) = m.args();
    m.fw.misc.photo_observers.retain(|x| *x != o);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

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
        let urls = b.class_msg("NSArray", "array", &[]);
        let r = b.class_msg("PHAsset", "fetchAssetsWithALAssetURLs:options:", &[urls, NIL]);
        assert_eq!(b.msg(r, "count", &[]), 0);
    }
}
