pub type GuestPtr = u32;

pub struct Memory {
    buf: Box<[u8]>,
}

impl Memory {
    pub fn new(size: usize) -> Self {
        Self {
            buf: vec![0u8; size].into_boxed_slice(),
        }
    }

    pub fn size(&self) -> u32 {
        self.buf.len() as u32
    }

    pub(crate) fn host_ptr_mut(&mut self, addr: GuestPtr) -> *mut u8 {
        self.buf[addr as usize..].as_mut_ptr()
    }

    fn check(&self, addr: GuestPtr, len: u32) -> usize {
        let a = addr as usize;
        let end = a.checked_add(len as usize);
        if addr < crate::NULL_PAGE_SIZE || end.map_or(true, |e| e > self.buf.len()) {
            panic!("guest memory fault: access of {len} bytes at {addr:#010x}");
        }
        a
    }

    pub fn bytes(&self, addr: GuestPtr, len: u32) -> &[u8] {
        if len == 0 {
            return &[];
        }
        let a = self.check(addr, len);
        &self.buf[a..a + len as usize]
    }

    pub fn bytes_mut(&mut self, addr: GuestPtr, len: u32) -> &mut [u8] {
        if len == 0 {
            return &mut [];
        }
        let a = self.check(addr, len);
        &mut self.buf[a..a + len as usize]
    }

    pub fn window(&mut self, addr: GuestPtr, len: u32) -> Window {
        let a = self.check(addr, len);
        Window {
            ptr: self.buf[a..a + len as usize].as_mut_ptr(),
            len: len as usize,
        }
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
        let s = self.check(src, len);
        let d = self.check(dst, len);
        self.buf.copy_within(s..s + len as usize, d);
    }

    pub fn cstr_len(&self, addr: GuestPtr) -> u32 {
        let a = self.check(addr, 1);
        match self.buf[a..].iter().position(|&b| b == 0) {
            Some(n) => n as u32,
            None => panic!("guest memory fault: unterminated string at {addr:#010x}"),
        }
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
