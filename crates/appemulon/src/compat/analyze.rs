use super::ipa;
use super::observe::{self, LoadError, METHOD_PREFIX};
use appemulon_macho::MachOImage;
use appemulon_runtime::{Bundle, Machine};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Analysis {
    pub load_error: Option<LoadError>,
    pub missing: Vec<String>,
    pub engines: Vec<String>,
    pub sdks: Vec<String>,
    pub online: Vec<String>,
    pub subsystems: Vec<String>,
}

type Table = &'static [(&'static str, &'static [&'static str])];

const ENGINES: Table = &[
    ("Unity (IL2CPP)", &["il2cpp_init", "global-metadata.dat"]),
    ("Unity (Mono)", &["mono_jit_init", "Managed/Assembly-CSharp.dll"]),
    ("Unity", &["UnitySendMessage", "UnityAppController", "unity default resources"]),
    ("cocos2d", &["CCDirector", "N7cocos2d"]),
    ("Marmalade (S3E)", &["s3eDevice", "s3eConfig", "s3eFile", ".s3e\n"]),
    ("Gameloft engine", &["Gameloft", "gameloft", "GLLiveLib", "glwebtools"]),
    ("Unreal Engine", &["UnrealEngine", "Unreal Engine", "UE4Game", "UDKGame"]),
    ("Sparrow", &["SPStage", "SPDisplayObject"]),
    ("Corona", &["CoronaLua", "CoronaRuntime"]),
    ("Adobe AIR", &["FlashRuntimeExtensions", "AIRSDK"]),
    ("Torque", &["TorqueEngine", "torque2d"]),
];

const SDKS: Table = &[
    ("OpenFeint", &["OpenFeint"]),
    ("Game Center", &["_OBJC_CLASS_$_GKLocalPlayer"]),
    ("Flurry", &["FlurryAnalytics", "FlurryAgent", "FlurryAds"]),
    ("AdMob", &["GADBannerView", "GADInterstitial", "AdMobView"]),
    ("iAd", &["_OBJC_CLASS_$_ADBannerView", "_OBJC_CLASS_$_ADInterstitialAd"]),
    ("Chartboost", &["Chartboost"]),
    ("Tapjoy", &["TapjoyConnect", "TJCOffers", "Tapjoy"]),
    ("AdColony", &["AdColony"]),
    ("MoPub", &["MPAdView", "MPInterstitialAdController"]),
    ("Millennial Media", &["MMAdView", "MillennialMedia"]),
    ("InMobi", &["IMBanner", "InMobi"]),
    ("Vungle", &["VungleSDK"]),
    ("PlayHaven", &["PlayHaven", "PHPublisherContentRequest"]),
    ("Facebook", &["FBSession", "FBSDKCoreKit", "FBRequest"]),
    ("Crashlytics", &["Crashlytics"]),
    ("Google Analytics", &["GANTracker", "GAITracker", "GoogleAnalytics"]),
    ("Kontagent", &["Kontagent"]),
    ("Burstly", &["Burstly"]),
    ("Fyber", &["SponsorPay", "FyberSDK"]),
    ("AppsFlyer", &["AppsFlyer"]),
    ("Localytics", &["Localytics"]),
    ("HockeyApp", &["BITHockeyManager"]),
];

const ONLINE: Table = &[
    ("login screen", &["LoginViewController", "LoginController", "SignInViewController"]),
    ("WebSocket", &["SRWebSocket", "SocketRocket"]),
    ("TCP sockets", &["GCDAsyncSocket", "AsyncSocket"]),
    ("Photon", &["ExitGames", "PhotonPeer"]),
    ("SmartFoxServer", &["SmartFox"]),
    ("Parse", &["PFUser", "PFObject"]),
    ("GameSparks", &["GameSparks"]),
    ("PlayFab", &["PlayFab"]),
    ("Zynga", &["ZyngaSession", "Zynga"]),
    ("Mobage", &["Mobage"]),
    ("GREE", &["GreePlatform"]),
];

const SUBSYSTEMS: Table = &[
    ("OpenGL ES 2", &["_glCreateShader", "_glUseProgram", "_glVertexAttribPointer"]),
    ("OpenGL ES 1", &["_glMatrixMode", "_glVertexPointer", "_glTexEnvi", "_glTexEnvf"]),
    ("OpenAL", &["_alGenSources", "_alcOpenDevice"]),
    ("Audio Queue", &["_AudioQueueNewOutput"]),
    ("Audio Unit", &["_AudioComponentInstanceNew", "_AudioUnitInitialize", "_AudioOutputUnitStart"]),
    ("Audio files", &["_ExtAudioFileOpenURL", "_AudioFileOpenURL", "_AudioFileOpenWithCallbacks"]),
    ("AVAudioPlayer", &["_OBJC_CLASS_$_AVAudioPlayer"]),
    ("System sounds", &["_AudioServicesCreateSystemSoundID", "_AudioServicesPlaySystemSound"]),
    ("Microphone", &["_OBJC_CLASS_$_AVAudioRecorder", "_AudioQueueNewInput"]),
    ("Camera", &["_OBJC_CLASS_$_AVCaptureSession", "_OBJC_CLASS_$_UIImagePickerController"]),
    ("Video", &["_OBJC_CLASS_$_MPMoviePlayerController", "_OBJC_CLASS_$_MPMoviePlayerViewController", "_OBJC_CLASS_$_AVPlayer", "_OBJC_CLASS_$_AVPlayerLayer"]),
    ("Music library", &["_OBJC_CLASS_$_MPMusicPlayerController", "_OBJC_CLASS_$_MPMediaQuery"]),
    ("StoreKit", &["_OBJC_CLASS_$_SKPaymentQueue", "_OBJC_CLASS_$_SKProductsRequest"]),
    ("Game Center", &["_OBJC_CLASS_$_GKLocalPlayer"]),
    ("HTTP", &["_OBJC_CLASS_$_NSURLConnection", "_OBJC_CLASS_$_NSURLSession", "_CFReadStreamCreateForHTTPRequest", "_CFHTTPMessageCreateRequest"]),
    ("Sockets", &["_socket", "_connect", "_CFSocketCreate", "_CFStreamCreatePairWithSocketToHost"]),
    ("Bonjour", &["_OBJC_CLASS_$_NSNetServiceBrowser", "_CFNetServiceCreate", "_DNSServiceBrowse"]),
    ("Reachability", &["_SCNetworkReachabilityCreateWithName", "_SCNetworkReachabilityCreateWithAddress"]),
    ("Security", &["_SecItemCopyMatching", "_SecTrustEvaluate", "_SecItemAdd"]),
    ("Motion", &["_OBJC_CLASS_$_UIAccelerometer", "_OBJC_CLASS_$_CMMotionManager"]),
    ("Location", &["_OBJC_CLASS_$_CLLocationManager"]),
    ("Web views", &["_OBJC_CLASS_$_UIWebView", "_OBJC_CLASS_$_WKWebView"]),
    ("Core Data", &["_OBJC_CLASS_$_NSManagedObjectContext"]),
    ("Core Text", &["_CTFramesetterCreateWithAttributedString", "_CTLineCreateWithAttributedString", "_CTFontCreateWithName"]),
    ("Game controllers", &["_OBJC_CLASS_$_GCController"]),
];

const CORE_PREFIXES: &[&str] = &["_UI", "_NS", "_CF", "_CG", "_CA", "_EAGL", "_gl", "_objc_", "_dispatch_", "_pthread_", "_kCF", "_kCA", "_kCG"];

fn tags(table: Table, hit: impl Fn(&str) -> bool) -> Vec<String> {
    table.iter().filter(|(_, needles)| needles.iter().any(|n| hit(n))).map(|(label, _)| label.to_string()).collect()
}

pub fn classify(imports: &HashSet<String>, text: &str, a: &mut Analysis) {
    let found = |n: &str| text.contains(n) || imports.contains(n);
    a.engines = tags(ENGINES, found);
    if a.engines.iter().any(|e| e.starts_with("Unity (")) {
        a.engines.retain(|e| e != "Unity");
    }
    a.sdks = tags(SDKS, found);
    a.online = tags(ONLINE, found);
    a.subsystems = tags(SUBSYSTEMS, |n| imports.contains(n));
}

pub fn is_core(item: &str) -> bool {
    !item.starts_with(METHOD_PREFIX) && CORE_PREFIXES.iter().any(|p| item.starts_with(p))
}

fn names(list: &[&String], shown: usize) -> String {
    let mut out = list.iter().take(shown).map(|s| s.as_str()).collect::<Vec<_>>().join(", ");
    if list.len() > shown {
        out.push_str(&format!(" and {} more", list.len() - shown));
    }
    out
}

pub fn predict(missing: &[String]) -> (u8, String) {
    let core: Vec<&String> = missing.iter().filter(|m| is_core(m)).collect();
    if !core.is_empty() {
        return (1, format!("Not run yet: loads, may stop: {} core functions not implemented ({})", core.len(), names(&core, 3)));
    }
    if missing.is_empty() {
        return (3, "Not run yet: loads, no missing features".into());
    }
    let all: Vec<&String> = missing.iter().collect();
    (2, format!("Not run yet: loads, {} features not implemented ({})", all.len(), names(&all, 3)))
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Drift {
    pub gone: Vec<String>,
    pub added: Vec<String>,
}

impl Drift {
    pub fn between(before: &[String], now: &[String]) -> Drift {
        let b: HashSet<&String> = before.iter().collect();
        let n: HashSet<&String> = now.iter().collect();
        Drift { gone: before.iter().filter(|x| !n.contains(x)).cloned().collect(), added: now.iter().filter(|x| !b.contains(x)).cloned().collect() }
    }

    pub fn is_empty(&self) -> bool {
        self.gone.is_empty() && self.added.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Reference,
    Changed,
    All,
    StaticOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    All,
    Asked,
    Reference,
    NeverRun,
    MoreMissing,
    FewerMissing,
}

impl Why {
    pub fn describe(self) -> &'static str {
        match self {
            Why::All => "--run-all",
            Why::Asked => "picked with --only",
            Why::Reference => "reference game",
            Why::NeverRun => "never run",
            Why::MoreMissing => "more missing features since its last run",
            Why::FewerMissing => "fewer missing features since its last run",
        }
    }
}

pub fn why_run(mode: Mode, asked: bool, reference: bool, ran_before: bool, drift: Option<&Drift>) -> Option<Why> {
    match mode {
        Mode::StaticOnly => return None,
        Mode::All => return Some(Why::All),
        _ => {}
    }
    if asked {
        return Some(Why::Asked);
    }
    if reference {
        return Some(Why::Reference);
    }
    if mode != Mode::Changed {
        return None;
    }
    if !ran_before {
        return Some(Why::NeverRun);
    }
    match drift {
        Some(d) if !d.added.is_empty() => Some(Why::MoreMissing),
        Some(d) if !d.gone.is_empty() => Some(Why::FewerMissing),
        _ => None,
    }
}

fn panic_text(p: Box<dyn std::any::Any + Send>) -> String {
    p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "the emulator stopped while loading the app".into())
}

fn imports_of(img: &MachOImage) -> HashSet<String> {
    let mut out: HashSet<String> = img.binds.iter().chain(&img.lazy_binds).chain(&img.weak_binds).map(|b| b.symbol.clone()).collect();
    out.extend(img.symbols.iter().filter(|s| s.is_undefined() && s.is_external()).map(|s| s.name.clone()));
    out
}

fn section_text(img: &MachOImage, out: &mut String) {
    for s in img.sections.iter().filter(|s| matches!(s.name.as_str(), "__cstring" | "__objc_classname")) {
        let start = s.offset as usize;
        let Some(bytes) = img.slice_data.get(start..start.saturating_add(s.size as usize)) else { continue };
        for chunk in bytes.split(|b| *b == 0).filter(|c| c.len() >= 3) {
            out.push_str(&String::from_utf8_lossy(chunk));
            out.push('\n');
        }
    }
    for s in &img.symbols {
        out.push_str(&s.name);
        out.push('\n');
    }
}

fn is_macho(bytes: &[u8]) -> bool {
    matches!(bytes.get(..4), Some([0xce, 0xfa, 0xed, 0xfe] | [0xca, 0xfe, 0xba, 0xbe] | [0xcf, 0xfa, 0xed, 0xfe]))
}

fn wanted_entry(name: &str, prefix: &str) -> bool {
    let Some(rest) = name.strip_prefix(prefix).filter(|r| !r.ends_with('/')) else { return false };
    let file = rest.rsplit('/').next().unwrap_or_default();
    rest.ends_with(".mom") || (rest.starts_with("Frameworks/") && (!file.contains('.') || file.ends_with(".dylib")))
}

fn extract_libraries_and_models<R: std::io::Read + std::io::Seek>(zip: &mut zip::ZipArchive<R>, names: &[String], prefix: &str, root: &Path) -> Result<(), String> {
    for n in names.iter().filter(|n| wanted_entry(n, prefix)) {
        let bytes = ipa::read_entry(zip, n)?;
        if !n.ends_with(".mom") && !is_macho(&bytes) {
            continue;
        }
        let dest = root.join(&n[prefix.len()..]);
        if let Some(dir) = dest.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("cannot extract {n}: {e}"))?;
        }
        std::fs::write(&dest, &bytes).map_err(|e| format!("cannot extract {n}: {e}"))?;
    }
    Ok(())
}

fn load(dict: plist::Dictionary, exe_name: &str, image: MachOImage, scratch: &Path) -> Result<Vec<String>, LoadError> {
    let root = scratch.join("app");
    let bundle = Bundle { executable: root.join(exe_name), root, info: dict, sandbox: scratch.join("sandbox") };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        Machine::new(bundle, image).map(|m| {
            let mut v = m.unimplemented_imports();
            v.extend(m.unimplemented_selectors().iter().map(|s| observe::method_item(s)));
            v
        })
    }));
    match r {
        Ok(Ok(v)) => Ok(observe::order_missing(v)),
        Ok(Err(e)) => Err(observe::parse_check(&format!("error: {e}\n"), false).0.unwrap_or_else(|| LoadError::Failed(e.to_string()))),
        Err(p) => Err(LoadError::Failed(observe::short_reason(&panic_text(p)))),
    }
}

pub fn analyze(path: &Path, scratch: &Path) -> Analysis {
    let mut a = Analysis::default();
    if let Err(e) = fill(path, scratch, &mut a) {
        a.load_error = Some(e);
    }
    a
}

fn fill(path: &Path, scratch: &Path, a: &mut Analysis) -> Result<(), LoadError> {
    let fail = |e: String| LoadError::Failed(e);
    let f = std::fs::File::open(path).map_err(|e| fail(format!("cannot open the IPA: {e}")))?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(f)).map_err(|e| fail(format!("not a valid IPA archive: {e}")))?;
    let names = ipa::entry_names(&zip).map_err(fail)?;
    let prefix = ipa::app_prefix(names.iter().map(String::as_str)).ok_or_else(|| fail("no Payload/*.app/Info.plist in the IPA".into()))?;
    let mut text = String::new();
    for n in &names {
        text.push_str(n);
        text.push('\n');
    }
    let plist_bytes = ipa::read_entry(&mut zip, &format!("{prefix}Info.plist")).map_err(fail)?;
    let dict = plist::Value::from_reader(std::io::Cursor::new(plist_bytes))
        .map_err(|e| fail(format!("Info.plist: {e}")))?
        .into_dictionary()
        .ok_or_else(|| fail("Info.plist is not a dictionary".into()))?;
    let exe_name = dict.get("CFBundleExecutable").and_then(|v| v.as_string()).ok_or_else(|| fail("Info.plist has no CFBundleExecutable".into()))?.to_string();
    let exe = ipa::read_entry(&mut zip, &format!("{prefix}{exe_name}")).map_err(fail)?;
    extract_libraries_and_models(&mut zip, &names, &prefix, &scratch.join("app")).map_err(fail)?;
    drop(zip);
    let image = MachOImage::parse(&exe).map_err(|e| fail(format!("the executable cannot be read: {e}")))?;
    drop(exe);
    let imports = imports_of(&image);
    for i in &imports {
        text.push_str(i);
        text.push('\n');
    }
    section_text(&image, &mut text);
    classify(&imports, &text, a);
    drop(text);
    a.missing = load(dict, &exe_name, image, scratch)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_libraries_and_core_data_models() {
        let p = "Payload/G.app/";
        for (name, wanted) in [
            ("Payload/G.app/Frameworks/Kit.framework/Kit", true),
            ("Payload/G.app/Frameworks/libz.dylib", true),
            ("Payload/G.app/Frameworks/Kit.framework/Info.plist", false),
            ("Payload/G.app/Model.momd/Model 2.mom", true),
            ("Payload/G.app/Store.mom", true),
            ("Payload/G.app/Model.momd/VersionInfo.plist", false),
            ("Payload/G.app/Frameworks/", false),
            ("Payload/Other.app/Store.mom", false),
        ] {
            assert_eq!(wanted_entry(name, p), wanted, "{name}");
        }
    }

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn predicts_a_ceiling_from_the_missing_features() {
        assert_eq!(predict(&[]), (3, "Not run yet: loads, no missing features".into()));
        let some = list(&["_umask", "@selector(addConstraint:)"]);
        assert_eq!(predict(&some), (2, "Not run yet: loads, 2 features not implemented (_umask, @selector(addConstraint:))".into()));
        let core = list(&["_umask", "_CFFoo", "_glBar", "_UIBaz", "_NSQux", "@selector(_CFNot:)"]);
        let (score, status) = predict(&core);
        assert_eq!(score, 1);
        assert_eq!(status, "Not run yet: loads, may stop: 4 core functions not implemented (_CFFoo, _glBar, _UIBaz and 1 more)");
        assert!(is_core("_kCFAbsoluteTimeIntervalSince1970") && !is_core("_SecTrustEvaluate") && !is_core("@selector(_UIx)"));
    }

    #[test]
    fn measures_how_the_missing_list_changed() {
        let d = Drift::between(&list(&["a", "b"]), &list(&["b", "c"]));
        assert_eq!((d.gone, d.added), (list(&["a"]), list(&["c"])));
        assert!(Drift::between(&list(&["a"]), &list(&["a"])).is_empty());
    }

    #[test]
    fn selects_the_games_to_run() {
        let same = Drift::default();
        let fewer = Drift { gone: list(&["a"]), added: vec![] };
        let more = Drift { gone: list(&["a"]), added: list(&["b"]) };
        assert_eq!(why_run(Mode::Reference, false, false, false, None), None);
        assert_eq!(why_run(Mode::Reference, false, true, true, Some(&same)), Some(Why::Reference));
        assert_eq!(why_run(Mode::Reference, true, false, true, Some(&same)), Some(Why::Asked));
        assert_eq!(why_run(Mode::Reference, false, false, true, Some(&more)), None);
        assert_eq!(why_run(Mode::Changed, false, false, false, None), Some(Why::NeverRun));
        assert_eq!(why_run(Mode::Changed, false, false, true, Some(&same)), None);
        assert_eq!(why_run(Mode::Changed, false, false, true, None), None);
        assert_eq!(why_run(Mode::Changed, false, false, true, Some(&fewer)), Some(Why::FewerMissing));
        assert_eq!(why_run(Mode::Changed, false, false, true, Some(&more)), Some(Why::MoreMissing));
        assert_eq!(why_run(Mode::Changed, false, true, true, Some(&same)), Some(Why::Reference));
        assert_eq!(why_run(Mode::All, false, false, true, Some(&same)), Some(Why::All));
        assert_eq!(why_run(Mode::StaticOnly, true, true, false, None), None);
    }

    #[test]
    fn detects_engines_sdks_and_subsystems() {
        let imports: HashSet<String> = list(&["_glUseProgram", "_alGenSources", "_OBJC_CLASS_$_SKPaymentQueue", "_OBJC_CLASS_$_GKLocalPlayer", "_socket"]).into_iter().collect();
        let text = "Payload/G.app/Data/Managed/Metadata/global-metadata.dat\nUnityAppController\nFlurryAnalytics\nSRWebSocket\n_socketpair\n";
        let mut a = Analysis::default();
        classify(&imports, text, &mut a);
        assert_eq!(a.engines, list(&["Unity (IL2CPP)"]));
        assert_eq!(a.sdks, list(&["Game Center", "Flurry"]));
        assert_eq!(a.online, list(&["WebSocket"]));
        assert_eq!(a.subsystems, list(&["OpenGL ES 2", "OpenAL", "StoreKit", "Game Center", "Sockets"]));
        let mut b = Analysis::default();
        classify(&HashSet::new(), "Payload/G.app/game.s3e\ns3eDevice\nCCDirector\n", &mut b);
        assert_eq!(b.engines, list(&["cocos2d", "Marmalade (S3E)"]));
        assert!(b.subsystems.is_empty());
    }
}
