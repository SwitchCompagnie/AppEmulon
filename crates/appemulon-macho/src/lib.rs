mod bind;

pub use bind::{parse_bind_ops, parse_rebase_ops, BindAction, DyldInfo, RebaseAction};

use std::path::Path;
use thiserror::Error;

const MH_MAGIC: u32 = 0xfeedface;
const MH_CIGAM: u32 = 0xcefaedfe;
const MH_MAGIC_64: u32 = 0xfeedfacf;
const MH_CIGAM_64: u32 = 0xcffaedfe;
const FAT_MAGIC: u32 = 0xcafebabe;

const LC_SEGMENT: u32 = 0x1;
const LC_SYMTAB: u32 = 0x2;
const LC_DYSYMTAB: u32 = 0xb;
const LC_UNIXTHREAD: u32 = 0x5;
const LC_LOAD_DYLIB: u32 = 0xc;
const LC_LOAD_WEAK_DYLIB: u32 = 0x80000018;
const LC_REEXPORT_DYLIB: u32 = 0x8000001f;
const LC_LAZY_LOAD_DYLIB: u32 = 0x20;
const LC_LOAD_UPWARD_DYLIB: u32 = 0x80000023;
const LC_ID_DYLIB: u32 = 0xd;
const LC_RPATH: u32 = 0x8000001c;
const MH_DYLIB: u32 = 0x6;
const LC_ENCRYPTION_INFO: u32 = 0x21;
const LC_ENCRYPTION_INFO_64: u32 = 0x2c;
const LC_DYLD_INFO: u32 = 0x22;
const LC_DYLD_INFO_ONLY: u32 = 0x80000022;
const LC_MAIN: u32 = 0x80000028;
const LC_SEGMENT_64: u32 = 0x19;

const CPU_TYPE_ARM: u32 = 12;
const CPU_TYPE_ARM64: u32 = 0x0100000c;
const CPU_SUBTYPE_ARM_V6: u32 = 6;
const CPU_SUBTYPE_ARM_V7: u32 = 9;
const CPU_SUBTYPE_ARM_V7S: u32 = 11;

const N_EXT: u8 = 0x01;
const N_UNDF: u8 = 0x0;
const N_SECT: u8 = 0xe;
const N_TYPE: u8 = 0x0e;

#[derive(Debug, Error)]
pub enum MachoError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("unsupported mach-o magic {0:#x}")]
    BadMagic(u32),
    #[error("truncated mach-o")]
    Truncated,
    #[error("no suitable arm slice in fat binary")]
    NoArmSlice,
    #[error("fairplay encryption active (cryptid={0}); decrypted binary required")]
    FairPlay(u32),
    #[error("missing entry point")]
    NoEntry,
    #[error("{0}")]
    Msg(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CpuKind {
    ArmV6,
    ArmV7,
    ArmV7s,
    Arm64,
    Other(u32, u32),
}

impl CpuKind {
    pub fn from_cpu(cputype: u32, cpusubtype: u32) -> Self {
        let sub = cpusubtype & 0x00ff_ffff;
        match cputype {
            CPU_TYPE_ARM => match sub {
                CPU_SUBTYPE_ARM_V6 => Self::ArmV6,
                CPU_SUBTYPE_ARM_V7 => Self::ArmV7,
                CPU_SUBTYPE_ARM_V7S => Self::ArmV7s,
                _ => Self::Other(cputype, cpusubtype),
            },
            CPU_TYPE_ARM64 => Self::Arm64,
            _ => Self::Other(cputype, cpusubtype),
        }
    }

    pub fn is_arm32(self) -> bool {
        matches!(self, Self::ArmV6 | Self::ArmV7 | Self::ArmV7s)
    }
}

#[derive(Debug, Clone)]
pub struct Segment {
    pub name: String,
    pub vmaddr: u64,
    pub vmsize: u64,
    pub fileoff: u64,
    pub filesize: u64,
    pub prot: u32,
}

#[derive(Debug, Clone)]
pub struct Section {
    pub name: String,
    pub segname: String,
    pub addr: u64,
    pub size: u64,
    pub offset: u32,
    pub flags: u32,
    pub reserved1: u32,
    pub reserved2: u32,
}

impl Section {
    pub fn section_type(&self) -> u32 {
        self.flags & 0xff
    }

    pub fn is_lazy_symbol_ptrs(&self) -> bool {
        self.section_type() == 0x7
    }

    pub fn is_non_lazy_symbol_ptrs(&self) -> bool {
        self.section_type() == 0x6
    }

    pub fn is_symbol_stubs(&self) -> bool {
        self.section_type() == 0x8
    }
}

#[derive(Debug, Clone)]
pub struct DylibRef {
    pub name: String,
    pub current_version: u32,
    pub weak: bool,
}

#[derive(Debug, Clone)]
pub struct EncryptionInfo {
    pub cryptoff: u32,
    pub cryptsize: u32,
    pub cryptid: u32,
}

#[derive(Debug, Clone)]
pub struct Symbol {
    pub name: String,
    pub n_type: u8,
    pub n_sect: u8,
    pub n_desc: u16,
    pub n_value: u64,
}

impl Symbol {
    pub fn is_undefined(&self) -> bool {
        (self.n_type & N_TYPE) == N_UNDF && self.n_value == 0
    }

    pub fn is_external(&self) -> bool {
        (self.n_type & N_EXT) != 0
    }

    pub fn is_defined_sect(&self) -> bool {
        (self.n_type & N_TYPE) == N_SECT
    }
}

#[derive(Debug, Clone)]
pub struct MachOImage {
    pub cpu: CpuKind,
    pub cputype: u32,
    pub cpusubtype: u32,
    pub filetype: u32,
    pub segments: Vec<Segment>,
    pub dylibs: Vec<DylibRef>,
    pub encryption: Option<EncryptionInfo>,
    pub entry_pc: u64,
    pub is_64: bool,
    pub slice_offset: usize,
    pub slice_data: Vec<u8>,
    pub symbols: Vec<Symbol>,
    pub dyld_info: Option<DyldInfo>,
    pub binds: Vec<BindAction>,
    pub lazy_binds: Vec<BindAction>,
    pub weak_binds: Vec<BindAction>,
    pub rebases: Vec<RebaseAction>,
    pub sections: Vec<Section>,
    pub indirect_syms: Vec<u32>,
    pub ext_relocs: Vec<ExtReloc>,
    pub rpaths: Vec<String>,
    pub install_name: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct ExtReloc {
    pub address: u32,
    pub symbol: u32,
    pub kind: u8,
    pub length: u8,
    pub pcrel: bool,
    pub external: bool,
}

impl MachOImage {
    pub fn is_prebound(&self) -> bool {
        self.slice_data.get(24..28).is_some_and(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) & 0x10 != 0)
    }

    pub fn find_section(&self, name: &str) -> Option<&Section> {
        self.sections.iter().find(|s| s.name == name)
    }

    pub fn load_file(path: &Path) -> Result<Self, MachoError> {
        let data = std::fs::read(path)?;
        Self::parse(&data)
    }

    pub fn parse(data: &[u8]) -> Result<Self, MachoError> {
        if data.len() < 8 {
            return Err(MachoError::Truncated);
        }
        let magic_le = u32::from_le_bytes(data[0..4].try_into().unwrap());
        let magic_be = u32::from_be_bytes(data[0..4].try_into().unwrap());
        match (magic_le, magic_be) {
            (_, FAT_MAGIC) | (FAT_MAGIC, _) => {
                let be = magic_be == FAT_MAGIC;
                let nfat = read_u32(data, 4, be)? as usize;
                let mut best: Option<(usize, usize, u32, u32)> = None;
                for i in 0..nfat {
                    let base = 8 + i * 20;
                    let cputype = read_u32(data, base, be)?;
                    let cpusub = read_u32(data, base + 4, be)?;
                    let offset = read_u32(data, base + 8, be)? as usize;
                    let size = read_u32(data, base + 12, be)? as usize;
                    let kind = CpuKind::from_cpu(cputype, cpusub);
                    let rank = match kind {
                        CpuKind::ArmV7 | CpuKind::ArmV7s => 3,
                        CpuKind::ArmV6 => 2,
                        CpuKind::Arm64 => 1,
                        CpuKind::Other(_, _) => 0,
                    };
                    if rank == 0 {
                        continue;
                    }
                    let better = match best {
                        None => true,
                        Some((_, _, ct, cs)) => {
                            let prev = match CpuKind::from_cpu(ct, cs) {
                                CpuKind::ArmV7 | CpuKind::ArmV7s => 3,
                                CpuKind::ArmV6 => 2,
                                CpuKind::Arm64 => 1,
                                CpuKind::Other(_, _) => 0,
                            };
                            rank > prev
                        }
                    };
                    if better {
                        best = Some((offset, size, cputype, cpusub));
                    }
                }
                let (offset, size, _, _) = best.ok_or(MachoError::NoArmSlice)?;
                if offset.checked_add(size).map(|e| e > data.len()).unwrap_or(true) {
                    return Err(MachoError::Truncated);
                }
                let mut img = Self::parse_thin(&data[offset..offset + size])?;
                img.slice_offset = offset;
                Ok(img)
            }
            (MH_MAGIC | MH_CIGAM | MH_MAGIC_64 | MH_CIGAM_64, _) => Self::parse_thin(data),
            (other, _) => Err(MachoError::BadMagic(other)),
        }
    }

    pub fn ensure_decrypted(&self) -> Result<(), MachoError> {
        if let Some(enc) = &self.encryption {
            if enc.cryptid != 0 {
                return Err(MachoError::FairPlay(enc.cryptid));
            }
        }
        Ok(())
    }

    pub fn segment_vmaddr(&self, index: usize) -> Option<u64> {
        self.segments.get(index).map(|s| s.vmaddr)
    }

    pub fn is_dylib(&self) -> bool {
        self.filetype == MH_DYLIB
    }

    pub fn vm_range(&self) -> (u64, u64) {
        let mapped = self.segments.iter().filter(|s| s.vmsize > 0 && s.name != "__PAGEZERO");
        let lo = mapped.clone().map(|s| s.vmaddr).min().unwrap_or(0);
        let hi = mapped.map(|s| s.vmaddr + s.vmsize).max().unwrap_or(0);
        (lo, hi)
    }

    pub fn slide(&mut self, delta: u64) {
        for s in &mut self.segments {
            if s.name != "__PAGEZERO" {
                s.vmaddr = s.vmaddr.wrapping_add(delta);
            }
        }
        for s in &mut self.sections {
            s.addr = s.addr.wrapping_add(delta);
        }
        for s in &mut self.symbols {
            if s.is_defined_sect() {
                s.n_value = s.n_value.wrapping_add(delta);
            }
        }
        if self.entry_pc != 0 {
            self.entry_pc = self.entry_pc.wrapping_add(delta);
        }
    }

    fn parse_thin(data: &[u8]) -> Result<Self, MachoError> {
        if data.len() < 28 {
            return Err(MachoError::Truncated);
        }
        let magic = u32::from_le_bytes(data[0..4].try_into().unwrap());
        let (le, is_64, hdr) = match magic {
            MH_MAGIC => (true, false, 28usize),
            MH_CIGAM => (false, false, 28usize),
            MH_MAGIC_64 => (true, true, 32usize),
            MH_CIGAM_64 => (false, true, 32usize),
            other => return Err(MachoError::BadMagic(other)),
        };
        let cputype = read_u32(data, 4, !le)?;
        let cpusubtype = read_u32(data, 8, !le)?;
        let filetype = read_u32(data, 12, !le)?;
        let ncmds = read_u32(data, 16, !le)? as usize;
        let sizeofcmds = read_u32(data, 20, !le)? as usize;
        if hdr.checked_add(sizeofcmds).map(|e| e > data.len()).unwrap_or(true) {
            return Err(MachoError::Truncated);
        }

        let mut segments = Vec::new();
        let mut sections = Vec::new();
        let mut dylibs = Vec::new();
        let mut encryption = None;
        let mut entry_pc = None;
        let mut symtab: Option<(u32, u32, u32, u32)> = None;
        let mut dyld_info = None;
        let mut ext_rel: Option<(u32, u32)> = None;
        let mut indirect_syms = Vec::new();
        let mut dysym_indirect: Option<(u32, u32)> = None;
        let mut rpaths = Vec::new();
        let mut install_name = None;
        let mut off = hdr;

        for _ in 0..ncmds {
            if off + 8 > data.len() {
                return Err(MachoError::Truncated);
            }
            let cmd = read_u32(data, off, !le)?;
            let cmdsize = read_u32(data, off + 4, !le)? as usize;
            if cmdsize < 8 || off + cmdsize > data.len() {
                return Err(MachoError::Truncated);
            }

            match cmd {
                LC_SEGMENT if !is_64 => {
                    let name = read_cname(data, off + 8, 16);
                    let vmaddr = read_u32(data, off + 24, !le)? as u64;
                    let vmsize = read_u32(data, off + 28, !le)? as u64;
                    let fileoff = read_u32(data, off + 32, !le)? as u64;
                    let filesize = read_u32(data, off + 36, !le)? as u64;
                    let prot = read_u32(data, off + 44, !le)?;
                    let nsects = read_u32(data, off + 48, !le)? as usize;
                    segments.push(Segment {
                        name,
                        vmaddr,
                        vmsize,
                        fileoff,
                        filesize,
                        prot,
                    });
                    let mut so = off + 56;
                    for _ in 0..nsects {
                        if so + 68 > data.len() {
                            break;
                        }
                        let sectname = read_cname(data, so, 16);
                        let segname = read_cname(data, so + 16, 16);
                        let addr = read_u32(data, so + 32, !le)? as u64;
                        let size = read_u32(data, so + 36, !le)? as u64;
                        let offset = read_u32(data, so + 40, !le)?;
                        let flags = read_u32(data, so + 56, !le)?;
                        let reserved1 = read_u32(data, so + 60, !le)?;
                        let reserved2 = read_u32(data, so + 64, !le)?;
                        sections.push(Section {
                            name: sectname,
                            segname,
                            addr,
                            size,
                            offset,
                            flags,
                            reserved1,
                            reserved2,
                        });
                        so += 68;
                    }
                }
                LC_SEGMENT_64 if is_64 => {
                    let name = read_cname(data, off + 8, 16);
                    let vmaddr = read_u64(data, off + 24, !le)?;
                    let vmsize = read_u64(data, off + 32, !le)?;
                    let fileoff = read_u64(data, off + 40, !le)?;
                    let filesize = read_u64(data, off + 48, !le)?;
                    let prot = read_u32(data, off + 60, !le)?;
                    let nsects = read_u32(data, off + 64, !le)? as usize;
                    segments.push(Segment {
                        name,
                        vmaddr,
                        vmsize,
                        fileoff,
                        filesize,
                        prot,
                    });
                    let mut so = off + 72;
                    for _ in 0..nsects {
                        if so + 80 > data.len() {
                            break;
                        }
                        let sectname = read_cname(data, so, 16);
                        let segname = read_cname(data, so + 16, 16);
                        let addr = read_u64(data, so + 32, !le)?;
                        let size = read_u64(data, so + 40, !le)?;
                        let offset = read_u32(data, so + 48, !le)?;
                        let flags = read_u32(data, so + 64, !le)?;
                        let reserved1 = read_u32(data, so + 68, !le)?;
                        let reserved2 = read_u32(data, so + 72, !le)?;
                        sections.push(Section {
                            name: sectname,
                            segname,
                            addr,
                            size,
                            offset,
                            flags,
                            reserved1,
                            reserved2,
                        });
                        so += 80;
                    }
                }
                LC_LOAD_DYLIB | LC_LOAD_WEAK_DYLIB | LC_REEXPORT_DYLIB | LC_LAZY_LOAD_DYLIB | LC_LOAD_UPWARD_DYLIB => {
                    let stroff = read_u32(data, off + 8, !le)? as usize;
                    if stroff < cmdsize {
                        let name = read_cstring(data, off + stroff, off + cmdsize);
                        let current_version = read_u32(data, off + 16, !le)?;
                        dylibs.push(DylibRef { name, current_version, weak: cmd == LC_LOAD_WEAK_DYLIB });
                    }
                }
                LC_ID_DYLIB => {
                    let stroff = read_u32(data, off + 8, !le)? as usize;
                    if stroff < cmdsize {
                        install_name = Some(read_cstring(data, off + stroff, off + cmdsize));
                    }
                }
                LC_RPATH => {
                    let stroff = read_u32(data, off + 8, !le)? as usize;
                    if stroff < cmdsize {
                        rpaths.push(read_cstring(data, off + stroff, off + cmdsize));
                    }
                }
                LC_ENCRYPTION_INFO | LC_ENCRYPTION_INFO_64 => {
                    encryption = Some(EncryptionInfo {
                        cryptoff: read_u32(data, off + 8, !le)?,
                        cryptsize: read_u32(data, off + 12, !le)?,
                        cryptid: read_u32(data, off + 16, !le)?,
                    });
                }
                LC_UNIXTHREAD => {
                    let flavor = read_u32(data, off + 8, !le)?;
                    let count = read_u32(data, off + 12, !le)?;
                    if !is_64 && (flavor == 1 || flavor == 6) && count >= 17 {
                        let pc = read_u32(data, off + 16 + 15 * 4, !le)? as u64;
                        entry_pc = Some(pc);
                    }
                    if is_64 && count >= 34 {
                        let pc = read_u64(data, off + 16 + 32 * 8, !le)?;
                        entry_pc = Some(pc);
                    }
                }
                LC_MAIN => {
                    let entryoff = read_u64(data, off + 8, !le)?;
                    let text = segments.iter().find(|s| s.name == "__TEXT");
                    if let Some(seg) = text {
                        entry_pc = Some(seg.vmaddr + entryoff);
                    } else {
                        entry_pc = Some(entryoff);
                    }
                }
                LC_SYMTAB => {
                    symtab = Some((
                        read_u32(data, off + 8, !le)?,
                        read_u32(data, off + 12, !le)?,
                        read_u32(data, off + 16, !le)?,
                        read_u32(data, off + 20, !le)?,
                    ));
                }
                LC_DYSYMTAB => {
                    let indirectsymoff = read_u32(data, off + 8 + 12 * 4, !le)?;
                    let nindirectsyms = read_u32(data, off + 8 + 13 * 4, !le)?;
                    dysym_indirect = Some((indirectsymoff, nindirectsyms));
                    ext_rel = Some((read_u32(data, off + 64, !le)?, read_u32(data, off + 68, !le)?));
                }
                LC_DYLD_INFO | LC_DYLD_INFO_ONLY => {
                    dyld_info = Some(DyldInfo {
                        rebase_off: read_u32(data, off + 8, !le)?,
                        rebase_size: read_u32(data, off + 12, !le)?,
                        bind_off: read_u32(data, off + 16, !le)?,
                        bind_size: read_u32(data, off + 20, !le)?,
                        weak_bind_off: read_u32(data, off + 24, !le)?,
                        weak_bind_size: read_u32(data, off + 28, !le)?,
                        lazy_bind_off: read_u32(data, off + 32, !le)?,
                        lazy_bind_size: read_u32(data, off + 36, !le)?,
                        export_off: read_u32(data, off + 40, !le)?,
                        export_size: read_u32(data, off + 44, !le)?,
                    });
                }
                _ => {}
            }
            off += cmdsize;
        }

        let mut ext_relocs = Vec::new();
        if let Some((reloff, nrel)) = ext_rel {
            for i in 0..nrel as usize {
                let o = reloff as usize + i * 8;
                if o + 8 > data.len() {
                    break;
                }
                let address = read_u32(data, o, !le)?;
                let info = read_u32(data, o + 4, !le)?;
                ext_relocs.push(ExtReloc {
                    address,
                    symbol: info & 0x00ff_ffff,
                    pcrel: (info >> 24) & 1 != 0,
                    length: ((info >> 25) & 3) as u8,
                    external: (info >> 27) & 1 != 0,
                    kind: (info >> 28) as u8,
                });
            }
        }
        if let Some((indirectsymoff, nindirectsyms)) = dysym_indirect {
            let start = indirectsymoff as usize;
            for i in 0..(nindirectsyms as usize) {
                let o = start + i * 4;
                if o + 4 > data.len() {
                    break;
                }
                indirect_syms.push(read_u32(data, o, !le)?);
            }
        }

        let mut symbols = Vec::new();
        if let Some((symoff, nsyms, stroff, strsize)) = symtab {
            let sym_size = if is_64 { 16usize } else { 12usize };
            let str_end = (stroff as usize).saturating_add(strsize as usize);
            for i in 0..(nsyms as usize) {
                let so = (symoff as usize).saturating_add(i * sym_size);
                if so + sym_size > data.len() {
                    break;
                }
                let n_strx = read_u32(data, so, !le)? as usize;
                let n_type = data[so + 4];
                let n_sect = data[so + 5];
                let n_desc = read_u16(data, so + 6, !le)?;
                let n_value = if is_64 {
                    read_u64(data, so + 8, !le)?
                } else {
                    read_u32(data, so + 8, !le)? as u64
                };
                let name = if stroff as usize + n_strx < str_end.min(data.len()) {
                    read_cstring(data, stroff as usize + n_strx, str_end.min(data.len()))
                } else {
                    String::new()
                };
                symbols.push(Symbol {
                    name,
                    n_type,
                    n_sect,
                    n_desc,
                    n_value,
                });
            }
        }

        let ptr_size = if is_64 { 8u64 } else { 4u64 };
        let mut binds = Vec::new();
        let mut lazy_binds = Vec::new();
        let mut weak_binds = Vec::new();
        let mut rebases = Vec::new();
        if let Some(info) = &dyld_info {
            if info.rebase_size > 0 {
                let start = info.rebase_off as usize;
                let end = start
                    .saturating_add(info.rebase_size as usize)
                    .min(data.len());
                if start < end {
                    rebases = parse_rebase_ops(&data[start..end], ptr_size)?;
                }
            }
            if info.bind_size > 0 {
                let start = info.bind_off as usize;
                let end = start.saturating_add(info.bind_size as usize).min(data.len());
                if start < end {
                    binds = parse_bind_ops(&data[start..end], ptr_size, false)?;
                }
            }
            if info.lazy_bind_size > 0 {
                let start = info.lazy_bind_off as usize;
                let end = start
                    .saturating_add(info.lazy_bind_size as usize)
                    .min(data.len());
                if start < end {
                    lazy_binds = parse_bind_ops(&data[start..end], ptr_size, true)?;
                }
            }
            if info.weak_bind_size > 0 {
                let start = info.weak_bind_off as usize;
                let end = start
                    .saturating_add(info.weak_bind_size as usize)
                    .min(data.len());
                if start < end {
                    weak_binds = parse_bind_ops(&data[start..end], ptr_size, false)?;
                }
            }
        }

        let cpu = CpuKind::from_cpu(cputype, cpusubtype);
        Ok(Self {
            cpu,
            cputype,
            cpusubtype,
            filetype,
            segments,
            dylibs,
            encryption,
            entry_pc: match entry_pc {
                Some(pc) => pc,
                None if filetype == MH_DYLIB => 0,
                None => return Err(MachoError::NoEntry),
            },
            is_64,
            slice_offset: 0,
            slice_data: data.to_vec(),
            symbols,
            dyld_info,
            binds,
            lazy_binds,
            weak_binds,
            rebases,
            sections,
            indirect_syms,
            ext_relocs,
            rpaths,
            install_name,
        })
    }
}

fn read_u16(data: &[u8], off: usize, be: bool) -> Result<u16, MachoError> {
    let bytes: [u8; 2] = data
        .get(off..off + 2)
        .ok_or(MachoError::Truncated)?
        .try_into()
        .map_err(|_| MachoError::Truncated)?;
    Ok(if be {
        u16::from_be_bytes(bytes)
    } else {
        u16::from_le_bytes(bytes)
    })
}

fn read_u32(data: &[u8], off: usize, be: bool) -> Result<u32, MachoError> {
    let bytes: [u8; 4] = data
        .get(off..off + 4)
        .ok_or(MachoError::Truncated)?
        .try_into()
        .map_err(|_| MachoError::Truncated)?;
    Ok(if be {
        u32::from_be_bytes(bytes)
    } else {
        u32::from_le_bytes(bytes)
    })
}

fn read_u64(data: &[u8], off: usize, be: bool) -> Result<u64, MachoError> {
    let bytes: [u8; 8] = data
        .get(off..off + 8)
        .ok_or(MachoError::Truncated)?
        .try_into()
        .map_err(|_| MachoError::Truncated)?;
    Ok(if be {
        u64::from_be_bytes(bytes)
    } else {
        u64::from_le_bytes(bytes)
    })
}

fn read_cname(data: &[u8], off: usize, len: usize) -> String {
    let end = (off + len).min(data.len());
    let slice = &data[off..end];
    let nul = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..nul]).into_owned()
}

fn read_cstring(data: &[u8], off: usize, end: usize) -> String {
    let slice = &data[off..end.min(data.len())];
    let nul = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..nul]).into_owned()
}
