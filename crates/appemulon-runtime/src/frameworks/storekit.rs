use crate::objc;
use crate::objc::alloc_object;
use crate::objc::autorelease;
use crate::objc::free_object;
use crate::objc::msg;
use crate::objc::ClassTemplate;
use crate::objc::Class;
use crate::objc::Id;
use crate::objc::Sel;
use crate::objc::NIL;
use crate::Machine;

macro_rules! product_field {
    ($name:ident, $field:ident) => {
        fn $name(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = m.objc.host::<ProductData>(this).map(|d| d.$field).unwrap_or(NIL);
            m.ret_u32(r);
        }
    };
}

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
    #[serde(default)]
    pub image_manager: Id,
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
    #[serde(default)]
    pub username: Id,
    #[serde(default)]
    pub request_data: Id,
}

fn payment_with_product_identifier(m: &mut Machine) {
    let (cls, _sel, pid): (Class, Sel, Id) = m.args();
    let o = alloc_object(m, cls);
    let pid = objc::msg(m, pid, "copy", &[]);
    m.objc.set_host(o, PaymentData { product_id: pid, quantity: 1, username: NIL, request_data: NIL });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn payment_with_product(m: &mut Machine) {
    let (cls, _sel, product): (Class, Sel, Id) = m.args();
    let pid = objc::msg(m, product, "productIdentifier", &[]);
    let o = alloc_object(m, cls);
    let pid = objc::msg(m, pid, "copy", &[]);
    m.objc.set_host(o, PaymentData { product_id: pid, quantity: 1, username: NIL, request_data: NIL });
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
        None => m.objc.set_host(this, PaymentData { product_id: pid, quantity: 1, username: NIL, request_data: NIL }),
    }
    objc::release(m, old);
}

fn payment_set_quantity(m: &mut Machine) {
    let (this, _sel, q): (Id, Sel, i32) = m.args();
    match m.objc.host_mut::<PaymentData>(this) {
        Some(p) => p.quantity = q,
        None => m.objc.set_host(this, PaymentData { product_id: NIL, quantity: q, username: NIL, request_data: NIL }),
    }
}

fn payment_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(p) = m.objc.host::<PaymentData>(this) {
        let all = [p.product_id, p.username, p.request_data];
        crate::foundation::util::release_all(m, &all);
    }
    free_object(m, this);
}

fn payment_username(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<PaymentData>(this).map(|p| p.username).unwrap_or(NIL);
    m.ret_u32(r);
}

fn payment_request_data(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<PaymentData>(this).map(|p| p.request_data).unwrap_or(NIL);
    m.ret_u32(r);
}

fn payment_set_copied(m: &mut Machine, this: Id, v: Id, username: bool) {
    let v = if v == NIL { NIL } else { objc::msg(m, v, "copy", &[]) };
    if m.objc.host::<PaymentData>(this).is_none() {
        m.objc.set_host(this, PaymentData { product_id: NIL, quantity: 1, username: NIL, request_data: NIL });
    }
    let p = m.objc.host_mut::<PaymentData>(this).expect("payment");
    let old = if username { std::mem::replace(&mut p.username, v) } else { std::mem::replace(&mut p.request_data, v) };
    objc::release(m, old);
}

fn payment_set_username(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    payment_set_copied(m, this, v, true);
}

fn payment_set_request_data(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    payment_set_copied(m, this, v, false);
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

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ProductsResponseData {
    products: Id,
    invalid: Id,
}

fn response_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let products = crate::foundation::array::new_array(m, &[]);
    let invalid = crate::foundation::array::new_array(m, &[]);
    m.objc.set_host(this, ProductsResponseData { products, invalid });
    m.ret_u32(this);
}

fn response_products(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ProductsResponseData>(this).map(|d| d.products).unwrap_or(NIL);
    m.ret_u32(r);
}

fn response_invalid(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ProductsResponseData>(this).map(|d| d.invalid).unwrap_or(NIL);
    m.ret_u32(r);
}

fn response_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((p, i)) = m.objc.host::<ProductsResponseData>(this).map(|d| (d.products, d.invalid)) {
        objc::release(m, p);
        objc::release(m, i);
    }
    free_object(m, this);
}

fn products_request_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(ids) = m.objc.host::<ProductsRequestData>(this).map(|r| r.ids) {
        objc::release(m, ids);
    }
    free_object(m, this);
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

pub struct ProductData {
    pub identifier: Id,
    pub title: Id,
    pub description: Id,
    pub price: Id,
    pub locale: Id,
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

fn product_no_hosted_content(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn product_no_introductory_offer(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn request_review(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
}

fn download_nil(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn download_content_length(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u64(0);
}

fn download_progress(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_f32(0.0);
}

fn download_state(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_i32(0);
}

fn download_time_remaining(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_f64(-1.0);
}

fn queue_downloads(m: &mut Machine) {
    let (_queue, _sel, _downloads): (Id, Sel, Id) = m.args();
}

fn product_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<ProductData>(this).map(|d| [d.identifier, d.title, d.description, d.price, d.locale]) {
        crate::foundation::util::release_all(m, &d);
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[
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
            ("downloadContentLengths", product_no_hosted_content),
            ("downloadContentVersion", product_no_hosted_content),
            ("introductoryPrice", product_no_introductory_offer),
            ("dealloc", product_dealloc),
        ],
    },
    ClassTemplate { name: "SKStoreReviewController", superclass: Some("NSObject"), class_methods: &[("requestReview", request_review)], instance_methods: &[] },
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
            ("startDownloads:", queue_downloads),
            ("cancelDownloads:", queue_downloads),
            ("pauseDownloads:", queue_downloads),
            ("resumeDownloads:", queue_downloads),
        ],
    },
    ClassTemplate {
        name: "SKPayment",
        superclass: Some("NSObject"),
        class_methods: &[("paymentWithProductIdentifier:", payment_with_product_identifier), ("paymentWithProduct:", payment_with_product)],
        instance_methods: &[
            ("productIdentifier", payment_product_identifier),
            ("quantity", payment_quantity),
            ("applicationUsername", payment_username),
            ("requestData", payment_request_data),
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
            ("setApplicationUsername:", payment_set_username),
            ("setRequestData:", payment_set_request_data),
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
            ("downloads", transaction_nil),
            ("dealloc", transaction_dealloc),
        ],
    },
    ClassTemplate {
        name: "SKDownload",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("contentIdentifier", download_nil),
            ("contentLength", download_content_length),
            ("expectedContentLength", download_content_length),
            ("contentVersion", download_nil),
            ("contentURL", download_nil),
            ("error", download_nil),
            ("progress", download_progress),
            ("downloadState", download_state),
            ("state", download_state),
            ("timeRemaining", download_time_remaining),
            ("transaction", download_nil),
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
        name: "SKProductsResponse",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("init", response_init),
            ("products", response_products),
            ("invalidProductIdentifiers", response_invalid),
            ("dealloc", response_dealloc),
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
];
