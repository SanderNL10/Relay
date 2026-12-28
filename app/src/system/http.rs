//! HTTPS downloads through WinHTTP, shared by the updater and the plugin catalog.
//!
//! Redirects are followed by hand, so every hop is checked against the caller's list of allowed hosts.

use std::ffi::c_void;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::ptr;
use windows_sys::Win32::Networking::WinHttp::*;

use super::wide;

/// Resolve, connect, send and receive timeouts in milliseconds.
type Timeouts = (i32, i32, i32, i32);
/// For small text files.
pub const QUICK: Timeouts = (5_000, 6_000, 10_000, 15_000);
/// For programs and plugins.
pub const DOWNLOAD: Timeouts = (10_000, 15_000, 30_000, 120_000);

pub struct Request<'a> {
    pub user_agent: &'a str,
    pub accept: Option<&'a str>,
    pub timeouts: Timeouts,
    pub max_redirects: usize,
    /// Called with the host and path of every hop; an error stops the request.
    pub check: fn(&str, &str) -> Result<(), String>,
}

struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// An open response. The handles close in this order: request, connection, session.
pub struct Response {
    request: Handle,
    _connection: Handle,
    _session: Handle,
    /// Size announced by the server, or 0.
    pub content_len: u64,
}

fn open_handle(raw: *mut c_void, error: &str) -> Result<Handle, String> {
    if raw.is_null() {
        Err(error.to_string())
    } else {
        Ok(Handle(raw))
    }
}

pub fn get(url: &str, options: &Request) -> Result<Response, String> {
    let agent = wide(options.user_agent);
    let session = open_handle(
        unsafe {
            WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, ptr::null(), ptr::null(), 0)
        },
        "Could not initialize WinHTTP",
    )?;
    let (resolve, connect, send, receive) = options.timeouts;
    unsafe { WinHttpSetTimeouts(session.0, resolve, connect, send, receive) };

    let verb = wide("GET");
    let headers = options.accept.map(|a| wide(&format!("Accept: {a}\r\n")));
    let (headers_ptr, headers_len) = match headers.as_ref() {
        Some(h) => (h.as_ptr(), (h.len() - 1) as u32),
        None => (ptr::null(), 0),
    };

    let mut current_url = url.to_string();
    for _hop in 0..=options.max_redirects {
        let (host, port, path) = parse_https_url(&current_url)?;
        (options.check)(&host, &path)?;

        let host_w = wide(&host);
        let connection = open_handle(
            unsafe { WinHttpConnect(session.0, host_w.as_ptr(), port, 0) },
            "Offline or unreachable: could not connect",
        )?;
        let path_w = wide(&path);
        let request = open_handle(
            unsafe {
                WinHttpOpenRequest(
                    connection.0,
                    verb.as_ptr(),
                    path_w.as_ptr(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    WINHTTP_FLAG_SECURE,
                )
            },
            "Could not open HTTPS request",
        )?;

        let redirect_policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
        let policy_ok = unsafe {
            WinHttpSetOption(
                request.0,
                WINHTTP_OPTION_REDIRECT_POLICY,
                &redirect_policy as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            )
        };
        if policy_ok == 0 {
            return Err("Could not configure redirect policy".to_string());
        }
        if unsafe { WinHttpSendRequest(request.0, headers_ptr, headers_len, ptr::null(), 0, 0, 0) } == 0 {
            return Err("Offline or unreachable: network request failed".to_string());
        }
        if unsafe { WinHttpReceiveResponse(request.0, ptr::null_mut()) } == 0 {
            return Err("Offline or unreachable: no response from server".to_string());
        }

        let mut status: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        let status_ok = unsafe {
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                ptr::null(),
                &mut status as *mut u32 as *mut c_void,
                &mut status_len,
                ptr::null_mut(),
            )
        };
        if status_ok == 0 {
            return Err("Could not read HTTP status".to_string());
        }
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let location = query_header_string(request.0, WINHTTP_QUERY_LOCATION)
                .ok_or_else(|| "Redirect missing Location header".to_string())?;
            current_url = resolve_redirect_url(&current_url, &location)?;
            continue;
        }
        if status != 200 {
            return Err(format!("Server returned HTTP {status}"));
        }
        if query_header_string(request.0, WINHTTP_QUERY_CONTENT_TYPE).is_some_and(|ct| is_html_content_type(&ct)) {
            return Err("Unexpected web page instead of a file".to_string());
        }
        let content_len = query_header_string(request.0, WINHTTP_QUERY_CONTENT_LENGTH)
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        return Ok(Response { request, _connection: connection, _session: session, content_len });
    }
    Err("Too many redirects".to_string())
}

impl Response {
    /// Passes the body to `sink` in pieces and fails once it is larger than `max_bytes`.
    fn read_body(&self, max_bytes: u64, mut sink: impl FnMut(&[u8]) -> Result<(), String>) -> Result<u64, String> {
        const TOO_BIG: &str = "Download exceeded maximum safe size";
        if self.content_len > max_bytes {
            return Err(TOO_BIG.to_string());
        }
        let mut total = 0u64;
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut available: u32 = 0;
            if unsafe { WinHttpQueryDataAvailable(self.request.0, &mut available) } == 0 {
                return Err("Offline or unreachable: failed while reading response".to_string());
            }
            if available == 0 {
                return Ok(total);
            }
            let want = (available as usize).min(buf.len()) as u32;
            let mut read: u32 = 0;
            if unsafe { WinHttpReadData(self.request.0, buf.as_mut_ptr() as *mut c_void, want, &mut read) } == 0 {
                return Err("Offline or unreachable: failed while downloading".to_string());
            }
            if read == 0 {
                return Ok(total);
            }
            total += u64::from(read);
            if total > max_bytes {
                return Err(TOO_BIG.to_string());
            }
            sink(&buf[..read as usize])?;
        }
    }

    pub fn into_bytes(self, max_bytes: usize) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        self.read_body(max_bytes as u64, |chunk| {
            out.extend_from_slice(chunk);
            Ok(())
        })?;
        Ok(out)
    }

    /// Writes the body to `path` and returns its size. `on_progress` gets the bytes so far.
    /// A failed download leaves no file behind.
    pub fn save_to(self, path: &Path, max_bytes: u64, mut on_progress: impl FnMut(u64)) -> Result<u64, String> {
        let mut file = fs::File::create(path).map_err(|e| format!("Could not create temp file: {e}"))?;
        let mut done = 0u64;
        let result = self
            .read_body(max_bytes, |chunk| {
                file.write_all(chunk).map_err(|e| format!("Write error: {e}"))?;
                done += chunk.len() as u64;
                on_progress(done);
                Ok(())
            })
            .and_then(|size| file.sync_all().map(|_| size).map_err(|e| format!("Sync error: {e}")));
        drop(file);
        if result.is_err() {
            let _ = fs::remove_file(path);
        }
        result
    }
}

pub(crate) fn is_html_content_type(content_type: &str) -> bool {
    content_type.to_ascii_lowercase().contains("text/html")
}

pub(crate) fn parse_https_url(url: &str) -> Result<(String, u16, String), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| "Only HTTPS URLs are allowed".to_string())?;
    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if host_port.is_empty() {
        return Err("Empty host in URL".to_string());
    }
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().map_err(|_| "Invalid port".to_string())?),
        None => (host_port, 443u16),
    };
    Ok((host.to_string(), port, path.to_string()))
}

pub(crate) fn resolve_redirect_url(current_url: &str, location: &str) -> Result<String, String> {
    let loc = location.trim();
    if loc.is_empty() {
        return Err("Empty redirect Location header".to_string());
    }
    if loc.starts_with("https://") {
        return Ok(loc.to_string());
    }
    if loc.starts_with("http://") {
        return Err("Blocked insecure HTTP redirect".to_string());
    }
    if loc.starts_with("//") {
        return Ok(format!("https:{loc}"));
    }
    if loc.starts_with('/') {
        let rest = current_url
            .strip_prefix("https://")
            .ok_or_else(|| "Only HTTPS URLs are allowed".to_string())?;
        let authority = rest.split('/').next().unwrap_or(rest);
        return Ok(format!("https://{authority}{loc}"));
    }
    Err("Unsupported relative redirect URL".to_string())
}

pub(crate) fn query_header_string(req: *mut c_void, query: u32) -> Option<String> {
    let mut buf = vec![0u16; 1024];
    let mut byte_len = (buf.len() * std::mem::size_of::<u16>()) as u32;
    let ok = unsafe {
        WinHttpQueryHeaders(
            req,
            query,
            ptr::null(),
            buf.as_mut_ptr() as *mut c_void,
            &mut byte_len,
            ptr::null_mut(),
        )
    };
    if ok == 0 {
        let needed_u16 = (byte_len as usize).div_ceil(2);
        if needed_u16 == 0 || needed_u16 > 8192 {
            return None;
        }
        buf.resize(needed_u16, 0);
        let mut retry_len = (buf.len() * std::mem::size_of::<u16>()) as u32;
        let ok2 = unsafe {
            WinHttpQueryHeaders(
                req,
                query,
                ptr::null(),
                buf.as_mut_ptr() as *mut c_void,
                &mut retry_len,
                ptr::null_mut(),
            )
        };
        if ok2 == 0 {
            return None;
        }
        byte_len = retry_len;
    }
    let char_len = (byte_len as usize / 2).min(buf.len());
    let s = String::from_utf16_lossy(&buf[..char_len]);
    let trimmed = s.trim_end_matches('\0').trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_web_pages() {
        assert!(is_html_content_type("text/html; charset=UTF-8"));
        assert!(is_html_content_type("TEXT/HTML"));
        assert!(!is_html_content_type("application/octet-stream"));
        assert!(!is_html_content_type("application/json"));
    }
}
