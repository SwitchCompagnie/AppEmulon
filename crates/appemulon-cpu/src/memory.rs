use crate::os::Region;
use std::cell::UnsafeCell;
use std::collections::BTreeMap;
use std::ops::{Deref, DerefMut};

pub type GuestPtr = u32;

pub const PAGE_SHIFT: u32 = 12;
pub const PAGE_SIZE: u32 = 1 << PAGE_SHIFT;

pub struct Memory {
    buf: Region,
    aliases: BTreeMap<u32, u32>,
    spans: UnsafeCell<Vec<Box<[u8]>>>,
}

enum Span {
    One(usize),
    Many(Vec<(usize, usize)>),
}

pub enum BytesMut<'a> {
    Direct(&'a mut [u8]),
    Gathered { data: Vec<u8>, segments: Vec<(usize, usize)>, buf: &'a mut [u8] },
}

impl Deref for BytesMut<'_> {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            BytesMut::Direct(s) => s,
            BytesMut::Gathered { data, .. } => data,
        }
    }
}

impl DerefMut for BytesMut<'_> {
    fn deref_mut(&mut self) -> &mut [u8] {
        match self {
            BytesMut::Direct(s) => s,
            BytesMut::Gathered { data, .. } => data,
        }
    }
}

impl Drop for BytesMut<'_> {
    fn drop(&mut self) {
        if let BytesMut::Gathered { data, segments, buf } = self {
            let mut at = 0;
            for &(host, n) in segments.iter() {
                buf[host..host + n].copy_from_slice(&data[at..at + n]);
                at += n;
            }
        }
    }
}

impl Memory {
    pub fn new(size: usize) -> Self {
        Self {
            buf: Region::reserve(size),
            aliases: BTreeMap::new(),
            spans: UnsafeCell::new(Vec::new()),
        }
    }

    pub fn size(&self) -> u32 {
        self.buf.len() as u32
    }

    pub fn committed_bytes(&self) -> usize {
        self.buf.committed_bytes()
    }

    fn data(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.buf.ptr(), self.buf.len()) }
    }

    fn data_mut(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.buf.ptr(), self.buf.len()) }
    }

    fn slice(&self, host: usize, n: usize) -> &[u8] {
        self.buf.ensure(host, n);
        &self.data()[host..host + n]
    }

    fn slice_mut(&mut self, host: usize, n: usize) -> &mut [u8] {
        self.buf.ensure(host, n);
        &mut self.data_mut()[host..host + n]
    }

    pub(crate) fn host_ptr_mut(&mut self, addr: GuestPtr) -> *mut u8 {
        assert!((addr as usize) < self.buf.len(), "host pointer past guest memory at {addr:#x}");
        unsafe { self.buf.ptr().add(addr as usize) }
    }

    pub(crate) fn release_spans(&mut self) {
        let spans = self.spans.get_mut();
        if !spans.is_empty() {
            spans.clear();
        }
    }

    fn check(&self, addr: GuestPtr, len: u32) -> usize {
        let a = addr as usize;
        let end = a.checked_add(len as usize);
        if addr < crate::NULL_PAGE_SIZE || end.map_or(true, |e| e > self.buf.len()) {
            panic!("guest memory fault: access of {len} bytes at {addr:#010x}");
        }
        a
    }

    pub fn physical_page(&self, page: u32) -> u32 {
        self.aliases.get(&page).copied().unwrap_or(page)
    }

    pub fn aliases(&self) -> Vec<(u32, u32)> {
        self.aliases.iter().map(|(d, s)| (*d, *s)).collect()
    }

    fn span(&self, addr: GuestPtr, len: u32) -> Span {
        let a = self.check(addr, len);
        if self.aliases.is_empty() {
            return Span::One(a);
        }
        let end = addr as u64 + len as u64;
        let first = addr >> PAGE_SHIFT;
        let last = ((end - 1) >> PAGE_SHIFT) as u32;
        let mut hits = self.aliases.range(first..=last).peekable();
        if hits.peek().is_none() {
            return Span::One(a);
        }
        let mut segments: Vec<(usize, usize)> = Vec::new();
        let mut push = |host: usize, n: usize| match segments.last_mut() {
            Some((h, l)) if *h + *l == host => *l += n,
            _ => segments.push((host, n)),
        };
        let mut at = addr as u64;
        for (&page, &phys) in hits {
            let page_start = (page as u64) << PAGE_SHIFT;
            if at < page_start {
                push(at as usize, (page_start - at) as usize);
                at = page_start;
            }
            let stop = end.min(page_start + PAGE_SIZE as u64);
            let host = ((phys as u64) << PAGE_SHIFT) + (at - page_start);
            push(host as usize, (stop - at) as usize);
            at = stop;
        }
        if at < end {
            push(at as usize, (end - at) as usize);
        }
        if segments.len() == 1 {
            Span::One(segments[0].0)
        } else {
            Span::Many(segments)
        }
    }

    pub fn bytes(&self, addr: GuestPtr, len: u32) -> &[u8] {
        if len == 0 {
            return &[];
        }
        match self.span(addr, len) {
            Span::One(a) => self.slice(a, len as usize),
            Span::Many(segments) => {
                let mut data = Vec::with_capacity(len as usize);
                for (host, n) in segments {
                    data.extend_from_slice(self.slice(host, n));
                }
                let boxed = data.into_boxed_slice();
                let ptr = boxed.as_ptr();
                unsafe {
                    (*self.spans.get()).push(boxed);
                    std::slice::from_raw_parts(ptr, len as usize)
                }
            }
        }
    }

    pub fn bytes_mut(&mut self, addr: GuestPtr, len: u32) -> BytesMut<'_> {
        if len == 0 {
            return BytesMut::Direct(&mut []);
        }
        match self.span(addr, len) {
            Span::One(a) => BytesMut::Direct(self.slice_mut(a, len as usize)),
            Span::Many(segments) => {
                let mut data = Vec::with_capacity(len as usize);
                for &(host, n) in &segments {
                    data.extend_from_slice(self.slice(host, n));
                }
                BytesMut::Gathered { data, segments, buf: self.data_mut() }
            }
        }
    }

    pub fn window(&mut self, addr: GuestPtr, len: u32) -> Window {
        let a = match self.span(addr, len) {
            Span::One(a) => a,
            Span::Many(_) => panic!("guest memory window at {addr:#010x} of {len} bytes crosses remapped pages"),
        };
        Window {
            ptr: self.slice_mut(a, len as usize).as_mut_ptr(),
            len: len as usize,
        }
    }

    fn dependents(&self, page: u32) -> Vec<u32> {
        self.aliases.iter().filter(|(_, s)| **s == page).map(|(d, _)| *d).collect()
    }

    fn detach(&mut self, page: u32, changed: &mut Vec<u32>) {
        let deps = self.dependents(page);
        let Some((&heir, rest)) = deps.split_first() else { return };
        let (from, to) = ((page << PAGE_SHIFT) as usize, (heir << PAGE_SHIFT) as usize);
        self.data_mut().copy_within(from..from + PAGE_SIZE as usize, to);
        self.aliases.remove(&heir);
        changed.push(heir);
        for &d in rest {
            self.aliases.insert(d, heir);
            changed.push(d);
        }
    }

    pub(crate) fn share_page(&mut self, dst: u32, src: u32) -> Vec<u32> {
        let mut changed = Vec::new();
        if self.physical_page(src) == dst || self.physical_page(dst) == self.physical_page(src) {
            return changed;
        }
        self.detach(dst, &mut changed);
        let phys = self.physical_page(src);
        self.aliases.insert(dst, phys);
        changed.push(dst);
        changed
    }

    pub(crate) fn drop_page(&mut self, page: u32) -> Vec<u32> {
        let mut changed = Vec::new();
        self.detach(page, &mut changed);
        if self.aliases.remove(&page).is_some() {
            changed.push(page);
        }
        changed
    }

    pub fn is_valid(&self, addr: GuestPtr, len: u32) -> bool {
        addr >= crate::NULL_PAGE_SIZE && (addr as usize + len as usize) <= self.buf.len()
    }

    pub fn read_u8(&self, addr: GuestPtr) -> u8 {
        self.bytes(addr, 1)[0]
    }

    pub fn read_u16(&self, addr: GuestPtr) -> u16 {
        u16::from_le_bytes(self.bytes(addr, 2).try_into().unwrap())
    }

    pub fn read_u32(&self, addr: GuestPtr) -> u32 {
        u32::from_le_bytes(self.bytes(addr, 4).try_into().unwrap())
    }

    pub fn read_i32(&self, addr: GuestPtr) -> i32 {
        self.read_u32(addr) as i32
    }

    pub fn read_u64(&self, addr: GuestPtr) -> u64 {
        u64::from_le_bytes(self.bytes(addr, 8).try_into().unwrap())
    }

    pub fn read_f32(&self, addr: GuestPtr) -> f32 {
        f32::from_bits(self.read_u32(addr))
    }

    pub fn read_f64(&self, addr: GuestPtr) -> f64 {
        f64::from_bits(self.read_u64(addr))
    }

    pub fn write_u8(&mut self, addr: GuestPtr, v: u8) {
        self.bytes_mut(addr, 1)[0] = v;
    }

    pub fn write_u16(&mut self, addr: GuestPtr, v: u16) {
        self.bytes_mut(addr, 2).copy_from_slice(&v.to_le_bytes());
    }

    pub fn write_u32(&mut self, addr: GuestPtr, v: u32) {
        self.bytes_mut(addr, 4).copy_from_slice(&v.to_le_bytes());
    }

    pub fn write_u64(&mut self, addr: GuestPtr, v: u64) {
        self.bytes_mut(addr, 8).copy_from_slice(&v.to_le_bytes());
    }

    pub fn write_f32(&mut self, addr: GuestPtr, v: f32) {
        self.write_u32(addr, v.to_bits());
    }

    pub fn write_f64(&mut self, addr: GuestPtr, v: f64) {
        self.write_u64(addr, v.to_bits());
    }

    pub fn write_bytes(&mut self, addr: GuestPtr, data: &[u8]) {
        self.bytes_mut(addr, data.len() as u32).copy_from_slice(data);
    }

    pub fn fill(&mut self, addr: GuestPtr, v: u8, len: u32) {
        self.bytes_mut(addr, len).fill(v);
    }

    pub fn copy_within(&mut self, src: GuestPtr, dst: GuestPtr, len: u32) {
        if len == 0 {
            return;
        }
        match (self.span(src, len), self.span(dst, len)) {
            (Span::One(s), Span::One(d)) => self.data_mut().copy_within(s..s + len as usize, d),
            _ => {
                let data = self.bytes(src, len).to_vec();
                self.write_bytes(dst, &data);
            }
        }
    }

    pub fn cstr_len(&self, addr: GuestPtr) -> u32 {
        let a = self.check(addr, 1);
        if self.aliases.is_empty() {
            return match self.data()[a..].iter().position(|&b| b == 0) {
                Some(n) => n as u32,
                None => panic!("guest memory fault: unterminated string at {addr:#010x}"),
            };
        }
        let total = self.buf.len() as u64;
        let mut at = addr as u64;
        while at < total {
            let page = (at >> PAGE_SHIFT) as u32;
            let run_end = if self.aliases.contains_key(&page) {
                (page as u64 + 1) << PAGE_SHIFT
            } else {
                self.aliases.range(page..).next().map(|(p, _)| (*p as u64) << PAGE_SHIFT).unwrap_or(total)
            };
            let host = if self.aliases.contains_key(&page) { ((self.physical_page(page) as u64) << PAGE_SHIFT) + (at & (PAGE_SIZE as u64 - 1)) } else { at } as usize;
            let n = (run_end - at) as usize;
            if let Some(i) = self.data()[host..host + n].iter().position(|&b| b == 0) {
                return (at + i as u64 - addr as u64) as u32;
            }
            at = run_end;
        }
        panic!("guest memory fault: unterminated string at {addr:#010x}")
    }

    pub fn cstr_bytes(&self, addr: GuestPtr) -> &[u8] {
        let n = self.cstr_len(addr);
        self.bytes(addr, n)
    }

    pub fn cstr(&self, addr: GuestPtr) -> String {
        String::from_utf8_lossy(self.cstr_bytes(addr)).into_owned()
    }

    pub fn write_cstr(&mut self, addr: GuestPtr, s: &[u8]) {
        self.write_bytes(addr, s);
        self.write_u8(addr + s.len() as u32, 0);
    }
}

pub struct Window {
    ptr: *mut u8,
    len: usize,
}

impl Window {
    fn at(&self, off: u32, n: usize) -> *mut u8 {
        let o = off as usize;
        assert!(o + n <= self.len, "guest window access of {n} bytes at offset {off:#x} past {:#x}", self.len);
        unsafe { self.ptr.add(o) }
    }

    pub fn read_u8(&self, off: u32) -> u8 {
        unsafe { self.at(off, 1).read() }
    }

    pub fn write_u8(&mut self, off: u32, v: u8) {
        unsafe { self.at(off, 1).write(v) }
    }

    pub fn read_u32(&self, off: u32) -> u32 {
        u32::from_le(unsafe { self.at(off, 4).cast::<u32>().read_unaligned() })
    }

    pub fn write_u32(&mut self, off: u32, v: u32) {
        unsafe { self.at(off, 4).cast::<u32>().write_unaligned(v.to_le()) }
    }
}
