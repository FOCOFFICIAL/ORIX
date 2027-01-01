use crate::clip::*;
use std::{fs, io, path::PathBuf, ptr::*, sync::Arc};
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
fn path() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
        .join("ORIX")
        .join("pins.bin")
}
pub fn dpapi(input: &[u8], encrypt: bool) -> io::Result<Vec<u8>> {
    unsafe {
        let data = CRYPT_INTEGER_BLOB {
            cbData: input.len() as u32,
            pbData: input.as_ptr().cast_mut(),
        };
        let mut out = CRYPT_INTEGER_BLOB::default();
        let ok = if encrypt {
            CryptProtectData(
                &data,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &data,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Ok(bytes)
    }
}
/// Read the original 1.0 file once. Never overwrite it during migration.
pub fn load() -> io::Result<Vec<Payload>> {
    let path = path();
    if !path.try_exists()? {
        return Ok(vec![]);
    }
    if fs::metadata(&path)?.len() > 80 * 1024 * 1024 + 65536 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let data = dpapi(&fs::read(path)?, false)?;
    let mut rest = data
        .strip_prefix(b"ORIX1")
        .ok_or(io::ErrorKind::InvalidData)?;
    let mut out = vec![];
    while rest.len() >= 8 {
        let kind = u32::from_le_bytes(rest[..4].try_into().unwrap());
        let len = u32::from_le_bytes(rest[4..8].try_into().unwrap()) as usize;
        if (kind == FILES && len < 24)
            || !matches!(kind, TEXT | DIB | V5 | FILES | PNG)
            || len > LIMIT
            || len == 0
            || rest.len() < 8 + len
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        out.push(Payload {
            kind,
            data: Arc::from(&rest[8..8 + len]),
            rich: Default::default(),
        });
        rest = &rest[8 + len..];
    }
    if !rest.is_empty() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(out)
}
