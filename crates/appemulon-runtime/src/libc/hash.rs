use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;

fn strhash_index(m: &Machine, table: GuestPtr, key: GuestPtr) -> u32 {
    let size = m.mem().read_u32(table).max(1);
    let h = m.mem().cstr_bytes(key).iter().fold(0u32, |h, b| (h << 1) ^ (h ^ *b as u32));
    h % size
}

fn strhash_find(m: &Machine, table: GuestPtr, key: GuestPtr) -> (GuestPtr, GuestPtr, GuestPtr) {
    let slot = m.mem().read_u32(table + 4) + strhash_index(m, table, key) * 4;
    let want = m.mem().cstr_bytes(key).to_vec();
    let mut prev = 0;
    let mut node = m.mem().read_u32(slot);
    while node != 0 {
        if m.mem().cstr_bytes(m.mem().read_u32(node)) == want.as_slice() {
            return (slot, prev, node);
        }
        prev = node;
        node = m.mem().read_u32(node + 8);
    }
    (slot, prev, 0)
}

fn hash_create(m: &mut Machine) {
    let (size,): (i32,) = m.args();
    if size < 0 {
        m.ret_u32(0);
        return;
    }
    let n = if size == 0 { 97 } else { size as u32 };
    let table = super::stdlib::guest_alloc(m, 8);
    let buckets = super::stdlib::guest_alloc(m, n * 4);
    m.mem_mut().fill(buckets, 0, n * 4);
    m.mem_mut().write_u32(table, n);
    m.mem_mut().write_u32(table + 4, buckets);
    m.ret_u32(table);
}

fn hash_search(m: &mut Machine) {
    let (table, key, datum, replace): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let (slot, _, node) = strhash_find(m, table, key);
    if node != 0 {
        if replace != 0 {
            let old = m.mem().read_u32(node + 4);
            m.call_guest(replace, &[old]);
            m.mem_mut().write_u32(node + 4, datum);
            m.ret_u32(0);
        } else {
            let r = m.mem().read_u32(node + 4);
            m.ret_u32(r);
        }
        return;
    }
    if datum == 0 {
        m.ret_u32(0);
        return;
    }
    let text = m.mem().cstr_bytes(key).to_vec();
    let copy = super::stdlib::guest_alloc(m, text.len() as u32 + 1);
    m.mem_mut().write_cstr(copy, &text);
    let node = super::stdlib::guest_alloc(m, 12);
    let head = m.mem().read_u32(slot);
    m.mem_mut().write_u32(node, copy);
    m.mem_mut().write_u32(node + 4, datum);
    m.mem_mut().write_u32(node + 8, head);
    m.mem_mut().write_u32(slot, node);
    m.ret_u32(node);
}

fn hash_destroy(m: &mut Machine) {
    let (table, key, nuke): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let (slot, prev, node) = strhash_find(m, table, key);
    if node == 0 {
        return;
    }
    let next = m.mem().read_u32(node + 8);
    m.mem_mut().write_u32(if prev == 0 { slot } else { prev + 8 }, next);
    if nuke != 0 {
        let (k, d) = (m.mem().read_u32(node), m.mem().read_u32(node + 4));
        m.call_guest(nuke, &[k, d]);
    }
    super::stdlib::free_ptr(m, node);
}

fn hash_traverse(m: &mut Machine) {
    let (table, func, arg): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    if func == 0 {
        return;
    }
    let (size, buckets) = (m.mem().read_u32(table), m.mem().read_u32(table + 4));
    for i in 0..size {
        let mut node = m.mem().read_u32(buckets + i * 4);
        while node != 0 {
            let (k, d, next) = (m.mem().read_u32(node), m.mem().read_u32(node + 4), m.mem().read_u32(node + 8));
            if m.call_guest(func, &[k, d, arg]).0 == 0 {
                return;
            }
            node = next;
        }
    }
}

fn hash_purge(m: &mut Machine) {
    let (table, purge): (GuestPtr, GuestPtr) = m.args();
    let (size, buckets) = (m.mem().read_u32(table), m.mem().read_u32(table + 4));
    for i in 0..size {
        let mut node = m.mem().read_u32(buckets + i * 4);
        while node != 0 {
            let (k, d, next) = (m.mem().read_u32(node), m.mem().read_u32(node + 4), m.mem().read_u32(node + 8));
            if purge != 0 {
                m.call_guest(purge, &[k, d]);
            }
            super::stdlib::free_ptr(m, node);
            node = next;
        }
        m.mem_mut().write_u32(buckets + i * 4, 0);
    }
}

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn strhash_insert_find_replace_destroy() {
        let mut b = Bench::new();
        assert_eq!(b.call_u32("_hash_create", &[u32::MAX]), 0);
        let t = b.call_u32("_hash_create", &[0]);
        assert_eq!(b.read_u32(t), 97);
        let k1 = b.cstr("alpha");
        let k2 = b.cstr("beta");
        assert_eq!(b.call_u32("_hash_search", &[t, k1, 0, 0]), 0);
        let n1 = b.call_u32("_hash_search", &[t, k1, 0x1111, 0]);
        assert_ne!(n1, 0);
        assert_ne!(b.read_u32(n1), k1);
        assert_eq!(b.read_cstr(b.read_u32(n1)), "alpha");
        b.call_u32("_hash_search", &[t, k2, 0x2222, 0]);
        let again = b.cstr("alpha");
        assert_eq!(b.call_u32("_hash_search", &[t, again, 0x9999, 0]), 0x1111);
        assert_eq!(b.call_u32("_hash_search", &[t, k2, 0, 0]), 0x2222);
        b.call_u32("_hash_destroy", &[t, k1, 0]);
        assert_eq!(b.call_u32("_hash_search", &[t, again, 0, 0]), 0);
        assert_eq!(b.call_u32("_hash_search", &[t, k2, 0, 0]), 0x2222);
        let small = b.call_u32("_hash_create", &[1]);
        for (i, k) in ["a", "b", "c"].iter().enumerate() {
            let p = b.cstr(k);
            b.call_u32("_hash_search", &[small, p, 10 + i as u32, 0]);
        }
        let kb = b.cstr("b");
        b.call_u32("_hash_destroy", &[small, kb, 0]);
        for (k, v) in [("a", 10), ("c", 12)] {
            let p = b.cstr(k);
            assert_eq!(b.call_u32("_hash_search", &[small, p, 0, 0]), v);
        }
        b.call_u32("_hash_purge", &[small, 0]);
        let ka = b.cstr("a");
        assert_eq!(b.call_u32("_hash_search", &[small, ka, 0, 0]), 0);
    }
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_hash_create", hash_create),
    ("_hash_search", hash_search),
    ("_hash_destroy", hash_destroy),
    ("_hash_traverse", hash_traverse),
    ("_hash_purge", hash_purge),
];
