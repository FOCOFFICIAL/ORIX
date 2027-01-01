use anyhow::{Result, ensure};
use std::sync::Arc;

pub const LIMIT: usize = 4 * 1024 * 1024;

#[derive(Clone, Default)]
pub struct RichText {
    pub html: Option<Arc<[u8]>>,
    pub rtf: Option<Arc<[u8]>>,
}

impl RichText {
    pub fn encode(&self) -> Option<Vec<u8>> {
        if self.html.is_none() && self.rtf.is_none() {
            return None;
        }
        let mut bytes = Vec::new();
        for data in [&self.html, &self.rtf] {
            let data = data.as_deref().unwrap_or(&[]);
            bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
            bytes.extend_from_slice(data);
        }
        Some(bytes)
    }

    pub fn decode(mut bytes: &[u8]) -> Result<Self> {
        fn next(bytes: &mut &[u8]) -> Result<Option<Arc<[u8]>>> {
            ensure!(bytes.len() >= 4);
            let n = u32::from_le_bytes(bytes[..4].try_into()?) as usize;
            ensure!(n <= LIMIT && bytes.len() - 4 >= n);
            let data = (n != 0).then(|| Arc::from(&bytes[4..4 + n]));
            *bytes = &bytes[4 + n..];
            Ok(data)
        }
        let html = next(&mut bytes)?;
        let rtf = next(&mut bytes)?;
        ensure!(bytes.is_empty());
        Ok(Self { html, rtf })
    }
}
