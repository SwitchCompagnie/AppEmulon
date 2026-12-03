use crate::foundation::string::to_rust;
use crate::frameworks::DataFn;
use crate::objc;
use crate::objc::msg;
use crate::objc::Id;
use crate::objc::NIL;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use super::cfbase::string_cell;

fn app_name(m: &mut Machine, app: Id) -> String {
    let a = to_rust(m, app);
    if a == "kCFPreferencesCurrentApplication" { m.bundle.identifier().to_string() } else { a }
}

fn check_user_host(m: &mut Machine, user: Id, host: Id, what: &str) {
    let u = to_rust(m, user);
    let h = to_rust(m, host);
    if u != "kCFPreferencesCurrentUser" || (h != "kCFPreferencesAnyHost" && h != "kCFPreferencesCurrentHost") {
        m.crash(&format!("{what} for user {u} / host {h} is not implemented (only the current user)"));
    }
}

fn prefs_copy_app_value(m: &mut Machine) {
    let (key, app): (Id, Id) = m.args();
    let name = app_name(m, app);
    let store = crate::foundation::defaults::named_domain(m, &name);
    let v = crate::foundation::dictionary::get(m, store, key);
    let r = objc::retain(m, v);
    m.ret_u32(r);
}

fn prefs_copy_key_list(m: &mut Machine) {
    let (app, user, host): (Id, Id, Id) = m.args();
    check_user_host(m, user, host, "CFPreferencesCopyKeyList");
    let name = app_name(m, app);
    let domain = crate::foundation::defaults::named_domain(m, &name);
    let store = crate::foundation::dictionary::entries(m, domain);
    if store.is_empty() {
        m.ret_u32(NIL);
        return;
    }
    let keys: Vec<Id> = store.iter().map(|(k, _)| *k).collect();
    let r = crate::foundation::array::new_array(m, &keys);
    m.ret_u32(r);
}

fn prefs_set_value(m: &mut Machine) {
    let (key, value, app, user, host): (Id, Id, Id, Id, Id) = m.args();
    check_user_host(m, user, host, "CFPreferencesSetValue");
    let name = app_name(m, app);
    let store = crate::foundation::defaults::named_domain(m, &name);
    if value == NIL {
        msg(m, store, "removeObjectForKey:", &[key]);
    } else {
        msg(m, store, "setObject:forKey:", &[value, key]);
    }
}

fn prefs_set_app_value(m: &mut Machine) {
    let (key, value, app): (Id, Id, Id) = m.args();
    let name = app_name(m, app);
    let store = crate::foundation::defaults::named_domain(m, &name);
    if value == NIL {
        msg(m, store, "removeObjectForKey:", &[key]);
    } else {
        msg(m, store, "setObject:forKey:", &[value, key]);
    }
}

fn prefs_set_multiple(m: &mut Machine) {
    let (set, remove, app, user, host): (Id, Id, Id, Id, Id) = m.args();
    check_user_host(m, user, host, "CFPreferencesSetMultiple");
    let name = app_name(m, app);
    let store = crate::foundation::defaults::named_domain(m, &name);
    if set != NIL {
        let keys = msg(m, set, "allKeys", &[]);
        for i in 0..msg(m, keys, "count", &[]) {
            let k = msg(m, keys, "objectAtIndex:", &[i]);
            let v = msg(m, set, "objectForKey:", &[k]);
            msg(m, store, "setObject:forKey:", &[v, k]);
        }
    }
    if remove != NIL {
        for i in 0..msg(m, remove, "count", &[]) {
            let k = msg(m, remove, "objectAtIndex:", &[i]);
            msg(m, store, "removeObjectForKey:", &[k]);
        }
    }
}

fn prefs_app_synchronize(m: &mut Machine) {
    let (app,): (Id,) = m.args();
    let name = app_name(m, app);
    let ok = crate::foundation::defaults::synchronize_domain(m, &name);
    m.ret_bool(ok);
}

fn prefs_synchronize(m: &mut Machine) {
    let (app, user, host): (Id, Id, Id) = m.args();
    check_user_host(m, user, host, "CFPreferencesSynchronize");
    let name = app_name(m, app);
    let ok = crate::foundation::defaults::synchronize_domain(m, &name);
    m.ret_bool(ok);
}

fn s_prefs_any_host(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFPreferencesAnyHost")
}

fn s_prefs_any_user(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFPreferencesAnyUser")
}

fn s_prefs_current_host(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFPreferencesCurrentHost")
}

fn s_prefs_current_user(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFPreferencesCurrentUser")
}

fn s_prefs_current_app(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFPreferencesCurrentApplication")
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFPreferencesCopyAppValue", prefs_copy_app_value),
    ("_CFPreferencesCopyKeyList", prefs_copy_key_list),
    ("_CFPreferencesSetValue", prefs_set_value),
    ("_CFPreferencesSynchronize", prefs_synchronize),
    ("_CFPreferencesSetAppValue", prefs_set_app_value),
    ("_CFPreferencesSetMultiple", prefs_set_multiple),
    ("_CFPreferencesAppSynchronize", prefs_app_synchronize),
];

pub const DATA: &[(&str, DataFn)] = &[
    ("_kCFPreferencesAnyHost", s_prefs_any_host),
    ("_kCFPreferencesAnyUser", s_prefs_any_user),
    ("_kCFPreferencesCurrentHost", s_prefs_current_host),
    ("_kCFPreferencesCurrentUser", s_prefs_current_user),
    ("_kCFPreferencesCurrentApplication", s_prefs_current_app),
];
