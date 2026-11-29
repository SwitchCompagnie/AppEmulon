use crate::MachoError;

const BIND_OPCODE_MASK: u8 = 0xf0;
const BIND_IMMEDIATE_MASK: u8 = 0x0f;
const BIND_OPCODE_DONE: u8 = 0x00;
const BIND_OPCODE_SET_DYLIB_ORDINAL_IMM: u8 = 0x10;
const BIND_OPCODE_SET_DYLIB_ORDINAL_ULEB: u8 = 0x20;
const BIND_OPCODE_SET_DYLIB_SPECIAL_IMM: u8 = 0x30;
const BIND_OPCODE_SET_SYMBOL_TRAILING_FLAGS_IMM: u8 = 0x40;
const BIND_OPCODE_SET_TYPE_IMM: u8 = 0x50;
const BIND_OPCODE_SET_ADDEND_SLEB: u8 = 0x60;
const BIND_OPCODE_SET_SEGMENT_AND_OFFSET_ULEB: u8 = 0x70;
const BIND_OPCODE_ADD_ADDR_ULEB: u8 = 0x80;
const BIND_OPCODE_DO_BIND: u8 = 0x90;
const BIND_OPCODE_DO_BIND_ADD_ADDR_ULEB: u8 = 0xa0;
const BIND_OPCODE_DO_BIND_ADD_ADDR_IMM_SCALED: u8 = 0xb0;
const BIND_OPCODE_DO_BIND_ULEB_TIMES_SKIPPING_ULEB: u8 = 0xc0;

#[derive(Debug, Clone)]
pub struct BindAction {
    pub segment_index: u8,
    pub segment_offset: u64,
    pub symbol: String,
    pub addend: i64,
    pub dylib_ordinal: i32,
    pub bind_type: u8,
    pub weak_import: bool,
}

#[derive(Debug, Clone, Default)]
pub struct DyldInfo {
    pub rebase_off: u32,
    pub rebase_size: u32,
    pub bind_off: u32,
    pub bind_size: u32,
    pub weak_bind_off: u32,
    pub weak_bind_size: u32,
    pub lazy_bind_off: u32,
    pub lazy_bind_size: u32,
    pub export_off: u32,
    pub export_size: u32,
}

#[derive(Debug, Clone)]
pub struct RebaseAction {
    pub segment_index: u8,
    pub segment_offset: u64,
    pub rebase_type: u8,
}

const REBASE_OPCODE_MASK: u8 = 0xf0;
const REBASE_IMMEDIATE_MASK: u8 = 0x0f;
const REBASE_OPCODE_DONE: u8 = 0x00;
const REBASE_OPCODE_SET_TYPE_IMM: u8 = 0x10;
const REBASE_OPCODE_SET_SEGMENT_AND_OFFSET_ULEB: u8 = 0x20;
const REBASE_OPCODE_ADD_ADDR_ULEB: u8 = 0x30;
const REBASE_OPCODE_ADD_ADDR_IMM_SCALED: u8 = 0x40;
const REBASE_OPCODE_DO_REBASE_IMM_TIMES: u8 = 0x50;
const REBASE_OPCODE_DO_REBASE_ULEB_TIMES: u8 = 0x60;
const REBASE_OPCODE_DO_REBASE_ADD_ADDR_ULEB: u8 = 0x70;
const REBASE_OPCODE_DO_REBASE_ULEB_TIMES_SKIPPING_ULEB: u8 = 0x80;

pub fn parse_rebase_ops(data: &[u8], ptr_size: u64) -> Result<Vec<RebaseAction>, MachoError> {
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut segment_index: u8 = 0;
    let mut segment_offset: u64 = 0;
    let mut rebase_type: u8 = 1;

    while i < data.len() {
        let byte = data[i];
        i += 1;
        let opcode = byte & REBASE_OPCODE_MASK;
        let imm = byte & REBASE_IMMEDIATE_MASK;
        match opcode {
            REBASE_OPCODE_DONE => break,
            REBASE_OPCODE_SET_TYPE_IMM => {
                rebase_type = imm;
            }
            REBASE_OPCODE_SET_SEGMENT_AND_OFFSET_ULEB => {
                segment_index = imm;
                let (v, n) = read_uleb128(data, i)?;
                i = n;
                segment_offset = v;
            }
            REBASE_OPCODE_ADD_ADDR_ULEB => {
                let (v, n) = read_uleb128(data, i)?;
                i = n;
                segment_offset = segment_offset.wrapping_add(v);
            }
            REBASE_OPCODE_ADD_ADDR_IMM_SCALED => {
                segment_offset = segment_offset.wrapping_add((imm as u64) * ptr_size);
            }
            REBASE_OPCODE_DO_REBASE_IMM_TIMES => {
                for _ in 0..imm {
                    out.push(RebaseAction {
                        segment_index,
                        segment_offset,
                        rebase_type,
                    });
                    segment_offset = segment_offset.wrapping_add(ptr_size);
                }
            }
            REBASE_OPCODE_DO_REBASE_ULEB_TIMES => {
                let (count, n) = read_uleb128(data, i)?;
                i = n;
                for _ in 0..count {
                    out.push(RebaseAction {
                        segment_index,
                        segment_offset,
                        rebase_type,
                    });
                    segment_offset = segment_offset.wrapping_add(ptr_size);
                }
            }
            REBASE_OPCODE_DO_REBASE_ADD_ADDR_ULEB => {
                out.push(RebaseAction {
                    segment_index,
                    segment_offset,
                    rebase_type,
                });
                let (v, n) = read_uleb128(data, i)?;
                i = n;
                segment_offset = segment_offset.wrapping_add(ptr_size).wrapping_add(v);
            }
            REBASE_OPCODE_DO_REBASE_ULEB_TIMES_SKIPPING_ULEB => {
                let (count, n1) = read_uleb128(data, i)?;
                i = n1;
                let (skip, n2) = read_uleb128(data, i)?;
                i = n2;
                for _ in 0..count {
                    out.push(RebaseAction {
                        segment_index,
                        segment_offset,
                        rebase_type,
                    });
                    segment_offset = segment_offset.wrapping_add(ptr_size).wrapping_add(skip);
                }
            }
            _ => {
                return Err(MachoError::Msg(format!(
                    "unknown rebase opcode {opcode:#x} at {i}"
                )));
            }
        }
    }
    Ok(out)
}

pub fn parse_bind_ops(
    data: &[u8],
    ptr_size: u64,
    lazy: bool,
) -> Result<Vec<BindAction>, MachoError> {
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut segment_index: u8 = 0;
    let mut segment_offset: u64 = 0;
    let mut symbol = String::new();
    let mut addend: i64 = 0;
    let mut dylib_ordinal: i32 = 0;
    let mut bind_type: u8 = 1;
    let mut weak_import = false;

    while i < data.len() {
        let byte = data[i];
        i += 1;
        let opcode = byte & BIND_OPCODE_MASK;
        let imm = byte & BIND_IMMEDIATE_MASK;
        match opcode {
            BIND_OPCODE_DONE if lazy => {}
            BIND_OPCODE_DONE => break,
            BIND_OPCODE_SET_DYLIB_ORDINAL_IMM => {
                dylib_ordinal = imm as i32;
            }
            BIND_OPCODE_SET_DYLIB_ORDINAL_ULEB => {
                let (v, n) = read_uleb128(data, i)?;
                i = n;
                dylib_ordinal = v as i32;
            }
            BIND_OPCODE_SET_DYLIB_SPECIAL_IMM => {
                if imm == 0 {
                    dylib_ordinal = 0;
                } else {
                    dylib_ordinal = (BIND_OPCODE_MASK | imm) as i8 as i32;
                }
            }
            BIND_OPCODE_SET_SYMBOL_TRAILING_FLAGS_IMM => {
                let (s, n) = read_cstring_at(data, i)?;
                i = n;
                symbol = s;
                weak_import = imm & 1 != 0;
            }
            BIND_OPCODE_SET_TYPE_IMM => {
                bind_type = imm;
            }
            BIND_OPCODE_SET_ADDEND_SLEB => {
                let (v, n) = read_sleb128(data, i)?;
                i = n;
                addend = v;
            }
            BIND_OPCODE_SET_SEGMENT_AND_OFFSET_ULEB => {
                segment_index = imm;
                let (v, n) = read_uleb128(data, i)?;
                i = n;
                segment_offset = v;
            }
            BIND_OPCODE_ADD_ADDR_ULEB => {
                let (v, n) = read_uleb128(data, i)?;
                i = n;
                segment_offset = segment_offset.wrapping_add(v);
            }
            BIND_OPCODE_DO_BIND => {
                out.push(BindAction {
                    segment_index,
                    segment_offset,
                    symbol: symbol.clone(),
                    addend,
                    dylib_ordinal,
                    bind_type,
                    weak_import,
                });
                segment_offset = segment_offset.wrapping_add(ptr_size);
            }
            BIND_OPCODE_DO_BIND_ADD_ADDR_ULEB => {
                out.push(BindAction {
                    segment_index,
                    segment_offset,
                    symbol: symbol.clone(),
                    addend,
                    dylib_ordinal,
                    bind_type,
                    weak_import,
                });
                let (v, n) = read_uleb128(data, i)?;
                i = n;
                segment_offset = segment_offset.wrapping_add(ptr_size).wrapping_add(v);
            }
            BIND_OPCODE_DO_BIND_ADD_ADDR_IMM_SCALED => {
                out.push(BindAction {
                    segment_index,
                    segment_offset,
                    symbol: symbol.clone(),
                    addend,
                    dylib_ordinal,
                    bind_type,
                    weak_import,
                });
                segment_offset = segment_offset
                    .wrapping_add(ptr_size)
                    .wrapping_add((imm as u64) * ptr_size);
            }
            BIND_OPCODE_DO_BIND_ULEB_TIMES_SKIPPING_ULEB => {
                let (count, n1) = read_uleb128(data, i)?;
                i = n1;
                let (skip, n2) = read_uleb128(data, i)?;
                i = n2;
                for _ in 0..count {
                    out.push(BindAction {
                        segment_index,
                        segment_offset,
                        symbol: symbol.clone(),
                        addend,
                        dylib_ordinal,
                        bind_type,
                        weak_import,
                    });
                    segment_offset = segment_offset.wrapping_add(ptr_size).wrapping_add(skip);
                }
            }
            _ => {
                return Err(MachoError::Msg(format!(
                    "unknown bind opcode {opcode:#x} at {i}"
                )));
            }
        }
    }
    Ok(out)
}

fn read_uleb128(data: &[u8], mut i: usize) -> Result<(u64, usize), MachoError> {
    let mut result = 0u64;
    let mut shift = 0u32;
    loop {
        if i >= data.len() {
            return Err(MachoError::Truncated);
        }
        let b = data[i];
        i += 1;
        result |= ((b & 0x7f) as u64) << shift;
        if b & 0x80 == 0 {
            break;
        }
        shift += 7;
        if shift > 63 {
            return Err(MachoError::Msg("uleb128 overflow".into()));
        }
    }
    Ok((result, i))
}

fn read_sleb128(data: &[u8], mut i: usize) -> Result<(i64, usize), MachoError> {
    let mut result = 0i64;
    let mut shift = 0u32;
    loop {
        if i >= data.len() {
            return Err(MachoError::Truncated);
        }
        let b = data[i];
        i += 1;
        result |= ((b & 0x7f) as i64) << shift;
        shift += 7;
        if b & 0x80 == 0 {
            if shift < 64 && (b & 0x40) != 0 {
                result |= (!0i64) << shift;
            }
            break;
        }
        if shift >= 64 {
            return Err(MachoError::Msg("sleb128 overflow".into()));
        }
    }
    Ok((result, i))
}

fn read_cstring_at(data: &[u8], i: usize) -> Result<(String, usize), MachoError> {
    if i >= data.len() {
        return Err(MachoError::Truncated);
    }
    let end = data[i..]
        .iter()
        .position(|&b| b == 0)
        .map(|p| i + p)
        .ok_or(MachoError::Truncated)?;
    let s = String::from_utf8_lossy(&data[i..end]).into_owned();
    Ok((s, end + 1))
}
