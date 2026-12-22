use crate::Machine;
use appemulon_cpu::GuestPtr;

pub struct ArgCursor {
    regs: [u32; 4],
    sp: GuestPtr,
    pub index: u32,
}

impl ArgCursor {
    pub fn new(m: &Machine, start: u32) -> Self {
        Self {
            regs: [m.cpu.reg(0), m.cpu.reg(1), m.cpu.reg(2), m.cpu.reg(3)],
            sp: m.cpu.sp(),
            index: start,
        }
    }

    pub fn word(&mut self, m: &Machine) -> u32 {
        let i = self.index;
        self.index += 1;
        if i < 4 {
            self.regs[i as usize]
        } else {
            m.cpu.mem().read_u32(self.sp + (i - 4) * 4)
        }
    }

    pub fn next<T: GuestArg>(&mut self, m: &Machine) -> T {
        T::read(self, m)
    }
}

pub trait GuestArg: Sized {
    fn read(c: &mut ArgCursor, m: &Machine) -> Self;
    fn words(&self) -> Vec<u32>;
}

impl GuestArg for u32 {
    fn read(c: &mut ArgCursor, m: &Machine) -> Self {
        c.word(m)
    }
    fn words(&self) -> Vec<u32> {
        vec![*self]
    }
}

impl GuestArg for i32 {
    fn read(c: &mut ArgCursor, m: &Machine) -> Self {
        c.word(m) as i32
    }
    fn words(&self) -> Vec<u32> {
        vec![*self as u32]
    }
}

impl GuestArg for u16 {
    fn read(c: &mut ArgCursor, m: &Machine) -> Self {
        c.word(m) as u16
    }
    fn words(&self) -> Vec<u32> {
        vec![*self as u32]
    }
}

impl GuestArg for i16 {
    fn read(c: &mut ArgCursor, m: &Machine) -> Self {
        c.word(m) as i16
    }
    fn words(&self) -> Vec<u32> {
        vec![*self as i32 as u32]
    }
}

impl GuestArg for u8 {
    fn read(c: &mut ArgCursor, m: &Machine) -> Self {
        c.word(m) as u8
    }
    fn words(&self) -> Vec<u32> {
        vec![*self as u32]
    }
}

impl GuestArg for i8 {
    fn read(c: &mut ArgCursor, m: &Machine) -> Self {
        c.word(m) as i8
    }
    fn words(&self) -> Vec<u32> {
        vec![*self as i32 as u32]
    }
}

impl GuestArg for bool {
    fn read(c: &mut ArgCursor, m: &Machine) -> Self {
        (c.word(m) & 0xff) != 0
    }
    fn words(&self) -> Vec<u32> {
        vec![*self as u32]
    }
}

impl GuestArg for f32 {
    fn read(c: &mut ArgCursor, m: &Machine) -> Self {
        f32::from_bits(c.word(m))
    }
    fn words(&self) -> Vec<u32> {
        vec![self.to_bits()]
    }
}

impl GuestArg for u64 {
    fn read(c: &mut ArgCursor, m: &Machine) -> Self {
        let lo = c.word(m) as u64;
        let hi = c.word(m) as u64;
        lo | (hi << 32)
    }
    fn words(&self) -> Vec<u32> {
        vec![*self as u32, (*self >> 32) as u32]
    }
}

impl GuestArg for i64 {
    fn read(c: &mut ArgCursor, m: &Machine) -> Self {
        u64::read(c, m) as i64
    }
    fn words(&self) -> Vec<u32> {
        (*self as u64).words()
    }
}

impl GuestArg for f64 {
    fn read(c: &mut ArgCursor, m: &Machine) -> Self {
        f64::from_bits(u64::read(c, m))
    }
    fn words(&self) -> Vec<u32> {
        self.to_bits().words()
    }
}

pub trait ArgTuple: Sized {
    fn read_all(c: &mut ArgCursor, m: &Machine) -> Self;
}

macro_rules! impl_arg_tuple {
    ($($t:ident),*) => {
        impl<$($t: GuestArg),*> ArgTuple for ($($t,)*) {
            #[allow(non_snake_case)]
            fn read_all(c: &mut ArgCursor, m: &Machine) -> Self {
                $(let $t = $t::read(c, m);)*
                ($($t,)*)
            }
        }
    };
}

impl ArgTuple for () {
    fn read_all(_: &mut ArgCursor, _: &Machine) -> Self {}
}

impl_arg_tuple!(A);
impl_arg_tuple!(A, B);
impl_arg_tuple!(A, B, C);
impl_arg_tuple!(A, B, C, D);
impl_arg_tuple!(A, B, C, D, E);
impl_arg_tuple!(A, B, C, D, E, F);
impl_arg_tuple!(A, B, C, D, E, F, G);
impl_arg_tuple!(A, B, C, D, E, F, G, H);
impl_arg_tuple!(A, B, C, D, E, F, G, H, I);
impl_arg_tuple!(A, B, C, D, E, F, G, H, I, J);
impl_arg_tuple!(A, B, C, D, E, F, G, H, I, J, K);
impl_arg_tuple!(A, B, C, D, E, F, G, H, I, J, K, L);

pub struct VaList {
    cursor: ArgCursor,
}

impl GuestArg for VaList {
    fn read(c: &mut ArgCursor, _m: &Machine) -> Self {
        let cursor = ArgCursor {
            regs: c.regs,
            sp: c.sp,
            index: c.index,
        };
        c.index = u32::MAX / 2;
        VaList { cursor }
    }
    fn words(&self) -> Vec<u32> {
        Vec::new()
    }
}

impl VaList {
    pub fn from_pointer(ptr: GuestPtr) -> Self {
        VaList {
            cursor: ArgCursor {
                regs: [0; 4],
                sp: ptr,
                index: 4,
            },
        }
    }

    pub fn next<T: GuestArg>(&mut self, m: &Machine) -> T {
        T::read(&mut self.cursor, m)
    }
}

pub fn words_of<T: GuestArg>(v: T) -> Vec<u32> {
    v.words()
}
