use crate::foundation::number::{new_number, number_of, NumberData};
use crate::foundation::string::get_or_constant;
use crate::objc::{self, alloc_object, msg, ClassTemplate, Id, Sel, NIL};
use crate::uikit::png::Decoded;
use crate::{HostFn, Machine};

#[derive(serde::Serialize, serde::Deserialize)]
struct ImageSourceData {
    bytes: Vec<u8>,
}

fn new_source(m: &mut Machine, bytes: Vec<u8>) -> Id {
    let cls = objc::class_named(m, "CGImageSource");
    let s = alloc_object(m, cls);
    m.objc.set_host(s, ImageSourceData { bytes });
    s
}

fn decode(m: &Machine, s: Id) -> Option<Decoded> {
    let d = m.objc.host::<ImageSourceData>(s)?;
    crate::uikit::image::decode_image(&d.bytes).ok()
}

fn create_with_data(m: &mut Machine) {
    let (data, _options): (Id, Id) = m.args();
    if data == NIL {
        m.ret_u32(NIL);
        return;
    }
    let bytes = crate::foundation::data::bytes_of(m, data);
    let r = new_source(m, bytes);
    m.ret_u32(r);
}

fn create_with_url(m: &mut Machine) {
    let (url, _options): (Id, Id) = m.args();
    let d = if url == NIL { NIL } else { objc::msg_class(m, "NSData", "dataWithContentsOfURL:", &[url]) };
    if d == NIL {
        m.ret_u32(NIL);
        return;
    }
    let bytes = crate::foundation::data::bytes_of(m, d);
    let r = new_source(m, bytes);
    m.ret_u32(r);
}

fn create_incremental(m: &mut Machine) {
    let (_options,): (Id,) = m.args();
    let r = new_source(m, Vec::new());
    m.ret_u32(r);
}

fn update_data(m: &mut Machine) {
    let (s, data, _final): (Id, Id, bool) = m.args();
    let bytes = if data == NIL { Vec::new() } else { crate::foundation::data::bytes_of(m, data) };
    if let Some(d) = m.objc.host_mut::<ImageSourceData>(s) {
        d.bytes = bytes;
    }
}

const STATUS_COMPLETE: i32 = 0;
const STATUS_INCOMPLETE: i32 = -1;
const STATUS_READING_HEADER: i32 = -2;

fn get_status(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let empty = m.objc.host::<ImageSourceData>(s).is_none_or(|d| d.bytes.is_empty());
    let r = if empty {
        STATUS_READING_HEADER
    } else if decode(m, s).is_some() {
        STATUS_COMPLETE
    } else {
        STATUS_INCOMPLETE
    };
    m.ret_i32(r);
}

fn get_count(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let r = decode(m, s).is_some() as u32;
    m.ret_u32(r);
}

fn create_image_at_index(m: &mut Machine) {
    let (s, index, _options): (Id, u32, Id) = m.args();
    let r = match decode(m, s).filter(|_| index == 0) {
        Some(d) => super::cg::new_image(m, d),
        None => NIL,
    };
    m.ret_u32(r);
}

fn number(m: &mut Machine, v: f64) -> Id {
    new_number(m, NumberData::Double(v))
}

fn copy_properties_at_index(m: &mut Machine) {
    let (s, index, _options): (Id, u32, Id) = m.args();
    let Some(d) = decode(m, s).filter(|_| index == 0) else {
        m.ret_u32(NIL);
        return;
    };
    let dict = objc::msg_class(m, "NSMutableDictionary", "new", &[]);
    for (k, v) in [("PixelWidth", d.width as f64), ("PixelHeight", d.height as f64), ("Depth", 8.0)] {
        let key = get_or_constant(m, k);
        let n = number(m, v);
        msg(m, dict, "setObject:forKey:", &[n, key]);
        objc::release(m, n);
    }
    let key = get_or_constant(m, "HasAlpha");
    let n = new_number(m, NumberData::Bool(d.has_alpha));
    msg(m, dict, "setObject:forKey:", &[n, key]);
    objc::release(m, n);
    m.ret_u32(dict);
}

fn scale_down(d: &Decoded, max: u32) -> Decoded {
    let (w, h) = (d.width.max(1), d.height.max(1));
    if w.max(h) <= max || max == 0 {
        return Decoded { width: d.width, height: d.height, rgba: d.rgba.clone(), has_alpha: d.has_alpha, gray: d.gray };
    }
    let f = max as f64 / w.max(h) as f64;
    let (nw, nh) = (((w as f64 * f).round() as u32).max(1), ((h as f64 * f).round() as u32).max(1));
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        let (y0, y1) = ((y * h / nh) as usize, (((y + 1) * h).div_ceil(nh)).min(h) as usize);
        for x in 0..nw {
            let (x0, x1) = ((x * w / nw) as usize, (((x + 1) * w).div_ceil(nw)).min(w) as usize);
            let mut sum = [0u32; 4];
            let mut n = 0u32;
            for sy in y0..y1.max(y0 + 1) {
                for sx in x0..x1.max(x0 + 1) {
                    let i = (sy * w as usize + sx) * 4;
                    for c in 0..4 {
                        sum[c] += d.rgba[i + c] as u32;
                    }
                    n += 1;
                }
            }
            let o = ((y * nw + x) * 4) as usize;
            for c in 0..4 {
                out[o + c] = ((sum[c] + n / 2) / n) as u8;
            }
        }
    }
    Decoded { width: nw, height: nh, rgba: out, has_alpha: d.has_alpha, gray: d.gray }
}

fn create_thumbnail_at_index(m: &mut Machine) {
    let (s, index, options): (Id, u32, Id) = m.args();
    let Some(d) = decode(m, s).filter(|_| index == 0) else {
        m.ret_u32(NIL);
        return;
    };
    let max = if options == NIL {
        0
    } else {
        let key = get_or_constant(m, "kCGImageSourceThumbnailMaxPixelSize");
        let v = msg(m, options, "objectForKey:", &[key]);
        if v == NIL { 0 } else { number_of(m, v).map(|n| n.as_f64() as u32).unwrap_or(0) }
    };
    let t = scale_down(&d, max);
    let r = super::cg::new_image(m, t);
    m.ret_u32(r);
}

fn source_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    objc::free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "CGImageSource",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[("dealloc", source_dealloc)],
}];

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CGImageSourceCreateWithData", create_with_data),
    ("_CGImageSourceCreateWithURL", create_with_url),
    ("_CGImageSourceGetCount", get_count),
    ("_CGImageSourceCreateIncremental", create_incremental),
    ("_CGImageSourceUpdateData", update_data),
    ("_CGImageSourceGetStatus", get_status),
    ("_CGImageSourceCreateImageAtIndex", create_image_at_index),
    ("_CGImageSourceCopyPropertiesAtIndex", copy_properties_at_index),
    ("_CGImageSourceCreateThumbnailAtIndex", create_thumbnail_at_index),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnails_keep_the_aspect_ratio() {
        let d = Decoded { width: 4, height: 2, rgba: vec![200; 32], has_alpha: true, gray: false };
        let t = scale_down(&d, 2);
        assert_eq!((t.width, t.height), (2, 1));
        assert_eq!(t.rgba, vec![200; 8]);
        let same = scale_down(&d, 10);
        assert_eq!((same.width, same.height), (4, 2));
    }

    #[test]
    fn incremental_sources_decode_once_the_data_is_complete() {
        let mut b = crate::testbench::Bench::new();
        let png = crate::encode_png(2, 3, &[255; 24]);
        let src = b.call_u32("_CGImageSourceCreateIncremental", &[0]);
        assert_eq!(b.call_u32("_CGImageSourceGetStatus", &[src]) as i32, STATUS_READING_HEADER);
        let half = b.data(&png[..png.len() / 2]);
        b.call("_CGImageSourceUpdateData", &[src, half, 0]);
        assert_eq!(b.call_u32("_CGImageSourceGetStatus", &[src]) as i32, STATUS_INCOMPLETE);
        assert_eq!(b.call_u32("_CGImageSourceGetCount", &[src]), 0);
        let all = b.data(&png);
        b.call("_CGImageSourceUpdateData", &[src, all, 1]);
        assert_eq!(b.call_u32("_CGImageSourceGetStatus", &[src]) as i32, STATUS_COMPLETE);
        let img = b.call_u32("_CGImageSourceCreateImageAtIndex", &[src, 0, 0]);
        assert_eq!(b.call_u32("_CGImageGetHeight", &[img]), 3);
    }
}
