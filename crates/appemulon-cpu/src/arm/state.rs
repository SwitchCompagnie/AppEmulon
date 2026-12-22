use super::ir::Cond;

pub const CPSR_N: u32 = 1 << 31;
pub const CPSR_Z: u32 = 1 << 30;
pub const CPSR_C: u32 = 1 << 29;
pub const CPSR_V: u32 = 1 << 28;
pub const CPSR_Q: u32 = 1 << 27;
pub const CPSR_T: u32 = 1 << 5;
pub const CPSR_GE_SHIFT: u32 = 16;
pub const CPSR_GE: u32 = 0xf << CPSR_GE_SHIFT;
pub const CPSR_IT: u32 = (3 << 25) | (0x3f << 10);
pub const CPSR_INITIAL: u32 = 0x4000_01d3;
pub const MRS_MASK: u32 = 0xf8ff_03df;
pub const FPSCR_MASK: u32 = 0xfff7_009f;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exclusive {
    pub addr: u32,
    pub value: u64,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct Monitor {
    pub value: u64,
    pub addr: u32,
    pub armed: u32,
}

impl Monitor {
    pub fn get(&self) -> Option<Exclusive> {
        (self.armed != 0).then_some(Exclusive { addr: self.addr, value: self.value })
    }

    pub fn set(&mut self, addr: u32, value: u64) {
        *self = Monitor { value, addr, armed: 1 };
    }

    pub fn clear(&mut self) {
        self.armed = 0;
    }
}

impl PartialEq for Monitor {
    fn eq(&self, other: &Monitor) -> bool {
        self.get() == other.get()
    }
}

impl Eq for Monitor {}

impl std::fmt::Debug for Monitor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.get().fmt(f)
    }
}

#[derive(Clone, Debug)]
#[repr(C, align(16))]
pub struct ArmState {
    pub r: [u32; 16],
    pub n: bool,
    pub z: bool,
    pub c: bool,
    pub v: bool,
    pub q: bool,
    pub ge: u8,
    pub it: u8,
    pub thumb: bool,
    pub cpsr_rest: u32,
    pub fpscr: u32,
    pub d: [u64; 32],
    pub monitor: Monitor,
    pub tpidruro: u32,
    pub tpidrurw: u32,
}

impl Default for ArmState {
    fn default() -> Self {
        let mut s = ArmState {
            r: [0; 16],
            n: false,
            z: false,
            c: false,
            v: false,
            q: false,
            ge: 0,
            it: 0,
            thumb: false,
            cpsr_rest: 0,
            fpscr: 0,
            d: [0; 32],
            monitor: Monitor::default(),
            tpidruro: 0,
            tpidrurw: 0,
        };
        s.set_cpsr(CPSR_INITIAL);
        s
    }
}

impl ArmState {
    pub fn cpsr(&self) -> u32 {
        let it = self.it as u32;
        self.cpsr_rest
            | (self.n as u32) << 31
            | (self.z as u32) << 30
            | (self.c as u32) << 29
            | (self.v as u32) << 28
            | (self.q as u32) << 27
            | (it & 3) << 25
            | (self.ge as u32) << CPSR_GE_SHIFT
            | (it >> 2) << 10
            | (self.thumb as u32) << 5
    }

    pub fn set_cpsr(&mut self, v: u32) {
        self.set_nzcvq(v);
        self.ge = ((v >> CPSR_GE_SHIFT) & 0xf) as u8;
        self.it = (((v >> 25) & 3) | ((v >> 10) & 0x3f) << 2) as u8;
        self.thumb = v & CPSR_T != 0;
        self.cpsr_rest = v & !(CPSR_N | CPSR_Z | CPSR_C | CPSR_V | CPSR_Q | CPSR_GE | CPSR_IT | CPSR_T);
    }

    pub fn set_nzcv(&mut self, v: u32) {
        self.n = v & CPSR_N != 0;
        self.z = v & CPSR_Z != 0;
        self.c = v & CPSR_C != 0;
        self.v = v & CPSR_V != 0;
    }

    pub fn set_nzcvq(&mut self, v: u32) {
        self.set_nzcv(v);
        self.q = v & CPSR_Q != 0;
    }

    #[inline]
    pub fn passes(&self, cond: Cond) -> bool {
        match cond {
            Cond::Al => true,
            Cond::Eq => self.z,
            Cond::Ne => !self.z,
            Cond::Cs => self.c,
            Cond::Cc => !self.c,
            Cond::Mi => self.n,
            Cond::Pl => !self.n,
            Cond::Vs => self.v,
            Cond::Vc => !self.v,
            Cond::Hi => self.c && !self.z,
            Cond::Ls => !self.c || self.z,
            Cond::Ge => self.n == self.v,
            Cond::Lt => self.n != self.v,
            Cond::Gt => !self.z && self.n == self.v,
            Cond::Le => self.z || self.n != self.v,
        }
    }

    #[inline]
    pub fn set_nz(&mut self, v: u32) {
        self.n = (v as i32) < 0;
        self.z = v == 0;
    }

    pub fn s(&self, n: usize) -> u32 {
        let d = self.d[n / 2];
        if n.is_multiple_of(2) {
            d as u32
        } else {
            (d >> 32) as u32
        }
    }

    pub fn set_s(&mut self, n: usize, v: u32) {
        let d = &mut self.d[n / 2];
        *d = if n.is_multiple_of(2) { (*d & !0xffff_ffff) | v as u64 } else { (*d & 0xffff_ffff) | (v as u64) << 32 };
    }

    pub fn in_it_block(&self) -> bool {
        self.it & 0xf != 0
    }

    pub fn advance_it(&mut self) {
        self.it = if self.it & 7 == 0 { 0 } else { (self.it & 0xe0) | ((self.it << 1) & 0x1f) };
    }
}
