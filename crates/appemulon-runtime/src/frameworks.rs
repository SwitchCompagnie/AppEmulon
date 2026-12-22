use crate::objc::ClassTemplate;
use crate::{cxx, foundation, gles, libc, objc, uikit, HostFn, Machine};
use appemulon_cpu::GuestPtr;

pub mod catransform;
pub mod cfarray;
pub mod cfbase;
pub mod cfbitvector;
pub mod cfbundle;
pub mod cfdata;
pub mod cfdate;
pub mod cferror;
pub mod cfhost;
pub mod cfhttp;
pub mod cflocale;
pub mod cftokenizer;
pub mod cfnotification;
pub mod cfnumber;
pub mod cfpreferences;
pub mod cfrunloop;
pub mod cffilestream;
pub mod imageio;
pub mod cfsocket;
pub mod cfstring;
pub mod cfurl;
pub mod cfuuid;
pub mod constants;
pub mod reachability;
pub mod storekit;
pub mod passkit;
pub mod audio;
pub mod audiofile;
pub mod audiofilestream;
pub mod extaudiofile;
pub mod audioqueue;
pub mod audioconverter;
pub mod audiounit;
pub mod audioengine;
pub mod security;
pub mod sectrust;
pub mod pkcs12;
pub mod securetransport;
pub mod avsession;
pub mod cftransform;
pub mod cfheap;
pub mod cfdict;
pub mod cfset;
pub mod accesslog;
pub mod metal;
pub mod tracksegment;
pub mod avplayer;
pub mod avplayback;
pub mod resourceloader;
pub mod libxml;
pub mod xpath;
pub mod addressbook;
pub mod contacts;
pub mod assetslibrary;
pub mod photolibrary;
pub mod photos;
pub mod assetreader;
pub mod cf;
pub mod cfstream;
pub mod cg;
pub mod coretext;
pub mod ctlayout;
pub mod cfattributed;
pub mod commoncrypto;
pub mod libcrypto;
pub mod devices;
pub mod localnet;
pub mod eventkit;
pub mod gamekit_ui;
pub mod gamecontroller;
pub mod iad;
pub mod replaykit;
pub mod mapkit;
pub mod placemark;
pub mod mapview;
pub mod messageui;
pub mod gamekit;
pub mod gamekit_turn;
pub mod mediaplayer;
pub mod movie;
pub mod nativevideo;
pub mod capture;
pub mod coreimage;
pub mod aacenc;
pub mod avwriter;
pub mod videocomposition;
pub mod coremedia;
pub mod facedetect;
pub mod mp4mux;
pub mod h264;
pub mod movieplayer;
pub mod mic;
pub mod recorder;
pub mod mixer;
pub mod openal;
pub mod social;
pub mod telephony;
pub mod vimage;
pub mod sqlite;
pub mod zlib;
pub mod watchconnectivity;
pub mod multipeer;
pub mod javascriptcore;

pub type DataFn = fn(&mut Machine) -> GuestPtr;

#[derive(Default)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct State {
    pub libc: libc::State,
    pub cxx: cxx::State,
    pub foundation: foundation::State,
    pub uikit: uikit::State,
    pub gles: gles::State,
    pub cg: cg::State,
    pub coretext: coretext::State,
    pub audio: audio::State,
    pub cf: cf::State,
    pub cf5: cfbase::State,
    pub misc: storekit::State,
    pub openal: openal::State,
    pub sqlite: sqlite::State,
    pub gamekit: gamekit::State,
    pub media: mediaplayer::State,
    pub crypto: commoncrypto::State,
    pub audiofile: audiofile::State,
    pub audiofilestream: audiofilestream::State,
    pub extaudiofile: extaudiofile::State,
    pub audioqueue: audioqueue::State,
    pub audioconverter: audioconverter::State,
    pub audiounit: audiounit::State,
    #[serde(default)]
    pub audioengine: audioengine::State,
    pub mic: mic::State,
    pub recorder: recorder::State,
    pub security: security::State,
    pub avsession: avsession::State,
    pub avplayback: avplayback::State,
    #[serde(default)]
    pub resourceloader: resourceloader::State,
    pub capture: capture::State,
    pub coremedia: coremedia::State,
    pub avwriter: avwriter::State,
    pub libxml: libxml::State,
    pub xpath: xpath::State,
    pub zlib: zlib::State,
    pub cf3: cfrunloop::State,
    #[serde(default)]
    pub reachability: reachability::State,
    pub cfset: cfset::State,
    pub devices: devices::State,
    pub localnet: localnet::State,
    pub eventkit: eventkit::State,
    pub watch: watchconnectivity::State,
    pub net: crate::net::State,
    #[serde(default)]
    pub addressbook: addressbook::State,
    #[serde(default)]
    pub gamecontroller: gamecontroller::State,
    #[serde(default)]
    pub photos: photolibrary::State,
    #[serde(default)]
    pub jscore: javascriptcore::State,
}

pub const FUNCTION_LISTS: &[&[(&str, HostFn)]] = &[
    objc::FUNCTIONS,
    libc::FUNCTIONS,
    libc::fenv::FUNCTIONS,
    libc::crypt::FUNCTIONS,
    libc::signals::FUNCTIONS,
    libc::rwlock::FUNCTIONS,
    libc::string::FUNCTIONS,
    libc::stdlib::FUNCTIONS,
    libc::regex::FUNCTIONS,
    libc::uregex::FUNCTIONS,
    libc::stdio::FUNCTIONS,
    libc::posix::FUNCTIONS,
    libc::system::FUNCTIONS,
    libc::math::FUNCTIONS,
    libc::time::FUNCTIONS,
    libc::ctype::FUNCTIONS,
    libc::blocks::FUNCTIONS,
    libc::dispatch::FUNCTIONS,
    libc::dispatch_data::FUNCTIONS,
    libc::pthread::FUNCTIONS,
    libc::sync::FUNCTIONS,
    libc::softfloat::FUNCTIONS,
    libc::compilerrt::FUNCTIONS,
    libc::dir::FUNCTIONS,
    libc::dl::FUNCTIONS,
    libc::fsinfo::FUNCTIONS,
    libc::getopt::FUNCTIONS,
    libc::hash::FUNCTIONS,
    libc::iconv::FUNCTIONS,
    libc::inet::FUNCTIONS,
    libc::langinfo::FUNCTIONS,
    libc::libgen::FUNCTIONS,
    libc::passwd::FUNCTIONS,
    libc::sem::FUNCTIONS,
    libc::socket::FUNCTIONS,
    crate::net::dns::FUNCTIONS,
    libc::kqueue::FUNCTIONS,
    libc::uuid::FUNCTIONS,
    libc::wchar::FUNCTIONS,
    libc::asl::FUNCTIONS,
    libc::notify::FUNCTIONS,
    libc::mach::FUNCTIONS,
    cftransform::FUNCTIONS,
    reachability::FUNCTIONS,
    constants::FUNCTIONS,
    cfuuid::FUNCTIONS,
    cfurl::FUNCTIONS,
    cfstring::FUNCTIONS,
    cfsocket::FUNCTIONS,
    cfrunloop::FUNCTIONS,
    cfpreferences::FUNCTIONS,
    cfnumber::FUNCTIONS,
    cfnotification::FUNCTIONS,
    cflocale::FUNCTIONS,
    cftokenizer::FUNCTIONS,
    cfhttp::FUNCTIONS,
    cfhost::FUNCTIONS,
    cferror::FUNCTIONS,
    cfdict::FUNCTIONS,
    cfdate::FUNCTIONS,
    cfdata::FUNCTIONS,
    cfbundle::FUNCTIONS,
    cfbitvector::FUNCTIONS,
    cfbase::FUNCTIONS,
    cfarray::FUNCTIONS,
    catransform::FUNCTIONS,
    cfheap::FUNCTIONS,
    crate::uikit::quartz::FUNCTIONS,
    libxml::FUNCTIONS,
    libxml::sax::FUNCTIONS,
    xpath::FUNCTIONS,
    addressbook::FUNCTIONS,
    cxx::FUNCTIONS,
    cxx::string::FUNCTIONS,
    cxx::wstring::FUNCTIONS,
    cxx::stream::FUNCTIONS,
    cxx::except::FUNCTIONS,
    cxx::libcxx::FUNCTIONS,
    cxx::system_error::FUNCTIONS,
    cxx::future::FUNCTIONS,
    cxx::codecvt::FUNCTIONS,
    cxx::thread::FUNCTIONS,
    cxx::algorithm::FUNCTIONS,
    cxx::regex::FUNCTIONS,
    cxx::libcxx_io::FUNCTIONS,
    foundation::FUNCTIONS,
    foundation::lock::FUNCTIONS,
    foundation::plist::FUNCTIONS,
    foundation::dictionary::FUNCTIONS,
    foundation::formatter::FUNCTIONS,
    uikit::FUNCTIONS,
    crate::uikit::image::FUNCTIONS,
    crate::uikit::accessibility::FUNCTIONS,
    gles::FUNCTIONS,
    gles::ES1_FUNCTIONS,
    cf::FUNCTIONS,
    cffilestream::FUNCTIONS,
    imageio::FUNCTIONS,
    cg::FUNCTIONS,
    vimage::FUNCTIONS,
    coretext::FUNCTIONS,
    ctlayout::FUNCTIONS,
    cfattributed::FUNCTIONS,
    audio::FUNCTIONS,
    audiofile::FUNCTIONS,
    audiofilestream::FUNCTIONS,
    extaudiofile::FUNCTIONS,
    audioqueue::FUNCTIONS,
    audioconverter::FUNCTIONS,
    audiounit::FUNCTIONS,
    security::FUNCTIONS,
    mapview::FUNCTIONS,
    sectrust::FUNCTIONS,
    pkcs12::FUNCTIONS,
    securetransport::FUNCTIONS,
    zlib::FUNCTIONS,
    openal::FUNCTIONS,
    sqlite::FUNCTIONS,
    sqlite::vfs::FUNCTIONS,
    localnet::FUNCTIONS,
    cfset::FUNCTIONS,
    metal::FUNCTIONS,
    commoncrypto::FUNCTIONS,
    libcrypto::FUNCTIONS,
    capture::FUNCTIONS,
    coremedia::FUNCTIONS,
    mediaplayer::FUNCTIONS,
    avplayback::FUNCTIONS,
    devices::FUNCTIONS,
];

pub const DATA_LISTS: &[&[(&str, DataFn)]] = &[
    libc::softfloat::DATA,
    libc::DATA,
    libc::mach::DATA,
    libc::inet::DATA,
    libc::signals::DATA,
    libc::socket::DATA,
    libc::fenv::DATA,
    libc::blocks::DATA,
    libc::dispatch::DATA,
    libc::dispatch_data::DATA,
    cxx::DATA,
    cxx::string::DATA,
    cxx::wstring::DATA,
    cxx::stream::DATA,
    cxx::except::DATA,
    cxx::system_error::DATA,
    cxx::future::DATA,
    cxx::libcxx::DATA,
    cxx::libcxx_io::DATA,
    objc::exceptions::DATA,
    libc::sync::DATA,
    foundation::DATA,
    foundation::coredata::DATA,
    foundation::metadata::DATA,
    foundation::netobj::DATA,
    foundation::formatter::DATA,
    foundation::undo::DATA,
    foundation::linguistic::DATA,
    devices::DATA,
    gamekit_turn::DATA,
    uikit::glkit::DATA,
    social::DATA,
    telephony::DATA,
    gamecontroller::DATA,
    localnet::DATA,
    iad::DATA,
    eventkit::DATA,
    uikit::DATA,
    uikit::activity::DATA,
    uikit::emitter::DATA,
    gles::DATA,
    cf::DATA,
    cg::DATA,
    audio::DATA,
    openal::DATA,
    sqlite::DATA,
    gamekit::DATA,
    cfset::DATA,
    mediaplayer::DATA,
    security::DATA,
    sectrust::DATA,
    avsession::DATA,
    cftransform::DATA,
    reachability::DATA,
    constants::DATA,
    cfsocket::DATA,
    cfrunloop::DATA,
    cfpreferences::DATA,
    cfnumber::DATA,
    cflocale::DATA,
    cfhttp::DATA,
    cfhost::DATA,
    cferror::DATA,
    cfdict::DATA,
    cfdate::DATA,
    cfbundle::DATA,
    cfbase::DATA,
    cfarray::DATA,
    catransform::DATA,
    libxml::DATA,
    addressbook::DATA,
    contacts::DATA,
    assetslibrary::DATA,
    photos::DATA,
    coretext::DATA,
    coremedia::DATA,
    avwriter::DATA,
    coreimage::DATA,
];

pub fn category_lists() -> Vec<&'static [objc::CategoryTemplate]> {
    vec![foundation::io::CATEGORIES, foundation::kvc::CATEGORIES, foundation::indexset::CATEGORIES, foundation::array::CATEGORIES, foundation::dictionary::CATEGORIES, foundation::string::CATEGORIES, foundation::string_locale::CATEGORIES, foundation::linguistic::CATEGORIES, foundation::bundle::CATEGORIES, foundation::data::CATEGORIES, foundation::date::CATEGORIES, foundation::naturaldate::CATEGORIES, foundation::timer::CATEGORIES, foundation::formatter::CATEGORIES, foundation::number::CATEGORIES, foundation::set::CATEGORIES, foundation::timezone::CATEGORIES, foundation::url::CATEGORIES, foundation::object::CATEGORIES, foundation::fileman::CATEGORIES, foundation::locale::CATEGORIES, foundation::orderedset::CATEGORIES, foundation::coder::CATEGORIES, foundation::charset::CATEGORIES, foundation::error::CATEGORIES, foundation::urlparts::CATEGORIES, foundation::urlresponse::CATEGORIES, foundation::fileman::EXTRA_CATEGORIES, uikit::CATEGORIES, uikit::quartz::CATEGORIES, uikit::textinput::CATEGORIES, uikit::gesture::CATEGORIES, uikit::animation::CATEGORIES, uikit::controls::CATEGORIES, uikit::accessibility::CATEGORIES, uikit::application::CATEGORIES, uikit::scroll::CATEGORIES, uikit::controller::CATEGORIES, uikit::label::CATEGORIES, uikit::view::CATEGORIES, uikit::font::CATEGORIES, uikit::image::CATEGORIES, uikit::window::CATEGORIES, uikit::appearance::CATEGORIES, uikit::device::CATEGORIES, uikit::color::CATEGORIES, uikit::spinner::CATEGORIES, uikit::webview::CATEGORIES, uikit::table::CATEGORIES, uikit::header_footer::CATEGORIES, uikit::framework_classes::CATEGORIES, uikit::screen::CATEGORIES, uikit::layout::CATEGORIES, uikit::layer_space::CATEGORIES, uikit::appearance::PROXY_CATEGORIES, uikit::transition::CATEGORIES, uikit::layout_guide::CATEGORIES, uikit::text_attributes::CATEGORIES, uikit::text_documents::CATEGORIES, uikit::refresh::CATEGORIES, uikit::searchbar::CATEGORIES, uikit::coordinate_space::CATEGORIES, uikit::traits::CATEGORIES, uikit::tint::CATEGORIES, uikit::popover::CATEGORIES, uikit::textkit::CATEGORIES, uikit::render::CATEGORIES, iad::CATEGORIES, movieplayer::CATEGORIES, coremedia::CATEGORIES, foundation::coder::SECURE_CODING_CATEGORIES]
}

pub fn class_lists() -> Vec<&'static [ClassTemplate]> {
    let mut v: Vec<&'static [ClassTemplate]> = Vec::new();
    v.extend_from_slice(foundation::CLASS_GROUPS);
    v.push(libc::blocks::CLASSES);
    v.extend_from_slice(uikit::CLASS_GROUPS);
    v.extend_from_slice(gles::CLASS_GROUPS);
    v.extend_from_slice(audio::CLASS_GROUPS);
    v.extend_from_slice(cf::CLASS_GROUPS);
    v.extend_from_slice(cg::CLASS_GROUPS);
    v.extend_from_slice(openal::CLASS_GROUPS);
    v.extend_from_slice(sqlite::CLASS_GROUPS);
    v.push(gamekit::CLASSES);
    v.push(gamekit_turn::CLASSES);
    v.push(mediaplayer::CLASSES);
    v.push(movieplayer::CLASSES);
    v.push(social::CLASSES);
    v.push(telephony::CLASSES);
    v.push(imageio::CLASSES);
    v.push(cftokenizer::CLASSES);
    v.push(devices::CLASSES);
    v.push(localnet::CLASSES);
    v.push(cfheap::CLASSES);
    v.push(storekit::CLASSES);
    v.push(passkit::CLASSES);
    v.push(reachability::CLASSES);
    v.push(cfsocket::CLASSES);
    v.push(cfrunloop::CLASSES);
    v.push(cfhttp::CLASSES);
    v.push(cfhost::CLASSES);
    v.push(cfbitvector::CLASSES);
    v.push(cfarray::CLASSES);
    v.push(recorder::CLASSES);
    v.push(audioengine::CLASSES);
    v.push(cfdict::CLASSES);
    v.push(cfset::CLASSES);
    v.push(avplayer::CLASSES);
    v.push(avplayback::CLASSES);
    v.push(resourceloader::CLASSES);
    v.push(libc::dispatch::CLASSES);
    v.push(iad::CLASSES);
    v.push(metal::CLASSES);
    v.push(replaykit::CLASSES);
    v.push(mapkit::CLASSES);
    v.push(placemark::CLASSES);
    v.push(mapview::CLASSES);
    v.push(messageui::CLASSES);
    v.push(eventkit::CLASSES);
    v.push(gamekit_ui::CLASSES);
    v.push(gamecontroller::CLASSES);
    v.push(movieplayer::VC_CLASSES);
    v.push(avsession::CLASSES);
    v.push(capture::CLASSES);
    v.push(coreimage::CLASSES);
    v.push(avwriter::CLASSES);
    v.push(tracksegment::CLASSES);
    v.push(accesslog::CLASSES);
    v.push(videocomposition::CLASSES);
    v.push(coremedia::CLASSES);
    v.push(security::CLASSES);
    v.push(sectrust::CLASSES);
    v.push(pkcs12::CLASSES);
    v.push(securetransport::CLASSES);
    v.push(coretext::CLASSES);
    v.push(ctlayout::CLASSES);
    v.push(cfattributed::CLASSES);
    v.push(addressbook::CLASSES);
    v.push(contacts::CLASSES);
    v.push(assetslibrary::CLASSES);
    v.push(photos::CLASSES);
    v.push(assetreader::CLASSES);
    v.push(watchconnectivity::CLASSES);
    v.push(multipeer::CLASSES);
    v.push(javascriptcore::CLASSES);
    v
}
