use crate::objc::{self, alloc_object, autorelease, free_object, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(serde::Serialize, serde::Deserialize)]
struct VersionData {
    url: Id,
    resolved: bool,
    discardable: bool,
}

fn existing_file(m: &mut Machine, url: Id) -> Option<std::path::PathBuf> {
    super::util::url_path_on_disk(m, url).filter(|p| p.exists())
}

fn missing_file_error(m: &mut Machine, err: GuestPtr) {
    if err != 0 {
        let e = super::error::new_error(m, "NSCocoaErrorDomain", 4, "The file doesn’t exist.");
        m.mem_mut().write_u32(err, e);
    }
}

fn current_version(m: &mut Machine) {
    let (cls, _sel, url): (Class, Sel, Id) = m.args();
    if existing_file(m, url).is_none() {
        m.ret_u32(NIL);
        return;
    }
    let o = alloc_object(m, cls);
    let url = msg(m, url, "copy", &[]);
    m.objc.set_host(o, VersionData { url, resolved: true, discardable: false });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn no_versions(m: &mut Machine) {
    let (_cls, _sel, url): (Class, Sel, Id) = m.args();
    let r = if existing_file(m, url).is_some() { super::array::new_array_autoreleased(m, &[]) } else { NIL };
    m.ret_u32(r);
}

fn remove_other_versions(m: &mut Machine) {
    let (_cls, _sel, url, err): (Class, Sel, Id, GuestPtr) = m.args();
    if existing_file(m, url).is_none() {
        missing_file_error(m, err);
        m.ret_bool(false);
        return;
    }
    m.ret_bool(true);
}

fn version(m: &mut Machine, this: Id) -> (Id, bool, bool) {
    m.objc.host::<VersionData>(this).map_or((NIL, true, false), |d| (d.url, d.resolved, d.discardable))
}

fn url(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = version(m, this).0;
    m.ret_u32(r);
}

fn localized_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let u = version(m, this).0;
    let r = if u == NIL { NIL } else { msg(m, u, "lastPathComponent", &[]) };
    m.ret_u32(r);
}

fn modification_date(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let u = version(m, this).0;
    let secs = existing_file(m, u)
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|meta| meta.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64());
    let r = match secs {
        Some(s) => {
            let d = super::date::new_date(m, s - super::date::REFERENCE_EPOCH);
            autorelease(m, d)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn is_conflict(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn has_local_contents(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let u = version(m, this).0;
    let r = existing_file(m, u).is_some();
    m.ret_bool(r);
}

fn is_resolved(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = version(m, this).1;
    m.ret_bool(r);
}

fn set_resolved(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    if let Some(d) = m.objc.host_mut::<VersionData>(this) {
        d.resolved = v & 0xff != 0;
    }
}

fn is_discardable(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = version(m, this).2;
    m.ret_bool(r);
}

fn set_discardable(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    if let Some(d) = m.objc.host_mut::<VersionData>(this) {
        d.discardable = v & 0xff != 0;
    }
}

fn remove_version(m: &mut Machine) {
    let (_this, _sel, err): (Id, Sel, GuestPtr) = m.args();
    if err != 0 {
        let e = super::error::new_error(m, "NSCocoaErrorDomain", 512, "The current version of a file cannot be removed.");
        m.mem_mut().write_u32(err, e);
    }
    m.ret_bool(false);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(u) = m.objc.host::<VersionData>(this).map(|d| d.url) {
        objc::release(m, u);
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSFileVersion",
    superclass: Some("NSObject"),
    class_methods: &[
        ("currentVersionOfItemAtURL:", current_version),
        ("otherVersionsOfItemAtURL:", no_versions),
        ("unresolvedConflictVersionsOfItemAtURL:", no_versions),
        ("removeOtherVersionsOfItemAtURL:error:", remove_other_versions),
    ],
    instance_methods: &[
        ("URL", url),
        ("localizedName", localized_name),
        ("modificationDate", modification_date),
        ("isConflict", is_conflict),
        ("hasLocalContents", has_local_contents),
        ("isResolved", is_resolved),
        ("setResolved:", set_resolved),
        ("isDiscardable", is_discardable),
        ("setDiscardable:", set_discardable),
        ("removeAndReturnError:", remove_version),
        ("dealloc", dealloc),
    ],
}];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn local_files_have_a_current_version_and_no_conflicts() {
        let mut b = Bench::new();
        let home = b.call_u32("_NSHomeDirectory", &[]);
        let home = b.to_string(home).unwrap();
        let path = b.string(&format!("{home}/Documents/version.txt"));
        let fm = b.class_msg("NSFileManager", "defaultManager", &[]);
        let dir = b.string(&format!("{home}/Documents"));
        b.msg(fm, "createDirectoryAtPath:withIntermediateDirectories:attributes:error:", &[dir, 1, 0, 0]);
        let contents = b.data(b"v1");
        b.msg(fm, "createFileAtPath:contents:attributes:", &[path, contents, 0]);
        let url = b.class_msg("NSURL", "fileURLWithPath:", &[path]);
        let v = b.class_msg("NSFileVersion", "currentVersionOfItemAtURL:", &[url]);
        assert_ne!(v, 0);
        assert_eq!(b.msg(v, "isConflict", &[]) & 0xff, 0);
        assert_ne!(b.msg(v, "modificationDate", &[]), 0);
        let name = b.msg(v, "localizedName", &[]);
        assert_eq!(b.to_string(name).as_deref(), Some("version.txt"));
        let conflicts = b.class_msg("NSFileVersion", "unresolvedConflictVersionsOfItemAtURL:", &[url]);
        assert_eq!(b.msg(conflicts, "count", &[]), 0);
        assert_eq!(b.class_msg("NSFileVersion", "removeOtherVersionsOfItemAtURL:error:", &[url, 0]) & 0xff, 1);
        let missing = b.string(&format!("{home}/Documents/none.txt"));
        let missing = b.class_msg("NSURL", "fileURLWithPath:", &[missing]);
        assert_eq!(b.class_msg("NSFileVersion", "currentVersionOfItemAtURL:", &[missing]), 0);
    }
}
