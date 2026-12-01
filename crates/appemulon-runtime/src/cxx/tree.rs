use crate::Machine;
use appemulon_cpu::GuestPtr;

const RED: u32 = 0;
const BLACK: u32 = 1;

pub const INCREMENT: [u32; 19] = [
    0xE590300C, 0xE3530000, 0x0A000005, 0xE1A00003, 0xE5903008, 0xE3530000, 0x11A00003, 0x1AFFFFFB, 0xE12FFF1E, 0xE5902004, 0xE592300C, 0xE1500003, 0x01A00002, 0x05922004, 0x0AFFFFFA, 0xE590300C, 0xE1530002, 0x11A00002, 0xE12FFF1E,
];

pub const DECREMENT: [u32; 25] = [
    0xE5903000, 0xE3530000, 0x1A000004, 0xE5903004, 0xE5933004, 0xE1530000, 0x0590000C, 0x012FFF1E, 0xE5903008, 0xE3530000, 0x0A000005, 0xE1A00003, 0xE590300C, 0xE3530000, 0x11A00003, 0x1AFFFFFB, 0xE12FFF1E, 0xE5902004,
    0xE5923008, 0xE1500003, 0x01A00002, 0x05922004, 0x0AFFFFFA, 0xE1A00002, 0xE12FFF1E,
];

pub const GUEST_CODE: &[(&str, &[u32], bool)] = &[
    ("__ZSt18_Rb_tree_incrementPSt18_Rb_tree_node_base", &INCREMENT, false),
    ("__ZSt18_Rb_tree_incrementPKSt18_Rb_tree_node_base", &INCREMENT, false),
    ("__ZSt18_Rb_tree_decrementPSt18_Rb_tree_node_base", &DECREMENT, false),
    ("__ZSt18_Rb_tree_decrementPKSt18_Rb_tree_node_base", &DECREMENT, false),
];

fn color(m: &Machine, n: GuestPtr) -> u32 {
    m.mem().read_u32(n)
}
fn parent(m: &Machine, n: GuestPtr) -> GuestPtr {
    m.mem().read_u32(n + 4)
}
fn left(m: &Machine, n: GuestPtr) -> GuestPtr {
    m.mem().read_u32(n + 8)
}
fn right(m: &Machine, n: GuestPtr) -> GuestPtr {
    m.mem().read_u32(n + 12)
}
fn set_color(m: &mut Machine, n: GuestPtr, c: u32) {
    m.mem_mut().write_u32(n, c);
}
fn set_parent(m: &mut Machine, n: GuestPtr, v: GuestPtr) {
    m.mem_mut().write_u32(n + 4, v);
}
fn set_left(m: &mut Machine, n: GuestPtr, v: GuestPtr) {
    m.mem_mut().write_u32(n + 8, v);
}
fn set_right(m: &mut Machine, n: GuestPtr, v: GuestPtr) {
    m.mem_mut().write_u32(n + 12, v);
}

fn increment_node(m: &Machine, mut x: GuestPtr) -> GuestPtr {
    if right(m, x) != 0 {
        x = right(m, x);
        while left(m, x) != 0 {
            x = left(m, x);
        }
    } else {
        let mut y = parent(m, x);
        while x == right(m, y) {
            x = y;
            y = parent(m, y);
        }
        if right(m, x) != y {
            x = y;
        }
    }
    x
}

fn decrement_node(m: &Machine, mut x: GuestPtr) -> GuestPtr {
    if color(m, x) == RED && parent(m, parent(m, x)) == x {
        x = right(m, x);
    } else if left(m, x) != 0 {
        let mut y = left(m, x);
        while right(m, y) != 0 {
            y = right(m, y);
        }
        x = y;
    } else {
        let mut y = parent(m, x);
        while x == left(m, y) {
            x = y;
            y = parent(m, y);
        }
        x = y;
    }
    x
}

pub fn increment(m: &mut Machine) {
    let (x,): (GuestPtr,) = m.args();
    let r = increment_node(m, x);
    m.ret_u32(r);
}

pub fn decrement(m: &mut Machine) {
    let (x,): (GuestPtr,) = m.args();
    let r = decrement_node(m, x);
    m.ret_u32(r);
}

fn rotate_left(m: &mut Machine, x: GuestPtr, header: GuestPtr) {
    let y = right(m, x);
    let yl = left(m, y);
    set_right(m, x, yl);
    if yl != 0 {
        set_parent(m, yl, x);
    }
    let xp = parent(m, x);
    set_parent(m, y, xp);
    if x == parent(m, header) {
        set_parent(m, header, y);
    } else if x == left(m, xp) {
        set_left(m, xp, y);
    } else {
        set_right(m, xp, y);
    }
    set_left(m, y, x);
    set_parent(m, x, y);
}

fn rotate_right(m: &mut Machine, x: GuestPtr, header: GuestPtr) {
    let y = left(m, x);
    let yr = right(m, y);
    set_left(m, x, yr);
    if yr != 0 {
        set_parent(m, yr, x);
    }
    let xp = parent(m, x);
    set_parent(m, y, xp);
    if x == parent(m, header) {
        set_parent(m, header, y);
    } else if x == right(m, xp) {
        set_right(m, xp, y);
    } else {
        set_left(m, xp, y);
    }
    set_right(m, y, x);
    set_parent(m, x, y);
}

pub fn insert_and_rebalance(m: &mut Machine) {
    let (insert_left, x, p, header): (bool, GuestPtr, GuestPtr, GuestPtr) = m.args();
    set_parent(m, x, p);
    set_left(m, x, 0);
    set_right(m, x, 0);
    set_color(m, x, RED);
    if insert_left {
        set_left(m, p, x);
        if p == header {
            set_parent(m, header, x);
            set_right(m, header, x);
        } else if p == left(m, header) {
            set_left(m, header, x);
        }
    } else {
        set_right(m, p, x);
        if p == right(m, header) {
            set_right(m, header, x);
        }
    }
    let mut x = x;
    while x != parent(m, header) && color(m, parent(m, x)) == RED {
        let xp = parent(m, x);
        let xpp = parent(m, xp);
        if xp == left(m, xpp) {
            let y = right(m, xpp);
            if y != 0 && color(m, y) == RED {
                set_color(m, xp, BLACK);
                set_color(m, y, BLACK);
                set_color(m, xpp, RED);
                x = xpp;
            } else {
                if x == right(m, xp) {
                    x = xp;
                    rotate_left(m, x, header);
                }
                let xp = parent(m, x);
                let xpp = parent(m, xp);
                set_color(m, xp, BLACK);
                set_color(m, xpp, RED);
                rotate_right(m, xpp, header);
            }
        } else {
            let y = left(m, xpp);
            if y != 0 && color(m, y) == RED {
                set_color(m, xp, BLACK);
                set_color(m, y, BLACK);
                set_color(m, xpp, RED);
                x = xpp;
            } else {
                if x == left(m, xp) {
                    x = xp;
                    rotate_right(m, x, header);
                }
                let xp = parent(m, x);
                let xpp = parent(m, xp);
                set_color(m, xp, BLACK);
                set_color(m, xpp, RED);
                rotate_left(m, xpp, header);
            }
        }
    }
    let root = parent(m, header);
    set_color(m, root, BLACK);
}

pub fn rebalance_for_erase(m: &mut Machine) {
    let (z, header): (GuestPtr, GuestPtr) = m.args();
    let mut y = z;
    let mut x;
    let mut x_parent;
    if left(m, y) == 0 {
        x = right(m, y);
    } else if right(m, y) == 0 {
        x = left(m, y);
    } else {
        y = right(m, y);
        while left(m, y) != 0 {
            y = left(m, y);
        }
        x = right(m, y);
    }
    if y != z {
        let zl = left(m, z);
        set_parent(m, zl, y);
        set_left(m, y, zl);
        if y != right(m, z) {
            x_parent = parent(m, y);
            if x != 0 {
                set_parent(m, x, parent(m, y));
            }
            let yp = parent(m, y);
            set_left(m, yp, x);
            let zr = right(m, z);
            set_right(m, y, zr);
            set_parent(m, zr, y);
        } else {
            x_parent = y;
        }
        let zp = parent(m, z);
        if parent(m, header) == z {
            set_parent(m, header, y);
        } else if left(m, zp) == z {
            set_left(m, zp, y);
        } else {
            set_right(m, zp, y);
        }
        set_parent(m, y, zp);
        let yc = color(m, y);
        let zc = color(m, z);
        set_color(m, y, zc);
        set_color(m, z, yc);
        y = z;
    } else {
        x_parent = parent(m, y);
        if x != 0 {
            set_parent(m, x, parent(m, y));
        }
        let zp = parent(m, z);
        if parent(m, header) == z {
            set_parent(m, header, x);
        } else if left(m, zp) == z {
            set_left(m, zp, x);
        } else {
            set_right(m, zp, x);
        }
        if left(m, header) == z {
            if right(m, z) == 0 {
                set_left(m, header, parent(m, z));
            } else {
                let mut mn = x;
                while left(m, mn) != 0 {
                    mn = left(m, mn);
                }
                set_left(m, header, mn);
            }
        }
        if right(m, header) == z {
            if left(m, z) == 0 {
                set_right(m, header, parent(m, z));
            } else {
                let mut mx = x;
                while right(m, mx) != 0 {
                    mx = right(m, mx);
                }
                set_right(m, header, mx);
            }
        }
    }
    if color(m, y) != RED {
        while x != parent(m, header) && (x == 0 || color(m, x) == BLACK) {
            if x == left(m, x_parent) {
                let mut w = right(m, x_parent);
                if color(m, w) == RED {
                    set_color(m, w, BLACK);
                    set_color(m, x_parent, RED);
                    rotate_left(m, x_parent, header);
                    w = right(m, x_parent);
                }
                let wl = left(m, w);
                let wr = right(m, w);
                if (wl == 0 || color(m, wl) == BLACK) && (wr == 0 || color(m, wr) == BLACK) {
                    set_color(m, w, RED);
                    x = x_parent;
                    x_parent = parent(m, x_parent);
                } else {
                    if wr == 0 || color(m, wr) == BLACK {
                        set_color(m, wl, BLACK);
                        set_color(m, w, RED);
                        rotate_right(m, w, header);
                        w = right(m, x_parent);
                    }
                    let c = color(m, x_parent);
                    set_color(m, w, c);
                    set_color(m, x_parent, BLACK);
                    let wr = right(m, w);
                    if wr != 0 {
                        set_color(m, wr, BLACK);
                    }
                    rotate_left(m, x_parent, header);
                    break;
                }
            } else {
                let mut w = left(m, x_parent);
                if color(m, w) == RED {
                    set_color(m, w, BLACK);
                    set_color(m, x_parent, RED);
                    rotate_right(m, x_parent, header);
                    w = left(m, x_parent);
                }
                let wl = left(m, w);
                let wr = right(m, w);
                if (wr == 0 || color(m, wr) == BLACK) && (wl == 0 || color(m, wl) == BLACK) {
                    set_color(m, w, RED);
                    x = x_parent;
                    x_parent = parent(m, x_parent);
                } else {
                    if wl == 0 || color(m, wl) == BLACK {
                        set_color(m, wr, BLACK);
                        set_color(m, w, RED);
                        rotate_left(m, w, header);
                        w = left(m, x_parent);
                    }
                    let c = color(m, x_parent);
                    set_color(m, w, c);
                    set_color(m, x_parent, BLACK);
                    let wl = left(m, w);
                    if wl != 0 {
                        set_color(m, wl, BLACK);
                    }
                    rotate_right(m, x_parent, header);
                    break;
                }
            }
        }
        if x != 0 {
            set_color(m, x, BLACK);
        }
    }
    m.ret_u32(y);
}
