use appemulon_cpu::{Cpu, RunExit};
use std::time::Instant;

fn load(cpu: &mut Cpu, base: u32, prog: &[u32]) {
    for (i, w) in prog.iter().enumerate() {
        cpu.mem_mut().write_u32(base + i as u32 * 4, *w);
    }
}

fn bench(cpu: &mut Cpu, name: &str, base: u32, prog: &[u32], iters: u32, setup: &dyn Fn(&mut Cpu)) {
    load(cpu, base, prog);
    cpu.set_reg(0, iters);
    setup(cpu);
    cpu.set_pc_with_thumb(base);
    let t = Instant::now();
    let r = cpu.run();
    let dt = t.elapsed().as_secs_f64();
    assert!(matches!(r, RunExit::Svc(1)), "{name}: {r:?}");
    println!("{name:<28} {:>8.1} M iterations/s", iters as f64 / dt / 1e6);
}

fn main() {
    let mut cpu = Cpu::new().expect("cpu");
    bench(
        &mut cpu,
        "integer add loop",
        0x10000,
        &[0xe3a01000, 0xe2811001, 0xe1510000, 0x1afffffc, 0xef000001],
        100_000_000,
        &|_| {},
    );
    bench(
        &mut cpu,
        "vfp vadd/vmul loop",
        0x11000,
        &[0xe3a01000, 0xee300a00, 0xee211a20, 0xe2811001, 0xe1510000, 0x1afffffa, 0xef000001],
        20_000_000,
        &|_| {},
    );
    bench(
        &mut cpu,
        "load stride 4KB over 16MB",
        0x12000,
        &[0xe3a01000, 0xe7923001, 0xe2811a01, 0xe3c1160f, 0xe2500001, 0x1afffffa, 0xef000001],
        20_000_000,
        &|c| c.set_reg(2, 0x1000_0000),
    );
    bench(
        &mut cpu,
        "ldrex/strex increment",
        0x13000,
        &[0xe1923f9f, 0xe2833001, 0xe182cf93, 0xe35c0000, 0x1afffffa, 0xe2500001, 0x1afffff8, 0xef000001],
        20_000_000,
        &|c| c.set_reg(2, 0x1000_0000),
    );
    bench(
        &mut cpu,
        "load same address",
        0x14000,
        &[0xe5923000, 0xe2500001, 0x1afffffc, 0xef000001],
        50_000_000,
        &|c| c.set_reg(2, 0x1000_0000),
    );
    bench(
        &mut cpu,
        "vfp vmov only",
        0x15000,
        &[0xee000a10, 0xe2500001, 0x1afffffc, 0xef000001],
        20_000_000,
        &|_| {},
    );
    bench(
        &mut cpu,
        "vfp vadd only",
        0x16000,
        &[0xee300a00, 0xe2500001, 0x1afffffc, 0xef000001],
        20_000_000,
        &|_| {},
    );
    bench(
        &mut cpu,
        "vfp vadd inexact",
        0x17000,
        &[0xeeb70a00, 0xeeb01a08, 0xee802a01, 0xee300a02, 0xe2500001, 0x1afffffc, 0xef000001],
        20_000_000,
        &|_| {},
    );
    bench(
        &mut cpu,
        "vfp vmul+vadd inexact",
        0x18000,
        &[0xeeb70a00, 0xeeb01a08, 0xee802a01, 0xee201a02, 0xee300a02, 0xe2500001, 0x1afffffb, 0xef000001],
        20_000_000,
        &|_| {},
    );
    bench(&mut cpu, "store same address", 0x19000, &[0xe5823000, 0xe2500001, 0x1afffffc, 0xef000001], 50_000_000, &|c| c.set_reg(2, 0x1000_0000));
    bench(&mut cpu, "vstr d16 same address", 0x1a000, &[0xedc20b00, 0xe2500001, 0x1afffffc, 0xef000001], 50_000_000, &|c| c.set_reg(2, 0x1000_0000));
    bench(&mut cpu, "vldr d16 same address", 0x1b000, &[0xedd20b00, 0xe2500001, 0x1afffffc, 0xef000001], 50_000_000, &|c| c.set_reg(2, 0x1000_0000));
    bench(&mut cpu, "sdiv loop", 0x1c000, &[0xe3a01064, 0xe3a02003, 0xe713f211, 0xe2500001, 0x1afffffc, 0xef000001], 20_000_000, &|_| {});
    load(&mut cpu, 0x20000, &[0xef000002, 0xe12fff1e]);
    let n = 200_000;
    let t = Instant::now();
    for _ in 0..n {
        cpu.set_pc_with_thumb(0x20000);
        match cpu.run() {
            RunExit::Svc(_) => {}
            other => panic!("{other:?}"),
        }
    }
    let dt = t.elapsed().as_secs_f64();
    println!("{:<28} {:>8.2} us each", "emu_start round trip", dt * 1e6 / n as f64);
}
