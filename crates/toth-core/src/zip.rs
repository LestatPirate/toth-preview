// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! ZIP mínimo: escreve e lê entradas **sem compressão** (método 0).
//! As imagens PNG já vão comprimidas, por isso comprimir mais não compensa; o ficheiro continua a ser um
//! ZIP normal que qualquer ferramenta abre. Os bytes escritos são iguais aos da app macOS.

use crate::error::CoreError;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const LOCAL_SIG: u32 = 0x0403_4b50;
const CENTRAL_SIG: u32 = 0x0201_4b50;
const END_SIG: u32 = 0x0605_4b50;

const fn crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
}

static CRC_TABLE: [u32; 256] = crc_table();

pub fn crc32(data: &[u8]) -> u32 {
    let mut c: u32 = 0xFFFF_FFFF;
    for b in data {
        c = CRC_TABLE[((c ^ *b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

fn le16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn le32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// Constrói o ZIP em memória. A ordem das entradas é a alfabética (resultado determinístico).
pub fn make(entries: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, CoreError> {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    let mut count: u16 = 0;
    // 1 jan 2024 00:00 (data fixa: o conteúdo não depende da hora de gravação)
    let dos_time: u16 = 0;
    let dos_date: u16 = (44 << 9) | (1 << 5) | 1;
    for (name, data) in entries {
        let name_bytes = name.as_bytes();
        if data.len() >= 0xFFFF_FFFF || out.len() >= 0xFFFF_FFFF || name_bytes.len() >= 0xFFFF || count == 0xFFFF {
            return Err(CoreError::TooLarge);
        }
        let crc = crc32(data);
        let size = data.len() as u32;
        let offset = out.len() as u32;

        le32(&mut out, LOCAL_SIG);
        le16(&mut out, 20);
        le16(&mut out, 0x0800); // nomes em UTF-8
        le16(&mut out, 0);
        le16(&mut out, dos_time);
        le16(&mut out, dos_date);
        le32(&mut out, crc);
        le32(&mut out, size);
        le32(&mut out, size);
        le16(&mut out, name_bytes.len() as u16);
        le16(&mut out, 0);
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        le32(&mut central, CENTRAL_SIG);
        le16(&mut central, 20);
        le16(&mut central, 20);
        le16(&mut central, 0x0800);
        le16(&mut central, 0);
        le16(&mut central, dos_time);
        le16(&mut central, dos_date);
        le32(&mut central, crc);
        le32(&mut central, size);
        le32(&mut central, size);
        le16(&mut central, name_bytes.len() as u16);
        le16(&mut central, 0);
        le16(&mut central, 0);
        le16(&mut central, 0);
        le16(&mut central, 0);
        le32(&mut central, 0);
        le32(&mut central, offset);
        central.extend_from_slice(name_bytes);
        count += 1;
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend_from_slice(&central);
    le32(&mut out, END_SIG);
    le16(&mut out, 0);
    le16(&mut out, 0);
    le16(&mut out, count);
    le16(&mut out, count);
    le32(&mut out, cd_size);
    le32(&mut out, cd_offset);
    le16(&mut out, 0);
    Ok(out)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub method: u16,
    pub compressed_size: usize,
    pub size: usize,
    local_offset: usize,
    crc: u32,
}

fn u16_at(d: &[u8], o: usize) -> usize {
    d[o] as usize | (d[o + 1] as usize) << 8
}
fn u32_at(d: &[u8], o: usize) -> usize {
    u16_at(d, o) | u16_at(d, o + 2) << 16
}

/// Lê até `len` bytes (menos, se o ficheiro acabar antes).
fn read_up_to<R: Read>(r: &mut R, len: usize) -> Result<Vec<u8>, CoreError> {
    let mut buf = Vec::new();
    r.take(len as u64).read_to_end(&mut buf)?;
    Ok(buf)
}

/// Lê o índice (diretório central) a partir do fim do ficheiro, sem carregar os dados.
pub fn index<R: Read + Seek>(handle: &mut R) -> Result<Vec<Entry>, CoreError> {
    let file_size = handle.seek(SeekFrom::End(0))? as usize;
    if file_size < 22 {
        return Err(CoreError::NotAZip);
    }
    let tail_len = file_size.min(22 + 0xFFFF);
    handle.seek(SeekFrom::Start((file_size - tail_len) as u64))?;
    let tail = read_up_to(handle, tail_len)?;
    if tail.len() < 22 {
        return Err(CoreError::NotAZip);
    }
    // procura a assinatura do fim de diretório, de trás para a frente
    let eocd = (0..=(tail.len() - 22))
        .rev()
        .find(|&o| u32_at(&tail, o) == END_SIG as usize)
        .ok_or(CoreError::NotAZip)?;
    let total = u16_at(&tail, eocd + 10);
    let cd_size = u32_at(&tail, eocd + 12);
    let cd_offset = u32_at(&tail, eocd + 16);
    if cd_offset + cd_size > file_size {
        return Err(CoreError::Corrupt("diretório central fora do ficheiro".into()));
    }

    handle.seek(SeekFrom::Start(cd_offset as u64))?;
    let cd = read_up_to(handle, cd_size)?;
    let mut entries = Vec::with_capacity(total);
    let mut p = 0usize;
    for _ in 0..total {
        if p + 46 > cd.len() || u32_at(&cd, p) != CENTRAL_SIG as usize {
            return Err(CoreError::Corrupt("entrada inválida".into()));
        }
        let name_len = u16_at(&cd, p + 28);
        let extra_len = u16_at(&cd, p + 30);
        let comment_len = u16_at(&cd, p + 32);
        if p + 46 + name_len > cd.len() {
            return Err(CoreError::Corrupt("nome fora do diretório".into()));
        }
        entries.push(Entry {
            name: String::from_utf8_lossy(&cd[p + 46..p + 46 + name_len]).into_owned(),
            method: u16_at(&cd, p + 10) as u16,
            compressed_size: u32_at(&cd, p + 20),
            size: u32_at(&cd, p + 24),
            local_offset: u32_at(&cd, p + 42),
            crc: u32_at(&cd, p + 16) as u32,
        });
        p += 46 + name_len + extra_len + comment_len;
    }
    Ok(entries)
}

/// Lê os dados de uma entrada e confere o CRC.
pub fn read<R: Read + Seek>(entry: &Entry, handle: &mut R) -> Result<Vec<u8>, CoreError> {
    if entry.method != 0 {
        return Err(CoreError::UnsupportedCompression { entry: entry.name.clone(), method: entry.method });
    }
    handle.seek(SeekFrom::Start(entry.local_offset as u64))?;
    let header = read_up_to(handle, 30)?;
    if header.len() != 30 || u32_at(&header, 0) != LOCAL_SIG as usize {
        return Err(CoreError::Corrupt(format!("cabeçalho local de {}", entry.name)));
    }
    let skip = u16_at(&header, 26) + u16_at(&header, 28);
    handle.seek(SeekFrom::Start((entry.local_offset + 30 + skip) as u64))?;
    let data = read_up_to(handle, entry.compressed_size)?;
    if data.len() != entry.size {
        return Err(CoreError::Corrupt(format!("tamanho de {}", entry.name)));
    }
    if crc32(&data) != entry.crc {
        return Err(CoreError::Corrupt(format!("CRC de {}", entry.name)));
    }
    Ok(data)
}

/// Lê todas as entradas.
pub fn read_all(path: &Path) -> Result<BTreeMap<String, Vec<u8>>, CoreError> {
    let mut handle = File::open(path)?;
    let mut out = BTreeMap::new();
    for e in index(&mut handle)? {
        if !e.name.ends_with('/') {
            let data = read(&e, &mut handle)?;
            out.insert(e.name, data);
        }
    }
    Ok(out)
}

/// Lê uma só entrada, sem carregar o resto (usado nas miniaturas).
pub fn read_entry(name: &str, path: &Path) -> Option<Vec<u8>> {
    let mut handle = File::open(path).ok()?;
    let entries = index(&mut handle).ok()?;
    let e = entries.iter().find(|e| e.name == name)?;
    read(e, &mut handle).ok()
}
