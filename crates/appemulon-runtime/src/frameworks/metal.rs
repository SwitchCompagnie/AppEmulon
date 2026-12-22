use crate::objc::{self, Class, ClassTemplate, Id, Sel, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::BTreeMap;

fn create_system_default_device(m: &mut Machine) {
    m.ret_u32(0);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[("_MTLCreateSystemDefaultDevice", create_system_default_device)];

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Word,
    Flag,
    Double,
    Float,
    Copied,
    Strong,
}

struct Prop {
    get: &'static str,
    set: Option<&'static str>,
    kind: Kind,
    default: u64,
}

struct Owned {
    get: &'static str,
    set: Option<&'static str>,
    class: &'static str,
}

struct Shape {
    class: &'static str,
    props: &'static [Prop],
    owned: &'static [Owned],
    element: Option<(&'static str, u32)>,
}

const fn word(get: &'static str, set: &'static str, default: u32) -> Prop {
    Prop { get, set: Some(set), kind: Kind::Word, default: default as u64 }
}

const fn flag(get: &'static str, set: &'static str, default: bool) -> Prop {
    Prop { get, set: Some(set), kind: Kind::Flag, default: default as u64 }
}

const fn copied(get: &'static str, set: &'static str) -> Prop {
    Prop { get, set: Some(set), kind: Kind::Copied, default: 0 }
}

const fn strong(get: &'static str, set: &'static str) -> Prop {
    Prop { get, set: Some(set), kind: Kind::Strong, default: 0 }
}

const fn read_word(get: &'static str) -> Prop {
    Prop { get, set: None, kind: Kind::Word, default: 0 }
}

const fn read_object(get: &'static str) -> Prop {
    Prop { get, set: None, kind: Kind::Strong, default: 0 }
}

const TEXTURE_2D: u32 = 2;
const TEXTURE_CUBE: u32 = 5;
const PIXEL_FORMAT_RGBA8_UNORM: u32 = 70;
const STEP_PER_VERTEX: u32 = 1;
const BLEND_ONE: u32 = 1;
const COMPARE_ALWAYS: u32 = 7;
const COLOR_WRITE_ALL: u32 = 0xf;
const TEXTURE_USAGE_SHADER_READ: u32 = 1;
const STORAGE_MODE_SHIFT: u32 = 4;
const MAX_VERTEX_ATTRIBUTES: u32 = 31;
const MAX_BUFFER_LAYOUTS: u32 = 31;
const MAX_COLOR_ATTACHMENTS: u32 = 8;

const SHAPES: &[Shape] = &[
    Shape {
        class: "MTLTextureDescriptor",
        props: &[
            word("textureType", "setTextureType:", TEXTURE_2D),
            word("pixelFormat", "setPixelFormat:", PIXEL_FORMAT_RGBA8_UNORM),
            word("width", "setWidth:", 1),
            word("height", "setHeight:", 1),
            word("depth", "setDepth:", 1),
            word("mipmapLevelCount", "setMipmapLevelCount:", 1),
            word("sampleCount", "setSampleCount:", 1),
            word("arrayLength", "setArrayLength:", 1),
            word("cpuCacheMode", "setCpuCacheMode:", 0),
            word("storageMode", "setStorageMode:", 0),
            word("usage", "setUsage:", TEXTURE_USAGE_SHADER_READ),
        ],
        owned: &[],
        element: None,
    },
    Shape {
        class: "MTLVertexDescriptor",
        props: &[],
        owned: &[
            Owned { get: "attributes", set: None, class: "MTLVertexAttributeDescriptorArray" },
            Owned { get: "layouts", set: None, class: "MTLVertexBufferLayoutDescriptorArray" },
        ],
        element: None,
    },
    Shape { class: "MTLVertexAttributeDescriptorArray", props: &[], owned: &[], element: Some(("MTLVertexAttributeDescriptor", MAX_VERTEX_ATTRIBUTES)) },
    Shape {
        class: "MTLVertexAttributeDescriptor",
        props: &[word("format", "setFormat:", 0), word("offset", "setOffset:", 0), word("bufferIndex", "setBufferIndex:", 0)],
        owned: &[],
        element: None,
    },
    Shape { class: "MTLVertexBufferLayoutDescriptorArray", props: &[], owned: &[], element: Some(("MTLVertexBufferLayoutDescriptor", MAX_BUFFER_LAYOUTS)) },
    Shape {
        class: "MTLVertexBufferLayoutDescriptor",
        props: &[word("stride", "setStride:", 0), word("stepFunction", "setStepFunction:", STEP_PER_VERTEX), word("stepRate", "setStepRate:", 1)],
        owned: &[],
        element: None,
    },
    Shape {
        class: "MTLRenderPipelineDescriptor",
        props: &[
            copied("label", "setLabel:"),
            strong("vertexFunction", "setVertexFunction:"),
            strong("fragmentFunction", "setFragmentFunction:"),
            copied("vertexDescriptor", "setVertexDescriptor:"),
            word("sampleCount", "setSampleCount:", 1),
            flag("isAlphaToCoverageEnabled", "setAlphaToCoverageEnabled:", false),
            flag("isAlphaToOneEnabled", "setAlphaToOneEnabled:", false),
            flag("isRasterizationEnabled", "setRasterizationEnabled:", true),
            word("depthAttachmentPixelFormat", "setDepthAttachmentPixelFormat:", 0),
            word("stencilAttachmentPixelFormat", "setStencilAttachmentPixelFormat:", 0),
        ],
        owned: &[Owned { get: "colorAttachments", set: None, class: "MTLRenderPipelineColorAttachmentDescriptorArray" }],
        element: None,
    },
    Shape {
        class: "MTLRenderPipelineColorAttachmentDescriptorArray",
        props: &[],
        owned: &[],
        element: Some(("MTLRenderPipelineColorAttachmentDescriptor", MAX_COLOR_ATTACHMENTS)),
    },
    Shape {
        class: "MTLRenderPipelineColorAttachmentDescriptor",
        props: &[
            word("pixelFormat", "setPixelFormat:", 0),
            flag("isBlendingEnabled", "setBlendingEnabled:", false),
            word("sourceRGBBlendFactor", "setSourceRGBBlendFactor:", BLEND_ONE),
            word("destinationRGBBlendFactor", "setDestinationRGBBlendFactor:", 0),
            word("rgbBlendOperation", "setRgbBlendOperation:", 0),
            word("sourceAlphaBlendFactor", "setSourceAlphaBlendFactor:", BLEND_ONE),
            word("destinationAlphaBlendFactor", "setDestinationAlphaBlendFactor:", 0),
            word("alphaBlendOperation", "setAlphaBlendOperation:", 0),
            word("writeMask", "setWriteMask:", COLOR_WRITE_ALL),
        ],
        owned: &[],
        element: None,
    },
    Shape {
        class: "MTLRenderPassDescriptor",
        props: &[strong("visibilityResultBuffer", "setVisibilityResultBuffer:")],
        owned: &[
            Owned { get: "colorAttachments", set: None, class: "MTLRenderPassColorAttachmentDescriptorArray" },
            Owned { get: "depthAttachment", set: Some("setDepthAttachment:"), class: "MTLRenderPassDepthAttachmentDescriptor" },
            Owned { get: "stencilAttachment", set: Some("setStencilAttachment:"), class: "MTLRenderPassStencilAttachmentDescriptor" },
        ],
        element: None,
    },
    Shape {
        class: "MTLRenderPassColorAttachmentDescriptorArray",
        props: &[],
        owned: &[],
        element: Some(("MTLRenderPassColorAttachmentDescriptor", MAX_COLOR_ATTACHMENTS)),
    },
    Shape {
        class: "MTLRenderPassAttachmentDescriptor",
        props: &[
            strong("texture", "setTexture:"),
            word("level", "setLevel:", 0),
            word("slice", "setSlice:", 0),
            word("depthPlane", "setDepthPlane:", 0),
            strong("resolveTexture", "setResolveTexture:"),
            word("resolveLevel", "setResolveLevel:", 0),
            word("resolveSlice", "setResolveSlice:", 0),
            word("resolveDepthPlane", "setResolveDepthPlane:", 0),
            word("loadAction", "setLoadAction:", 0),
            word("storeAction", "setStoreAction:", 0),
        ],
        owned: &[],
        element: None,
    },
    Shape { class: "MTLRenderPassColorAttachmentDescriptor", props: &[], owned: &[], element: None },
    Shape {
        class: "MTLRenderPassDepthAttachmentDescriptor",
        props: &[Prop { get: "clearDepth", set: Some("setClearDepth:"), kind: Kind::Double, default: 0x3ff0_0000_0000_0000 }],
        owned: &[],
        element: None,
    },
    Shape { class: "MTLRenderPassStencilAttachmentDescriptor", props: &[word("clearStencil", "setClearStencil:", 0)], owned: &[], element: None },
    Shape {
        class: "MTLDepthStencilDescriptor",
        props: &[
            copied("label", "setLabel:"),
            word("depthCompareFunction", "setDepthCompareFunction:", COMPARE_ALWAYS),
            flag("isDepthWriteEnabled", "setDepthWriteEnabled:", false),
        ],
        owned: &[
            Owned { get: "frontFaceStencil", set: Some("setFrontFaceStencil:"), class: "MTLStencilDescriptor" },
            Owned { get: "backFaceStencil", set: Some("setBackFaceStencil:"), class: "MTLStencilDescriptor" },
        ],
        element: None,
    },
    Shape {
        class: "MTLStencilDescriptor",
        props: &[
            word("stencilCompareFunction", "setStencilCompareFunction:", COMPARE_ALWAYS),
            word("stencilFailureOperation", "setStencilFailureOperation:", 0),
            word("depthFailureOperation", "setDepthFailureOperation:", 0),
            word("depthStencilPassOperation", "setDepthStencilPassOperation:", 0),
            word("readMask", "setReadMask:", u32::MAX),
            word("writeMask", "setWriteMask:", u32::MAX),
        ],
        owned: &[],
        element: None,
    },
    Shape {
        class: "MTLSamplerDescriptor",
        props: &[
            copied("label", "setLabel:"),
            word("minFilter", "setMinFilter:", 0),
            word("magFilter", "setMagFilter:", 0),
            word("mipFilter", "setMipFilter:", 0),
            word("maxAnisotropy", "setMaxAnisotropy:", 1),
            word("sAddressMode", "setSAddressMode:", 0),
            word("tAddressMode", "setTAddressMode:", 0),
            word("rAddressMode", "setRAddressMode:", 0),
            flag("normalizedCoordinates", "setNormalizedCoordinates:", true),
            Prop { get: "lodMinClamp", set: Some("setLodMinClamp:"), kind: Kind::Float, default: 0 },
            Prop { get: "lodMaxClamp", set: Some("setLodMaxClamp:"), kind: Kind::Float, default: 0x7f7f_ffff },
            flag("lodAverage", "setLodAverage:", false),
            word("compareFunction", "setCompareFunction:", 0),
        ],
        owned: &[],
        element: None,
    },
    Shape {
        class: "MTLArgument",
        props: &[
            read_object("name"),
            read_word("type"),
            read_word("access"),
            read_word("index"),
            Prop { get: "isActive", set: None, kind: Kind::Flag, default: 0 },
            read_word("bufferAlignment"),
            read_word("bufferDataSize"),
            read_word("bufferDataType"),
            read_object("bufferStructType"),
            read_word("textureType"),
            read_word("textureDataType"),
            read_word("threadgroupMemoryAlignment"),
            read_word("threadgroupMemoryDataSize"),
        ],
        owned: &[],
        element: None,
    },
    Shape { class: "MTLStructType", props: &[read_object("members")], owned: &[], element: None },
    Shape {
        class: "MTLStructMember",
        props: &[read_object("name"), read_word("offset"), read_word("dataType"), read_object("structType"), read_object("arrayType")],
        owned: &[],
        element: None,
    },
    Shape {
        class: "MTLArrayType",
        props: &[read_word("arrayLength"), read_word("elementType"), read_word("stride"), read_object("elementStructType"), read_object("elementArrayType")],
        owned: &[],
        element: None,
    },
];

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
struct Fields {
    values: BTreeMap<String, u64>,
    owned: BTreeMap<String, Id>,
    items: BTreeMap<u32, Id>,
}

fn shape_named(name: &str) -> Option<&'static Shape> {
    SHAPES.iter().find(|s| s.class == name)
}

fn shapes_of(m: &Machine, obj: Id) -> Vec<&'static Shape> {
    let mut out = Vec::new();
    let mut cls = objc::isa(m, obj);
    for _ in 0..64 {
        if cls == 0 {
            break;
        }
        if let Some(s) = shape_named(m.objc.class_name(cls)) {
            out.push(s);
        }
        cls = m.objc.superclass_of(cls);
    }
    out
}

fn prop_for(m: &Machine, obj: Id, sel: &str) -> Option<&'static Prop> {
    shapes_of(m, obj).into_iter().flat_map(|s| s.props.iter()).find(|p| p.get == sel || p.set == Some(sel))
}

fn owned_for(m: &Machine, obj: Id, sel: &str) -> Option<&'static Owned> {
    shapes_of(m, obj).into_iter().flat_map(|s| s.owned.iter()).find(|o| o.get == sel || o.set == Some(sel))
}

fn element_of(m: &Machine, obj: Id) -> Option<(&'static str, u32)> {
    shapes_of(m, obj).into_iter().find_map(|s| s.element)
}

fn fields(m: &mut Machine, obj: Id) -> &mut Fields {
    if m.objc.host::<Fields>(obj).is_none() {
        m.objc.set_host(obj, Fields::default());
    }
    m.objc.host_mut::<Fields>(obj).expect("Metal descriptor fields")
}

fn value(m: &mut Machine, obj: Id, p: &Prop) -> u64 {
    fields(m, obj).values.get(p.get).copied().unwrap_or(p.default)
}

fn store(m: &mut Machine, obj: Id, p: &Prop, v: u64) {
    let old = fields(m, obj).values.insert(p.get.to_string(), v);
    if matches!(p.kind, Kind::Copied | Kind::Strong) {
        if let Some(old) = old {
            objc::release(m, old as Id);
        }
    }
}

fn selector(m: &Machine, sel: Sel) -> String {
    objc::sel_name(m, sel)
}

fn prop_get(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    let name = selector(m, sel);
    let Some(p) = prop_for(m, this, &name) else {
        m.ret_u32(0);
        return;
    };
    let v = value(m, this, p);
    match p.kind {
        Kind::Word | Kind::Copied | Kind::Strong => m.ret_u32(v as u32),
        Kind::Flag => m.ret_bool(v != 0),
        Kind::Double => m.ret_f64(f64::from_bits(v)),
        Kind::Float => m.ret_f32(f32::from_bits(v as u32)),
    }
}

fn prop_set(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    let name = selector(m, sel);
    let Some(p) = prop_for(m, this, &name) else { return };
    let v = match p.kind {
        Kind::Word => m.args::<(Id, Sel, u32)>().2 as u64,
        Kind::Flag => m.args::<(Id, Sel, bool)>().2 as u64,
        Kind::Double => m.args::<(Id, Sel, f64)>().2.to_bits(),
        Kind::Float => m.args::<(Id, Sel, f32)>().2.to_bits() as u64,
        Kind::Copied => {
            let o = m.args::<(Id, Sel, Id)>().2;
            (if o == NIL { NIL } else { objc::msg(m, o, "copy", &[]) }) as u64
        }
        Kind::Strong => objc::retain(m, m.args::<(Id, Sel, Id)>().2) as u64,
    };
    store(m, this, p, v);
}

fn new_of(m: &mut Machine, class: &str) -> Id {
    objc::msg_class(m, class, "new", &[])
}

fn owned_get(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    let name = selector(m, sel);
    let Some(o) = owned_for(m, this, &name) else {
        m.ret_u32(NIL);
        return;
    };
    let r = owned_child(m, this, o);
    m.ret_u32(r);
}

fn owned_child(m: &mut Machine, this: Id, o: &Owned) -> Id {
    if let Some(c) = fields(m, this).owned.get(o.get).copied() {
        return c;
    }
    let c = new_of(m, o.class);
    fields(m, this).owned.insert(o.get.to_string(), c);
    c
}

fn owned_set(m: &mut Machine) {
    let (this, sel, v): (Id, Sel, Id) = m.args();
    let name = selector(m, sel);
    let Some(o) = owned_for(m, this, &name) else { return };
    let c = if v == NIL { new_of(m, o.class) } else { objc::msg(m, v, "copy", &[]) };
    if let Some(old) = fields(m, this).owned.insert(o.get.to_string(), c) {
        objc::release(m, old);
    }
}

fn check_index(m: &mut Machine, this: Id, index: u32) -> &'static str {
    let Some((class, capacity)) = element_of(m, this) else {
        m.crash("Metal descriptor array without an element class");
    };
    if index >= capacity {
        let name = m.objc.class_name(objc::isa(m, this)).to_string();
        objc::raise_exception(m, "NSRangeException", &format!("-[{name} objectAtIndexedSubscript:]: index {index} beyond bounds [0 .. {}]", capacity - 1));
    }
    class
}

fn item_get(m: &mut Machine) {
    let (this, _sel, index): (Id, Sel, u32) = m.args();
    let class = check_index(m, this, index);
    let r = match fields(m, this).items.get(&index).copied() {
        Some(e) => e,
        None => {
            let e = new_of(m, class);
            fields(m, this).items.insert(index, e);
            e
        }
    };
    m.ret_u32(r);
}

fn item_set(m: &mut Machine) {
    let (this, _sel, v, index): (Id, Sel, Id, u32) = m.args();
    check_index(m, this, index);
    let old = if v == NIL {
        fields(m, this).items.remove(&index)
    } else {
        let c = objc::msg(m, v, "copy", &[]);
        fields(m, this).items.insert(index, c)
    };
    if let Some(old) = old {
        objc::release(m, old);
    }
}

fn object_kind(p: Option<&Prop>) -> bool {
    p.is_some_and(|p| matches!(p.kind, Kind::Copied | Kind::Strong))
}

fn held_objects(m: &Machine, obj: Id, f: &Fields) -> Vec<Id> {
    let shapes = shapes_of(m, obj);
    let prop = |name: &str| shapes.iter().flat_map(|s| s.props.iter()).find(|p| p.get == name);
    let mut out: Vec<Id> = f.values.iter().filter(|(k, _)| object_kind(prop(k))).map(|(_, v)| *v as Id).collect();
    out.extend(f.owned.values().copied());
    out.extend(f.items.values().copied());
    out.retain(|o| *o != NIL);
    out
}

fn desc_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, GuestPtr) = m.args();
    let r = copy_descriptor(m, this);
    m.ret_u32(r);
}

fn copy_descriptor(m: &mut Machine, this: Id) -> Id {
    let cls: Class = objc::isa(m, this);
    let copy = objc::alloc_object(m, cls);
    let copy = objc::msg(m, copy, "init", &[]);
    let Some(src) = m.objc.host::<Fields>(this).cloned() else { return copy };
    let shapes = shapes_of(m, this);
    let mut out = Fields::default();
    for (k, v) in &src.values {
        let p = shapes.iter().flat_map(|s| s.props.iter()).find(|p| p.get == k);
        let v = match p.map(|p| p.kind) {
            Some(Kind::Copied) if *v != 0 => objc::msg(m, *v as Id, "copy", &[]) as u64,
            Some(Kind::Strong) => objc::retain(m, *v as Id) as u64,
            _ => *v,
        };
        out.values.insert(k.clone(), v);
    }
    for (k, c) in &src.owned {
        let c = objc::msg(m, *c, "copy", &[]);
        out.owned.insert(k.clone(), c);
    }
    for (i, c) in &src.items {
        let c = objc::msg(m, *c, "copy", &[]);
        out.items.insert(*i, c);
    }
    m.objc.set_host(copy, out);
    copy
}

fn clear(m: &mut Machine, this: Id) {
    let Some(f) = m.objc.host::<Fields>(this).cloned() else { return };
    let held = held_objects(m, this, &f);
    m.objc.set_host(this, Fields::default());
    for o in held {
        objc::release(m, o);
    }
}

fn desc_reset(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    clear(m, this);
}

fn desc_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    clear(m, this);
    objc::free_object(m, this);
}

fn texture_resource_options(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let cpu = prop_for(m, this, "cpuCacheMode").map(|p| value(m, this, p)).unwrap_or(0) as u32;
    let storage = prop_for(m, this, "storageMode").map(|p| value(m, this, p)).unwrap_or(0) as u32;
    m.ret_u32(cpu | (storage << STORAGE_MODE_SHIFT));
}

fn texture_set_resource_options(m: &mut Machine) {
    let (this, _sel, options): (Id, Sel, u32) = m.args();
    if let Some(p) = prop_for(m, this, "cpuCacheMode") {
        store(m, this, p, (options & 0xf) as u64);
    }
    if let Some(p) = prop_for(m, this, "storageMode") {
        store(m, this, p, ((options >> STORAGE_MODE_SHIFT) & 0xf) as u64);
    }
}

fn mip_levels(width: u32, height: u32) -> u32 {
    32 - width.max(height).max(1).leading_zeros()
}

fn texture_descriptor(m: &mut Machine, kind: u32, format: u32, width: u32, height: u32, mipmapped: bool) -> Id {
    let d = new_of(m, "MTLTextureDescriptor");
    let levels = if mipmapped { mip_levels(width, height) } else { 1 };
    for (name, v) in [("textureType", kind), ("pixelFormat", format), ("width", width), ("height", height), ("mipmapLevelCount", levels)] {
        if let Some(p) = prop_for(m, d, name) {
            store(m, d, p, v as u64);
        }
    }
    objc::autorelease(m, d)
}

fn texture_2d(m: &mut Machine) {
    let (_cls, _sel, format, width, height, mipmapped): (Class, Sel, u32, u32, u32, bool) = m.args();
    let r = texture_descriptor(m, TEXTURE_2D, format, width, height, mipmapped);
    m.ret_u32(r);
}

fn texture_cube(m: &mut Machine) {
    let (_cls, _sel, format, size, mipmapped): (Class, Sel, u32, u32, bool) = m.args();
    let r = texture_descriptor(m, TEXTURE_CUBE, format, size, size, mipmapped);
    m.ret_u32(r);
}

fn class_new_autoreleased(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = objc::msg(m, cls, "new", &[]);
    let r = objc::autorelease(m, o);
    m.ret_u32(r);
}

fn clear_color_of(m: &mut Machine, this: Id) -> [f64; 4] {
    let f = fields(m, this);
    let get = |k: &str, d: f64| f.values.get(k).map(|v| f64::from_bits(*v)).unwrap_or(d);
    [get("clearColor.red", 0.0), get("clearColor.green", 0.0), get("clearColor.blue", 0.0), get("clearColor.alpha", 1.0)]
}

fn clear_color(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let c = clear_color_of(m, this);
    for (i, v) in c.iter().enumerate() {
        m.mem_mut().write_f64(dest + i as u32 * 8, *v);
    }
}

fn set_clear_color(m: &mut Machine) {
    let (this, _sel, r, g, b, a): (Id, Sel, f64, f64, f64, f64) = m.args();
    let f = fields(m, this);
    for (k, v) in [("clearColor.red", r), ("clearColor.green", g), ("clearColor.blue", b), ("clearColor.alpha", a)] {
        f.values.insert(k.to_string(), v.to_bits());
    }
}

const COPYING: [(&str, HostFn); 2] = [("copyWithZone:", desc_copy), ("dealloc", desc_dealloc)];

macro_rules! methods {
    ($($name:expr => $f:expr),* $(,)?) => {
        &[$(($name, $f as HostFn)),*, COPYING[0], COPYING[1]]
    };
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "MTLTextureDescriptor",
        superclass: Some("NSObject"),
        class_methods: &[
            ("texture2DDescriptorWithPixelFormat:width:height:mipmapped:", texture_2d),
            ("textureCubeDescriptorWithPixelFormat:size:mipmapped:", texture_cube),
        ],
        instance_methods: methods![
            "textureType" => prop_get, "setTextureType:" => prop_set,
            "pixelFormat" => prop_get, "setPixelFormat:" => prop_set,
            "width" => prop_get, "setWidth:" => prop_set,
            "height" => prop_get, "setHeight:" => prop_set,
            "depth" => prop_get, "setDepth:" => prop_set,
            "mipmapLevelCount" => prop_get, "setMipmapLevelCount:" => prop_set,
            "sampleCount" => prop_get, "setSampleCount:" => prop_set,
            "arrayLength" => prop_get, "setArrayLength:" => prop_set,
            "cpuCacheMode" => prop_get, "setCpuCacheMode:" => prop_set,
            "storageMode" => prop_get, "setStorageMode:" => prop_set,
            "usage" => prop_get, "setUsage:" => prop_set,
            "resourceOptions" => texture_resource_options, "setResourceOptions:" => texture_set_resource_options,
        ],
    },
    ClassTemplate {
        name: "MTLVertexDescriptor",
        superclass: Some("NSObject"),
        class_methods: &[("vertexDescriptor", class_new_autoreleased)],
        instance_methods: methods!["attributes" => owned_get, "layouts" => owned_get, "reset" => desc_reset],
    },
    ClassTemplate {
        name: "MTLVertexAttributeDescriptorArray",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: methods!["objectAtIndexedSubscript:" => item_get, "setObject:atIndexedSubscript:" => item_set],
    },
    ClassTemplate {
        name: "MTLVertexAttributeDescriptor",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: methods![
            "format" => prop_get, "setFormat:" => prop_set,
            "offset" => prop_get, "setOffset:" => prop_set,
            "bufferIndex" => prop_get, "setBufferIndex:" => prop_set,
        ],
    },
    ClassTemplate {
        name: "MTLVertexBufferLayoutDescriptorArray",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: methods!["objectAtIndexedSubscript:" => item_get, "setObject:atIndexedSubscript:" => item_set],
    },
    ClassTemplate {
        name: "MTLVertexBufferLayoutDescriptor",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: methods![
            "stride" => prop_get, "setStride:" => prop_set,
            "stepFunction" => prop_get, "setStepFunction:" => prop_set,
            "stepRate" => prop_get, "setStepRate:" => prop_set,
        ],
    },
    ClassTemplate {
        name: "MTLRenderPipelineDescriptor",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: methods![
            "label" => prop_get, "setLabel:" => prop_set,
            "vertexFunction" => prop_get, "setVertexFunction:" => prop_set,
            "fragmentFunction" => prop_get, "setFragmentFunction:" => prop_set,
            "vertexDescriptor" => prop_get, "setVertexDescriptor:" => prop_set,
            "sampleCount" => prop_get, "setSampleCount:" => prop_set,
            "isAlphaToCoverageEnabled" => prop_get, "setAlphaToCoverageEnabled:" => prop_set,
            "isAlphaToOneEnabled" => prop_get, "setAlphaToOneEnabled:" => prop_set,
            "isRasterizationEnabled" => prop_get, "setRasterizationEnabled:" => prop_set,
            "depthAttachmentPixelFormat" => prop_get, "setDepthAttachmentPixelFormat:" => prop_set,
            "stencilAttachmentPixelFormat" => prop_get, "setStencilAttachmentPixelFormat:" => prop_set,
            "colorAttachments" => owned_get,
            "reset" => desc_reset,
        ],
    },
    ClassTemplate {
        name: "MTLRenderPipelineColorAttachmentDescriptorArray",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: methods!["objectAtIndexedSubscript:" => item_get, "setObject:atIndexedSubscript:" => item_set],
    },
    ClassTemplate {
        name: "MTLRenderPipelineColorAttachmentDescriptor",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: methods![
            "pixelFormat" => prop_get, "setPixelFormat:" => prop_set,
            "isBlendingEnabled" => prop_get, "setBlendingEnabled:" => prop_set,
            "sourceRGBBlendFactor" => prop_get, "setSourceRGBBlendFactor:" => prop_set,
            "destinationRGBBlendFactor" => prop_get, "setDestinationRGBBlendFactor:" => prop_set,
            "rgbBlendOperation" => prop_get, "setRgbBlendOperation:" => prop_set,
            "sourceAlphaBlendFactor" => prop_get, "setSourceAlphaBlendFactor:" => prop_set,
            "destinationAlphaBlendFactor" => prop_get, "setDestinationAlphaBlendFactor:" => prop_set,
            "alphaBlendOperation" => prop_get, "setAlphaBlendOperation:" => prop_set,
            "writeMask" => prop_get, "setWriteMask:" => prop_set,
        ],
    },
    ClassTemplate {
        name: "MTLRenderPassDescriptor",
        superclass: Some("NSObject"),
        class_methods: &[("renderPassDescriptor", class_new_autoreleased)],
        instance_methods: methods![
            "colorAttachments" => owned_get,
            "depthAttachment" => owned_get, "setDepthAttachment:" => owned_set,
            "stencilAttachment" => owned_get, "setStencilAttachment:" => owned_set,
            "visibilityResultBuffer" => prop_get, "setVisibilityResultBuffer:" => prop_set,
        ],
    },
    ClassTemplate {
        name: "MTLRenderPassColorAttachmentDescriptorArray",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: methods!["objectAtIndexedSubscript:" => item_get, "setObject:atIndexedSubscript:" => item_set],
    },
    ClassTemplate {
        name: "MTLRenderPassAttachmentDescriptor",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: methods![
            "texture" => prop_get, "setTexture:" => prop_set,
            "level" => prop_get, "setLevel:" => prop_set,
            "slice" => prop_get, "setSlice:" => prop_set,
            "depthPlane" => prop_get, "setDepthPlane:" => prop_set,
            "resolveTexture" => prop_get, "setResolveTexture:" => prop_set,
            "resolveLevel" => prop_get, "setResolveLevel:" => prop_set,
            "resolveSlice" => prop_get, "setResolveSlice:" => prop_set,
            "resolveDepthPlane" => prop_get, "setResolveDepthPlane:" => prop_set,
            "loadAction" => prop_get, "setLoadAction:" => prop_set,
            "storeAction" => prop_get, "setStoreAction:" => prop_set,
        ],
    },
    ClassTemplate {
        name: "MTLRenderPassColorAttachmentDescriptor",
        superclass: Some("MTLRenderPassAttachmentDescriptor"),
        class_methods: &[],
        instance_methods: &[("clearColor", clear_color), ("setClearColor:", set_clear_color)],
    },
    ClassTemplate {
        name: "MTLRenderPassDepthAttachmentDescriptor",
        superclass: Some("MTLRenderPassAttachmentDescriptor"),
        class_methods: &[],
        instance_methods: &[("clearDepth", prop_get), ("setClearDepth:", prop_set)],
    },
    ClassTemplate {
        name: "MTLRenderPassStencilAttachmentDescriptor",
        superclass: Some("MTLRenderPassAttachmentDescriptor"),
        class_methods: &[],
        instance_methods: &[("clearStencil", prop_get), ("setClearStencil:", prop_set)],
    },
    ClassTemplate {
        name: "MTLDepthStencilDescriptor",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: methods![
            "label" => prop_get, "setLabel:" => prop_set,
            "depthCompareFunction" => prop_get, "setDepthCompareFunction:" => prop_set,
            "isDepthWriteEnabled" => prop_get, "setDepthWriteEnabled:" => prop_set,
            "frontFaceStencil" => owned_get, "setFrontFaceStencil:" => owned_set,
            "backFaceStencil" => owned_get, "setBackFaceStencil:" => owned_set,
        ],
    },
    ClassTemplate {
        name: "MTLStencilDescriptor",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: methods![
            "stencilCompareFunction" => prop_get, "setStencilCompareFunction:" => prop_set,
            "stencilFailureOperation" => prop_get, "setStencilFailureOperation:" => prop_set,
            "depthFailureOperation" => prop_get, "setDepthFailureOperation:" => prop_set,
            "depthStencilPassOperation" => prop_get, "setDepthStencilPassOperation:" => prop_set,
            "readMask" => prop_get, "setReadMask:" => prop_set,
            "writeMask" => prop_get, "setWriteMask:" => prop_set,
        ],
    },
    ClassTemplate {
        name: "MTLSamplerDescriptor",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: methods![
            "label" => prop_get, "setLabel:" => prop_set,
            "minFilter" => prop_get, "setMinFilter:" => prop_set,
            "magFilter" => prop_get, "setMagFilter:" => prop_set,
            "mipFilter" => prop_get, "setMipFilter:" => prop_set,
            "maxAnisotropy" => prop_get, "setMaxAnisotropy:" => prop_set,
            "sAddressMode" => prop_get, "setSAddressMode:" => prop_set,
            "tAddressMode" => prop_get, "setTAddressMode:" => prop_set,
            "rAddressMode" => prop_get, "setRAddressMode:" => prop_set,
            "normalizedCoordinates" => prop_get, "setNormalizedCoordinates:" => prop_set,
            "lodMinClamp" => prop_get, "setLodMinClamp:" => prop_set,
            "lodMaxClamp" => prop_get, "setLodMaxClamp:" => prop_set,
            "lodAverage" => prop_get, "setLodAverage:" => prop_set,
            "compareFunction" => prop_get, "setCompareFunction:" => prop_set,
        ],
    },
    ClassTemplate {
        name: "MTLArgument",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: methods![
            "name" => prop_get, "type" => prop_get, "access" => prop_get, "index" => prop_get, "isActive" => prop_get,
            "bufferAlignment" => prop_get, "bufferDataSize" => prop_get, "bufferDataType" => prop_get, "bufferStructType" => prop_get,
            "textureType" => prop_get, "textureDataType" => prop_get,
            "threadgroupMemoryAlignment" => prop_get, "threadgroupMemoryDataSize" => prop_get,
        ],
    },
    ClassTemplate {
        name: "MTLStructType",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: methods!["members" => prop_get, "memberByName:" => struct_member_by_name],
    },
    ClassTemplate {
        name: "MTLStructMember",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: methods!["name" => prop_get, "offset" => prop_get, "dataType" => prop_get, "structType" => prop_get, "arrayType" => prop_get],
    },
    ClassTemplate {
        name: "MTLArrayType",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: methods![
            "arrayLength" => prop_get, "elementType" => prop_get, "stride" => prop_get,
            "elementStructType" => prop_get, "elementArrayType" => prop_get,
        ],
    },
];

fn struct_member_by_name(m: &mut Machine) {
    let (this, _sel, name): (Id, Sel, Id) = m.args();
    let members = prop_for(m, this, "members").map(|p| value(m, this, p) as Id).unwrap_or(NIL);
    let items = if members == NIL { Vec::new() } else { crate::foundation::array::items_of(m, members) };
    let wanted = if name == NIL { None } else { Some(crate::foundation::string::to_rust(m, name)) };
    let mut found = NIL;
    for member in items {
        let n = objc::msg(m, member, "name", &[]);
        if n != NIL && Some(crate::foundation::string::to_rust(m, n)) == wanted {
            found = member;
            break;
        }
    }
    m.ret_u32(found);
}

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn texture_descriptors_start_from_the_documented_defaults() {
        let mut b = Bench::new();
        let d = b.class_msg("MTLTextureDescriptor", "new", &[]);
        assert_eq!(b.msg(d, "textureType", &[]), super::TEXTURE_2D);
        assert_eq!(b.msg(d, "pixelFormat", &[]), super::PIXEL_FORMAT_RGBA8_UNORM);
        for sel in ["width", "height", "depth", "mipmapLevelCount", "sampleCount", "arrayLength"] {
            assert_eq!(b.msg(d, sel, &[]), 1, "{sel}");
        }
        b.msg(d, "setDepth:", &[4]);
        b.msg(d, "setSampleCount:", &[4]);
        b.msg(d, "setArrayLength:", &[6]);
        b.msg(d, "setMipmapLevelCount:", &[3]);
        assert_eq!(b.msg(d, "depth", &[]), 4);
        assert_eq!(b.msg(d, "sampleCount", &[]), 4);
        assert_eq!(b.msg(d, "arrayLength", &[]), 6);
        assert_eq!(b.msg(d, "mipmapLevelCount", &[]), 3);
        b.msg(d, "setResourceOptions:", &[0x21]);
        assert_eq!(b.msg(d, "cpuCacheMode", &[]), 1);
        assert_eq!(b.msg(d, "storageMode", &[]), 2);
        assert_eq!(b.msg(d, "resourceOptions", &[]), 0x21);
        let c = b.msg(d, "copy", &[]);
        assert_ne!(c, d);
        assert_eq!(b.msg(c, "depth", &[]), 4);
        b.msg(c, "setDepth:", &[2]);
        assert_eq!(b.msg(d, "depth", &[]), 4);
        let t = b.class_msg("MTLTextureDescriptor", "texture2DDescriptorWithPixelFormat:width:height:mipmapped:", &[80, 256, 64, 1]);
        assert_eq!((b.msg(t, "pixelFormat", &[]), b.msg(t, "width", &[]), b.msg(t, "height", &[])), (80, 256, 64));
        assert_eq!(b.msg(t, "mipmapLevelCount", &[]), 9);
        let cube = b.class_msg("MTLTextureDescriptor", "textureCubeDescriptorWithPixelFormat:size:mipmapped:", &[80, 32, 0]);
        assert_eq!(b.msg(cube, "textureType", &[]), super::TEXTURE_CUBE);
        assert_eq!((b.msg(cube, "width", &[]), b.msg(cube, "height", &[]), b.msg(cube, "mipmapLevelCount", &[])), (32, 32, 1));
    }

    #[test]
    fn vertex_descriptors_hold_attributes_and_layouts() {
        let mut b = Bench::new();
        let vd = b.class_msg("MTLVertexDescriptor", "vertexDescriptor", &[]);
        let attrs = b.msg(vd, "attributes", &[]);
        assert_eq!(b.msg(vd, "attributes", &[]), attrs);
        let a0 = b.msg(attrs, "objectAtIndexedSubscript:", &[0]);
        assert_eq!(b.msg(attrs, "objectAtIndexedSubscript:", &[0]), a0);
        b.msg(a0, "setFormat:", &[30]);
        b.msg(a0, "setOffset:", &[12]);
        b.msg(a0, "setBufferIndex:", &[1]);
        let fresh = b.class_msg("MTLVertexAttributeDescriptor", "new", &[]);
        b.msg(fresh, "setOffset:", &[8]);
        b.msg(attrs, "setObject:atIndexedSubscript:", &[fresh, 3]);
        let a3 = b.msg(attrs, "objectAtIndexedSubscript:", &[3]);
        assert_ne!(a3, fresh);
        assert_eq!(b.msg(a3, "offset", &[]), 8);
        let layout = b.msg(vd, "layouts", &[]);
        let l0 = b.msg(layout, "objectAtIndexedSubscript:", &[0]);
        assert_eq!((b.msg(l0, "stride", &[]), b.msg(l0, "stepFunction", &[]), b.msg(l0, "stepRate", &[])), (0, super::STEP_PER_VERTEX, 1));
        let p = b.class_msg("MTLRenderPipelineDescriptor", "new", &[]);
        assert_eq!(b.msg(p, "vertexDescriptor", &[]), 0);
        assert_eq!(b.msg(p, "sampleCount", &[]), 1);
        assert_eq!(b.msg(p, "isRasterizationEnabled", &[]) & 0xff, 1);
        b.msg(p, "setVertexDescriptor:", &[vd]);
        let held = b.msg(p, "vertexDescriptor", &[]);
        assert_ne!(held, vd);
        let held_attrs = b.msg(held, "attributes", &[]);
        let copied = b.msg(held_attrs, "objectAtIndexedSubscript:", &[0]);
        assert_eq!((b.msg(copied, "format", &[]), b.msg(copied, "offset", &[]), b.msg(copied, "bufferIndex", &[])), (30, 12, 1));
        b.msg(p, "setSampleCount:", &[4]);
        b.msg(p, "reset", &[]);
        assert_eq!(b.msg(p, "sampleCount", &[]), 1);
        assert_eq!(b.msg(p, "vertexDescriptor", &[]), 0);
        let color = b.msg(p, "colorAttachments", &[]);
        let c0 = b.msg(color, "objectAtIndexedSubscript:", &[0]);
        assert_eq!(b.msg(c0, "writeMask", &[]), super::COLOR_WRITE_ALL);
        assert_eq!(b.msg(c0, "sourceRGBBlendFactor", &[]), super::BLEND_ONE);
    }

    #[test]
    fn render_pass_and_sampler_descriptors_keep_their_values() {
        let mut b = Bench::new();
        let pass = b.class_msg("MTLRenderPassDescriptor", "renderPassDescriptor", &[]);
        let depth = b.msg(pass, "depthAttachment", &[]);
        let clear_depth = crate::objc::sel(&mut b.m, "clearDepth");
        let f = b.m.objc.lookup_imp(crate::objc::isa(&b.m, depth), clear_depth).expect("clearDepth");
        let (lo, hi) = b.m.call_guest(f, &[depth, clear_depth]);
        assert_eq!(f64::from_bits(lo as u64 | (hi as u64) << 32), 1.0);
        let colors = b.msg(pass, "colorAttachments", &[]);
        let c0 = b.msg(colors, "objectAtIndexedSubscript:", &[0]);
        let dest = b.alloc(32);
        let sel = crate::objc::sel(&mut b.m, "clearColor");
        let imp = b.m.objc.lookup_imp(crate::objc::isa(&b.m, c0), sel).expect("clearColor");
        b.m.call_guest(imp, &[dest, c0, sel]);
        assert_eq!(b.m.mem().read_f64(dest + 24), 1.0);
        let half = 0.5f64.to_bits();
        b.msg(c0, "setClearColor:", &[half as u32, (half >> 32) as u32, 0, 0, 0, 0, 0, 0x3ff0_0000]);
        b.m.call_guest(imp, &[dest, c0, sel]);
        assert_eq!((b.m.mem().read_f64(dest), b.m.mem().read_f64(dest + 24)), (0.5, 1.0));
        b.msg(c0, "setLoadAction:", &[2]);
        assert_eq!(b.msg(c0, "loadAction", &[]), 2);
        let s = b.class_msg("MTLSamplerDescriptor", "new", &[]);
        assert_eq!(b.msg(s, "maxAnisotropy", &[]), 1);
        assert_eq!(b.msg(s, "normalizedCoordinates", &[]) & 0xff, 1);
        assert_eq!(b.msg(s, "lodMaxClamp", &[]), f32::MAX.to_bits());
        let ds = b.class_msg("MTLDepthStencilDescriptor", "new", &[]);
        assert_eq!(b.msg(ds, "depthCompareFunction", &[]), super::COMPARE_ALWAYS);
        let front = b.msg(ds, "frontFaceStencil", &[]);
        assert_eq!(b.msg(front, "readMask", &[]), u32::MAX);
        b.msg(ds, "setFrontFaceStencil:", &[0]);
        assert_ne!(b.msg(ds, "frontFaceStencil", &[]), 0);
        let colors_out = b.msg(colors, "objectAtIndexedSubscript:", &[7]);
        assert_ne!(colors_out, 0);
    }
}
