use anyhow::{Result, ensure};
use semver::Version;
use serde_json::Value;
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
};
use windows_sys::{Win32::Networking::WinHttp::*, core::w};

const ASSET: &str = "ORIX.exe";

pub enum Check {
    Current,
    Available(Version, String),
    Missing,
    Limited,
    Failed,
}
struct Handle(*mut c_void);
impl Handle {
    fn new(raw: *mut c_void) -> Result<Self> {
        ensure!(!raw.is_null());
        Ok(Self(raw))
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

fn repository() -> &'static str {
    env!("CARGO_PKG_REPOSITORY")
        .strip_prefix("https://github.com/")
        .expect("Cargo repository uses github.com")
}
pub fn releases_url() -> String {
    format!("https://github.com/{}/releases", repository())
}
pub fn check() -> Check {
    request().unwrap_or(Check::Failed)
}
fn request() -> Result<Check> {
    let path = crate::clip::wide(&format!("/repos/{}/releases/latest", repository()));
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("ORIX release checker"),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            null(),
            null(),
            0,
        ))?;
        ensure!(WinHttpSetTimeouts(session.0, 4000, 4000, 4000, 5000) != 0);
        let server = Handle::new(WinHttpConnect(session.0, w!("api.github.com"), 443, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            server.0,
            w!("GET"),
            path.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let disabled = WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES;
        ensure!(
            WinHttpSetOption(
                request.0,
                WINHTTP_OPTION_DISABLE_FEATURE,
                (&disabled as *const u32).cast(),
                4
            ) != 0
        );
        ensure!(
            WinHttpSendRequest(
                request.0,
                w!("Accept: application/vnd.github+json\r\n"),
                u32::MAX,
                null(),
                0,
                0,
                0
            ) != 0
        );
        ensure!(WinHttpReceiveResponse(request.0, null_mut()) != 0);
        let mut status = 0u32;
        let mut size = 4u32;
        ensure!(
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&mut status as *mut u32).cast(),
                &mut size,
                null_mut()
            ) != 0
        );
        match status {
            200 => {}
            404 => return Ok(Check::Missing),
            403 | 429 => return Ok(Check::Limited),
            _ => return Ok(Check::Failed),
        }
        let mut body = Vec::new();
        let mut buffer = [0u8; 8192];
        loop {
            let mut count = 0;
            ensure!(
                WinHttpReadData(
                    request.0,
                    buffer.as_mut_ptr().cast(),
                    buffer.len() as u32,
                    &mut count
                ) != 0
            );
            if count == 0 {
                break;
            }
            ensure!(body.len() + count as usize <= 512 * 1024);
            body.extend_from_slice(&buffer[..count as usize]);
        }
        let current = Version::parse(env!("CARGO_PKG_VERSION"))?;
        classify(&body, &current)
    }
}

fn classify(body: &[u8], current: &Version) -> Result<Check> {
    let release: Value = serde_json::from_slice(body)?;
    if release["draft"].as_bool() != Some(false) || release["prerelease"].as_bool() != Some(false) {
        return Ok(Check::Missing);
    }
    let tag = release["tag_name"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("missing tag"))?;
    let version = Version::parse(tag.strip_prefix('v').unwrap_or(tag))?;
    if !version.pre.is_empty() {
        return Ok(Check::Missing);
    }
    if version.cmp_precedence(current).is_le() {
        return Ok(Check::Current);
    }
    let has_asset = release["assets"].as_array().is_some_and(|assets| {
        assets.iter().any(|asset| {
            asset["name"].as_str() == Some(ASSET)
                && asset["state"].as_str() == Some("uploaded")
                && asset["size"].as_u64().is_some_and(|size| size > 0)
        })
    });
    if !has_asset {
        return Ok(Check::Missing);
    }
    // SemVer permits only URL-safe ASCII characters, and the repository is compiled in.
    let url = format!("{}/tag/{tag}", releases_url());
    Ok(Check::Available(version, url))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_versions_and_assets() {
        let version = Version::parse("1.2.9").unwrap();
        let body = |tag: &str, pre: bool, asset: &str| {
            serde_json::json!({
                "tag_name":tag,"draft":false,"prerelease":pre,
                "assets":[{"name":asset,"state":"uploaded","size":9}]
            })
            .to_string()
        };
        assert!(matches!(
            classify(body("v1.2.10", false, "ORIX.exe").as_bytes(), &version).unwrap(),
            Check::Available(_, _)
        ));
        assert!(matches!(
            classify(body("v1.2.8", false, "ORIX.exe").as_bytes(), &version).unwrap(),
            Check::Current
        ));
        assert!(matches!(
            classify(body("v1.3.0-beta.1", true, "ORIX.exe").as_bytes(), &version).unwrap(),
            Check::Missing
        ));
        assert!(matches!(
            classify(body("v1.3.0", false, "other.exe").as_bytes(), &version).unwrap(),
            Check::Missing
        ));
        assert!(classify(body("../invalid", false, "ORIX.exe").as_bytes(), &version).is_err());
    }
}
