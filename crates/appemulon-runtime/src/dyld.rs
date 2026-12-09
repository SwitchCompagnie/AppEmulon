use crate::{frameworks, HostFn, Machine, TRAMPOLINE_BASE, TRAMPOLINE_SIZE};
use appemulon_cpu::{GuestPtr, Memory};
use appemulon_macho::{BindAction, MachOImage};
use std::collections::HashMap;

const SVC_ARM: u32 = 0xef00_0000;
const BX_LR: u32 = 0xe12f_ff1e;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct HostFnEntry {
    pub name: String,
    #[serde(with = "crate::savestate::code")]
    pub f: HostFn,
}

pub struct Dyld {
    pub image: MachOImage,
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
        if (TRAMPOLINE_BASE..TRAMPOLINE_BASE + TRAMPOLINE_SIZE).contains(&addr) && addr % 8 == 0 {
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

    pub fn initializers(&self, mem: &Memory) -> Vec<GuestPtr> {
        let mut out = Vec::new();
        for s in &self.image.sections {
            if s.section_type() == 0x9 {
                for i in 0..(s.size / 4) as u32 {
                    out.push(mem.read_u32(s.addr as u32 + i * 4));
                }
            }
        }
        out
    }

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

pub fn map_image(m: &mut Machine) {
    let segs = m.dyld.image.segments.clone();
    for seg in &segs {
        if seg.name == "__PAGEZERO" || seg.vmsize == 0 {
            continue;
        }
        let start = seg.fileoff as usize;
        let end = (start + seg.filesize as usize).min(m.dyld.image.slice_data.len());
        if end > start {
            let bytes = m.dyld.image.slice_data[start..end].to_vec();
            m.mem_mut().write_bytes(seg.vmaddr as u32, &bytes);
        }
    }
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
    m.crash(&format!(
        "called unimplemented function {name} from {}",
        m.dyld.describe_addr(m.cpu.lr())
    ));
}

pub fn lookup_existing(m: &mut Machine, name: &str) -> Option<GuestPtr> {
    let known = m.dyld.symbols.contains_key(name)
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
    let addr = if let Some(class) = name.strip_prefix("_OBJC_CLASS_$_") {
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
        let p = m.alloc_static(code.len() as u32 * 4);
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

fn apply_bind(m: &mut Machine, b: &BindAction) -> Result<(), String> {
    let seg = m
        .dyld
        .image
        .segments
        .get(b.segment_index as usize)
        .ok_or_else(|| format!("bind to bad segment {}", b.segment_index))?;
    let addr = (seg.vmaddr + b.segment_offset) as u32;
    if b.weak_import && absent_on_ios5(m, &b.symbol) {
        m.mem_mut().write_u32(addr, 0);
        return Ok(());
    }
    let target = match resolve_symbol(m, &b.symbol) {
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

fn apply_weak_bind(m: &mut Machine, b: &BindAction) -> Result<(), String> {
    let seg = m
        .dyld
        .image
        .segments
        .get(b.segment_index as usize)
        .ok_or_else(|| format!("weak bind to bad segment {}", b.segment_index))?;
    let addr = (seg.vmaddr + b.segment_offset) as u32;
    let own = local_definition(m, &b.symbol);
    let target = resolve_symbol(m, &b.symbol)?;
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

pub fn bind_all(m: &mut Machine) -> Result<(), String> {
    let mut errors = Vec::new();
    if m.dyld.image.dyld_info.is_some() {
        let binds: Vec<BindAction> = m
            .dyld
            .image
            .binds
            .iter()
            .chain(m.dyld.image.lazy_binds.iter())
            .cloned()
            .collect();
        for b in &binds {
            if let Err(e) = apply_bind(m, b) {
                errors.push(e);
            }
        }
        let weak = m.dyld.image.weak_binds.clone();
        for b in &weak {
            if let Err(e) = apply_weak_bind(m, b) {
                errors.push(e);
            }
        }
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
                let slot = (sect.addr + i * 4) as u32;
                match resolve_symbol(m, &name) {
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
            let slot = base.wrapping_add(r.address);
            match resolve_symbol(m, &name) {
                Ok(target) => {
                    let v = m.mem().read_u32(slot).wrapping_add(target);
                    m.mem_mut().write_u32(slot, v);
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
