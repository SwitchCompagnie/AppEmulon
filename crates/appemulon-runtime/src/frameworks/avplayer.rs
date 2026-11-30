use crate::objc::{self, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(Default)]
struct StoreVc {
    delegate: Id,
}

fn sk_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = crate::uikit::ext_get::<StoreVc>(m, this).map(|d| d.delegate).unwrap_or(NIL);
    m.ret_u32(r);
}

fn sk_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    crate::uikit::ext::<StoreVc>(m, this).delegate = d;
}

fn sk_load_product(m: &mut Machine) {
    let (_this, _sel, params, block): (Id, Sel, Id, GuestPtr) = m.args();
    if params == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[SKStoreProductViewController loadProductWithParameters:completionBlock:]: nil parameters");
    }
    let err = crate::foundation::error::new_error(m, "SKErrorDomain", 0, "Cannot connect to iTunes Store");
    crate::foundation::runloop::call_block_later_raw(m, block, &[0, err], &[err]);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate { name: "AVAsset", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "AVURLAsset", superclass: Some("AVAsset"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "AVAudioMix", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "AVMutableAudioMix", superclass: Some("AVAudioMix"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "AVAudioMixInputParameters", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "AVMutableAudioMixInputParameters", superclass: Some("AVAudioMixInputParameters"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "AVAssetImageGenerator", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "AVPlayer", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "AVPlayerItem", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "AVPlayerLayer", superclass: Some("CALayer"), class_methods: &[], instance_methods: &[] },
    ClassTemplate {
        name: "SKStoreProductViewController",
        superclass: Some("UIViewController"),
        class_methods: &[],
        instance_methods: &[
            ("delegate", sk_delegate),
            ("setDelegate:", sk_set_delegate),
            ("loadProductWithParameters:completionBlock:", sk_load_product),
        ],
    },
];
