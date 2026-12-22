use super::string::{new_autoreleased, path_append, to_rust};
use crate::objc::{self, alloc_object, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use crate::objc::msg;
use crate::objc::msg_class;
use crate::objc::CategoryTemplate;
use super::util::file_path;
use super::util::string_with_fs_representation;

fn default_manager(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.foundation.file_manager == 0 {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.foundation.file_manager = o;
    }
    let r = m.fw.foundation.file_manager;
    m.ret_u32(r);
}

fn exists(m: &mut Machine, path: &str) -> Option<bool> {
    if m.fs.is_dir(path) {
        return Some(true);
    }
    let hp = m.fs.resolve(path)?;
    if hp.host.is_dir() {
        Some(true)
    } else if hp.host.exists() {
        Some(false)
    } else {
        None
    }
}

fn file_exists(m: &mut Machine) {
    let (_this, _sel, path): (Id, Sel, Id) = m.args();
    let p = to_rust(m, path);
    let r = exists(m, &p).is_some();
    m.ret_bool(r);
}

fn file_exists_is_dir(m: &mut Machine) {
    let (_this, _sel, path, is_dir): (Id, Sel, Id, GuestPtr) = m.args();
    let p = to_rust(m, path);
    match exists(m, &p) {
        Some(d) => {
            if is_dir != 0 {
                m.mem_mut().write_u8(is_dir, d as u8);
            }
            m.ret_bool(true);
        }
        None => m.ret_bool(false),
    }
}

fn writable(m: &mut Machine) {
    let (_this, _sel, path): (Id, Sel, Id) = m.args();
    let p = to_rust(m, path);
    let r = m.fs.resolve(&p).is_some_and(|h| h.writable);
    m.ret_bool(r);
}

fn readable(m: &mut Machine) {
    let (_this, _sel, path): (Id, Sel, Id) = m.args();
    let p = to_rust(m, path);
    let r = exists(m, &p).is_some();
    m.ret_bool(r);
}

fn set_error(m: &mut Machine, err: GuestPtr, code: i32, desc: &str) {
    if err != 0 {
        let e = super::error::new_error(m, "NSCocoaErrorDomain", code, desc);
        m.mem_mut().write_u32(err, e);
    }
}

fn create_directory(m: &mut Machine) {
    let (_this, _sel, path, inter, _attrs, err): (Id, Sel, Id, bool, Id, GuestPtr) = m.args();
    let p = to_rust(m, path);
    let ok = match m.fs.resolve(&p) {
        Some(hp) if hp.writable => {
            if inter {
                std::fs::create_dir_all(&hp.host).is_ok()
            } else {
                std::fs::create_dir(&hp.host).is_ok()
            }
        }
        _ => false,
    };
    if !ok {
        set_error(m, err, 513, "You don't have permission to save the file.");
    }
    m.ret_bool(ok);
}

fn create_directory_old(m: &mut Machine) {
    let (_this, _sel, path, _attrs): (Id, Sel, Id, Id) = m.args();
    let p = to_rust(m, path);
    let ok = match m.fs.resolve(&p) {
        Some(hp) if hp.writable => std::fs::create_dir(&hp.host).is_ok(),
        _ => false,
    };
    m.ret_bool(ok);
}

fn create_file(m: &mut Machine) {
    let (_this, _sel, path, data, _attrs): (Id, Sel, Id, Id, Id) = m.args();
    let p = to_rust(m, path);
    let bytes = super::data::bytes_of(m, data);
    let ok = match m.fs.resolve(&p) {
        Some(hp) if hp.writable => std::fs::write(&hp.host, bytes).is_ok(),
        _ => false,
    };
    m.ret_bool(ok);
}

fn remove_item(m: &mut Machine) {
    let (_this, _sel, path, err): (Id, Sel, Id, GuestPtr) = m.args();
    let p = to_rust(m, path);
    if m.fs.remove_link(&p) {
        m.ret_bool(true);
        return;
    }
    let ok = match m.fs.resolve(&p) {
        Some(hp) if hp.writable => {
            if hp.host.is_dir() {
                std::fs::remove_dir_all(&hp.host).is_ok()
            } else {
                std::fs::remove_file(&hp.host).is_ok()
            }
        }
        _ => false,
    };
    if !ok {
        set_error(m, err, 4, "The file doesn't exist.");
    }
    m.ret_bool(ok);
}

fn copy_item(m: &mut Machine) {
    let (_this, _sel, from, to, err): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let a = to_rust(m, from);
    let b = to_rust(m, to);
    let ok = match (m.fs.resolve(&a), m.fs.resolve(&b)) {
        (Some(x), Some(y)) if y.writable && !y.host.exists() => std::fs::copy(&x.host, &y.host).is_ok(),
        _ => false,
    };
    if !ok {
        set_error(m, err, 516, "The file couldn't be copied.");
    }
    m.ret_bool(ok);
}

pub fn hard_link_tree(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(from)?.is_dir() {
        std::fs::create_dir(to)?;
        for entry in crate::payload::read_dir(from)? {
            let entry = entry?;
            hard_link_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::hard_link(from, to)
    }
}

fn link_item(m: &mut Machine) {
    let (_this, _sel, from, to, err): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let a = to_rust(m, from);
    let b = to_rust(m, to);
    let result = match (m.fs.resolve(&a), m.fs.resolve(&b)) {
        (Some(x), _) if !x.host.exists() => Err((260, "The file couldn't be opened because there is no such file.")),
        (Some(_), Some(y)) if y.host.exists() => Err((516, "The file couldn't be linked because an item with the same name already exists.")),
        (Some(x), Some(y)) if y.writable => hard_link_tree(&x.host, &y.host).map_err(|_| (512, "The file couldn't be linked.")),
        (Some(_), Some(_)) => Err((513, "You don't have permission to link the file.")),
        _ => Err((4, "The file doesn't exist.")),
    };
    if let Err((code, text)) = result {
        set_error(m, err, code, text);
    }
    m.ret_bool(result.is_ok());
}

fn move_item(m: &mut Machine) {
    let (_this, _sel, from, to, err): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let a = to_rust(m, from);
    let b = to_rust(m, to);
    let ok = match (m.fs.resolve(&a), m.fs.resolve(&b)) {
        (Some(x), Some(y)) if x.writable && y.writable && !y.host.exists() => std::fs::rename(&x.host, &y.host).is_ok(),
        _ => false,
    };
    if !ok {
        set_error(m, err, 516, "The file couldn't be moved.");
    }
    m.ret_bool(ok);
}

fn list_dir(m: &mut Machine, path: &str) -> Option<Vec<String>> {
    let hp = m.fs.resolve(path)?;
    let rd = crate::payload::read_dir(&hp.host).ok()?;
    let mut v: Vec<String> = rd.flatten().map(|e| crate::fs::guest_name(&e.file_name().to_string_lossy())).collect();
    v.extend(m.fs.links_in(path));
    v.sort();
    v.dedup();
    Some(v)
}

fn contents_of_directory(m: &mut Machine) {
    let (_this, _sel, path, err): (Id, Sel, Id, GuestPtr) = m.args();
    let p = to_rust(m, path);
    let r = match list_dir(m, &p) {
        Some(names) => {
            let items: Vec<Id> = names.iter().map(|n| new_autoreleased(m, n)).collect();
            super::array::new_array_autoreleased(m, &items)
        }
        None => {
            set_error(m, err, 260, "The folder doesn't exist.");
            NIL
        }
    };
    m.ret_u32(r);
}

fn directory_contents_old(m: &mut Machine) {
    let (_this, _sel, path): (Id, Sel, Id) = m.args();
    let p = to_rust(m, path);
    let r = match list_dir(m, &p) {
        Some(names) => {
            let items: Vec<Id> = names.iter().map(|n| new_autoreleased(m, n)).collect();
            super::array::new_array_autoreleased(m, &items)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn subpaths(m: &mut Machine, root: &str, rel: &str, out: &mut Vec<String>) {
    let full = if rel.is_empty() { root.to_string() } else { path_append(root, rel) };
    if let Some(names) = list_dir(m, &full) {
        for n in names {
            let r = if rel.is_empty() { n.clone() } else { path_append(rel, &n) };
            out.push(r.clone());
            if m.fs.is_dir(&path_append(root, &r)) {
                subpaths(m, root, &r, out);
            }
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct DirEnum {
    root: String,
    items: Vec<String>,
    ids: Vec<Id>,
    pos: usize,
    skip: Option<String>,
}

fn enumerator_at_path(m: &mut Machine) {
    let (_this, _sel, path): (Id, Sel, Id) = m.args();
    let p = to_rust(m, path);
    if exists(m, &p) != Some(true) {
        m.ret_u32(NIL);
        return;
    }
    let mut out = Vec::new();
    subpaths(m, &p, "", &mut out);
    let ids: Vec<Id> = out.iter().map(|n| super::string::new_string(m, n)).collect();
    let cls = objc::class_named(m, "NSDirectoryEnumerator");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, DirEnum { root: p, items: out, ids, pos: 0, skip: None });
    let r = objc::autorelease(m, o);
    m.ret_u32(r);
}

fn dir_next(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match m.objc.host_mut::<DirEnum>(this) {
        Some(d) => {
            let mut r = NIL;
            while d.pos < d.items.len() {
                d.pos += 1;
                let it = &d.items[d.pos - 1];
                if let Some(s) = &d.skip {
                    if it.starts_with(s.as_str()) && it.as_bytes().get(s.len()) == Some(&b'/') {
                        continue;
                    }
                }
                d.skip = None;
                r = d.ids[d.pos - 1];
                break;
            }
            r
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn dir_all(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let rest = m.objc.host_mut::<DirEnum>(this).map(|d| {
        let r = d.ids[d.pos..].to_vec();
        d.pos = d.items.len();
        r
    });
    let r = super::array::new_array_autoreleased(m, &rest.unwrap_or_default());
    m.ret_u32(r);
}

fn dir_skip(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host_mut::<DirEnum>(this) {
        if d.pos > 0 {
            d.skip = Some(d.items[d.pos - 1].clone());
        }
    }
}

fn dir_file_attributes(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let path = m.objc.host::<DirEnum>(this).filter(|d| d.pos > 0).map(|d| path_append(&d.root, &d.items[d.pos - 1]));
    let r = match path {
        Some(p) => attributes_dict(m, &p).unwrap_or(NIL),
        None => NIL,
    };
    m.ret_u32(r);
}

fn dir_attributes(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let root = m.objc.host::<DirEnum>(this).map(|d| d.root.clone()).unwrap_or_default();
    let r = attributes_dict(m, &root).unwrap_or(NIL);
    m.ret_u32(r);
}

fn dir_level(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<DirEnum>(this).filter(|d| d.pos > 0).map(|d| d.items[d.pos - 1].matches('/').count() as u32 + 1).unwrap_or(0);
    m.ret_u32(r);
}

fn dir_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<DirEnum>(this) {
        let ids = d.ids.clone();
        for i in ids {
            objc::release(m, i);
        }
    }
    objc::free_object(m, this);
}

fn subpaths_at_path(m: &mut Machine) {
    let (_this, _sel, path): (Id, Sel, Id) = m.args();
    let p = to_rust(m, path);
    let r = if exists(m, &p) == Some(true) {
        let mut out = Vec::new();
        subpaths(m, &p, "", &mut out);
        let items: Vec<Id> = out.iter().map(|n| new_autoreleased(m, n)).collect();
        super::array::new_array_autoreleased(m, &items)
    } else {
        NIL
    };
    m.ret_u32(r);
}

fn subpaths_of_directory(m: &mut Machine) {
    let (_this, _sel, path, err): (Id, Sel, Id, GuestPtr) = m.args();
    let p = to_rust(m, path);
    let r = if exists(m, &p) == Some(true) {
        let mut out = Vec::new();
        subpaths(m, &p, "", &mut out);
        let items: Vec<Id> = out.iter().map(|n| new_autoreleased(m, n)).collect();
        super::array::new_array_autoreleased(m, &items)
    } else {
        set_error(m, err, 260, "The folder doesn't exist.");
        NIL
    };
    m.ret_u32(r);
}

fn change_cwd(m: &mut Machine) {
    let (_this, _sel, path): (Id, Sel, Id) = m.args();
    let p = to_rust(m, path);
    let ok = m.fs.is_dir(&p);
    if ok {
        m.fs.cwd = m.fs.normalize(&p);
    }
    m.ret_bool(ok);
}

fn create_symlink(m: &mut Machine) {
    let (_this, _sel, path, dest, err): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let p = to_rust(m, path);
    let d = to_rust(m, dest);
    let ok = m.fs.add_link(&p, &d);
    if !ok {
        let code = if exists(m, &p).is_some() || m.fs.link_target(&p).is_some() { 516 } else { 513 };
        set_error(m, err, code, "The operation couldn't be completed.");
    }
    m.ret_bool(ok);
}

fn destination_of_symlink(m: &mut Machine) {
    let (_this, _sel, path, err): (Id, Sel, Id, GuestPtr) = m.args();
    let p = to_rust(m, path);
    let r = match m.fs.link_target(&p) {
        Some(d) => new_autoreleased(m, &d),
        None => {
            if err != 0 {
                let e = super::error::new_error(m, "NSCocoaErrorDomain", 256, "The operation couldn't be completed. (Cocoa error 256.)");
                m.mem_mut().write_u32(err, e);
            }
            NIL
        }
    };
    m.ret_u32(r);
}

fn display_name(m: &mut Machine) {
    let (_this, _sel, path): (Id, Sel, Id) = m.args();
    let p = to_rust(m, path);
    let t = p.trim_end_matches('/');
    let name = if t.is_empty() { "/" } else { t.rsplit('/').next().unwrap_or(t) };
    let r = new_autoreleased(m, name);
    m.ret_u32(r);
}

fn attributes_dict(m: &mut Machine, p: &str) -> Option<Id> {
    if let Some(dest) = m.fs.link_target(p) {
        let size_key = super::string::get_or_constant(m, "NSFileSize");
        let size = super::number::new_number_autoreleased(m, super::number::NumberData::UInt(dest.len() as u64));
        let type_key = super::string::get_or_constant(m, "NSFileType");
        let ty = super::string::get_or_constant(m, "NSFileTypeSymbolicLink");
        let d = super::dictionary::new_dict(m, &[(size_key, size), (type_key, ty)]);
        return Some(objc::autorelease(m, d));
    }
    let meta = m.fs.resolve(p).and_then(|h| std::fs::metadata(&h.host).ok());
    meta.map(|meta| {
            let size_key = super::string::get_or_constant(m, "NSFileSize");
            let size = super::number::new_number_autoreleased(m, super::number::NumberData::UInt(meta.len()));
            let type_key = super::string::get_or_constant(m, "NSFileType");
            let ty = super::string::get_or_constant(
                m,
                if meta.is_dir() { "NSFileTypeDirectory" } else { "NSFileTypeRegular" },
            );
            let mod_key = super::string::get_or_constant(m, "NSFileModificationDate");
            let secs = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
            let date = super::date::new_date(m, secs - super::date::REFERENCE_EPOCH);
            let date = objc::autorelease(m, date);
            let d = super::dictionary::new_dict(m, &[(size_key, size), (type_key, ty), (mod_key, date)]);
            objc::autorelease(m, d)
    })
}

fn attributes_of_item(m: &mut Machine) {
    let (_this, _sel, path, err): (Id, Sel, Id, GuestPtr) = m.args();
    let p = to_rust(m, path);
    let r = match attributes_dict(m, &p) {
        Some(d) => d,
        None => {
            set_error(m, err, 260, "The file doesn't exist.");
            NIL
        }
    };
    m.ret_u32(r);
}

fn file_attributes_traverse(m: &mut Machine) {
    let (_this, _sel, path, traverse): (Id, Sel, Id, bool) = m.args();
    let p = to_rust(m, path);
    let r = if traverse && m.fs.link_target(&p).is_some() { attributes_dict_followed(m, &p) } else { attributes_dict(m, &p) };
    m.ret_u32(r.unwrap_or(NIL));
}

fn attributes_dict_followed(m: &mut Machine, p: &str) -> Option<Id> {
    let target = m.fs.link_target(p)?;
    let base = if target.starts_with('/') { target } else { path_append(p.rsplit_once('/').map(|x| x.0).unwrap_or(""), &target) };
    attributes_dict(m, &base)
}

fn current_directory(m: &mut Machine) {
    let cwd = m.fs.cwd.clone();
    let r = new_autoreleased(m, &cwd);
    m.ret_u32(r);
}

fn contents_at_path(m: &mut Machine) {
    let (_this, _sel, path): (Id, Sel, Id) = m.args();
    let p = to_rust(m, path);
    let r = match m.fs.resolve(&p).and_then(|h| std::fs::read(h.host).ok()) {
        Some(b) => super::data::new_data_autoreleased(m, &b),
        None => NIL,
    };
    m.ret_u32(r);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSDirectoryEnumerator",
    superclass: Some("NSEnumerator"),
    class_methods: &[],
    instance_methods: &[
        ("nextObject", dir_next),
        ("allObjects", dir_all),
        ("skipDescendents", dir_skip),
        ("skipDescendants", dir_skip),
        ("fileAttributes", dir_file_attributes),
        ("directoryAttributes", dir_attributes),
        ("level", dir_level),
        ("dealloc", dir_dealloc),
    ],
}, ClassTemplate {
    name: "NSFileManager",
    superclass: Some("NSObject"),
    class_methods: &[("defaultManager", default_manager)],
    instance_methods: &[
        ("fileExistsAtPath:", file_exists),
        ("fileExistsAtPath:isDirectory:", file_exists_is_dir),
        ("isWritableFileAtPath:", writable),
        ("isReadableFileAtPath:", readable),
        ("isDeletableFileAtPath:", writable),
        (
            "createDirectoryAtPath:withIntermediateDirectories:attributes:error:",
            create_directory,
        ),
        ("createDirectoryAtPath:attributes:", create_directory_old),
        ("createFileAtPath:contents:attributes:", create_file),
        ("removeItemAtPath:error:", remove_item),
        ("copyItemAtPath:toPath:error:", copy_item),
        ("moveItemAtPath:toPath:error:", move_item),
        ("linkItemAtPath:toPath:error:", link_item),
        ("contentsOfDirectoryAtPath:error:", contents_of_directory),
        ("directoryContentsAtPath:", directory_contents_old),
        ("enumeratorAtPath:", enumerator_at_path),
        ("attributesOfItemAtPath:error:", attributes_of_item),
        ("currentDirectoryPath", current_directory),
        ("changeCurrentDirectoryPath:", change_cwd),
        ("createSymbolicLinkAtPath:withDestinationPath:error:", create_symlink),
        ("destinationOfSymbolicLinkAtPath:error:", destination_of_symlink),
        ("displayNameAtPath:", display_name),
        ("subpathsAtPath:", subpaths_at_path),
        ("subpathsOfDirectoryAtPath:error:", subpaths_of_directory),
        ("fileAttributesAtPath:traverseLink:", file_attributes_traverse),
        ("contentsAtPath:", contents_at_path),
    ],
}];

pub fn filesystem_sizes() -> (u64, u64) {
    (16_000_000_000, 8_000_000_000)
}

fn filesystem_attributes(m: &mut Machine) {
    let (_this, _sel, path, err): (Id, Sel, Id, GuestPtr) = m.args();
    let p = to_rust(m, path);
    if exists(m, &p).is_none() {
        set_error(m, err, 260, "The file doesn't exist.");
        m.ret_u32(NIL);
        return;
    }
    let (total, free) = filesystem_sizes();
    let size_key = super::string::get_or_constant(m, "NSFileSystemSize");
    let free_key = super::string::get_or_constant(m, "NSFileSystemFreeSize");
    let nodes_key = super::string::get_or_constant(m, "NSFileSystemNodes");
    let free_nodes_key = super::string::get_or_constant(m, "NSFileSystemFreeNodes");
    let number_key = super::string::get_or_constant(m, "NSFileSystemNumber");
    let size = super::number::new_number_autoreleased(m, super::number::NumberData::UInt(total));
    let free_v = super::number::new_number_autoreleased(m, super::number::NumberData::UInt(free));
    let nodes = super::number::new_number_autoreleased(m, super::number::NumberData::UInt(1_000_000));
    let free_nodes = super::number::new_number_autoreleased(m, super::number::NumberData::UInt(900_000));
    let number = super::number::new_number_autoreleased(m, super::number::NumberData::UInt(0x0100_0004));
    let d = super::dictionary::new_dict(m, &[(size_key, size), (free_key, free_v), (nodes_key, nodes), (free_nodes_key, free_nodes), (number_key, number)]);
    let r = objc::autorelease(m, d);
    m.ret_u32(r);
}

fn url_for_directory(m: &mut Machine) {
    let (_this, _sel, dir, domain, _appropriate, create, err): (Id, Sel, u32, u32, Id, bool, GuestPtr) = m.args();
    let home = m.fs.guest_home().to_string();
    let sub = match (dir, domain & 1) {
        (9, 1) => Some("Documents"),
        (13, 1) => Some("Library/Caches"),
        (5, 1) => Some("Library"),
        (14, 1) => Some("Library/Application Support"),
        _ => None,
    };
    let Some(sub) = sub else {
        set_error(m, err, 4, "The requested directory is not available.");
        m.ret_u32(NIL);
        return;
    };
    let path = path_append(&home, sub);
    if create {
        if let Some(hp) = m.fs.resolve(&path) {
            let _ = std::fs::create_dir_all(&hp.host);
        }
    }
    let r = super::url::new_file_url(m, &format!("{path}/"));
    m.ret_u32(r);
}

pub const EXTRA_CATEGORIES: &[crate::objc::CategoryTemplate] = &[crate::objc::CategoryTemplate {
    class: "NSFileManager",
    class_methods: &[],
    instance_methods: &[("attributesOfFileSystemForPath:error:", filesystem_attributes), ("URLForDirectory:inDomain:appropriateForURL:create:error:", url_for_directory)],
}];

fn fm_contents_url(m: &mut Machine) {
    let (this, _sel, url, _keys, opts, err): (Id, Sel, Id, Id, u32, GuestPtr) = m.args();
    let path = file_path(m, url, "contentsOfDirectoryAtURL:includingPropertiesForKeys:options:error:");
    let names = msg(m, this, "contentsOfDirectoryAtPath:error:", &[path, err]);
    if names == NIL {
        m.ret_u32(NIL);
        return;
    }
    let mut out = Vec::new();
    for n in super::array::items_of(m, names) {
        let t = to_rust(m, n);
        if opts & 4 != 0 && t.starts_with('.') {
            continue;
        }
        let full = msg(m, path, "stringByAppendingPathComponent:", &[n]);
        out.push(msg_class(m, "NSURL", "fileURLWithPath:", &[full]));
    }
    let r = super::array::new_array_autoreleased(m, &out);
    m.ret_u32(r);
}

fn fm_create_dir_url(m: &mut Machine) {
    let (this, _sel, url, inter, attrs, err): (Id, Sel, Id, u32, Id, GuestPtr) = m.args();
    let path = file_path(m, url, "createDirectoryAtURL:withIntermediateDirectories:attributes:error:");
    let r = msg(m, this, "createDirectoryAtPath:withIntermediateDirectories:attributes:error:", &[path, inter & 0xff, attrs, err]);
    m.ret_bool(r & 0xff != 0);
}

fn fm_move_url(m: &mut Machine) {
    let (this, _sel, from, to, err): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let a = file_path(m, from, "moveItemAtURL:toURL:error:");
    let b = file_path(m, to, "moveItemAtURL:toURL:error:");
    let r = msg(m, this, "moveItemAtPath:toPath:error:", &[a, b, err]);
    m.ret_bool(r & 0xff != 0);
}

fn fm_link_url(m: &mut Machine) {
    let (this, _sel, from, to, err): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let a = file_path(m, from, "linkItemAtURL:toURL:error:");
    let b = file_path(m, to, "linkItemAtURL:toURL:error:");
    let r = msg(m, this, "linkItemAtPath:toPath:error:", &[a, b, err]);
    m.ret_bool(r & 0xff != 0);
}

fn fm_copy_url(m: &mut Machine) {
    let (this, _sel, from, to, err): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let a = file_path(m, from, "copyItemAtURL:toURL:error:");
    let b = file_path(m, to, "copyItemAtURL:toURL:error:");
    let r = msg(m, this, "copyItemAtPath:toPath:error:", &[a, b, err]);
    m.ret_bool(r & 0xff != 0);
}

fn fm_remove_url(m: &mut Machine) {
    let (this, _sel, url, err): (Id, Sel, Id, GuestPtr) = m.args();
    let a = file_path(m, url, "removeItemAtURL:error:");
    let r = msg(m, this, "removeItemAtPath:error:", &[a, err]);
    m.ret_bool(r & 0xff != 0);
}

fn fm_enumerator_url(m: &mut Machine) {
    let (this, _sel, url, _keys, opts, _handler): (Id, Sel, Id, Id, u32, GuestPtr) = m.args();
    let path = file_path(m, url, "enumeratorAtURL:includingPropertiesForKeys:options:errorHandler:");
    let subs = msg(m, this, "subpathsAtPath:", &[path]);
    let mut out = Vec::new();
    if subs != NIL {
        for n in super::array::items_of(m, subs) {
            let t = to_rust(m, n);
            if opts & 1 != 0 && t.contains('/') {
                continue;
            }
            if opts & 4 != 0 && t.split('/').any(|c| c.starts_with('.')) {
                continue;
            }
            let full = msg(m, path, "stringByAppendingPathComponent:", &[n]);
            out.push(msg_class(m, "NSURL", "fileURLWithPath:", &[full]));
        }
    }
    let r = super::enumerator::new_enumerator(m, out);
    m.ret_u32(r);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "NSFileManager",
        class_methods: &[],
        instance_methods: &[
            ("contentsOfDirectoryAtURL:includingPropertiesForKeys:options:error:", fm_contents_url),
            ("createDirectoryAtURL:withIntermediateDirectories:attributes:error:", fm_create_dir_url),
            ("moveItemAtURL:toURL:error:", fm_move_url),
            ("linkItemAtURL:toURL:error:", fm_link_url),
            ("copyItemAtURL:toURL:error:", fm_copy_url),
            ("removeItemAtURL:error:", fm_remove_url),
            ("enumeratorAtURL:includingPropertiesForKeys:options:errorHandler:", fm_enumerator_url),
        ],
    },
    CategoryTemplate {
        class: "NSFileManager",
        class_methods: &[],
        instance_methods: &[
            ("URLsForDirectory:inDomains:", fm_urls_for_directory),
            ("setAttributes:ofItemAtPath:error:", fm_set_attributes),
            ("fileSystemRepresentationWithPath:", fm_fs_representation),
            ("stringWithFileSystemRepresentation:length:", string_with_fs_representation),
            ("URLForUbiquityContainerIdentifier:", fm_no_ubiquity),
            ("ubiquityIdentityToken", fm_no_ubiquity_token),
            ("evictUbiquitousItemAtURL:error:", fm_evict_ubiquitous),
            ("startDownloadingUbiquitousItemAtURL:error:", fm_start_downloading_ubiquitous),
            ("setUbiquitous:itemAtURL:destinationURL:error:", fm_set_ubiquitous),
            ("fileSystemAttributesAtPath:", fm_file_system_attributes),
            ("movePath:toPath:handler:", fm_move_path_handler),
        ],
    },
];

fn fm_fs_representation(m: &mut Machine) {
    let (_this, _sel, path): (Id, Sel, Id) = m.args();
    let r = msg(m, path, "fileSystemRepresentation", &[]);
    m.ret_u32(r);
}

fn fm_urls_for_directory(m: &mut Machine) {
    let (this, _sel, dir, domain): (Id, Sel, u32, u32) = m.args();
    let sel = objc::sel(m, "URLForDirectory:inDomain:appropriateForURL:create:error:");
    let u = objc::msg_send(m, this, sel, &[dir, domain, NIL, 0, 0]).0;
    let list = if u == NIL { Vec::new() } else { vec![u] };
    let r = super::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn fm_set_attributes(m: &mut Machine) {
    let (_this, _sel, attrs, path, err): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let p = to_rust(m, path);
    let Some(hp) = m.fs.resolve(&p) else {
        set_error(m, err, 4, "The file doesn't exist.");
        m.ret_bool(false);
        return;
    };
    if !hp.host.exists() {
        set_error(m, err, 4, "The file doesn't exist.");
        m.ret_bool(false);
        return;
    }
    for (k, v) in super::dictionary::entries(m, attrs) {
        let key = to_rust(m, k);
        match key.as_str() {
            "NSFileProtectionKey" | "NSFileExtendedAttributes" | "NSFilePosixPermissions" | "NSFileOwnerAccountName" | "NSFileGroupOwnerAccountName" => {}
            "NSFileOwnerAccountID" | "NSFileGroupOwnerAccountID" => {
                let id = super::number::number_of(m, v).map(|n| n.as_i64()).unwrap_or(-1);
                if id != 501 {
                    set_error(m, err, 513, "You don't have permission to change the owner of the file.");
                    m.ret_bool(false);
                    return;
                }
            }
            "NSFileModificationDate" => {
                let t = super::date::interval_of(m, v) + 978_307_200.0;
                let when = std::time::UNIX_EPOCH + std::time::Duration::from_secs_f64(t.max(0.0));
                let ok = std::fs::File::options().write(true).open(&hp.host).and_then(|f| f.set_modified(when)).is_ok();
                if !ok {
                    set_error(m, err, 513, "You don't have permission to modify the file.");
                    m.ret_bool(false);
                    return;
                }
            }
            other => m.crash(&format!("-[NSFileManager setAttributes:ofItemAtPath:error:] with the attribute {other} is not implemented")),
        }
    }
    m.ret_bool(true);
}

fn fm_no_ubiquity(m: &mut Machine) {
    let (_this, _sel, _ident): (Id, Sel, Id) = m.args();
    m.ret_u32(NIL);
}

fn ubiquity_failure(m: &mut Machine, url: Id, err: GuestPtr) {
    let on_disk = url != NIL && msg(m, url, "isFileURL", &[]) & 0xff != 0 && {
        let p = msg(m, url, "path", &[]);
        let p = to_rust(m, p);
        exists(m, &p).is_some()
    };
    if on_disk {
        set_error(m, err, 4353, "The file isn't in iCloud: no iCloud account is available.");
    } else {
        set_error(m, err, 4, "The file doesn't exist.");
    }
    m.ret_bool(false);
}

fn fm_evict_ubiquitous(m: &mut Machine) {
    let (_this, _sel, url, err): (Id, Sel, Id, GuestPtr) = m.args();
    ubiquity_failure(m, url, err);
}

fn fm_start_downloading_ubiquitous(m: &mut Machine) {
    let (_this, _sel, url, err): (Id, Sel, Id, GuestPtr) = m.args();
    ubiquity_failure(m, url, err);
}

fn fm_set_ubiquitous(m: &mut Machine) {
    let (_this, _sel, _flag, url, _dest, err): (Id, Sel, bool, Id, Id, GuestPtr) = m.args();
    ubiquity_failure(m, url, err);
}

fn fm_file_system_attributes(m: &mut Machine) {
    let (this, _sel, path): (Id, Sel, Id) = m.args();
    let r = msg(m, this, "attributesOfFileSystemForPath:error:", &[path, 0]);
    m.ret_u32(r);
}

fn fm_move_path_handler(m: &mut Machine) {
    let (this, _sel, from, to, handler): (Id, Sel, Id, Id, Id) = m.args();
    if objc::responds_to(m, handler, "fileManager:willProcessPath:") {
        msg(m, handler, "fileManager:willProcessPath:", &[this, from]);
    }
    let ok = msg(m, this, "moveItemAtPath:toPath:error:", &[from, to, 0]) & 0xff != 0;
    if !ok && objc::responds_to(m, handler, "fileManager:shouldProceedAfterError:") {
        let path_key = super::string::get_or_constant(m, "Path");
        let to_key = super::string::get_or_constant(m, "ToPath");
        let error_key = super::string::get_or_constant(m, "Error");
        let reason = new_autoreleased(m, "Move failed");
        let info = super::dictionary::new_dict(m, &[(path_key, from), (to_key, to), (error_key, reason)]);
        msg(m, handler, "fileManager:shouldProceedAfterError:", &[this, info]);
        objc::release(m, info);
    }
    m.ret_bool(ok);
}

fn fm_no_ubiquity_token(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}
