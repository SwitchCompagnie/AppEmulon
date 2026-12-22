use super::coremedia::{add, CmTime};
use crate::objc::{self, Class, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Range {
    pub start: CmTime,
    pub duration: CmTime,
}

impl Range {
    pub fn end(&self) -> CmTime {
        add(self.start, self.duration, false)
    }

    fn read_args(m: &Machine, first: u32) -> Range {
        let time = |i: u32| CmTime::from_words(&(0..6).map(|k| crate::arg::<u32>(m, first + i * 6 + k)).collect::<Vec<u32>>());
        Range { start: time(0), duration: time(1) }
    }

    fn write(&self, m: &mut Machine, dest: GuestPtr) {
        self.start.write(m, dest);
        self.duration.write(m, dest + 24);
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SegmentData {
    source: Range,
    target: Range,
    empty: bool,
    url: Id,
    track_id: i32,
}

pub struct Piece {
    pub source: Range,
    pub target: Range,
    pub url: Id,
    pub track_id: i32,
}

fn new_segment(m: &mut Machine, class: &str, source: Range, target: Range, empty: bool, url: Id, track_id: i32) -> Id {
    let cls = objc::class_named(m, class);
    let o = objc::alloc_object(m, cls);
    let url = if url == NIL { NIL } else { objc::msg(m, url, "copy", &[]) };
    m.objc.set_host(o, SegmentData { source, target, empty, url, track_id });
    o
}

fn empty_source(target: Range) -> Range {
    Range { start: CmTime::INVALID, duration: target.duration }
}

pub fn composition_segments(m: &mut Machine, mut pieces: Vec<Piece>) -> Id {
    pieces.sort_by(|a, b| a.target.start.compare(&b.target.start));
    let mut cursor = CmTime::new(0, 600);
    let mut out = Vec::new();
    for p in pieces {
        if p.target.start.compare(&cursor).is_gt() {
            let gap = Range { start: cursor, duration: add(p.target.start, cursor, true) };
            out.push(new_segment(m, "AVCompositionTrackSegment", empty_source(gap), gap, true, NIL, 0));
        }
        out.push(new_segment(m, "AVCompositionTrackSegment", p.source, p.target, false, p.url, p.track_id));
        let end = p.target.end();
        if end.compare(&cursor).is_gt() {
            cursor = end;
        }
    }
    owned_array(m, out)
}

fn owned_array(m: &mut Machine, items: Vec<Id>) -> Id {
    let r = crate::foundation::array::new_array_autoreleased(m, &items);
    crate::foundation::util::release_all(m, &items);
    r
}

fn data(m: &Machine, seg: Id) -> Option<&SegmentData> {
    m.objc.host::<SegmentData>(seg)
}

fn distance(t: CmTime, r: Range) -> CmTime {
    if t.compare(&r.start).is_lt() {
        add(r.start, t, true)
    } else if t.compare(&r.end()).is_ge() {
        add(t, r.end(), true)
    } else {
        CmTime::new(0, 1)
    }
}

pub fn closest(m: &Machine, segments: &[Id], t: CmTime) -> Id {
    let mut best: Option<(CmTime, Id)> = None;
    for &s in segments {
        let Some(target) = data(m, s).map(|d| d.target) else { continue };
        let d = distance(t, target);
        if best.is_none_or(|(b, _)| d.compare(&b).is_lt()) {
            best = Some((d, s));
        }
    }
    best.map(|(_, s)| s).unwrap_or(NIL)
}

pub fn track_segments(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let dest = m.heap.alloc(48);
    let s = objc::sel(m, "timeRange");
    objc::msg_send_stret(m, dest, this, s, &[]);
    let range = Range { start: CmTime::read(m, dest), duration: CmTime::read(m, dest + 24) };
    m.heap.free(dest);
    let items = if range.duration.is_numeric() && range.duration.value > 0 {
        vec![new_segment(m, "AVAssetTrackSegment", range, range, false, NIL, 0)]
    } else {
        Vec::new()
    };
    let r = owned_array(m, items);
    m.ret_u32(r);
}

pub fn track_segment_for_time(m: &mut Machine) {
    let this: Id = crate::arg(m, 0);
    let t = CmTime::from_words(&(0..6).map(|k| crate::arg::<u32>(m, 2 + k)).collect::<Vec<u32>>());
    let list = objc::msg(m, this, "segments", &[]);
    let items = if list == NIL { Vec::new() } else { crate::foundation::array::items_of(m, list) };
    let r = closest(m, &items, t);
    m.ret_u32(r);
}

fn segment_time_mapping(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let invalid = Range { start: CmTime::INVALID, duration: CmTime::INVALID };
    let (source, target) = data(m, this).map(|d| (d.source, d.target)).unwrap_or((invalid, invalid));
    source.write(m, dest);
    target.write(m, dest + 48);
}

fn segment_is_empty(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).is_some_and(|d| d.empty);
    m.ret_bool(r);
}

fn segment_url(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).map(|d| d.url).unwrap_or(NIL);
    m.ret_u32(r);
}

fn segment_track_id(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).map(|d| d.track_id).unwrap_or(0);
    m.ret_i32(r);
}

fn init_with_url(m: &mut Machine, this: Id) -> Id {
    let url: Id = crate::arg(m, 2);
    let track_id: i32 = crate::arg(m, 3);
    let source = Range::read_args(m, 4);
    let target = Range::read_args(m, 16);
    let url = if url == NIL { NIL } else { objc::msg(m, url, "copy", &[]) };
    m.objc.set_host(this, SegmentData { source, target, empty: false, url, track_id });
    this
}

fn init_with_time_range(m: &mut Machine, this: Id) -> Id {
    let target = Range::read_args(m, 2);
    m.objc.set_host(this, SegmentData { source: empty_source(target), target, empty: true, url: NIL, track_id: 0 });
    this
}

fn segment_init_with_url(m: &mut Machine) {
    let this: Id = crate::arg(m, 0);
    let r = init_with_url(m, this);
    m.ret_u32(r);
}

fn segment_init_with_time_range(m: &mut Machine) {
    let this: Id = crate::arg(m, 0);
    let r = init_with_time_range(m, this);
    m.ret_u32(r);
}

fn class_segment_with_url(m: &mut Machine) {
    let cls: Class = crate::arg(m, 0);
    let o = objc::alloc_object(m, cls);
    let o = init_with_url(m, o);
    let r = objc::autorelease(m, o);
    m.ret_u32(r);
}

fn class_segment_with_time_range(m: &mut Machine) {
    let cls: Class = crate::arg(m, 0);
    let o = objc::alloc_object(m, cls);
    let o = init_with_time_range(m, o);
    let r = objc::autorelease(m, o);
    m.ret_u32(r);
}

fn segment_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let url = data(m, this).map(|d| d.url).unwrap_or(NIL);
    objc::release(m, url);
    objc::free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "AVAssetTrackSegment",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("timeMapping", segment_time_mapping), ("isEmpty", segment_is_empty), ("dealloc", segment_dealloc)],
    },
    ClassTemplate {
        name: "AVCompositionTrackSegment",
        superclass: Some("AVAssetTrackSegment"),
        class_methods: &[
            ("compositionTrackSegmentWithURL:trackID:sourceTimeRange:targetTimeRange:", class_segment_with_url),
            ("compositionTrackSegmentWithTimeRange:", class_segment_with_time_range),
        ],
        instance_methods: &[
            ("initWithURL:trackID:sourceTimeRange:targetTimeRange:", segment_init_with_url),
            ("initWithTimeRange:", segment_init_with_time_range),
            ("sourceURL", segment_url),
            ("sourceTrackID", segment_track_id),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    fn secs(v: i64) -> CmTime {
        CmTime::new(v * 600, 600)
    }

    fn range(start: i64, duration: i64) -> Range {
        Range { start: secs(start), duration: secs(duration) }
    }

    fn mapping(b: &mut Bench, seg: Id) -> (Range, Range) {
        let dest = b.alloc(96);
        let sel = objc::sel(&mut b.m, "timeMapping");
        objc::msg_send_stret(&mut b.m, dest, seg, sel, &[]);
        let read = |b: &Bench, p: GuestPtr| Range { start: CmTime::read(&b.m, p), duration: CmTime::read(&b.m, p + 24) };
        (read(b, dest), read(b, dest + 48))
    }

    #[test]
    fn composition_segments_fill_gaps_with_empty_segments() {
        let mut b = Bench::new();
        let pieces = vec![
            Piece { source: range(10, 2), target: range(5, 2), url: NIL, track_id: 1 },
            Piece { source: range(0, 3), target: range(1, 3), url: NIL, track_id: 2 },
        ];
        let list = composition_segments(&mut b.m, pieces);
        let items = crate::foundation::array::items_of(&mut b.m, list);
        assert_eq!(items.len(), 4);
        let empties: Vec<u32> = items.iter().map(|s| b.msg(*s, "isEmpty", &[]) & 0xff).collect();
        assert_eq!(empties, [1, 0, 1, 0]);
        let (source, target) = mapping(&mut b, items[0]);
        assert_eq!(target, range(0, 1));
        assert!(!source.start.is_valid());
        assert_eq!(mapping(&mut b, items[1]), (range(0, 3), range(1, 3)));
        assert_eq!(mapping(&mut b, items[2]).1, range(4, 1));
        assert_eq!(b.msg(items[3], "sourceTrackID", &[]), 1);
        assert_eq!(closest(&b.m, &items, secs(6)), items[3]);
        assert_eq!(closest(&b.m, &items, secs(30)), items[3]);
        assert_eq!(closest(&b.m, &items, secs(2)), items[1]);
    }

    #[test]
    fn composition_track_segments_are_built_from_urls_and_time_ranges() {
        let mut b = Bench::new();
        let text = b.string("file:///clip.mov");
        let url = b.class_msg("NSURL", "URLWithString:", &[text]);
        let mut args = vec![url, 3];
        for t in [secs(1), secs(2), secs(4), secs(2)] {
            args.extend(t.bytes().as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)));
        }
        let seg = b.class_msg("AVCompositionTrackSegment", "compositionTrackSegmentWithURL:trackID:sourceTimeRange:targetTimeRange:", &args);
        assert_eq!(b.msg(seg, "sourceTrackID", &[]), 3);
        assert_eq!(b.msg(seg, "isEmpty", &[]) & 0xff, 0);
        let held = b.msg(seg, "sourceURL", &[]);
        assert_eq!(b.msg(held, "isEqual:", &[url]) & 0xff, 1);
        assert_eq!(mapping(&mut b, seg), (range(1, 2), range(4, 2)));
        let words: Vec<u32> = [secs(7), secs(1)].iter().flat_map(|t| t.bytes().as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect::<Vec<u32>>()).collect();
        let empty = b.class_msg("AVCompositionTrackSegment", "compositionTrackSegmentWithTimeRange:", &words);
        assert_eq!(b.msg(empty, "isEmpty", &[]) & 0xff, 1);
        assert_eq!(mapping(&mut b, empty).1, range(7, 1));
    }
}
