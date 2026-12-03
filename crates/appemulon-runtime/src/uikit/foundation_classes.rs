use crate::objc;
use crate::objc::msg;
use crate::objc::Class;
use crate::objc::ClassTemplate;
use crate::objc::Id;
use crate::objc::Sel;
use crate::objc::NIL;
use crate::Machine;

fn transformer_set(m: &mut Machine) {
    let (_cls, _sel, t, name): (Class, Sel, Id, Id) = m.args();
    let key = crate::foundation::string::to_rust(m, name);
    let t = objc::retain(m, t);
    if let Some(old) = if t == NIL { m.fw.uikit.value_transformers.remove(&key) } else { m.fw.uikit.value_transformers.insert(key, t) } {
        objc::release(m, old);
    }
}

fn transformer_get(m: &mut Machine) {
    let (_cls, _sel, name): (Class, Sel, Id) = m.args();
    let key = crate::foundation::string::to_rust(m, name);
    let r = m.fw.uikit.value_transformers.get(&key).copied().unwrap_or(NIL);
    m.ret_u32(r);
}

fn transformer_names(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let keys: Vec<String> = m.fw.uikit.value_transformers.keys().cloned().collect();
    let items: Vec<Id> = keys.iter().map(|k| crate::foundation::string::new_autoreleased(m, k)).collect();
    let r = crate::foundation::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn transformer_value_class(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let r = objc::class_named(m, "NSObject");
    m.ret_u32(r);
}

fn transformer_allows_reverse(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    m.ret_bool(true);
}

fn transformer_transform(m: &mut Machine) {
    let (_this, _sel, v): (Id, Sel, Id) = m.args();
    m.ret_u32(v);
}

fn transformer_reverse(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let cls = objc::isa(m, this);
    if msg(m, cls, "allowsReverseTransformation", &[]) & 0xff == 0 {
        objc::raise_exception(m, "NSInternalInconsistencyException", "NSValueTransformer: this transformer does not allow reverse transformation");
    }
    let r = msg(m, this, "transformedValue:", &[v]);
    m.ret_u32(r);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSValueTransformer",
        superclass: Some("NSObject"),
        class_methods: &[
            ("setValueTransformer:forName:", transformer_set),
            ("valueTransformerForName:", transformer_get),
            ("valueTransformerNames", transformer_names),
            ("transformedValueClass", transformer_value_class),
            ("allowsReverseTransformation", transformer_allows_reverse),
        ],
        instance_methods: &[("transformedValue:", transformer_transform), ("reverseTransformedValue:", transformer_reverse)],
    },
    ClassTemplate { name: "NSPipe", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "NSDataDetector", superclass: Some("NSRegularExpression"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "NSMetadataQuery", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "NSPointerArray", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "NSProgress", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "NSFileVersion", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
];
