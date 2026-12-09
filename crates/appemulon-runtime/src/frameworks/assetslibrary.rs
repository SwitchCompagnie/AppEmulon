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
        ],
        instance_methods: &[],
    },
    ClassTemplate {
        name: "PHAssetCollection",
        superclass: Some("PHObject"),
        class_methods: &[("fetchAssetCollectionsWithType:subtype:options:", fetch_collections)],
        instance_methods: &[],
    },
];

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
