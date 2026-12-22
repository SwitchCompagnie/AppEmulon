use crate::{frameworks, HostFn, Machine, TRAMPOLINE_BASE, TRAMPOLINE_SIZE};
use appemulon_cpu::{GuestPtr, Memory};
use appemulon_macho::{BindAction, MachOImage, Section};
use std::collections::HashMap;
use std::path::Path;

const SVC_ARM: u32 = 0xef00_0000;
const BX_LR: u32 = 0xe12f_ff1e;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct HostFnEntry {
    pub name: String,
    #[serde(with = "crate::savestate::code")]
    pub f: HostFn,
}

pub struct Library {
    pub path: String,
    pub image: MachOImage,
    pub slide: u32,
    pub deps: Vec<Option<usize>>,
    pub exports: HashMap<String, GuestPtr>,
}

pub struct Dyld {
    pub image: MachOImage,
    pub libraries: Vec<Library>,
    pub main_deps: Vec<Option<usize>>,
    pub host_fns: Vec<HostFnEntry>,
    pub return_trampoline: GuestPtr,
    pub(crate) symbols: HashMap<String, GuestPtr>,
    pub(crate) fn_table: HashMap<&'static str, HostFn>,
    data_table: HashMap<&'static str, frameworks::DataFn>,
    defined: Vec<(u32, String)>,
    local: HashMap<String, GuestPtr>,
}

impl Dyld {
    pub fn local_symbols(&self) -> &HashMap<String, GuestPtr> {
        &self.local
    }

    pub fn set_local_symbols(&mut self, local: HashMap<String, GuestPtr>) {
        self.local = local;
    }

    pub fn new(image: MachOImage) -> Self {
        let mut fn_table = HashMap::new();
        for list in frameworks::FUNCTION_LISTS {
            for (name, f) in list.iter() {
                fn_table.insert(*name, *f);
            }
        }
        let mut data_table = HashMap::new();
        for list in frameworks::DATA_LISTS {
            for (name, f) in list.iter() {
                data_table.insert(*name, *f);
            }
        }
        let mut defined: Vec<(u32, String)> = image
            .symbols
            .iter()
            .filter(|s| s.is_defined_sect() && !s.name.is_empty() && (s.n_type & 0xe0) == 0)
            .map(|s| {
                let thumb = (s.n_desc & 0x0008) != 0;
                ((s.n_value as u32) | thumb as u32, s.name.clone())
            })
            .collect();
        defined.sort();
        let mut local = HashMap::new();
        for s in image.symbols.iter().filter(|s| s.is_defined_sect()) {
            local.entry(s.name.clone()).or_insert(s.n_value as u32 | ((s.n_desc & 0x0008) != 0) as u32);
        }
        Dyld {
            image,
            libraries: Vec::new(),
            main_deps: Vec::new(),
            host_fns: Vec::new(),
            return_trampoline: 0,
            symbols: HashMap::new(),
            fn_table,
            data_table,
            defined,
            local,
        }
    }

    pub fn host_fn_addr(index: u32) -> GuestPtr {
        TRAMPOLINE_BASE + index * 8
    }

    pub fn host_fn_index(addr: GuestPtr) -> Option<u32> {
        if (TRAMPOLINE_BASE..TRAMPOLINE_BASE + TRAMPOLINE_SIZE).contains(&addr) && addr.is_multiple_of(8) {
            Some((addr - TRAMPOLINE_BASE) / 8)
        } else {
            None
        }
    }

    pub fn describe_addr(&self, addr: GuestPtr) -> String {
        if let Some(i) = Self::host_fn_index(addr & !7) {
            if let Some(e) = self.host_fns.get(i as usize) {
                return format!("host:{} ({addr:#x})", e.name);
            }
        }
        let a = addr & !1;
        let idx = self.defined.partition_point(|(v, _)| (*v & !1) <= a);
        if idx > 0 {
            let (v, name) = &self.defined[idx - 1];
            let off = a - (*v & !1);
            if off < 0x10000 {
                return format!("{name}+{off:#x} ({addr:#x})");
            }
        }
        if (crate::DATA_BASE..crate::DATA_END).contains(&a) {
            let routine = self.symbols.iter().filter(|(_, v)| (**v & !1) <= a && a - (**v & !1) < 0x400).max_by_key(|(_, v)| **v & !1);
            if let Some((name, v)) = routine {
                return format!("guest:{name}+{:#x} ({addr:#x})", a - (*v & !1));
            }
        }
        format!("{addr:#x}")
    }

    pub fn attach_libraries(&mut self, libraries: Vec<Library>, main_deps: Vec<Option<usize>>) {
        for lib in &libraries {
            let defined = lib.image.symbols.iter().filter(|s| s.is_defined_sect() && !s.name.is_empty() && (s.n_type & 0xe0) == 0);
            self.defined.extend(defined.map(|s| ((s.n_value as u32) | ((s.n_desc & 0x0008) != 0) as u32, s.name.clone())));
        }
        self.defined.sort();
        self.libraries = libraries;
        self.main_deps = main_deps;
    }

    pub fn describe_image(&self, addr: GuestPtr) -> String {
        let inside = |img: &MachOImage| img.segments.iter().any(|s| s.name != "__PAGEZERO" && (s.vmaddr..s.vmaddr + s.vmsize).contains(&(addr as u64)));
        match self.libraries.iter().find(|l| inside(&l.image)) {
            Some(l) => l.path.clone(),
            None => "the main executable".to_string(),
        }
    }

    pub fn image_sections(&self) -> Vec<Vec<Section>> {
        self.libraries.iter().map(|l| l.image.sections.clone()).chain(std::iter::once(self.image.sections.clone())).collect()
    }

}

pub fn initializers_in(sections: &[Section], mem: &Memory) -> Vec<GuestPtr> {
    let mut out = Vec::new();
    for s in sections {
        if s.section_type() == 0x9 {
            for i in 0..(s.size / 4) as u32 {
                out.push(mem.read_u32(s.addr as u32 + i * 4));
            }
        }
    }
    out
}

impl Dyld {
    pub fn symbol_at(&self, addr: GuestPtr) -> Option<(u32, String)> {
        let a = addr & !1;
        let idx = self.defined.partition_point(|(v, _)| (*v & !1) <= a);
        if idx == 0 {
            return None;
        }
        let (v, name) = &self.defined[idx - 1];
        Some((*v & !1, name.clone()))
    }

    pub fn lookup_symbol(&self, name: &str) -> Option<GuestPtr> {
        self.symbols.get(name).copied()
    }
}

pub fn map_image(m: &mut Machine) -> Result<(), String> {
    let data = std::mem::take(&mut m.dyld.image.slice_data);
    let segments = m.dyld.image.segments.clone();
    map_segments(m, &segments, &data);
    m.dyld.image.slice_data = data;
    for i in 0..m.dyld.libraries.len() {
        let data = std::mem::take(&mut m.dyld.libraries[i].image.slice_data);
        let segments = m.dyld.libraries[i].image.segments.clone();
        map_segments(m, &segments, &data);
        m.dyld.libraries[i].image.slice_data = data;
        rebase_library(m, i)?;
    }
    Ok(())
}

pub fn install_return_trampoline(m: &mut Machine) {
    let idx = register_host_fn(m, "<return to host>", return_marker);
    debug_assert_eq!(idx, 0);
    m.dyld.return_trampoline = Dyld::host_fn_addr(idx);
}

fn return_marker(m: &mut Machine) {
    m.crash("return trampoline dispatched as a function");
}

pub fn register_host_fn(m: &mut Machine, name: &str, f: HostFn) -> u32 {
    let idx = m.dyld.host_fns.len() as u32;
    let addr = Dyld::host_fn_addr(idx);
    if addr + 8 > TRAMPOLINE_BASE + TRAMPOLINE_SIZE {
        panic!("host trampoline region exhausted");
    }
    m.mem_mut().write_u32(addr, SVC_ARM | idx);
    m.mem_mut().write_u32(addr + 4, BX_LR);
    m.dyld.host_fns.push(HostFnEntry {
        name: name.to_string(),
        f,
    });
    idx
}

pub fn missing_constant(m: &Machine, value: u32) -> Option<String> {
    if value & 0xff00_0000 != SVC_ARM {
        return None;
    }
    let e = m.dyld.host_fns.get((value & 0x00ff_ffff) as usize)?;
    Some(e.name.trim_start_matches('_').to_string())
}

pub fn host_fn_trampoline(m: &mut Machine, name: &str, f: HostFn) -> GuestPtr {
    Dyld::host_fn_addr(register_host_fn(m, name, f))
}

pub fn unimplemented_imports(m: &Machine) -> Vec<String> {
    let stub = unimplemented_function as HostFn as usize;
    let mut v: Vec<String> = m.dyld.host_fns.iter().filter(|e| e.f as usize == stub).map(|e| e.name.clone()).collect();
    v.sort();
    v.dedup();
    v
}

fn unimplemented_function(m: &mut Machine) {
    let name = m.current_fn_name();
    let from = m.dyld.describe_addr(m.cpu.lr());
    if skip_unimplemented(m, &format!("function {name} from {from}"), &name) {
        m.ret_u64(0);
        return;
    }
    m.crash(&format!("called unimplemented function {name} from {from}"));
}

pub fn skip_unimplemented(m: &mut Machine, report: &str, key: &str) -> bool {
    if !m.options.skip_unimplemented {
        return false;
    }
    if m.options.unimplemented.insert(key.to_string()) {
        eprintln!("[unimplemented] {report}");
    }
    true
}

fn returns_zero(m: &mut Machine) {
    m.ret_u64(0);
}

pub fn zero_imp(m: &mut Machine) -> GuestPtr {
    if m.options.unimplemented_imp == 0 {
        m.options.unimplemented_imp = host_fn_trampoline(m, "<unimplemented method>", returns_zero);
    }
    m.options.unimplemented_imp
}

pub fn lookup_existing(m: &mut Machine, name: &str) -> Option<GuestPtr> {
    let known = m.dyld.symbols.contains_key(name)
        || flat_library_export(m, name).is_some()
        || m.dyld.fn_table.contains_key(name)
        || m.dyld.data_table.contains_key(name)
        || m.dyld.local.contains_key(name)
        || name.strip_prefix("_OBJC_CLASS_$_").is_some_and(|c| m.objc.class_named(c).is_some());
    if known {
        resolve_symbol(m, name).ok()
    } else {
        None
    }
}

pub fn tail_call(m: &mut Machine, symbol: &str, args: &[u32]) {
    let target = match resolve_symbol(m, symbol) {
        Ok(a) => a,
        Err(e) => m.crash(&format!("cannot resolve {symbol}: {e}")),
    };
    for (i, a) in args.iter().enumerate() {
        m.cpu.set_reg(i, *a);
    }
    m.cpu.set_pc_with_thumb(target);
}

pub fn resolve_symbol(m: &mut Machine, name: &str) -> Result<GuestPtr, String> {
    if let Some(a) = m.dyld.symbols.get(name) {
        return Ok(*a);
    }
    let addr = if let Some(p) = flat_library_export(m, name) {
        p
    } else if let Some(class) = name.strip_prefix("_OBJC_CLASS_$_") {
        crate::objc::class_symbol(m, class, false)
            .ok_or_else(|| format!("missing Objective-C class {class}"))?
    } else if let Some(class) = name.strip_prefix("_OBJC_METACLASS_$_") {
        crate::objc::class_symbol(m, class, true)
            .ok_or_else(|| format!("missing Objective-C metaclass {class}"))?
    } else if let Some(p) = m.dyld.fn_table.get(name).copied().and_then(|f| crate::objc::guest_cache::install(m, name, f)) {
        p
    } else if let Some(p) = crate::libc::fast::install(m, name) {
        p
    } else if let Some((_, code, fallback)) = crate::libc::math::GUEST_CODE.iter().chain(crate::libc::pthread::GUEST_CODE).chain(crate::cxx::tree::GUEST_CODE).chain(crate::libc::fast::GUEST_CODE).find(|(n, _, _)| *n == name) {
        let p = m.alloc_code(code.len() as u32 * 4);
        for (i, w) in code.iter().enumerate() {
            m.mem_mut().write_u32(p + i as u32 * 4, *w);
        }
        if *fallback {
            let Some(f) = m.dyld.fn_table.get(name).copied() else {
                return Err(format!("{name} has a guest fast path but no host implementation"));
            };
            let host = host_fn_trampoline(m, name, f);
            m.mem_mut().write_u32(p + (code.len() as u32 - 1) * 4, host);
        }
        p
    } else if let Some(f) = m.dyld.data_table.get(name).copied() {
        f(m)
    } else if let Some(f) = m.dyld.fn_table.get(name).copied() {
        host_fn_trampoline(m, name, f)
    } else if name == "_OBJC_EHTYPE_id" {
        crate::objc::exceptions::ehtype_id(m)
    } else if let Some(class) = name.strip_prefix("_OBJC_EHTYPE_$_") {
        crate::objc::ehtype_symbol(m, class)
            .ok_or_else(|| format!("missing exception type for class {class}"))?
    } else if let Some(local) = m.dyld.local.get(name).copied() {
        local
    } else {
        host_fn_trampoline(m, name, unimplemented_function)
    };
    m.dyld.symbols.insert(name.to_string(), addr);
    Ok(addr)
}

const ABSENT_ON_IOS5: &[(&str, u32)] = &[
    ("GKChallengeEventHandler", 6),
    ("SLComposeViewController", 6),
    ("SLRequest", 6),
    ("UICollectionView", 6),
    ("UICollectionViewCell", 6),
    ("UICollectionViewController", 6),
    ("UICollectionViewFlowLayout", 6),
    ("UICollectionViewLayout", 6),
    ("UICollectionViewLayoutAttributes", 6),
    ("UICollectionReusableView", 6),
    ("NSLayoutConstraint", 6),
    ("UIRefreshControl", 6),
    ("UIActivityViewController", 6),
    ("UIActivity", 6),
    ("PKPass", 6),
    ("PKPassLibrary", 6),
    ("PKAddPassesViewController", 6),
    ("SKDownload", 6),
    ("GKGameCenterViewController", 6),
    ("SKStoreProductViewController", 6),
    ("SKReceiptRefreshRequest", 7),
    ("NSProgress", 7),
    ("PHPhotoLibrary", 8),
    ("NSUUID", 6),
    ("EKReminder", 6),
    ("EKStructuredLocation", 6),
    ("AVPlayerViewController", 8),
    ("PHAsset", 8),
    ("PHFetchResult", 8),
    ("PHAssetCollection", 8),
    ("PHObject", 8),
    ("PHImageManager", 8),
    ("PHCachingImageManager", 8),
    ("PHImageRequestOptions", 8),
    ("PHVideoRequestOptions", 8),
    ("PHFetchOptions", 8),
    ("PHCollection", 8),
    ("PHChange", 8),
    ("PHFetchResultChangeDetails", 8),
    ("PHObjectChangeDetails", 8),
    ("AVAssetResourceLoader", 6),
    ("AVAssetResourceLoadingRequest", 6),
    ("AVAssetResourceLoadingContentInformationRequest", 7),
    ("AVAssetResourceLoadingDataRequest", 7),
    ("_kEAGLColorFormatSRGBA8", 7),
    ("MKMapItem", 6),
    ("UIStoryboardUnwindSegueSource", 6),
    ("_ABAddressBookCreateWithOptions", 6),
    ("_ABAddressBookGetAuthorizationStatus", 6),
    ("_ABAddressBookRequestAccessWithCompletion", 6),
    ("_ACFacebookAppIdKey", 6),
    ("_ACFacebookPermissionsKey", 6),
    ("_ACFacebookAudienceKey", 6),
    ("_ACFacebookAudienceEveryone", 6),
    ("_ACFacebookAudienceFriends", 6),
    ("_ACFacebookAudienceOnlyMe", 6),
    ("_ACAccountTypeIdentifierFacebook", 6),
    ("_SLServiceTypeFacebook", 6),
    ("_SLServiceTypeTwitter", 6),
    ("_SLServiceTypeSinaWeibo", 6),
    ("UIAlertController", 8),
    ("UIInputViewController", 8),
    ("UIAlertAction", 8),
    ("WKWebView", 8),
    ("WKWebViewConfiguration", 8),
    ("WKUserContentController", 8),
    ("WKUserScript", 8),
    ("WKPreferences", 8),
    ("WKProcessPool", 8),
    ("WKNavigation", 8),
    ("WKNavigationAction", 8),
    ("WKFrameInfo", 8),
    ("WKWebsiteDataStore", 9),
    ("WKHTTPCookieStore", 11),
    ("UIUserNotificationSettings", 8),
    ("UIUserNotificationAction", 8),
    ("UIMutableUserNotificationAction", 8),
    ("UIUserNotificationCategory", 8),
    ("UIMutableUserNotificationCategory", 8),
    ("UITraitCollection", 8),
    ("UIPresentationController", 8),
    ("UIPopoverPresentationController", 8),
    ("UIPercentDrivenInteractiveTransition", 7),
    ("_CTRadioAccessTechnologyDidChangeNotification", 7),
    ("_CTRadioAccessTechnologyEdge", 7),
    ("_CTRadioAccessTechnologyLTE", 7),
    ("_PHImageResultRequestIDKey", 8),
    ("_PHImageManagerMaximumSize", 8),
    ("_PHImageResultIsInCloudKey", 8),
    ("_PHImageResultIsDegradedKey", 8),
    ("_PHImageCancelledKey", 8),
    ("_PHImageErrorKey", 8),
    ("_NSURLUbiquitousItemDownloadingStatusKey", 7),
    ("_NSURLUbiquitousItemDownloadingStatusNotDownloaded", 7),
    ("_UIContentSizeCategoryMedium", 7),
    ("_UIContentSizeCategorySmall", 7),
    ("_NSURLSessionDownloadTaskResumeData", 7),
    ("_UIApplicationOpenSettingsURLString", 8),
    ("_UIApplicationBackgroundRefreshStatusDidChangeNotification", 7),
    ("_UIActivityTypeAddToReadingList", 7),
    ("_UIActivityTypePostToFlickr", 7),
    ("_UIActivityTypePostToVimeo", 7),
    ("_UIActivityTypePostToTencentWeibo", 7),
    ("_NSDocumentTypeDocumentAttribute", 7),
    ("_NSHTMLTextDocumentType", 7),
    ("_NSPlainTextDocumentType", 7),
    ("_NSRTFTextDocumentType", 7),
    ("_NSRTFDTextDocumentType", 7),
    ("_NSCharacterEncodingDocumentAttribute", 7),
    ("_NSDefaultAttributesDocumentAttribute", 7),
    ("_NSBackgroundColorAttributeName", 6),
    ("_UIContentSizeCategoryExtraSmall", 7),
    ("_UIContentSizeCategoryLarge", 7),
    ("_UIContentSizeCategoryExtraLarge", 7),
    ("_UIContentSizeCategoryExtraExtraLarge", 7),
    ("_UIContentSizeCategoryExtraExtraExtraLarge", 7),
    ("_UIContentSizeCategoryAccessibilityMedium", 7),
    ("_UIContentSizeCategoryAccessibilityLarge", 7),
    ("_UIContentSizeCategoryAccessibilityExtraLarge", 7),
    ("_UIContentSizeCategoryAccessibilityExtraExtraLarge", 7),
    ("_UIContentSizeCategoryAccessibilityExtraExtraExtraLarge", 7),
    ("_UIContentSizeCategoryDidChangeNotification", 7),
    ("_UICollectionElementKindSectionHeader", 6),
    ("_UIActivityTypeAirDrop", 7),
    ("_WKWebsiteDataTypeCookies", 9),
    ("_WKWebsiteDataTypeDiskCache", 9),
    ("_WKWebsiteDataTypeMemoryCache", 9),
    ("_WKWebsiteDataTypeLocalStorage", 9),
    ("_WKWebsiteDataTypeSessionStorage", 9),
    ("_kCGColorSpaceSRGB", 9),
    ("_kCGColorSpaceExtendedSRGB", 10),
    ("_kCGColorSpaceExtendedLinearSRGB", 10),
    ("_kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly", 8),
    ("_kSecAttrSynchronizable", 7),
    ("_kSecAttrSynchronizableAny", 7),
    ("_kSecUseNoAuthenticationUI", 8),
    ("_kSecUseOperationPrompt", 8),
    ("_kSecTrustInfoExtendedValidationKey", 7),
    ("_SecTrustCopyInfo", 7),
    ("_UIApplicationUserDidTakeScreenshotNotification", 7),
    ("_NSURLSessionTransferSizeUnknown", 7),
    ("_CTRadioAccessTechnologyGPRS", 7),
    ("_CTRadioAccessTechnologyWCDMA", 7),
    ("_CTRadioAccessTechnologyHSDPA", 7),
    ("_CTRadioAccessTechnologyHSUPA", 7),
    ("_CTRadioAccessTechnologyCDMA1x", 7),
    ("_CTRadioAccessTechnologyCDMAEVDORev0", 7),
    ("_CTRadioAccessTechnologyCDMAEVDORevA", 7),
    ("_CTRadioAccessTechnologyCDMAEVDORevB", 7),
    ("_CTRadioAccessTechnologyeHRPD", 7),
    ("_SKStoreProductParameterCampaignToken", 8),
    ("_SKStoreProductParameterProviderToken", 8),
    ("_UIApplicationOpenURLOptionsAnnotationKey", 9),
    ("_UIApplicationOpenURLOptionsSourceApplicationKey", 9),
    ("_UIFontTextStyleBody", 7),
    ("_UIFontTextStyleHeadline", 7),
    ("_UIFontTextStyleSubheadline", 7),
    ("_UIFontTextStyleFootnote", 7),
    ("_UIFontTextStyleCaption1", 7),
    ("_UIFontTextStyleCaption2", 7),
    ("_UIFontTextStyleCallout", 9),
    ("_UIFontTextStyleTitle1", 9),
    ("_UIFontTextStyleTitle2", 9),
    ("_UIFontTextStyleTitle3", 9),
    ("_UIFontTextStyleLargeTitle", 11),
    ("UIFontDescriptor", 7),
    ("NSTextContainer", 7),
    ("NSLayoutAnchor", 9),
    ("NSLayoutXAxisAnchor", 9),
    ("NSLayoutYAxisAnchor", 9),
    ("NSLayoutDimension", 9),
    ("_UITransitionContextFromViewControllerKey", 7),
    ("_UITransitionContextToViewControllerKey", 7),
    ("CAMetalLayer", 8),
    ("MTLDepthStencilDescriptor", 8),
    ("MTLRenderPassDescriptor", 8),
    ("MTLRenderPipelineDescriptor", 8),
    ("MTLSamplerDescriptor", 8),
    ("MTLTextureDescriptor", 8),
    ("MTLVertexDescriptor", 8),
    ("_MTLCreateSystemDefaultDevice", 8),
    ("_CVMetalTextureCacheCreate", 8),
    ("_CVMetalTextureCacheCreateTextureFromImage", 8),
    ("_CVMetalTextureCacheFlush", 8),
    ("_CVMetalTextureGetTexture", 8),
    ("_CVMetalTextureIsFlipped", 8),
    ("_glGetProgramBinary", 7),
    ("_glProgramBinary", 7),
    ("_MTAudioProcessingTapCreate", 6),
    ("_MTAudioProcessingTapGetStorage", 6),
    ("_MTAudioProcessingTapGetSourceAudio", 6),
];

fn weak_class_fallback(m: &mut Machine, symbol: &str) -> Option<GuestPtr> {
    let (class, meta) = match symbol.strip_prefix("_OBJC_CLASS_$_") {
        Some(c) => (c, false),
        None => (symbol.strip_prefix("_OBJC_METACLASS_$_")?, true),
    };
    let cls = crate::objc::unimplemented_class(m, class);
    let addr = if meta { m.objc.metaclass_of(cls) } else { cls };
    m.dyld.symbols.insert(symbol.to_string(), addr);
    Some(addr)
}

pub fn minimum_os_major(m: &Machine) -> u32 {
    m.bundle.string("MinimumOSVersion").and_then(|v| v.split('.').next()?.parse().ok()).unwrap_or(3)
}

pub fn absent_on_ios5(m: &Machine, symbol: &str) -> bool {
    let class = symbol.strip_prefix("_OBJC_CLASS_$_").or_else(|| symbol.strip_prefix("_OBJC_METACLASS_$_"));
    let name = class.unwrap_or(symbol);
    let min = minimum_os_major(m);
    ABSENT_ON_IOS5.iter().any(|(n, since)| (*n == symbol || *n == name) && (min < *since || only_declared(m, name)))
}

fn only_declared(m: &Machine, name: &str) -> bool {
    let Some(cls) = m.objc.class_named(name) else { return false };
    let empty = |c: crate::objc::Class| m.objc.classes.get(&c).is_some_and(|i| i.host && i.methods.is_empty());
    empty(cls) && empty(m.objc.metaclass_of(cls))
}

fn apply_bind(m: &mut Machine, who: Option<usize>, b: &BindAction) -> Result<(), String> {
    let addr = segment_base(m, who, b.segment_index)? + b.segment_offset as u32;
    if b.weak_import && absent_on_ios5(m, &b.symbol) {
        m.mem_mut().write_u32(addr, 0);
        return Ok(());
    }
    let target = match resolve_import(m, who, b.dylib_ordinal, &b.symbol) {
        Ok(t) => t,
        Err(e) if b.weak_import => weak_class_fallback(m, &b.symbol).ok_or_else(|| format!("{e} (weak import)"))?,
        Err(e) => return Err(e),
    };
    let value = (target as i64 + b.addend) as u32;
    m.mem_mut().write_u32(addr, value);
    Ok(())
}

fn local_definition(m: &Machine, name: &str) -> Option<GuestPtr> {
    m.dyld.local.get(name).copied()
}

fn patch_mov_imm(word: u32, imm: u32) -> Option<u32> {
    let hw1 = word & 0xffff;
    if matches!(hw1 & 0xfbf0, 0xf240 | 0xf2c0) {
        let hw1 = (hw1 & 0xfbf0) | ((imm >> 12) & 0xf) | (((imm >> 11) & 1) << 10);
        let hw2 = ((word >> 16) & 0x8f00) | (((imm >> 8) & 7) << 12) | (imm & 0xff);
        return Some(hw1 | (hw2 << 16));
    }
    if matches!(word & 0x0ff0_0000, 0x0300_0000 | 0x0340_0000) {
        return Some((word & 0xfff0_f000) | ((imm >> 12) << 16) | (imm & 0xfff));
    }
    None
}

fn is_mov_high(word: u32) -> bool {
    (word & 0xfbf0) == 0xf2c0 || (word & 0x0ff0_0000) == 0x0340_0000
}

fn weak_definition(m: &mut Machine, who: Option<usize>, symbol: &str) -> Result<(Option<GuestPtr>, GuestPtr), String> {
    let Some(i) = who else {
        let own = local_definition(m, symbol);
        return Ok((own, resolve_symbol(m, symbol)?));
    };
    let own = m.dyld.libraries[i].exports.get(symbol).copied();
    let earlier = m.dyld.local.get(symbol).copied().or_else(|| m.dyld.libraries.iter().find_map(|l| l.exports.get(symbol).copied()));
    match earlier.or(own) {
        Some(t) => Ok((own, t)),
        None => Ok((own, resolve_symbol(m, symbol)?)),
    }
}

fn apply_weak_bind(m: &mut Machine, who: Option<usize>, b: &BindAction) -> Result<(), String> {
    let addr = segment_base(m, who, b.segment_index)? + b.segment_offset as u32;
    let (own, target) = weak_definition(m, who, &b.symbol)?;
    if own == Some(target) {
        return Ok(());
    }
    let value = (target as i64 + b.addend) as u32;
    let word = m.mem().read_u32(addr);
    let points_to_own = own.is_some_and(|o| word == (o as i64 + b.addend) as u32);
    if own.is_none() || points_to_own {
        m.mem_mut().write_u32(addr, value);
        return Ok(());
    }
    let half = if is_mov_high(word) { value >> 16 } else { value & 0xffff };
    match patch_mov_imm(word, half) {
        Some(patched) => {
            m.mem_mut().write_u32(addr, patched);
            Ok(())
        }
        None => Err(format!("weak bind of {} at {addr:#x} is neither a pointer nor a movw/movt instruction", b.symbol)),
    }
}

fn bind_compressed(m: &mut Machine, who: Option<usize>, errors: &mut Vec<String>) {
    let image = match who {
        None => &m.dyld.image,
        Some(i) => &m.dyld.libraries[i].image,
    };
    let binds: Vec<BindAction> = image.binds.iter().chain(image.lazy_binds.iter()).cloned().collect();
    let weak = image.weak_binds.clone();
    let prefix = who.map(|i| format!("{}: ", m.dyld.libraries[i].path)).unwrap_or_default();
    for b in &binds {
        if let Err(e) = apply_bind(m, who, b) {
            errors.push(format!("{prefix}{e}"));
        }
    }
    for b in &weak {
        if let Err(e) = apply_weak_bind(m, who, b) {
            errors.push(format!("{prefix}{e}"));
        }
    }
}

enum Prebinding {
    None,
    Symbol(u32),
    WeakDefinition(u32, u8),
}

fn relocation_addend(sections: &[appemulon_macho::Section], current: u32, prebinding: Prebinding) -> u32 {
    match prebinding {
        Prebinding::None => current,
        Prebinding::Symbol(value) => current.wrapping_sub(value),
        Prebinding::WeakDefinition(value, sect) => {
            let in_section = sections
                .get((sect as usize).wrapping_sub(1))
                .is_some_and(|s| (s.addr..s.addr + s.size).contains(&((current & !1) as u64)));
            if current == value || in_section {
                current.wrapping_sub(value)
            } else {
                0
            }
        }
    }
}

pub fn bind_all(m: &mut Machine) -> Result<(), String> {
    let mut errors = Vec::new();
    for i in 0..m.dyld.libraries.len() {
        bind_compressed(m, Some(i), &mut errors);
    }
    if m.dyld.image.dyld_info.is_some() {
        bind_compressed(m, None, &mut errors);
    } else {
        let sections = m.dyld.image.sections.clone();
        let indirect = m.dyld.image.indirect_syms.clone();
        for sect in sections {
            if !(sect.is_lazy_symbol_ptrs() || sect.is_non_lazy_symbol_ptrs()) {
                continue;
            }
            for i in 0..(sect.size / 4) {
                let ind = indirect
                    .get(sect.reserved1 as usize + i as usize)
                    .copied()
                    .unwrap_or(0x8000_0000);
                if ind & 0xc000_0000 != 0 {
                    continue;
                }
                let Some(sym) = m.dyld.image.symbols.get(ind as usize) else {
                    continue;
                };
                let name = sym.name.clone();
                let weak = sym.n_desc & 0x40 != 0;
                let ordinal = (sym.n_desc >> 8) as i8 as i32;
                let slot = (sect.addr + i * 4) as u32;
                match resolve_import(m, None, ordinal, &name) {
                    Ok(target) => m.mem_mut().write_u32(slot, target),
                    Err(_) if weak && absent_on_ios5(m, &name) => m.mem_mut().write_u32(slot, 0),
                    Err(e) => match if weak { weak_class_fallback(m, &name) } else { None } {
                        Some(t) => m.mem_mut().write_u32(slot, t),
                        None => errors.push(e),
                    },
                }
            }
        }
        let base = m.dyld.image.segments.first().map(|s| s.vmaddr as u32).unwrap_or(0);
        let relocs = m.dyld.image.ext_relocs.clone();
        let prebound = m.dyld.image.is_prebound();
        for r in relocs {
            if !r.external {
                continue;
            }
            if r.kind != 0 || r.length != 2 || r.pcrel {
                errors.push(format!("unsupported external relocation type {} length {} pcrel {} at {:#x}", r.kind, r.length, r.pcrel, r.address));
                continue;
            }
            let Some(sym) = m.dyld.image.symbols.get(r.symbol as usize) else {
                errors.push(format!("external relocation at {:#x} names missing symbol {}", r.address, r.symbol));
                continue;
            };
            let name = sym.name.clone();
            let weak = sym.n_desc & 0x40 != 0;
            let ordinal = (sym.n_desc >> 8) as i8 as i32;
            let value = sym.n_value as u32 | ((sym.n_desc & 0x0008) != 0) as u32;
            let prebinding = if !prebound {
                Prebinding::None
            } else if sym.is_defined_sect() && sym.n_desc & 0x0080 != 0 {
                Prebinding::WeakDefinition(value, sym.n_sect)
            } else {
                Prebinding::Symbol(value)
            };
            let slot = base.wrapping_add(r.address);
            match resolve_import(m, None, ordinal, &name) {
                Ok(target) => {
                    let addend = relocation_addend(&m.dyld.image.sections, m.mem().read_u32(slot), prebinding);
                    m.mem_mut().write_u32(slot, addend.wrapping_add(target));
                }
                Err(_) if weak && absent_on_ios5(m, &name) => {}
                Err(e) => errors.push(e),
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        errors.sort();
        errors.dedup();
        Err(format!("unresolved imports:\n  {}", errors.join("\n  ")))
    }
}

const LIBRARY_ALIGN: u64 = 0x1_0000;

fn join_path(dir: &str, rest: &str) -> String {
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for p in rest.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

fn parent_dir(path: &str) -> String {
    path.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default()
}

pub fn expand_rpath(rpath: &str, loader_dir: &str) -> Option<String> {
    if let Some(rest) = rpath.strip_prefix("@executable_path") {
        Some(join_path("", rest))
    } else { rpath.strip_prefix("@loader_path").map(|rest| join_path(loader_dir, rest)) }
}

pub fn resolve_install_path(name: &str, loader_dir: &str, rpaths: &[String], exists: &dyn Fn(&str) -> bool) -> Option<String> {
    if let Some(rest) = name.strip_prefix("@executable_path/") {
        return Some(join_path("", rest)).filter(|p| exists(p));
    }
    if let Some(rest) = name.strip_prefix("@loader_path/") {
        return Some(join_path(loader_dir, rest)).filter(|p| exists(p));
    }
    if let Some(rest) = name.strip_prefix("@rpath/") {
        return rpaths.iter().map(|r| join_path(r, rest)).find(|p| exists(p));
    }
    None
}

fn is_embedded_reference(name: &str) -> bool {
    name.starts_with('@')
}

struct Loader<'a> {
    root: &'a Path,
    loaded: Vec<(String, MachOImage, Vec<Option<usize>>)>,
    visiting: Vec<String>,
}

impl Loader<'_> {
    fn exists(&self, rel: &str) -> bool {
        !rel.is_empty() && {
            let path = self.root.join(rel);
            crate::payload::ensure(&path);
            path.is_file()
        }
    }

    fn deps(&mut self, image: &MachOImage, path: &str, inherited: &[String]) -> Result<Vec<Option<usize>>, String> {
        let dir = parent_dir(path);
        let mut rpaths: Vec<String> = image.rpaths.iter().filter_map(|r| expand_rpath(r, &dir)).collect();
        rpaths.extend(inherited.iter().cloned());
        let mut out = Vec::new();
        for d in &image.dylibs {
            if !is_embedded_reference(&d.name) {
                out.push(None);
                continue;
            }
            let found = resolve_install_path(&d.name, &dir, &rpaths, &|p| self.exists(p));
            let Some(rel) = found else {
                if !d.weak {
                    let who = if path.is_empty() { "the main executable".to_string() } else { path.to_string() };
                    eprintln!("dyld: Library not loaded: {}\n  Referenced from: {who}\n  Reason: image not found, its imports stay unresolved", d.name);
                }
                out.push(None);
                continue;
            };
            out.push(Some(self.load(&rel, &rpaths)?));
        }
        Ok(out)
    }

    fn load(&mut self, rel: &str, inherited: &[String]) -> Result<usize, String> {
        if let Some(i) = self.loaded.iter().position(|(p, _, _)| p == rel) {
            return Ok(i);
        }
        if self.visiting.iter().any(|p| p == rel) {
            return Err(format!("embedded libraries depend on each other in a cycle through {rel}"));
        }
        let path = self.root.join(rel);
        crate::payload::ensure(&path);
        let image = MachOImage::load_file(&path).map_err(|e| format!("cannot load embedded library {rel}: {e}"))?;
        image.ensure_decrypted().map_err(|e| format!("cannot load embedded library {rel}: {e}"))?;
        if !image.cpu.is_arm32() || !image.is_dylib() {
            return Err(format!("embedded library {rel} has no 32-bit ARM dynamic library slice"));
        }
        if image.dyld_info.is_none() && !image.rebases.is_empty() {
            return Err(format!("embedded library {rel} has no compressed dyld info and cannot be relocated"));
        }
        self.visiting.push(rel.to_string());
        let deps = self.deps(&image, rel, inherited)?;
        self.visiting.pop();
        self.loaded.push((rel.to_string(), image, deps));
        Ok(self.loaded.len() - 1)
    }
}

pub fn exports_of(image: &MachOImage) -> HashMap<String, GuestPtr> {
    let mut out = HashMap::new();
    for s in &image.symbols {
        if s.is_defined_sect() && s.is_external() && s.n_type & 0x10 == 0 && !s.name.is_empty() {
            out.entry(s.name.clone()).or_insert(s.n_value as u32 | ((s.n_desc & 0x0008) != 0) as u32);
        }
    }
    out
}

pub fn load_libraries(root: &Path, main: &MachOImage) -> Result<(Vec<Library>, Vec<Option<usize>>), String> {
    let mut loader = Loader { root, loaded: Vec::new(), visiting: Vec::new() };
    let main_deps = loader.deps(main, "", &[])?;
    let mut next = main.vm_range().1.div_ceil(LIBRARY_ALIGN) * LIBRARY_ALIGN;
    let mut libraries = Vec::new();
    for (path, mut image, deps) in loader.loaded {
        let (lo, hi) = image.vm_range();
        let slide = next.wrapping_sub(lo);
        let end = next + (hi - lo);
        if end > crate::TRAMPOLINE_BASE as u64 {
            return Err(format!("embedded library {path} does not fit below {:#x}", crate::TRAMPOLINE_BASE));
        }
        image.slide(slide);
        next = end.div_ceil(LIBRARY_ALIGN) * LIBRARY_ALIGN;
        let exports = exports_of(&image);
        libraries.push(Library { path, image, slide: slide as u32, deps, exports });
    }
    Ok((libraries, main_deps))
}

fn map_segments(m: &mut Machine, segments: &[appemulon_macho::Segment], data: &[u8]) {
    for seg in segments {
        if seg.name == "__PAGEZERO" || seg.vmsize == 0 {
            continue;
        }
        let start = seg.fileoff as usize;
        let end = (start + seg.filesize as usize).min(data.len());
        if end > start {
            m.mem_mut().write_bytes(seg.vmaddr as u32, &data[start..end]);
        }
    }
}

fn rebase_library(m: &mut Machine, index: usize) -> Result<(), String> {
    let lib = &m.dyld.libraries[index];
    let slide = lib.slide;
    let mut fixups = Vec::new();
    for r in &lib.image.rebases {
        let seg = lib.image.segments.get(r.segment_index as usize).ok_or_else(|| format!("{}: rebase in bad segment {}", lib.path, r.segment_index))?;
        if !matches!(r.rebase_type, 1 | 2) {
            return Err(format!("{}: rebase type {} is not supported", lib.path, r.rebase_type));
        }
        fixups.push((seg.vmaddr + r.segment_offset) as u32);
    }
    for addr in fixups {
        let v = m.mem().read_u32(addr).wrapping_add(slide);
        m.mem_mut().write_u32(addr, v);
    }
    Ok(())
}

fn segment_base(m: &Machine, who: Option<usize>, index: u8) -> Result<u32, String> {
    let image = match who {
        None => &m.dyld.image,
        Some(i) => &m.dyld.libraries[i].image,
    };
    image.segments.get(index as usize).map(|s| s.vmaddr as u32).ok_or_else(|| format!("bind to bad segment {index}"))
}

fn library_export(m: &Machine, index: usize, symbol: &str) -> Result<GuestPtr, String> {
    let lib = &m.dyld.libraries[index];
    lib.exports.get(symbol).copied().ok_or_else(|| format!("Symbol not found: {symbol} (expected in {})", lib.path))
}

fn resolve_import(m: &mut Machine, who: Option<usize>, ordinal: i32, symbol: &str) -> Result<GuestPtr, String> {
    let deps = match who {
        None => &m.dyld.main_deps,
        Some(i) => &m.dyld.libraries[i].deps,
    };
    let target = match ordinal {
        0 => who,
        n if n > 0 => deps.get(n as usize - 1).copied().flatten(),
        _ => None,
    };
    if let Some(i) = target {
        return library_export(m, i, symbol);
    }
    if ordinal == -1 && who.is_some() {
        return m.dyld.local.get(symbol).copied().ok_or_else(|| format!("Symbol not found: {symbol} (expected in the main executable)"));
    }
    resolve_symbol(m, symbol)
}

fn flat_library_export(m: &Machine, symbol: &str) -> Option<GuestPtr> {
    m.dyld.libraries.iter().find_map(|l| l.exports.get(symbol).copied())
}

pub fn library_for_header(m: &Machine, header: GuestPtr) -> Option<usize> {
    m.dyld.libraries.iter().position(|l| l.image.segments.iter().any(|s| s.name == "__TEXT" && s.vmaddr as u32 == header))
}

pub fn image_slide_for_header(m: &Machine, header: GuestPtr) -> u32 {
    library_for_header(m, header).map(|i| m.dyld.libraries[i].slide).unwrap_or(0)
}

pub fn text_base(image: &MachOImage) -> GuestPtr {
    image.segments.iter().find(|s| s.name == "__TEXT").map(|s| s.vmaddr as u32).unwrap_or(0x1000)
}

pub fn image_headers(m: &Machine) -> Vec<(GuestPtr, u32, String)> {
    let mut out = vec![(text_base(&m.dyld.image), 0, String::new())];
    for l in &m.dyld.libraries {
        out.push((text_base(&l.image), l.slide, l.path.clone()));
    }
    out
}

pub fn image_containing(m: &Machine, addr: GuestPtr) -> Option<Option<usize>> {
    let inside = |img: &MachOImage| img.segments.iter().any(|s| s.name != "__PAGEZERO" && (s.vmaddr..s.vmaddr + s.vmsize).contains(&(addr as u64)));
    if inside(&m.dyld.image) {
        return Some(None);
    }
    m.dyld.libraries.iter().position(|l| inside(&l.image)).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use appemulon_macho::Section;

    #[test]
    fn skipped_unimplemented_calls_return_zero_and_are_reported_once() {
        let mut b = crate::testbench::Bench::new();
        b.m.options.skip_unimplemented = true;
        assert_eq!(b.call("_NoSuchFunctionAnywhere", &[5, 6]), (0, 0));
        assert_eq!(b.call("_NoSuchFunctionAnywhere", &[7]), (0, 0));
        let s = b.string("text");
        assert_eq!(b.msg(s, "noSuchSelectorAnywhere:", &[1]), 0);
        let mut seen: Vec<String> = b.m.options.unimplemented.iter().cloned().collect();
        seen.sort();
        assert_eq!(seen.len(), 2);
        assert!(seen[0].starts_with("-[") && seen[0].ends_with(" noSuchSelectorAnywhere:]"));
        assert_eq!(seen[1], "_NoSuchFunctionAnywhere");
    }

    #[test]
    fn install_names_resolve_inside_the_bundle() {
        let files = ["Frameworks/A.framework/A", "Frameworks/libswiftCore.dylib", "Frameworks/A.framework/Frameworks/libInner.dylib"];
        let exists = |p: &str| files.contains(&p);
        let main_rpaths: Vec<String> = ["@executable_path/Frameworks"].iter().filter_map(|r| expand_rpath(r, "")).collect();
        assert_eq!(main_rpaths, vec!["Frameworks".to_string()]);
        assert_eq!(resolve_install_path("@rpath/A.framework/A", "", &main_rpaths, &exists).as_deref(), Some("Frameworks/A.framework/A"));
        assert_eq!(resolve_install_path("@executable_path/Frameworks/libswiftCore.dylib", "", &[], &exists).as_deref(), Some("Frameworks/libswiftCore.dylib"));
        let a_dir = "Frameworks/A.framework";
        let mut a_rpaths: Vec<String> = ["@loader_path/Frameworks", "@executable_path/Frameworks"].iter().filter_map(|r| expand_rpath(r, a_dir)).collect();
        a_rpaths.extend(main_rpaths.iter().cloned());
        assert_eq!(resolve_install_path("@rpath/libInner.dylib", a_dir, &a_rpaths, &exists).as_deref(), Some("Frameworks/A.framework/Frameworks/libInner.dylib"));
        assert_eq!(resolve_install_path("@rpath/libswiftCore.dylib", a_dir, &a_rpaths, &exists).as_deref(), Some("Frameworks/libswiftCore.dylib"));
        assert_eq!(resolve_install_path("@loader_path/../libswiftCore.dylib", a_dir, &[], &exists).as_deref(), Some("Frameworks/libswiftCore.dylib"));
        assert_eq!(resolve_install_path("@rpath/Missing.dylib", "", &main_rpaths, &exists), None);
        assert_eq!(resolve_install_path("/usr/lib/libobjc.A.dylib", "", &main_rpaths, &exists), None);
        assert!(is_embedded_reference("@rpath/A"));
        assert!(!is_embedded_reference("/System/Library/Frameworks/UIKit.framework/UIKit"));
    }

    #[test]
    fn slid_images_export_their_public_symbols() {
        let mut image = crate::testbench::empty_image();
        image.filetype = 6;
        image.segments.push(appemulon_macho::Segment { name: "__TEXT".into(), vmaddr: 0, vmsize: 0x2000, fileoff: 0, filesize: 0, prot: 5 });
        let sym = |name: &str, n_type: u8, n_value: u64, n_desc: u16| appemulon_macho::Symbol { name: name.into(), n_type, n_sect: 1, n_desc, n_value };
        image.symbols.push(sym("_public", 0x0f, 0x100, 0x0008));
        image.symbols.push(sym("_hidden", 0x1f, 0x200, 0));
        image.symbols.push(sym("_local", 0x0e, 0x300, 0));
        image.slide(0x0200_0000);
        assert_eq!(image.vm_range(), (0x0200_0000, 0x0200_2000));
        let e = exports_of(&image);
        assert_eq!(e.get("_public").copied(), Some(0x0200_0101));
        assert!(!e.contains_key("_hidden"));
        assert!(!e.contains_key("_local"));
    }

    fn section(addr: u64, size: u64) -> Section {
        Section { name: "__text".into(), segname: "__TEXT".into(), addr, size, offset: 0, flags: 0, reserved1: 0, reserved2: 0 }
    }

    #[test]
    fn prebound_external_relocation_to_a_weak_definition_keeps_only_the_addend() {
        let sections = [section(0x2000, 0x1000), section(0x9000, 0x100)];
        assert_eq!(relocation_addend(&sections, 0x24a8, Prebinding::WeakDefinition(0x24a8, 1)), 0);
        assert_eq!(relocation_addend(&sections, 0x24b0, Prebinding::WeakDefinition(0x24a8, 1)), 8);
        assert_eq!(relocation_addend(&sections, 0x24a9, Prebinding::WeakDefinition(0x24a9, 1)), 0);
        assert_eq!(relocation_addend(&sections, 0x9010, Prebinding::WeakDefinition(0x24a8, 1)), 0);
    }

    #[test]
    fn prebound_external_relocation_subtracts_the_prebound_address() {
        assert_eq!(relocation_addend(&[], 0x3000_0010, Prebinding::Symbol(0x3000_0000)), 0x10);
    }

    #[test]
    fn external_relocation_in_an_image_that_is_not_prebound_adds_the_stored_value() {
        assert_eq!(relocation_addend(&[], 0, Prebinding::None), 0);
        assert_eq!(relocation_addend(&[], 12, Prebinding::None), 12);
    }
}
