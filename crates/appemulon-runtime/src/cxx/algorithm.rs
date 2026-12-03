use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

fn sort_elements<T: Copy + PartialOrd>(m: &mut Machine, first: GuestPtr, last: GuestPtr, size: u32, read: fn(&[u8]) -> T, write: fn(T) -> Vec<u8>) {
    if last <= first {
        return;
    }
    let n = (last - first) / size;
    let bytes = m.mem().bytes(first, n * size).to_vec();
    let mut v: Vec<T> = bytes.chunks_exact(size as usize).map(read).collect();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let out: Vec<u8> = v.into_iter().flat_map(write).collect();
    m.mem_mut().write_bytes(first, &out);
}

macro_rules! sort_fn {
    ($name:ident, $t:ty) => {
        fn $name(m: &mut Machine) {
            let (first, last, _comp): (GuestPtr, GuestPtr, GuestPtr) = m.args();
            const SIZE: usize = std::mem::size_of::<$t>();
            sort_elements::<$t>(m, first, last, SIZE as u32, |b| <$t>::from_le_bytes(b.try_into().expect("element")), |v| v.to_le_bytes().to_vec());
        }
    };
}

sort_fn!(sort_i8, i8);
sort_fn!(sort_u8, u8);
sort_fn!(sort_i16, i16);
sort_fn!(sort_u16, u16);
sort_fn!(sort_i32, i32);
sort_fn!(sort_u32, u32);
sort_fn!(sort_i64, i64);
sort_fn!(sort_u64, u64);
sort_fn!(sort_f32, f32);
sort_fn!(sort_f64, f64);

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("__ZNSt3__16__sortIRNS_6__lessIccEEPcEEvT0_S5_T_", sort_i8),
    ("__ZNSt3__16__sortIRNS_6__lessIaaEEPaEEvT0_S5_T_", sort_i8),
    ("__ZNSt3__16__sortIRNS_6__lessIhhEEPhEEvT0_S5_T_", sort_u8),
    ("__ZNSt3__16__sortIRNS_6__lessIssEEPsEEvT0_S5_T_", sort_i16),
    ("__ZNSt3__16__sortIRNS_6__lessIttEEPtEEvT0_S5_T_", sort_u16),
    ("__ZNSt3__16__sortIRNS_6__lessIwwEEPwEEvT0_S5_T_", sort_i32),
    ("__ZNSt3__16__sortIRNS_6__lessIiiEEPiEEvT0_S5_T_", sort_i32),
    ("__ZNSt3__16__sortIRNS_6__lessIjjEEPjEEvT0_S5_T_", sort_u32),
    ("__ZNSt3__16__sortIRNS_6__lessIllEEPlEEvT0_S5_T_", sort_i32),
    ("__ZNSt3__16__sortIRNS_6__lessImmEEPmEEvT0_S5_T_", sort_u32),
    ("__ZNSt3__16__sortIRNS_6__lessIxxEEPxEEvT0_S5_T_", sort_i64),
    ("__ZNSt3__16__sortIRNS_6__lessIyyEEPyEEvT0_S5_T_", sort_u64),
    ("__ZNSt3__16__sortIRNS_6__lessIffEEPfEEvT0_S5_T_", sort_f32),
    ("__ZNSt3__16__sortIRNS_6__lessIddEEPdEEvT0_S5_T_", sort_f64),
    ("__ZNSt3__16__sortIRNS_6__lessIeeEEPeEEvT0_S5_T_", sort_f64),
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn libcxx_sort_orders_bytes_and_ints() {
        let mut b = Bench::new();
        let p = b.bytes(&[5, 1, 4, 2, 3]);
        b.call("__ZNSt3__16__sortIRNS_6__lessIhhEEPhEEvT0_S5_T_", &[p, p + 5, 0]);
        assert_eq!(b.read(p, 5), vec![1, 2, 3, 4, 5]);
        let ints: Vec<u8> = [3i32, -7, 10, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
        let q = b.bytes(&ints);
        b.call("__ZNSt3__16__sortIRNS_6__lessIiiEEPiEEvT0_S5_T_", &[q, q + 16, 0]);
        let got: Vec<i32> = b.read(q, 16).chunks_exact(4).map(|c| i32::from_le_bytes(c.try_into().unwrap())).collect();
        assert_eq!(got, vec![-7, 0, 3, 10]);
    }

    #[test]
    fn libcxx_sort_ints_and_uints() {
        let mut b = Bench::new();
        let vals: [i32; 5] = [3, -7, 0, 12, -1];
        let p = b.bytes(&vals.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>());
        b.call_u32("__ZNSt3__16__sortIRNS_6__lessIiiEEPiEEvT0_S5_T_", &[p, p + 20, 0]);
        let got: Vec<i32> = (0..5).map(|i| b.read_u32(p + i * 4) as i32).collect();
        assert_eq!(got, vec![-7, -1, 0, 3, 12]);
        b.call_u32("__ZNSt3__16__sortIRNS_6__lessIjjEEPjEEvT0_S5_T_", &[p, p + 20, 0]);
        let got: Vec<u32> = (0..5).map(|i| b.read_u32(p + i * 4)).collect();
        assert_eq!(got, vec![0, 3, 12, (-7i32) as u32, (-1i32) as u32]);
    }
}
