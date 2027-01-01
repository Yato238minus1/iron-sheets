use super::abi::{HostError, HttpMethod, HttpRequest};
use iron_sheets_core::plugins::host_matches_domain;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::Read;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const MAX_REQ_BODY: usize = 256 << 10;
pub const MAX_RESP_BODY: usize = 512 << 10;
pub const MAX_REQ_HEADERS: usize = 16;
pub const MAX_SYNC_TIMEOUT_MS: u32 = 5_000;
pub const MAX_ASYNC_TIMEOUT_MS: u32 = 15_000;
pub const MAX_ASYNC_IN_FLIGHT: usize = 4;
pub const MAX_REQS_PER_MIN: usize = 30;
pub const MAX_REDIRECTS: usize = 5;
const RATE_WINDOW: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpOutcome {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub body: String,
    pub truncated: bool,
}

#[derive(Default)]
struct PluginNetState {
    timestamps: VecDeque<Instant>,
    in_flight: usize,
}

#[derive(Default)]
pub struct RateLimiter {
    per_plugin: HashMap<String, PluginNetState>,
}

impl RateLimiter {
    fn prune(st: &mut PluginNetState, now: Instant) {
        while st
            .timestamps
            .front()
            .is_some_and(|&t| now.saturating_duration_since(t) >= RATE_WINDOW)
        {
            st.timestamps.pop_front();
        }
    }

    pub fn try_sync(&mut self, plugin: &str, now: Instant) -> Result<(), HostError> {
        let st = self.per_plugin.entry(plugin.to_string()).or_default();
        Self::prune(st, now);
        if st.timestamps.len() >= MAX_REQS_PER_MIN {
            return Err(HostError::Unavailable);
        }
        st.timestamps.push_back(now);
        Ok(())
    }

    pub fn try_start_async(&mut self, plugin: &str, now: Instant) -> Result<(), HostError> {
        let st = self.per_plugin.entry(plugin.to_string()).or_default();
        Self::prune(st, now);
        if st.in_flight >= MAX_ASYNC_IN_FLIGHT || st.timestamps.len() >= MAX_REQS_PER_MIN {
            return Err(HostError::Unavailable);
        }
        st.in_flight += 1;
        st.timestamps.push_back(now);
        Ok(())
    }

    pub fn finish_async(&mut self, plugin: &str) {
        if let Some(st) = self.per_plugin.get_mut(plugin) {
            st.in_flight = st.in_flight.saturating_sub(1);
        }
    }
}

pub fn parse_url_parts(url: &str) -> Result<(&str, &str, &str), HostError> {
    if url.is_empty()
        || url.len() > 4096
        || url.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(HostError::BadRequest);
    }
    let (scheme, rest) = url.split_once("://").ok_or(HostError::BadRequest)?;
    if !matches!(scheme, "https" | "http") {
        return Err(HostError::Denied);
    }
    let auth_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..auth_end];
    if authority.is_empty() || authority.contains('@') {
        return Err(HostError::Denied);
    }
    let host = if let Some(after_open) = authority.strip_prefix('[') {
        let (ip, tail) = after_open.split_once(']').ok_or(HostError::BadRequest)?;
        if let Some(port) = tail.strip_prefix(':') {
            if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
                return Err(HostError::BadRequest);
            }
        } else if !tail.is_empty() {
            return Err(HostError::BadRequest);
        }
        ip
    } else if let Some((h, port)) = authority.rsplit_once(':') {
        if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
            return Err(HostError::BadRequest);
        }
        h
    } else {
        authority
    };
    if host.is_empty() {
        return Err(HostError::BadRequest);
    }
    Ok((scheme, authority, host))
}

pub fn validate_url(url: &str, allowed_domains: &[String]) -> Result<(), HostError> {
    let (scheme, _, host) = parse_url_parts(url)?;
    let is_local = host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "::1";
    if scheme == "http" && !is_local {
        return Err(HostError::Denied);
    }
    if allowed_domains
        .iter()
        .any(|pat| host_matches_domain(host, pat))
    {
        Ok(())
    } else {
        Err(HostError::Denied)
    }
}

fn resolve_redirect(base: &str, location: &str) -> Result<String, HostError> {
    let loc = location.trim();
    if loc.starts_with("https://") || loc.starts_with("http://") {
        return Ok(loc.to_string());
    }
    let (scheme, authority, _) = parse_url_parts(base)?;
    if loc.starts_with("//") {
        return Ok(format!("{scheme}:{loc}"));
    }
    if loc.starts_with('/') {
        return Ok(format!("{scheme}://{authority}{loc}"));
    }
    let path_base = base.split(['?', '#']).next().unwrap_or(base);
    if loc.starts_with('?') {
        return Ok(format!("{path_base}{loc}"));
    }
    let prefix = match path_base.rfind('/') {
        Some(idx) if idx >= scheme.len() + 3 => &path_base[..=idx],
        _ => return Ok(format!("{scheme}://{authority}/{loc}")),
    };
    Ok(format!("{prefix}{loc}"))
}

fn method_str(m: HttpMethod) -> &'static str {
    match m {
        HttpMethod::Get => "GET",
        HttpMethod::Post => "POST",
        HttpMethod::Put => "PUT",
        HttpMethod::Delete => "DELETE",
        HttpMethod::Head => "HEAD",
    }
}

fn valid_header(k: &str, v: &str) -> bool {
    !k.is_empty()
        && k.len() <= 128
        && v.len() <= 4096
        && k.bytes().all(|b| b.is_ascii_graphic() && b != b':')
        && !v.chars().any(char::is_control)
        && !matches!(
            k.to_ascii_lowercase().as_str(),
            "host" | "content-length" | "transfer-encoding" | "connection" | "user-agent"
        )
}

pub fn execute_http(
    plugin_id: &str,
    req: &HttpRequest,
    allowed_domains: &[String],
    max_timeout_ms: u32,
) -> Result<HttpOutcome, HostError> {
    if req.headers.len() > MAX_REQ_HEADERS {
        return Err(HostError::TooLarge);
    }
    if req.body.as_ref().is_some_and(|b| b.len() > MAX_REQ_BODY) {
        return Err(HostError::TooLarge);
    }
    for (k, v) in &req.headers {
        if !valid_header(k, v) {
            return Err(HostError::BadRequest);
        }
    }
    let timeout_ms = req
        .timeout_ms
        .unwrap_or(max_timeout_ms)
        .clamp(100, max_timeout_ms);
    let mut builder = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout(Duration::from_millis(u64::from(timeout_ms)))
        .user_agent(&format!("iron-sheets-plugin/{plugin_id}"));
    if let Ok(tls) = ureq::native_tls::TlsConnector::new() {
        builder = builder.tls_connector(Arc::new(tls));
    }
    let agent = builder.build();

    let mut cur_url = req.url.clone();
    let mut cur_method = method_str(req.method);
    let mut send_body = req.body.as_deref();

    for hop in 0..=MAX_REDIRECTS {
        validate_url(&cur_url, allowed_domains)?;
        let mut r = agent.request(cur_method, &cur_url);
        for (k, v) in &req.headers {
            r = r.set(k, v);
        }
        let resp = match send_body {
            Some(b) => r.send_string(b),
            None => r.call(),
        };
        let resp = match resp {
            Ok(resp) => resp,
            Err(ureq::Error::Status(_, resp)) => resp,
            Err(ureq::Error::Transport(_)) => return Err(HostError::Unavailable),
        };
        let status = resp.status();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if hop == MAX_REDIRECTS {
                return Err(HostError::Unavailable);
            }
            let Some(loc) = resp.header("Location") else {
                return Err(HostError::Unavailable);
            };
            cur_url = resolve_redirect(&cur_url, loc)?;
            if matches!(status, 301..=303) && matches!(cur_method, "POST" | "PUT") {
                cur_method = "GET";
                send_body = None;
            }
            continue;
        }
        let mut headers = BTreeMap::new();
        for name in resp.headers_names() {
            if let Some(val) = resp.header(&name) {
                if headers.len() < 64 {
                    headers.insert(name.to_ascii_lowercase(), val.to_string());
                }
            }
        }
        let mut buf = Vec::new();
        let mut reader = resp.into_reader().take(MAX_RESP_BODY as u64 + 1);
        let mut tmp = [0u8; 8192];
        loop {
            match reader.read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => buf.extend_from_slice(&tmp[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return Err(HostError::Unavailable),
            }
        }
        let truncated = buf.len() > MAX_RESP_BODY;
        if truncated {
            buf.truncate(MAX_RESP_BODY);
        }
        let body = String::from_utf8_lossy(&buf).into_owned();
        return Ok(HttpOutcome {
            status,
            headers,
            body,
            truncated,
        });
    }
    Err(HostError::Unavailable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_redirect_to_another_query_keeps_the_path() {
        let to = |l| resolve_redirect("https://a.org/x/y?q=1", l).ok();
        assert_eq!(to("?a=1").as_deref(), Some("https://a.org/x/y?a=1"));
        assert_eq!(to("z").as_deref(), Some("https://a.org/x/z"));
    }
}
