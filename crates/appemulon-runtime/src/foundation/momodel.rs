use super::coder::{self, Val};
use super::string::{new_string, to_rust};
use crate::objc::{self, alloc_object, autorelease, msg, msg_class, Class, Id, Sel, NIL};
use crate::Machine;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

struct Obj {
    class: String,
    values: Vec<(String, Val)>,
    prim: Option<Val>,
}

impl Obj {
    fn val(&self, key: &str) -> Option<&Val> {
        self.values.iter().find(|(k, _)| k == key).map(|x| &x.1)
    }

    fn uid(&self, key: &str) -> usize {
        match self.val(key) {
            Some(Val::Obj(i)) => *i,
            _ => 0,
        }
    }

    fn int(&self, key: &str) -> i64 {
        match self.val(key) {
            Some(Val::Int(i)) => *i,
            Some(Val::Bool(b)) => *b as i64,
            Some(Val::Float(f)) => *f as i64,
            _ => 0,
        }
    }

    fn flag(&self, key: &str) -> bool {
        self.int(key) != 0
    }

    fn refs(&self, key: &str) -> Vec<usize> {
        match self.val(key) {
            Some(Val::Array(a)) => a.iter().filter_map(|v| if let Val::Obj(i) = v { Some(*i) } else { None }).collect(),
            _ => Vec::new(),
        }
    }

    fn text(&self) -> Option<String> {
        match (&self.prim, self.val("NS.string")) {
            (Some(Val::Str(s)), _) => Some(s.clone()),
            (_, Some(Val::Str(s))) => Some(s.clone()),
            _ => None,
        }
    }
}

fn dict_pairs(o: &Obj, mut obj: impl FnMut(usize) -> Option<Obj>) -> Vec<(usize, usize)> {
    if o.val("NS.keys").is_none() && o.val("searchMapping").is_some() {
        let keys = obj(o.uid("searchMapping")).and_then(|s| obj(s.uid("keys"))).map(|k| k.refs("NS.objects")).unwrap_or_default();
        let values = obj(o.uid("values")).map(|v| v.refs("NS.objects")).unwrap_or_default();
        return keys.into_iter().zip(values).collect();
    }
    o.refs("NS.keys").into_iter().zip(o.refs("NS.objects")).collect()
}

struct Model {
    coder: Id,
}

impl Model {
    fn obj(&self, m: &mut Machine, i: usize) -> Option<Obj> {
        if i == 0 {
            return None;
        }
        let (classes, values, prim) = coder::entry_at(m, self.coder, i)?;
        Some(Obj { class: classes.first().cloned().unwrap_or_default(), values, prim })
    }

    fn need(&self, m: &mut Machine, i: usize, what: &str) -> Result<Obj, String> {
        self.obj(m, i).ok_or_else(|| format!("the model archive is missing its {what}"))
    }

    fn text(&self, m: &mut Machine, i: usize) -> Option<String> {
        self.obj(m, i)?.text()
    }

    fn string(&self, m: &mut Machine, o: &Obj, key: &str) -> Option<String> {
        match o.val(key)? {
            Val::Str(s) => Some(s.clone()),
            Val::Obj(i) => self.text(m, *i),
            _ => None,
        }
    }

    fn pairs(&self, m: &mut Machine, i: usize) -> Vec<(usize, usize)> {
        let Some(o) = self.obj(m, i) else { return Vec::new() };
        dict_pairs(&o, |j| self.obj(m, j))
    }

    fn items(&self, m: &mut Machine, i: usize) -> Vec<usize> {
        self.obj(m, i).map(|o| o.refs("NS.objects")).unwrap_or_default()
    }

    fn value(&self, m: &mut Machine, o: &Obj, key: &str) -> Id {
        match o.val(key) {
            Some(v) => {
                let v = v.clone();
                coder::decode_val(m, self.coder, &v)
            }
            None => NIL,
        }
    }
}

fn operator(kind: i64) -> Option<&'static str> {
    Some(match kind {
        0 => "<",
        1 => "<=",
        2 => ">",
        3 => ">=",
        4 => "==",
        5 => "!=",
        6 => "MATCHES",
        7 => "LIKE",
        8 => "BEGINSWITH",
        9 => "ENDSWITH",
        10 => "IN",
        99 => "CONTAINS",
        100 => "BETWEEN",
        _ => return None,
    })
}

fn key_arg(m: &mut Machine, path: &str, args: &mut Vec<Id>) -> String {
    let s = new_string(m, path);
    let s = autorelease(m, s);
    args.push(s);
    "%K".into()
}

fn expression(md: &Model, m: &mut Machine, i: usize, args: &mut Vec<Id>) -> Result<String, String> {
    let d = md.need(m, i, "expression")?;
    match d.int("NSExpressionType") {
        0 => {
            let v = md.value(m, &d, "NSConstantValue");
            if v == NIL {
                return Ok("nil".into());
            }
            args.push(v);
            Ok("%@".into())
        }
        1 => Ok("SELF".into()),
        2 => Ok(format!("${}", md.string(m, &d, "NSVariable").unwrap_or_default())),
        3 => {
            let selector = md.string(m, &d, "NSSelectorName").unwrap_or_default();
            let operand = md.obj(m, d.uid("NSOperand")).map(|o| o.int("NSExpressionType"));
            let first = md.obj(m, d.uid("NSArguments")).and_then(|a| a.refs("NS.objects").first().copied());
            let path = match first.and_then(|f| md.obj(m, f)) {
                Some(p) => md.string(m, &p, "NSKeyPath"),
                None => None,
            };
            match (selector.as_str(), operand, path) {
                ("valueForKey:", Some(1), Some(p)) => Ok(key_arg(m, &p, args)),
                _ => Err(format!("the Core Data model expression {selector} is not implemented yet")),
            }
        }
        10 => {
            let p = md.string(m, &d, "NSKeyPath").unwrap_or_default();
            Ok(key_arg(m, &p, args))
        }
        t => Err(format!("Core Data model expressions of type {t} are not implemented yet")),
    }
}

fn predicate(md: &Model, m: &mut Machine, i: usize, args: &mut Vec<Id>) -> Result<String, String> {
    let d = md.need(m, i, "predicate")?;
    match d.class.as_str() {
        "NSTruePredicate" => Ok("TRUEPREDICATE".into()),
        "NSFalsePredicate" => Ok("FALSEPREDICATE".into()),
        "NSCompoundPredicate" => {
            let mut parts = Vec::new();
            for s in md.items(m, d.uid("NSSubpredicates")) {
                parts.push(format!("({})", predicate(md, m, s, args)?));
            }
            match d.int("NSCompoundPredicateType") {
                0 => Ok(format!("NOT {}", parts.first().cloned().unwrap_or_default())),
                1 => Ok(parts.join(" AND ")),
                2 => Ok(parts.join(" OR ")),
                k => Err(format!("compound predicate type {k} is invalid")),
            }
        }
        "NSComparisonPredicate" => {
            let op = md.need(m, d.uid("NSPredicateOperator"), "predicate operator")?;
            let kind = op.int("NSOperatorType");
            let name = operator(kind).ok_or_else(|| format!("predicate operator {kind} is not implemented yet"))?;
            let options = op.int("NSOptions");
            let mut flags = String::new();
            if options & 1 != 0 {
                flags.push('c');
            }
            if options & 2 != 0 {
                flags.push('d');
            }
            let op_text = if flags.is_empty() { name.to_string() } else { format!("{name}[{flags}]") };
            let modifier = match op.int("NSModifier") {
                1 => "ALL ",
                2 => "ANY ",
                _ => "",
            };
            let left = expression(md, m, d.uid("NSLeftExpression"), args)?;
            let right = expression(md, m, d.uid("NSRightExpression"), args)?;
            let negate = if op.flag("NSNegate") { "NOT " } else { "" };
            Ok(format!("{negate}{modifier}{left} {op_text} {right}"))
        }
        other => Err(format!("archived {other} predicates in Core Data models are not implemented yet")),
    }
}

fn set_string(m: &mut Machine, o: Id, setter: &str, v: Option<String>) {
    if let Some(v) = v {
        let s = new_string(m, &v);
        msg(m, o, setter, &[s]);
        objc::release(m, s);
    }
}

fn make_attribute(md: &Model, m: &mut Machine, d: &Obj) -> Id {
    let cls = objc::class_named(m, "NSAttributeDescription");
    let attr = alloc_object(m, cls);
    let name = md.string(m, d, "NSPropertyName");
    set_string(m, attr, "setName:", name);
    msg(m, attr, "setAttributeType:", &[d.int("NSAttributeType") as u32]);
    msg(m, attr, "setOptional:", &[d.flag("NSIsOptional") as u32]);
    msg(m, attr, "setTransient:", &[d.flag("NSIsTransient") as u32]);
    msg(m, attr, "setIndexed:", &[d.flag("NSIsIndexed") as u32]);
    let class_name = md.string(m, d, "NSAttributeValueClassName");
    set_string(m, attr, "setAttributeValueClassName:", class_name);
    let transformer = md.string(m, d, "NSValueTransformerName");
    set_string(m, attr, "setValueTransformerName:", transformer);
    for (key, setter) in [("NSDefaultValue", "setDefaultValue:"), ("NSUserInfo", "setUserInfo:")] {
        let o = md.value(m, d, key);
        if o != NIL {
            msg(m, attr, setter, &[o]);
        }
    }
    attr
}

fn referenced(md: &Model, m: &mut Machine, d: &Obj, names: &[&str], object: &str, name_key: &str) -> Option<String> {
    for key in names {
        if let Some(s) = md.string(m, d, key) {
            return Some(s);
        }
    }
    let o = md.obj(m, d.uid(object))?;
    md.string(m, &o, name_key)
}

fn make_relationship(md: &Model, m: &mut Machine, d: &Obj) -> Id {
    let cls = objc::class_named(m, "NSRelationshipDescription");
    let r = alloc_object(m, cls);
    let name = md.string(m, d, "NSPropertyName");
    set_string(m, r, "setName:", name);
    msg(m, r, "setOptional:", &[d.flag("NSIsOptional") as u32]);
    msg(m, r, "setTransient:", &[d.flag("NSIsTransient") as u32]);
    msg(m, r, "setMinCount:", &[d.int("NSMinCount") as u32]);
    msg(m, r, "setMaxCount:", &[d.int("NSMaxCount") as u32]);
    msg(m, r, "setDeleteRule:", &[d.int("NSDeleteRule") as u32]);
    msg(m, r, "setOrdered:", &[d.flag("NSIsOrdered") as u32]);
    let dest = referenced(md, m, d, &["_NSDestinationEntityName", "NSDestinationEntityName"], "NSDestinationEntity", "NSEntityName");
    set_string(m, r, "setDestinationEntityName:", dest);
    let inverse = referenced(md, m, d, &["_NSInverseRelationshipName", "NSInverseName"], "NSInverseRelationship", "NSPropertyName");
    set_string(m, r, "setInverseRelationshipName:", inverse);
    let info = md.value(m, d, "NSUserInfo");
    if info != NIL {
        msg(m, r, "setUserInfo:", &[info]);
    }
    r
}

struct EntityParts {
    index: usize,
    entity: Id,
    parent: usize,
    own: Vec<Id>,
}

fn build(m: &mut Machine, model: Id, coder: Id, root: usize) -> Result<(), String> {
    let md = Model { coder };
    let rd = md.need(m, root, "root object")?;
    let ecls = objc::class_named(m, "NSEntityDescription");
    let mut parts: Vec<EntityParts> = Vec::new();
    for (_, ei) in md.pairs(m, rd.uid("NSEntities")) {
        let ed = md.need(m, ei, "entity")?;
        let name = md.string(m, &ed, "NSEntityName").unwrap_or_default();
        let entity = alloc_object(m, ecls);
        set_string(m, entity, "setName:", Some(name.clone()));
        let class_name = md.string(m, &ed, "NSClassNameForEntity");
        set_string(m, entity, "setManagedObjectClassName:", class_name);
        let hash = md.string(m, &ed, "NSVersionHashModifier");
        set_string(m, entity, "setVersionHashModifier:", hash);
        let mut own = Vec::new();
        for (_, pi) in md.pairs(m, ed.uid("NSProperties")) {
            let pd = md.need(m, pi, "property")?;
            match pd.class.as_str() {
                "NSAttributeDescription" => own.push(make_attribute(&md, m, &pd)),
                "NSRelationshipDescription" => own.push(make_relationship(&md, m, &pd)),
                other => {
                    let pname = md.string(m, &pd, "NSPropertyName").unwrap_or_default();
                    return Err(format!("{other} {name}.{pname} in Core Data models is not implemented yet"));
                }
            }
        }
        parts.push(EntityParts { index: ei, entity, parent: ed.uid("NSSuperentity"), own });
    }
    let mut entities = Vec::new();
    for idx in 0..parts.len() {
        let mut chain = Vec::new();
        let mut cur = Some(idx);
        while let Some(c) = cur {
            if chain.contains(&c) {
                break;
            }
            chain.push(c);
            let parent = parts[c].parent;
            cur = if parent == 0 { None } else { parts.iter().position(|p| p.index == parent) };
        }
        let mut all = Vec::new();
        for c in chain.iter().rev() {
            all.extend(parts[*c].own.iter().copied());
        }
        let arr = super::array::new_array_autoreleased(m, &all);
        msg(m, parts[idx].entity, "setProperties:", &[arr]);
        entities.push(parts[idx].entity);
    }
    for p in &parts {
        super::util::release_all(m, &p.own);
    }
    super::coredata_relationship::resolve(m, &entities);
    let arr = super::array::new_array_autoreleased(m, &entities);
    msg(m, model, "setEntities:", &[arr]);
    let mut templates = Vec::new();
    for (ki, ti) in md.pairs(m, rd.uid("NSFetchRequestTemplates")) {
        let tname = md.text(m, ki).unwrap_or_default();
        let td = md.need(m, ti, "fetch request template")?;
        let entity_index = td.uid("NSEntity");
        let ename = match md.obj(m, entity_index) {
            Some(e) => md.string(m, &e, "NSEntityName").unwrap_or_default(),
            None => String::new(),
        };
        let req = msg_class(m, "NSFetchRequest", "alloc", &[]);
        let en = new_string(m, &ename);
        let req = msg(m, req, "initWithEntityName:", &[en]);
        objc::release(m, en);
        if let Some(p) = parts.iter().find(|p| p.index == entity_index) {
            msg(m, req, "setEntity:", &[p.entity]);
        }
        let pi = td.uid("NSPredicate");
        if pi != 0 {
            let mut args = Vec::new();
            let format = predicate(&md, m, pi, &mut args)?;
            let f = new_string(m, &format);
            let arr = super::array::new_array_autoreleased(m, &args);
            let p = msg_class(m, "NSPredicate", "predicateWithFormat:argumentArray:", &[f, arr]);
            objc::release(m, f);
            msg(m, req, "setPredicate:", &[p]);
        }
        msg(m, req, "setFetchLimit:", &[td.int("NSFetchLimit") as u32]);
        msg(m, req, "setFetchOffset:", &[td.int("NSFetchOffset") as u32]);
        msg(m, req, "setFetchBatchSize:", &[td.int("NSBatchSize") as u32]);
        let key = new_string(m, &tname);
        templates.push((key, req));
    }
    for p in &parts {
        objc::release(m, p.entity);
    }
    let dict = super::dictionary::new_dict(m, &templates);
    for (k, r) in templates {
        super::util::release_all(m, &[k, r]);
    }
    msg(m, model, "setFetchRequestTemplatesByName:", &[dict]);
    objc::release(m, dict);
    Ok(())
}

struct ModelFile<'a>(&'a coder::Archive);

impl ModelFile<'_> {
    fn obj(&self, i: usize) -> Option<Obj> {
        let e = self.0.entries.get(i).filter(|_| i != 0)?;
        Some(Obj { class: e.classes.first().cloned().unwrap_or_default(), values: e.values.clone(), prim: e.prim.clone() })
    }

    fn string(&self, o: &Obj, key: &str) -> Option<String> {
        match o.val(key)? {
            Val::Str(s) => Some(s.clone()),
            Val::Obj(i) => self.obj(*i).and_then(|t| t.text()),
            _ => None,
        }
    }

    fn pairs(&self, i: usize) -> Vec<(usize, usize)> {
        self.obj(i).map(|o| dict_pairs(&o, |j| self.obj(j))).unwrap_or_default()
    }
}

pub fn model_accessors(bytes: &[u8]) -> Vec<String> {
    let Ok(archive) = coder::parse_keyed_archive(bytes) else { return Vec::new() };
    let file = ModelFile(&archive);
    let Some(root) = file.obj(archive.root).and_then(|top| file.obj(top.uid("root"))) else { return Vec::new() };
    let mut out = Vec::new();
    for (_, ei) in file.pairs(root.uid("NSEntities")) {
        let Some(entity) = file.obj(ei) else { continue };
        for (_, pi) in file.pairs(entity.uid("NSProperties")) {
            let Some(p) = file.obj(pi) else { continue };
            let many = match p.class.as_str() {
                "NSAttributeDescription" => false,
                "NSRelationshipDescription" => p.int("NSMaxCount") != 1,
                _ => continue,
            };
            if let Some(name) = file.string(&p, "NSPropertyName").filter(|n| !n.is_empty()) {
                out.extend(super::coredata::model_accessor_names(&name, many));
            }
        }
    }
    out
}

pub fn bundle_model_accessors(root: &Path) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        let Ok(rd) = crate::payload::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let path = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                dirs.push(path);
            } else if path.extension().is_some_and(|x| x == "mom") {
                if let Ok(bytes) = std::fs::read(&path) {
                    out.extend(model_accessors(&bytes));
                }
            }
        }
    }
    out
}

pub fn init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let Some(i) = coder::current_index(m, c) else {
        m.crash("-[NSManagedObjectModel initWithCoder:] outside of a keyed archive");
    };
    if let Err(e) = build(m, this, c, i) {
        m.crash(&format!("-[NSManagedObjectModel initWithCoder:]: {e}"));
    }
    m.ret_u32(this);
}

fn model_file(dir: &Path) -> Option<PathBuf> {
    if !dir.is_dir() {
        return Some(dir.to_path_buf());
    }
    let info = plist::Value::from_file(dir.join("VersionInfo.plist")).ok();
    let current = info.as_ref().and_then(|v| v.as_dictionary()).and_then(|d| d.get("NSManagedObjectModel_CurrentVersionName")).and_then(|v| v.as_string()).map(|s| s.to_string());
    if let Some(c) = current {
        let p = dir.join(format!("{c}.mom"));
        if p.is_file() {
            return Some(p);
        }
    }
    let mut moms: Vec<PathBuf> = crate::payload::read_dir(dir).ok()?.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "mom")).collect();
    moms.sort();
    if moms.len() == 1 { moms.pop() } else { None }
}

fn load_into(m: &mut Machine, model: Id, guest: &str) -> bool {
    let Some(hp) = m.fs.resolve(guest) else { return false };
    if !hp.host.exists() {
        return false;
    }
    let Some(file) = model_file(&hp.host) else {
        m.crash(&format!("Core Data: cannot choose the current model version in {guest}"));
    };
    let bytes = match std::fs::read(&file) {
        Ok(b) => b,
        Err(_) => return false,
    };
    let archive = match coder::parse_keyed_archive(&bytes) {
        Ok(a) => a,
        Err(e) => m.crash(&format!("Core Data model {guest}: {e}")),
    };
    let c = coder::new_coder(m, "NSKeyedUnarchiver", archive, NIL, Vec::new());
    let root = coder::root_index(m, c);
    let r = match root {
        Some(r) => build(m, model, c, r),
        None => Err("the model archive has no root object".into()),
    };
    objc::release(m, c);
    if let Err(e) = r {
        m.crash(&format!("Core Data model {guest}: {e}"));
    }
    true
}

pub fn init_with_contents_of_url(m: &mut Machine) {
    let (this, _sel, url): (Id, Sel, Id) = m.args();
    let p = if url == NIL { NIL } else { msg(m, url, "path", &[]) };
    let path = if p == NIL { String::new() } else { to_rust(m, p) };
    if path.is_empty() || !load_into(m, this, &path) {
        objc::release(m, this);
        m.ret_u32(NIL);
        return;
    }
    m.ret_u32(this);
}

fn bundle_models(m: &mut Machine, bundle: Id) -> Vec<String> {
    let p = msg(m, bundle, "bundlePath", &[]);
    if p == NIL {
        return Vec::new();
    }
    let guest = to_rust(m, p);
    let Some(hp) = m.fs.resolve(&guest) else { return Vec::new() };
    let Ok(rd) = crate::payload::read_dir(&hp.host) else { return Vec::new() };
    let mut names: Vec<String> = rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".mom") || n.ends_with(".momd")).collect();
    names.sort();
    names.into_iter().map(|n| format!("{}/{n}", guest.trim_end_matches('/'))).collect()
}

pub fn model_by_merging_models(m: &mut Machine) {
    let (cls, _sel, models): (Class, Sel, Id) = m.args();
    if models == NIL {
        m.ret_u32(NIL);
        return;
    }
    let mut entities: Vec<Id> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    let mut templates = Vec::new();
    for part in super::array::items_of(m, models) {
        let e = msg(m, part, "entities", &[]);
        for entity in super::array::items_of(m, e) {
            let n = msg(m, entity, "name", &[]);
            let name = if n == NIL { String::new() } else { super::string::to_rust(m, n) };
            match names.iter().position(|x| *x == name) {
                Some(i) if entities[i] == entity => {}
                Some(_) => objc::raise_exception(m, "NSInvalidArgumentException", &format!("Can't merge models with two different entities named '{name}'")),
                None => {
                    names.push(name);
                    entities.push(entity);
                }
            }
        }
        let t = msg(m, part, "fetchRequestTemplatesByName", &[]);
        if t != NIL {
            let keys = msg(m, t, "allKeys", &[]);
            for k in super::array::items_of(m, keys) {
                let v = msg(m, t, "objectForKey:", &[k]);
                templates.push((k, v));
            }
        }
    }
    let model = alloc_object(m, cls);
    let model = msg(m, model, "init", &[]);
    let arr = super::array::new_array_autoreleased(m, &entities);
    msg(m, model, "setEntities:", &[arr]);
    let dict = super::dictionary::new_dict(m, &templates);
    msg(m, model, "setFetchRequestTemplatesByName:", &[dict]);
    objc::release(m, dict);
    let r = autorelease(m, model);
    m.ret_u32(r);
}

pub fn merged_model_from_bundles(m: &mut Machine) {
    let (cls, _sel, bundles): (Class, Sel, Id) = m.args();
    let list = if bundles == NIL { vec![msg_class(m, "NSBundle", "mainBundle", &[])] } else { super::array::items_of(m, bundles) };
    let mut paths = Vec::new();
    for b in list {
        paths.extend(bundle_models(m, b));
    }
    if paths.is_empty() {
        m.ret_u32(NIL);
        return;
    }
    let mut entities = Vec::new();
    let mut templates = Vec::new();
    for p in paths {
        let part = alloc_object(m, cls);
        let part = msg(m, part, "init", &[]);
        if load_into(m, part, &p) {
            let e = msg(m, part, "entities", &[]);
            entities.extend(super::array::items_of(m, e));
            let t = msg(m, part, "fetchRequestTemplatesByName", &[]);
            if t != NIL {
                let keys = msg(m, t, "allKeys", &[]);
                for k in super::array::items_of(m, keys) {
                    let v = msg(m, t, "objectForKey:", &[k]);
                    templates.push((k, v));
                }
            }
        }
        autorelease(m, part);
    }
    let model = alloc_object(m, cls);
    let model = msg(m, model, "init", &[]);
    let arr = super::array::new_array_autoreleased(m, &entities);
    msg(m, model, "setEntities:", &[arr]);
    let dict = super::dictionary::new_dict(m, &templates);
    msg(m, model, "setFetchRequestTemplatesByName:", &[dict]);
    objc::release(m, dict);
    let r = autorelease(m, model);
    m.ret_u32(r);
}

#[cfg(test)]
mod tests {
    use super::model_accessors;
    use plist::{Dictionary, Uid, Value};

    fn object(class: u64, fields: &[(&str, Value)]) -> Value {
        let mut d = Dictionary::new();
        d.insert("$class".into(), Value::Uid(Uid::new(class)));
        for (k, v) in fields {
            d.insert((*k).into(), v.clone());
        }
        Value::Dictionary(d)
    }

    fn class(name: &str) -> Value {
        let mut d = Dictionary::new();
        d.insert("$classname".into(), Value::String(name.into()));
        d.insert("$classes".into(), Value::Array(vec![Value::String(name.into()), Value::String("NSObject".into())]));
        Value::Dictionary(d)
    }

    fn uid(i: u64) -> Value {
        Value::Uid(Uid::new(i))
    }

    fn uids(v: &[u64]) -> Value {
        Value::Array(v.iter().map(|i| uid(*i)).collect())
    }

    #[test]
    fn lists_accessors_of_compiled_model_entities() {
        let objects = vec![
            Value::String("$null".into()),
            object(12, &[("NSEntities", uid(2))]),
            object(13, &[("NS.keys", uids(&[3])), ("NS.objects", uids(&[4]))]),
            Value::String("TFSScribe".into()),
            object(14, &[("NSEntityName", uid(3)), ("NSProperties", uid(5))]),
            object(13, &[("NS.keys", uids(&[6, 8, 10])), ("NS.objects", uids(&[7, 9, 11]))]),
            Value::String("eventName".into()),
            object(15, &[("NSPropertyName", uid(6))]),
            Value::String("items".into()),
            object(16, &[("NSPropertyName", uid(8)), ("NSMaxCount", Value::Integer(0.into()))]),
            Value::String("owner".into()),
            object(16, &[("NSPropertyName", uid(10)), ("NSMaxCount", Value::Integer(1.into()))]),
            class("NSManagedObjectModel"),
            class("NSDictionary"),
            class("NSEntityDescription"),
            class("NSAttributeDescription"),
            class("NSRelationshipDescription"),
        ];
        let mut top = Dictionary::new();
        top.insert("root".into(), uid(1));
        let mut archive = Dictionary::new();
        archive.insert("$archiver".into(), Value::String("NSKeyedArchiver".into()));
        archive.insert("$version".into(), Value::Integer(100000.into()));
        archive.insert("$top".into(), Value::Dictionary(top));
        archive.insert("$objects".into(), Value::Array(objects));
        let mut bytes = Vec::new();
        plist::to_writer_binary(&mut bytes, &Value::Dictionary(archive)).expect("binary plist");
        let names = model_accessors(&bytes);
        for sel in ["eventName", "setEventName:", "primitiveEventName", "setPrimitiveEventName:", "items", "addItemsObject:", "removeItems:", "owner", "setOwner:"] {
            assert!(names.iter().any(|n| n == sel), "{sel}");
        }
        assert!(!names.iter().any(|n| n == "addEventNameObject:" || n == "addOwnerObject:"));
        assert!(model_accessors(b"not a plist").is_empty());
    }
}
