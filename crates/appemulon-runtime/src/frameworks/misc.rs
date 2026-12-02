use crate::frameworks::DataFn;
use crate::objc::{self, alloc_object, autorelease, free_object, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub payment_queue: Id,
    pub transaction_observers: Vec<Id>,
    #[serde(default)]
    pub photo_library: Id,
    #[serde(default)]
    pub photo_access_answered: bool,
    #[serde(default)]
    pub photo_observers: Vec<Id>,
    #[serde(default)]
    pub asset_filters: [Id; 3],
    #[serde(default)]
    pub ad_client: Id,
}

fn payment_queue_default(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.misc.payment_queue == NIL {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.misc.payment_queue = o;
    }
    let r = m.fw.misc.payment_queue;
    m.ret_u32(r);
}

fn can_make_payments(m: &mut Machine) {
    m.ret_bool(false);
}

fn add_transaction_observer(m: &mut Machine) {
    let (_this, _sel, o): (Id, Sel, Id) = m.args();
    if !m.fw.misc.transaction_observers.contains(&o) {
        m.fw.misc.transaction_observers.push(o);
    }
}

fn remove_transaction_observer(m: &mut Machine) {
    let (_this, _sel, o): (Id, Sel, Id) = m.args();
    m.fw.misc.transaction_observers.retain(|x| *x != o);
}

fn store_error(m: &mut Machine) -> Id {
    crate::foundation::error::new_error(m, "SKErrorDomain", 2, "In-App Purchases are disabled on this device.")
}

fn add_payment(m: &mut Machine) {
    let (queue, _sel, payment): (Id, Sel, Id) = m.args();
    let cls = objc::class_named(m, "SKPaymentTransaction");
    let t = alloc_object(m, cls);
    let payment = objc::retain(m, payment);
    let err = store_error(m);
    let err = objc::retain(m, err);
    m.objc.set_host(t, TransactionData { payment, error: err, state: 2 });
    let t = autorelease(m, t);
    let arr = crate::foundation::array::new_array_autoreleased(m, &[t]);
    let observers = m.fw.misc.transaction_observers.clone();
    for o in observers {
        msg(m, o, "paymentQueue:updatedTransactions:", &[queue, arr]);
    }
}

fn finish_transaction(m: &mut Machine) {
    let (_this, _sel, _t): (Id, Sel, Id) = m.args();
}

fn restore_completed(m: &mut Machine) {
    let (queue, _sel): (Id, Sel) = m.args();
    let err = store_error(m);
    let observers = m.fw.misc.transaction_observers.clone();
    for o in observers {
        if objc::responds_to(m, o, "paymentQueue:restoreCompletedTransactionsFailedWithError:") {
            msg(m, o, "paymentQueue:restoreCompletedTransactionsFailedWithError:", &[queue, err]);
        }
    }
}

fn queue_transactions(m: &mut Machine) {
    let r = crate::foundation::array::new_array_autoreleased(m, &[]);
    m.ret_u32(r);
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct PaymentData {
    pub product_id: Id,
    pub quantity: i32,
}

fn payment_with_product_identifier(m: &mut Machine) {
    let (cls, _sel, pid): (Class, Sel, Id) = m.args();
    let o = alloc_object(m, cls);
    let pid = objc::msg(m, pid, "copy", &[]);
    m.objc.set_host(o, PaymentData { product_id: pid, quantity: 1 });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn payment_with_product(m: &mut Machine) {
    let (cls, _sel, product): (Class, Sel, Id) = m.args();
    let pid = objc::msg(m, product, "productIdentifier", &[]);
    let o = alloc_object(m, cls);
    let pid = objc::msg(m, pid, "copy", &[]);
    m.objc.set_host(o, PaymentData { product_id: pid, quantity: 1 });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn payment_product_identifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<PaymentData>(this).map(|p| p.product_id).unwrap_or(NIL);
    m.ret_u32(r);
}

fn payment_quantity(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<PaymentData>(this).map(|p| p.quantity).unwrap_or(1);
    m.ret_i32(r);
}

fn payment_set_product_identifier(m: &mut Machine) {
    let (this, _sel, pid): (Id, Sel, Id) = m.args();
    let pid = objc::msg(m, pid, "copy", &[]);
    let old = m.objc.host::<PaymentData>(this).map(|p| p.product_id).unwrap_or(NIL);
    match m.objc.host_mut::<PaymentData>(this) {
        Some(p) => p.product_id = pid,
        None => m.objc.set_host(this, PaymentData { product_id: pid, quantity: 1 }),
    }
    objc::release(m, old);
}

fn payment_set_quantity(m: &mut Machine) {
    let (this, _sel, q): (Id, Sel, i32) = m.args();
    match m.objc.host_mut::<PaymentData>(this) {
        Some(p) => p.quantity = q,
        None => m.objc.set_host(this, PaymentData { product_id: NIL, quantity: q }),
    }
}

fn payment_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(p) = m.objc.host::<PaymentData>(this).map(|p| p.product_id) {
        objc::release(m, p);
    }
    free_object(m, this);
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct TransactionData {
    pub payment: Id,
    pub error: Id,
    pub state: i32,
}

fn transaction_payment(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<TransactionData>(this).map(|t| t.payment).unwrap_or(NIL);
    m.ret_u32(r);
}

fn transaction_state(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<TransactionData>(this).map(|t| t.state).unwrap_or(2);
    m.ret_i32(r);
}

fn transaction_error(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<TransactionData>(this).map(|t| t.error).unwrap_or(NIL);
    m.ret_u32(r);
}

fn transaction_nil(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(0);
}

fn transaction_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((p, e)) = m.objc.host::<TransactionData>(this).map(|t| (t.payment, t.error)) {
        objc::release(m, p);
        objc::release(m, e);
    }
    free_object(m, this);
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ProductsRequestData {
    pub ids: Id,
    pub delegate: Id,
}

fn products_request_init(m: &mut Machine) {
    let (this, _sel, ids): (Id, Sel, Id) = m.args();
    let ids = objc::msg(m, ids, "copy", &[]);
    m.objc.set_host(this, ProductsRequestData { ids, delegate: NIL });
    m.ret_u32(this);
}

fn products_request_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    if let Some(r) = m.objc.host_mut::<ProductsRequestData>(this) {
        r.delegate = d;
    }
}

fn products_request_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ProductsRequestData>(this).map(|r| r.delegate).unwrap_or(NIL);
    m.ret_u32(r);
}

fn products_request_start(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    objc::retain(m, this);
    let s = objc::sel(m, "_appemulonFail:");
    crate::foundation::runloop::schedule_perform(m, this, s, NIL, 0.0);
}

fn products_request_fail(m: &mut Machine) {
    let (this, _sel, _arg): (Id, Sel, Id) = m.args();
    let delegate = m.objc.host::<ProductsRequestData>(this).map(|r| r.delegate).unwrap_or(NIL);
    if delegate != NIL {
        let e = crate::foundation::error::new_error(m, "SKErrorDomain", 0, "Cannot connect to iTunes Store");
        if objc::responds_to(m, delegate, "request:didFailWithError:") {
            msg(m, delegate, "request:didFailWithError:", &[this, e]);
        }
        if objc::responds_to(m, delegate, "requestDidFinish:") {
            msg(m, delegate, "requestDidFinish:", &[this]);
        }
    }
    objc::release(m, this);
}

fn products_request_cancel(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(r) = m.objc.host_mut::<ProductsRequestData>(this) {
        r.delegate = NIL;
    }
}

fn products_request_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(ids) = m.objc.host::<ProductsRequestData>(this).map(|r| r.ids) {
        objc::release(m, ids);
    }
    free_object(m, this);
}

fn reachability_create_with_address(m: &mut Machine) {
    let (_alloc, addr): (GuestPtr, GuestPtr) = m.args();
    if crate::net::enabled(m) {
        let o = crate::net::reach::create_with_address(m, addr);
        m.ret_u32(o);
        return;
    }
    let cls = objc::class_named(m, "__SCNetworkReachability");
    let o = alloc_object(m, cls);
    m.ret_u32(o);
}

fn reachability_create_with_name(m: &mut Machine) {
    let (_alloc, name): (GuestPtr, GuestPtr) = m.args();
    let n = m.mem().cstr(name);
    if crate::net::enabled(m) {
        let o = crate::net::reach::create_with_name(m, &n);
        m.ret_u32(o);
        return;
    }
    let cls = objc::class_named(m, "__SCNetworkReachability");
    let o = alloc_object(m, cls);
    m.ret_u32(o);
}

fn reachability_get_flags(m: &mut Machine) {
    let (r, out): (Id, GuestPtr) = m.args();
    let flags = if crate::net::enabled(m) { crate::net::reach::flags(m, r) } else { 0 };
    m.mem_mut().write_u32(out, flags);
    m.ret_bool(true);
}

fn reachability_set_callback(m: &mut Machine) {
    let (r, cb, ctx): (Id, GuestPtr, GuestPtr) = m.args();
    if crate::net::enabled(m) {
        let ok = crate::net::reach::set_callback(m, r, cb, ctx);
        m.ret_bool(ok);
        return;
    }
    m.ret_bool(true);
}

fn reachability_schedule(m: &mut Machine) {
    let (r, _rl, _mode): (Id, GuestPtr, Id) = m.args();
    if crate::net::enabled(m) {
        let ok = crate::net::reach::schedule(m, r, true);
        m.ret_bool(ok);
        return;
    }
    m.ret_bool(true);
}

fn reachability_set_queue(m: &mut Machine) {
    let (r, q): (Id, GuestPtr) = m.args();
    if crate::net::enabled(m) {
        let ok = crate::net::reach::schedule(m, r, q != 0);
        m.ret_bool(ok);
        return;
    }
    m.ret_bool(true);
}

fn reachability_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, crate::objc::Sel) = m.args();
    crate::net::reach::dealloc(m, this);
    crate::objc::free_object(m, this);
}

fn receipt_request_init_properties(m: &mut Machine) {
    let (this, _sel, props): (Id, Sel, Id) = m.args();
    let ids = if props == NIL { NIL } else { objc::msg(m, props, "copy", &[]) };
    m.objc.set_host(this, ProductsRequestData { ids, delegate: NIL });
    m.ret_u32(this);
}

fn receipt_request_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.objc.set_host(this, ProductsRequestData { ids: NIL, delegate: NIL });
    m.ret_u32(this);
}

fn receipt_request_properties(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ProductsRequestData>(this).map(|r| r.ids).unwrap_or(NIL);
    m.ret_u32(r);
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

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_SCNetworkReachabilitySetDispatchQueue", reachability_set_queue),
    ("_SCNetworkReachabilityCreateWithAddress", reachability_create_with_address),
    ("_SCNetworkReachabilityCreateWithName", reachability_create_with_name),
    ("_SCNetworkReachabilityGetFlags", reachability_get_flags),
    ("_SCNetworkReachabilitySetCallback", reachability_set_callback),
    ("_SCNetworkReachabilityScheduleWithRunLoop", reachability_schedule),
];

pub const DATA: &[(&str, DataFn)] = &[];

pub struct ProductData {
    pub identifier: Id,
    pub title: Id,
    pub description: Id,
    pub price: Id,
    pub locale: Id,
}

macro_rules! product_field {
    ($name:ident, $field:ident) => {
        fn $name(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = m.objc.host::<ProductData>(this).map(|d| d.$field).unwrap_or(NIL);
            m.ret_u32(r);
        }
    };
}

product_field!(product_identifier, identifier);
product_field!(product_title, title);
product_field!(product_description, description);
product_field!(product_price, price);
product_field!(product_locale, locale);

fn product_downloadable(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn product_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<ProductData>(this).map(|d| [d.identifier, d.title, d.description, d.price, d.locale]) {
        crate::foundation::util::release_all(m, &d);
    }
    free_object(m, this);
}

pub const CLASS_GROUPS: &[&[ClassTemplate]] = &[&[
    ClassTemplate {
        name: "SKProduct",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("productIdentifier", product_identifier),
            ("localizedTitle", product_title),
            ("localizedDescription", product_description),
            ("price", product_price),
            ("priceLocale", product_locale),
            ("downloadable", product_downloadable),
            ("isDownloadable", product_downloadable),
            ("dealloc", product_dealloc),
        ],
    },
    ClassTemplate {
        name: "SKPaymentQueue",
        superclass: Some("NSObject"),
        class_methods: &[("defaultQueue", payment_queue_default), ("canMakePayments", can_make_payments)],
        instance_methods: &[
            ("addTransactionObserver:", add_transaction_observer),
            ("removeTransactionObserver:", remove_transaction_observer),
            ("addPayment:", add_payment),
            ("finishTransaction:", finish_transaction),
            ("restoreCompletedTransactions", restore_completed),
            ("transactions", queue_transactions),
        ],
    },
    ClassTemplate {
        name: "SKPayment",
        superclass: Some("NSObject"),
        class_methods: &[("paymentWithProductIdentifier:", payment_with_product_identifier), ("paymentWithProduct:", payment_with_product)],
        instance_methods: &[
            ("productIdentifier", payment_product_identifier),
            ("quantity", payment_quantity),
            ("dealloc", payment_dealloc),
        ],
    },
    ClassTemplate {
        name: "SKMutablePayment",
        superclass: Some("SKPayment"),
        class_methods: &[],
        instance_methods: &[
            ("setProductIdentifier:", payment_set_product_identifier),
            ("setQuantity:", payment_set_quantity),
        ],
    },
    ClassTemplate {
        name: "SKPaymentTransaction",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("payment", transaction_payment),
            ("transactionState", transaction_state),
            ("error", transaction_error),
            ("transactionReceipt", transaction_nil),
            ("transactionIdentifier", transaction_nil),
            ("transactionDate", transaction_nil),
            ("originalTransaction", transaction_nil),
            ("dealloc", transaction_dealloc),
        ],
    },
    ClassTemplate {
        name: "SKRequest",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("setDelegate:", products_request_set_delegate),
            ("delegate", products_request_delegate),
            ("start", products_request_start),
            ("cancel", products_request_cancel),
            ("_appemulonFail:", products_request_fail),
        ],
    },
    ClassTemplate {
        name: "SKProductsRequest",
        superclass: Some("SKRequest"),
        class_methods: &[],
        instance_methods: &[
            ("initWithProductIdentifiers:", products_request_init),
            ("dealloc", products_request_dealloc),
        ],
    },
    ClassTemplate {
        name: "SKReceiptRefreshRequest",
        superclass: Some("SKRequest"),
        class_methods: &[],
        instance_methods: &[
            ("init", receipt_request_init),
            ("initWithReceiptProperties:", receipt_request_init_properties),
            ("receiptProperties", receipt_request_properties),
            ("dealloc", products_request_dealloc),
        ],
    },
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
        name: "__SCNetworkReachability",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("dealloc", reachability_dealloc)],
    },
]];
