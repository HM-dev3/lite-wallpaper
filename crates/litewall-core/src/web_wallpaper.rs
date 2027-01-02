//! Platform-independent URL / Browser wallpaper parsing, validation,
//! virtual-hosted YouTube IFrame wrapper generation, and fullscreen watch injector JS.

use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebWallpaperSource {
    pub raw_url: String,
    pub resolved_url: String,
    pub html_doc: Option<String>,
    pub is_youtube: bool,
    pub youtube_id: Option<String>,
    pub start_secs: Option<u32>,
    pub title: String,
}

pub fn is_web_source_path(input: &str) -> bool {
    let trimmed = strip_wrapping_quotes(input);
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        return true;
    }
    lower.ends_with(".html") || lower.ends_with(".htm")
}

fn strip_wrapping_quotes(input: &str) -> &str {
    let mut s = input.trim();
    loop {
        let prev = s;
        if (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
            || (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
            || (s.starts_with('<') && s.ends_with('>') && s.len() >= 2)
        {
            s = s[1..s.len() - 1].trim();
        }
        if s == prev {
            break;
        }
    }
    s
}

/// If a user pasted extra text around an http(s):// link (e.g. from YouTube share),
/// extract the first clean URL token while keeping local paths untouched.
fn extract_url_candidate(raw: &str) -> String {
    let stripped = strip_wrapping_quotes(raw);
    let lower = stripped.to_ascii_lowercase();
    if let Some(idx) = lower
        .find("https://")
        .or_else(|| lower.find("http://"))
    {
        let tail = &stripped[idx..];
        let end = tail
            .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == '>' || c == '<')
            .unwrap_or(tail.len());
        return tail[..end].trim_end_matches([',', '.', ';', ')', '!']).to_string();
    }
    stripped.to_string()
}

fn has_bad_chars(s: &str) -> bool {
    s.chars()
        .any(|c| c.is_control() || c == '\0' || c == '<' || c == '>' || c == '"')
}

fn is_valid_yt_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn extract_query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    let prefix = format!("{key}=");
    for part in query.split('&') {
        if let Some(val) = part.strip_prefix(&prefix) {
            return Some(val);
        }
    }
    None
}

fn parse_youtube_start_secs(query: &str) -> Option<u32> {
    let raw = extract_query_param(query, "t").or_else(|| extract_query_param(query, "start"))?;
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return None;
    }
    // Support both plain seconds (`t=90`, `t=90s`) and compound (`t=1m30s`, `t=1h2m3s`).
    let mut total: u32 = 0;
    let mut num: u32 = 0;
    let mut saw_unit = false;
    let mut saw_digit = false;
    for ch in trimmed.chars() {
        if ch.is_ascii_digit() {
            saw_digit = true;
            num = num.saturating_mul(10).saturating_add(u32::from(ch as u8 - b'0'));
        } else if ch == 'h' {
            saw_unit = true;
            total = total.saturating_add(num.saturating_mul(3600));
            num = 0;
        } else if ch == 'm' {
            saw_unit = true;
            total = total.saturating_add(num.saturating_mul(60));
            num = 0;
        } else if ch == 's' {
            saw_unit = true;
            total = total.saturating_add(num);
            num = 0;
        } else {
            break;
        }
    }
    if !saw_digit {
        return None;
    }
    if !saw_unit {
        total = num;
    } else if num > 0 {
        total = total.saturating_add(num);
    }
    (total > 0 && total <= 86400).then_some(total)
}

pub fn extract_youtube_id(url: &str) -> Option<(String, Option<u32>)> {
    let lower_full = url.to_ascii_lowercase();
    let without_scheme = if lower_full.starts_with("https://") {
        &url[8..]
    } else if lower_full.starts_with("http://") {
        &url[7..]
    } else {
        return None;
    };
    let (host_raw, rest) = {
        let idx = without_scheme.find('/')?;
        (&without_scheme[..idx], &without_scheme[idx..])
    };
    let host_no_port = host_raw.split(':').next().unwrap_or(host_raw);
    let mut host = host_no_port.to_ascii_lowercase();
    for prefix in ["www.", "m.", "music."] {
        if let Some(stripped) = host.strip_prefix(prefix) {
            host = stripped.to_string();
        }
    }
    let (path, query_frag) = match rest.find('?') {
        Some(idx) => (&rest[..idx], &rest[idx + 1..]),
        None => (rest, ""),
    };
    let query = query_frag.split('#').next().unwrap_or("");
    let start = parse_youtube_start_secs(query);

    let candidate = if host == "youtu.be" {
        path.trim_start_matches('/').split('/').next()
    } else if host == "youtube.com" || host == "youtube-nocookie.com" {
        if path == "/watch" || path == "/watch/" {
            extract_query_param(query, "v")
        } else if let Some(after) = path
            .strip_prefix("/shorts/")
            .or_else(|| path.strip_prefix("/live/"))
            .or_else(|| path.strip_prefix("/embed/"))
            .or_else(|| path.strip_prefix("/v/"))
        {
            after.split('/').next()
        } else {
            None
        }
    } else {
        None
    }?;
    let clean = candidate.split(&['?', '#', '&'][..]).next().unwrap_or("");
    if is_valid_yt_id(clean) {
        Some((clean.to_string(), start))
    } else {
        None
    }
}

/// Returns candidate HTTPS thumbnail URLs for a YouTube video (HD maxres first, HQ fallback).
pub fn youtube_thumbnail_urls(video_id: &str) -> [String; 2] {
    [
        format!("https://i.ytimg.com/vi/{video_id}/maxresdefault.jpg"),
        format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg"),
    ]
}

/// Returns the public YouTube oEmbed metadata endpoint (used best-effort for video title).
pub fn youtube_oembed_url(video_id: &str) -> String {
    format!("https://www.youtube.com/oembed?url=https://www.youtube.com/watch?v={video_id}&format=json")
}

/// Virtual-hosted HTTPS trampoline (`https://litewall.local/yt.html`) that preserves an instant
/// poster backdrop and valid HTTPS `Referer: https://litewall.local/` while performing a
/// top-level navigation to YouTube `/embed/{id}` (avoiding Error 153 and allowing
/// `AddScriptToExecuteOnDocumentCreated` to run at `document_start` inside YouTube's DOM).
pub fn youtube_host_page_html(video_id: &str, start_secs: Option<u32>) -> String {
    youtube_host_page_html_with_poster(video_id, start_secs, false)
}

pub fn youtube_host_page_html_with_poster(
    video_id: &str,
    start_secs: Option<u32>,
    has_poster: bool,
) -> String {
    let start_q = start_secs
        .map(|s| format!("&start={s}"))
        .unwrap_or_default();
    let target = format!(
        "https://www.youtube.com/embed/{video_id}?autoplay=1&mute=1&controls=0&rel=0&loop=1&playlist={video_id}&playsinline=1&iv_load_policy=3&disablekb=1&fs=0&modestbranding=1&vq=hd1080{start_q}"
    );
    let bg_css = if has_poster {
        "background:#000 url('https://litewall.local/poster.png') center/cover no-repeat;"
    } else {
        "background:#000;"
    };
    format!(
        r#"<!doctype html>
<html>
<head>
<meta charset="utf-8">
<meta name="referrer" content="strict-origin-when-cross-origin">
<style>
  html, body {{
    margin: 0; padding: 0; width: 100vw; height: 100vh;
    overflow: hidden; {bg_css}
  }}
  #lw-go {{ position: fixed; width: 1px; height: 1px; opacity: 0; pointer-events: none; }}
</style>
</head>
<body>
<a id="lw-go" href="{target}" referrerpolicy="strict-origin-when-cross-origin"></a>
<script>
(function() {{
  var target = "{target}";
  var a = document.getElementById("lw-go");
  if (a && typeof a.click === "function") {{
    try {{ a.click(); return; }} catch (_) {{}}
  }}
  try {{ window.location.replace(target); }} catch (_) {{ window.location.href = target; }}
}})();
</script>
</body>
</html>"#
    )
}

/// Script registered via `ICoreWebView2::AddScriptToExecuteOnDocumentCreated` for YouTube sources.
/// Injects nuclear zero-chrome CSS and a smooth black curtain reveal on BOTH `/embed/` and
/// `/watch` / `/shorts/` / `/live/`, hiding every button, logo, watermark, overlay, and spinner.
pub fn youtube_watch_injector_js() -> &'static str {
    r#"(function(){
  var host = (location.hostname || '').toLowerCase();
  if (host.indexOf('youtube') === -1) return;
  if (window.__litewallYtInstalled) return;
  window.__litewallYtInstalled = true;

  var isEmbed = location.pathname === '/embed/' || location.pathname.indexOf('/embed/') === 0;
  var revealed = false;
  var fellBack = false;
  var startAt = Date.now();
  var qualitySet = false;

  var NUCLEAR_CSS = [
    'html,body{margin:0!important;padding:0!important;width:100vw!important;height:100vh!important;overflow:hidden!important;background:#000!important;cursor:default!important;}',
    '.ytp-chrome-top,.ytp-chrome-bottom,.ytp-chrome-controls,.ytp-gradient-top,.ytp-gradient-bottom,.ytp-large-play-button,.ytp-cued-thumbnail-overlay,.ytp-cued-thumbnail-overlay-image,.ytp-watermark,.ytp-youtube-button,.ytp-impression-link,.ytp-title,.ytp-title-channel,.ytp-title-text,.ytp-title-beacon,.ytp-show-cards-title,.ytp-share-button,.ytp-watch-later-button,.ytp-button,.ytp-spinner,.ytp-bezel,.ytp-bezel-text-wrapper,.ytp-pause-overlay,.ytp-pause-overlay-container,.ytp-ce-element,.ytp-cards-teaser,.ytp-paid-content-overlay,.ytp-ad-module,.ytp-ad-overlay-container,.ytp-ad-player-overlay,.ytp-ad-image-overlay,.ytp-error,.ytp-error-content-wrap,.ytp-suggested-action,.ytp-player-content,.ytp-iv-video-content,.ytp-endscreen-content,.ytp-videowall-still,.iv-branding,.annotation,ytd-masthead,#masthead-container,#secondary,#below,#comments,#related,#guide,tp-yt-app-drawer,ytd-mini-guide-renderer,ytd-popup-container,ytd-consent-bump-v2-lightbox,ytd-mealbar-promo-renderer,ytd-enforcement-message-view-model,tp-yt-iron-overlay-backdrop{display:none!important;opacity:0!important;visibility:hidden!important;pointer-events:none!important;}',
    'ytd-app,ytd-watch-flexy,#page-manager,#columns,#primary,#primary-inner,#player,#player-container,#player-container-outer,#player-container-inner,#ytd-player,.html5-video-player,.html5-video-container{position:fixed!important;inset:0!important;width:100vw!important;height:100vh!important;max-width:none!important;max-height:none!important;margin:0!important;padding:0!important;background:#000!important;border:0!important;overflow:hidden!important;}',
    '.html5-video-player > :not(.html5-video-container){display:none!important;opacity:0!important;visibility:hidden!important;pointer-events:none!important;}',
    '.html5-video-container{position:fixed!important;inset:0!important;width:100vw!important;height:100vh!important;z-index:2147483640!important;overflow:hidden!important;background:#000!important;}',
    '.html5-video-container > :not(video){display:none!important;opacity:0!important;visibility:hidden!important;pointer-events:none!important;}',
    'video,.video-stream.html5-main-video{position:fixed!important;inset:0!important;top:0!important;left:0!important;width:100vw!important;height:100vh!important;min-width:100vw!important;min-height:100vh!important;object-fit:cover!important;z-index:2147483640!important;background:#000!important;transform:none!important;pointer-events:none!important;}',
    'html:not(.lw-ready) video{opacity:0!important;}',
    'html.lw-ready video{opacity:1!important;transition:opacity 420ms cubic-bezier(0.22,1,0.36,1)!important;}',
    '#litewall-curtain{position:fixed!important;inset:0!important;z-index:2147483645!important;background:#000!important;pointer-events:none!important;opacity:1;transition:opacity 420ms cubic-bezier(0.22,1,0.36,1)!important;}',
    'html.lw-ready #litewall-curtain{opacity:0!important;}',
    '::-webkit-scrollbar{display:none!important;}'
  ].join('');

  function ensureChromeHidden() {
    var root = document.head || document.documentElement;
    if (!root) return;
    if (!document.getElementById('litewall-yt-style')) {
      var st = document.createElement('style');
      st.id = 'litewall-yt-style';
      st.textContent = NUCLEAR_CSS;
      root.appendChild(st);
    }
    if (!document.getElementById('litewall-curtain')) {
      var hostNode = document.body || document.documentElement;
      if (hostNode) {
        var c = document.createElement('div');
        c.id = 'litewall-curtain';
        hostNode.appendChild(c);
      }
    }
    var player = document.querySelector('.html5-video-player');
    if (player) {
      var vc = player.querySelector('.html5-video-container');
      var kids = player.children;
      for (var i = 0; i < kids.length; i++) {
        var el = kids[i];
        if (el === vc || (vc && el.contains(vc)) || el.tagName === 'VIDEO' || el.querySelector('video')) continue;
        el.style.setProperty('display', 'none', 'important');
        el.style.setProperty('opacity', '0', 'important');
        el.style.setProperty('visibility', 'hidden', 'important');
        el.style.setProperty('pointer-events', 'none', 'important');
      }
    }
  }

  function extractStartQuery() {
    try {
      var p = new URLSearchParams(location.search || '');
      var s = p.get('start') || p.get('t');
      if (s && /^\d+$/.test(s)) return '&t=' + s + 's';
    } catch (_) {}
    return '';
  }

  function fallbackToWatch() {
    if (!isEmbed || fellBack || revealed) return;
    var m = location.pathname.match(/\/embed\/([A-Za-z0-9_-]{11})/);
    if (!m || !m[1]) return;
    fellBack = true;
    try {
      location.replace('https://www.youtube.com/watch?v=' + m[1] + '&autoplay=1' + extractStartQuery());
    } catch (_) {
      location.href = 'https://www.youtube.com/watch?v=' + m[1] + '&autoplay=1' + extractStartQuery();
    }
  }

  function bindEnded(v) {
    if (v.__lwEndedBound) return;
    v.__lwEndedBound = true;
    v.addEventListener('ended', function() {
      if (window.__litewallPaused === true) return;
      try { v.currentTime = 0; v.play().catch(function(){}); } catch (_) {}
    });
  }

  function tick() {
    ensureChromeHidden();

    var skip = document.querySelector('.ytp-skip-ad-button,.ytp-ad-skip-button,.ytp-ad-skip-button-modern');
    if (skip) try { skip.click(); } catch (_) {}
    var consent = document.querySelector('form[action*="consent"] button[aria-label*="Accept"], button[aria-label*="Accept all"]');
    if (consent) try { consent.click(); } catch (_) {}

    if (isEmbed && !revealed) {
      var errEl = document.querySelector('.ytp-error,.ytp-error-content-wrap');
      if (errEl) {
        fallbackToWatch();
        return;
      }
    }

    var mp = document.getElementById('movie_player');
    var inAd = mp && (mp.classList.contains('ad-showing') || mp.classList.contains('ad-interrupting'));
    if (mp && !qualitySet && typeof mp.setPlaybackQualityRange === 'function') {
      try {
        mp.setPlaybackQualityRange('hd1080');
        if (typeof mp.setPlaybackQuality === 'function') mp.setPlaybackQuality('hd1080');
        qualitySet = true;
      } catch (_) {}
    }

    var v = document.querySelector('video');
    if (v) {
      bindEnded(v);
      v.loop = true;
      v.playsInline = true;
      if (inAd) {
        v.muted = true;
        if (isFinite(v.duration) && v.duration > 0 && v.currentTime < v.duration - 0.15) {
          try { v.currentTime = v.duration; } catch (_) {}
        }
      } else {
        if (window.__litewallMuted === true && !v.muted) v.muted = true;
        if (window.__litewallMuted === false && v.muted) v.muted = false;
      }
      if (window.__litewallPaused === true) {
        if (!v.paused) try { v.pause(); } catch (_) {}
      } else if (v.paused) {
        v.play().catch(function(){});
      }
      if (!revealed && !inAd && v.readyState >= 2 && v.videoWidth > 0 && v.currentTime > 0 && (!v.paused || window.__litewallPaused === true)) {
        revealed = true;
        if (document.documentElement) document.documentElement.classList.add('lw-ready');
      }
    }

    if (isEmbed && !revealed && Date.now() - startAt >= 3500) {
      fallbackToWatch();
    }
  }

  ensureChromeHidden();
  try {
    var obs = new MutationObserver(function() {
      ensureChromeHidden();
      if (isEmbed && !revealed && document.querySelector('.ytp-error,.ytp-error-content-wrap')) {
        fallbackToWatch();
      }
    });
    if (document.documentElement) {
      obs.observe(document.documentElement, { childList: true, subtree: true });
    }
  } catch (_) {}
  document.addEventListener('DOMContentLoaded', tick);
  window.addEventListener('load', tick);
  setInterval(tick, 200);
})();"#
}

/// Minimal chrome-hiding scrollbar CSS + smooth reveal and pause hook for HTTPS/local HTML wallpapers.
pub fn generic_web_injector_js() -> &'static str {
    r#"(function(){
  if (window.__litewallWebInstalled) return;
  window.__litewallWebInstalled = true;
  var add = function(){
    var root = document.head || document.documentElement;
    if (root && !document.getElementById('litewall-web-style')) {
      var st = document.createElement('style');
      st.id = 'litewall-web-style';
      st.textContent = 'html,body{overflow:hidden!important;background:#000;}html:not(.lw-web-ready) body{opacity:0;}html.lw-web-ready body{opacity:1;transition:opacity 360ms cubic-bezier(0.22,1,0.36,1);}::-webkit-scrollbar{display:none!important;}';
      root.appendChild(st);
    }
  };
  var reveal = function(){
    add();
    if (document.documentElement) document.documentElement.classList.add('lw-web-ready');
  };
  var syncPause = function(){
    var vs = document.querySelectorAll('video');
    for (var i = 0; i < vs.length; i++) {
      var v = vs[i];
      if (window.__litewallPaused === true) {
        if (!v.paused) try { v.pause(); } catch (_) {}
      } else if (window.__litewallPaused === false && v.paused && v.autoplay) {
        v.play().catch(function(){});
      }
    }
  };
  add();
  document.addEventListener('DOMContentLoaded', function(){ reveal(); syncPause(); });
  window.addEventListener('load', function(){ reveal(); syncPause(); });
  setTimeout(reveal, 1200);
  setInterval(syncPause, 500);
})();"#
}

pub fn parse_web_source(input: &str) -> Result<WebWallpaperSource> {
    let extracted = extract_url_candidate(input);
    let raw = extracted.trim();
    if raw.is_empty() {
        return Err(Error::new("URL or HTML file path cannot be empty"));
    }
    if raw.len() > 2048 || has_bad_chars(raw) {
        return Err(Error::new("URL contains invalid characters or is too long"));
    }
    let lower = raw.to_ascii_lowercase();
    for blocked in ["javascript:", "data:", "vbscript:", "blob:", "about:", "file://"] {
        if lower.starts_with(blocked) {
            return Err(Error::new(format!(
                "Unsupported URL scheme ({blocked}) — use https://, http://, or a local .html path"
            )));
        }
    }

    if lower.starts_with("https://") || lower.starts_with("http://") {
        let after_scheme = raw.split_once("://").map(|(_, r)| r).unwrap_or("");
        let authority = after_scheme
            .split(&['/', '?', '#'][..])
            .next()
            .unwrap_or("");
        if authority.is_empty() || authority.contains('@') || authority.contains(' ') {
            return Err(Error::new("Invalid web host in URL"));
        }
        let host = authority.split(':').next().unwrap_or("");
        if host.is_empty() || (!host.contains('.') && !host.eq_ignore_ascii_case("localhost")) {
            return Err(Error::new("URL must include a valid domain or localhost"));
        }
        if let Some((yt_id, start)) = extract_youtube_id(raw) {
            let embed_url = format!("https://www.youtube.com/embed/{yt_id}");
            return Ok(WebWallpaperSource {
                raw_url: raw.to_string(),
                resolved_url: embed_url,
                html_doc: Some(youtube_host_page_html(&yt_id, start)),
                is_youtube: true,
                youtube_id: Some(yt_id.clone()),
                start_secs: start,
                title: format!("YouTube · {yt_id}"),
            });
        }
        let title = if host.len() > 42 {
            format!("{}...", &host[..39])
        } else {
            host.to_string()
        };
        return Ok(WebWallpaperSource {
            raw_url: raw.to_string(),
            resolved_url: raw.to_string(),
            html_doc: None,
            is_youtube: false,
            youtube_id: None,
            start_secs: None,
            title,
        });
    }

    // Local .html / .htm file path (no traversal segments allowed).
    if lower.ends_with(".html") || lower.ends_with(".htm") {
        if raw.contains("..") {
            return Err(Error::new("Local HTML path must not contain '..'"));
        }
        let normalized = raw.replace('\\', "/");
        let uri = if normalized.starts_with('/') {
            format!("file://{normalized}")
        } else {
            format!("file:///{normalized}")
        };
        let title = normalized
            .rsplit('/')
            .next()
            .unwrap_or("Web Wallpaper")
            .to_string();
        return Ok(WebWallpaperSource {
            raw_url: raw.to_string(),
            resolved_url: uri,
            html_doc: None,
            is_youtube: false,
            youtube_id: None,
            start_secs: None,
            title,
        });
    }

    Err(Error::new(
        "Enter an https:// URL, YouTube link, or local .html/.htm file path",
    ))
}


#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WallpaperEngineImportKind {
    Video(std::path::PathBuf),
    Web(std::path::PathBuf),
    SceneExtracted {
        media_path: std::path::PathBuf,
        from_pkg: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WallpaperEngineProject {
    pub title: String,
    pub kind: WallpaperEngineImportKind,
    pub preview: Option<std::path::PathBuf>,
}

fn validate_safe_rel_path(rel: &str) -> Result<std::path::PathBuf> {
    let trimmed = rel.trim();
    if trimmed.is_empty() {
        return Err(Error::new("Wallpaper Engine project path is empty"));
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err(Error::new("Wallpaper Engine project path must be relative"));
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' {
        return Err(Error::new("Wallpaper Engine project path must not include drive"));
    }
    let mut clean = std::path::PathBuf::new();
    for part in trimmed.replace('\\', "/").split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err(Error::new("Wallpaper Engine project path must not contain '..'"));
        }
        clean.push(part);
    }
    if clean.as_os_str().is_empty() {
        return Err(Error::new("Wallpaper Engine project path is empty"));
    }
    Ok(clean)
}

fn is_pkg_extractable_media(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".mp4")
        || lower.ends_with(".webm")
        || lower.ends_with(".gif")
        || lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
}

fn extract_pkg_first_media(pkg_path: &std::path::Path, out_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    const MAX_PKG_BYTES: u64 = 256 * 1024 * 1024;
    let meta = std::fs::metadata(pkg_path).ok()?;
    if meta.len() > MAX_PKG_BYTES || meta.len() < 16 {
        return None;
    }
    let data = std::fs::read(pkg_path).ok()?;
    let read_u32 = |pos: usize| -> Option<u32> {
        let bytes = data.get(pos..pos.checked_add(4)?)?;
        Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    };
    let mut pos = 0usize;
    let magic_len = read_u32(pos)? as usize;
    pos = pos.checked_add(4)?;
    let magic = data.get(pos..pos.checked_add(magic_len)?)?;
    if !magic.starts_with(b"PKGV000") {
        return None;
    }
    pos = pos.checked_add(magic_len)?;
    let count = read_u32(pos)? as usize;
    pos = pos.checked_add(4)?;
    if count == 0 || count > 10_000 {
        return None;
    }
    let mut entries: Vec<(String, usize, usize)> = Vec::new();
    for _ in 0..count {
        let name_len = read_u32(pos)? as usize;
        pos = pos.checked_add(4)?;
        if name_len > 1024 {
            return None;
        }
        let name_bytes = data.get(pos..pos.checked_add(name_len)?)?;
        pos = pos.checked_add(name_len)?;
        let name = std::str::from_utf8(name_bytes).ok()?.to_string();
        let offset = read_u32(pos)? as usize;
        pos = pos.checked_add(4)?;
        let size = read_u32(pos)? as usize;
        pos = pos.checked_add(4)?;
        entries.push((name, offset, size));
    }
    let data_base = pos;
    let best = entries
        .into_iter()
        .filter(|(name, _, size)| {
            *size > 0 && (*size as u64) <= MAX_PKG_BYTES && is_pkg_extractable_media(name)
        })
        .max_by_key(|(_, _, size)| *size)?;
    let (name, offset, size) = best;
    let start = data_base.checked_add(offset)?;
    let end = start.checked_add(size)?;
    let slice = data.get(start..end)?;
    let file_name = std::path::Path::new(&name.replace('\\', "/"))
        .file_name()?
        .to_string_lossy()
        .to_string();
    std::fs::create_dir_all(out_dir).ok()?;
    let target = out_dir.join(file_name);
    std::fs::write(&target, slice).ok()?;
    Some(target)
}

/// Parses a Wallpaper Engine `project.json` directory (`video`, `web`, or `scene`).
/// For `scene` wallpapers, attempts uncompressed `PKGV0001` `.pkg` media extraction and falls back to `preview.*`.
pub fn parse_wallpaper_engine_project(
    dir: &std::path::Path,
    json_text: &str,
) -> Result<WallpaperEngineProject> {
    let val = crate::json::Json::parse(json_text)?;
    let title = val
        .get("title")
        .and_then(crate::json::Json::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            dir.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "Wallpaper Engine Project".into())
        });
    let proj_type = val
        .get("type")
        .and_then(crate::json::Json::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let file_rel = val
        .get("file")
        .and_then(crate::json::Json::as_str)
        .unwrap_or("")
        .trim();
    let preview = val
        .get("preview")
        .and_then(crate::json::Json::as_str)
        .and_then(|p| validate_safe_rel_path(p).ok())
        .map(|rel| dir.join(rel))
        .filter(|p| p.is_file());

    match proj_type.as_str() {
        "video" => {
            let path = dir.join(validate_safe_rel_path(file_rel)?);
            if !path.is_file() {
                return Err(Error::new("Wallpaper Engine video file not found"));
            }
            Ok(WallpaperEngineProject {
                title,
                kind: WallpaperEngineImportKind::Video(path),
                preview,
            })
        }
        "web" => {
            let path = dir.join(validate_safe_rel_path(file_rel)?);
            if !path.is_file() {
                return Err(Error::new("Wallpaper Engine web HTML file not found"));
            }
            Ok(WallpaperEngineProject {
                title,
                kind: WallpaperEngineImportKind::Web(path),
                preview,
            })
        }
        "scene" => {
            let pkg_candidate = if !file_rel.is_empty() && file_rel.to_ascii_lowercase().ends_with(".pkg") {
                validate_safe_rel_path(file_rel).ok().map(|r| dir.join(r))
            } else {
                Some(dir.join("scene.pkg"))
            };
            if let Some(pkg) = pkg_candidate.filter(|p| p.is_file()) {
                if let Some(extracted) =
                    extract_pkg_first_media(&pkg, &dir.join(".litewall-extracted"))
                {
                    return Ok(WallpaperEngineProject {
                        title,
                        kind: WallpaperEngineImportKind::SceneExtracted {
                            media_path: extracted,
                            from_pkg: true,
                        },
                        preview,
                    });
                }
            }
            if let Some(prev) = preview.clone() {
                return Ok(WallpaperEngineProject {
                    title,
                    kind: WallpaperEngineImportKind::SceneExtracted {
                        media_path: prev,
                        from_pkg: false,
                    },
                    preview,
                });
            }
            Err(Error::new(
                "Wallpaper Engine scene has no extractable media or preview image",
            ))
        }
        _ => Err(Error::new(format!(
            "Unsupported Wallpaper Engine project type: {proj_type}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_youtube_variants_into_virtual_host_html() {
        let urls = [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://www.youtube.com/watch?si=abc123&v=dQw4w9WgXcQ&list=PL1234",
            "https://youtu.be/dQw4w9WgXcQ?si=xyz&t=12",
            "https://youtube.com/shorts/dQw4w9WgXcQ",
            "https://m.youtube.com/live/dQw4w9WgXcQ",
            "https://music.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://www.youtube.com/embed/dQw4w9WgXcQ",
            "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ",
            "\"https://www.youtube.com/watch?v=dQw4w9WgXcQ\"",
            "Watch this https://youtu.be/dQw4w9WgXcQ!",
        ];
        for url in urls {
            let src = parse_web_source(url).expect(url);
            assert!(src.is_youtube, "{url}");
            assert_eq!(src.youtube_id.as_deref(), Some("dQw4w9WgXcQ"), "{url}");
            let html = src.html_doc.as_deref().unwrap();
            assert!(html.contains("www.youtube.com/embed/dQw4w9WgXcQ"), "{url}");
            assert!(html.contains("strict-origin-when-cross-origin"), "{url}");
            assert!(html.contains("lw-go"), "{url}");
        }
        let thumbs = youtube_thumbnail_urls("dQw4w9WgXcQ");
        assert_eq!(thumbs[0], "https://i.ytimg.com/vi/dQw4w9WgXcQ/maxresdefault.jpg");
        assert_eq!(thumbs[1], "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg");
        assert_eq!(
            youtube_oembed_url("dQw4w9WgXcQ"),
            "https://www.youtube.com/oembed?url=https://www.youtube.com/watch?v=dQw4w9WgXcQ&format=json"
        );
        let poster_html = youtube_host_page_html_with_poster("dQw4w9WgXcQ", Some(90), true);
        assert!(poster_html.contains("https://litewall.local/poster.png"));
        assert!(poster_html.contains("&start=90"));
        let js = youtube_watch_injector_js();
        assert!(js.contains(".ytp-large-play-button"));
        assert!(js.contains(".ytp-youtube-button"));
        assert!(js.contains(".html5-video-player > :not(.html5-video-container)"));
        assert!(js.contains("litewall-curtain"));
        assert!(js.contains("__litewallPaused"));
        assert!(js.contains("3500"));
        let with_start = parse_web_source("https://youtu.be/dQw4w9WgXcQ?t=1m30s").unwrap();
        assert_eq!(with_start.start_secs, Some(90));
        assert!(with_start.html_doc.unwrap().contains("&start=90"));
    }

    #[test]
    fn parses_https_and_local_html_and_rejects_dangerous_schemes() {
        let web = parse_web_source("https://example.com/shader").unwrap();
        assert!(!web.is_youtube);
        assert!(web.html_doc.is_none());
        assert_eq!(web.title, "example.com");

        let local = parse_web_source(r"C:\Walls\clock.html").unwrap();
        assert_eq!(local.resolved_url, "file:///C:/Walls/clock.html");
        assert_eq!(local.title, "clock.html");

        for bad in [
            "",
            "javascript:alert(1)",
            "data:text/html,<h1>x</h1>",
            "vbscript:msgbox(1)",
            "file:///C:/Windows/System32/calc.exe",
            "https://user:pass@example.com/",
            "https://notahost",
            r"C:\Walls\..\secret.html",
            "ftp://example.com/a",
        ] {
            assert!(parse_web_source(bad).is_err(), "should reject: {bad}");
        }
    }

    #[test]
    fn parses_wallpaper_engine_video_web_and_pkg_scene_projects() {
        let base = std::env::temp_dir().join(format!("lw-we-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        // Video project
        let vid_dir = base.join("vid");
        std::fs::create_dir_all(&vid_dir).unwrap();
        let vid_file = vid_dir.join("loop.mp4");
        std::fs::write(&vid_file, b"mp4").unwrap();
        let pv = parse_wallpaper_engine_project(
            &vid_dir,
            r#"{"title":"Rain Loop","type":"video","file":"loop.mp4","preview":"preview.jpg"}"#,
        )
        .unwrap();
        assert_eq!(pv.title, "Rain Loop");
        assert_eq!(pv.kind, WallpaperEngineImportKind::Video(vid_file));

        // Web project
        let web_dir = base.join("web");
        std::fs::create_dir_all(&web_dir).unwrap();
        let web_file = web_dir.join("index.html");
        std::fs::write(&web_file, b"<html></html>").unwrap();
        let pw = parse_wallpaper_engine_project(
            &web_dir,
            r#"{"title":"Shader Clock","type":"web","file":"index.html"}"#,
        )
        .unwrap();
        assert_eq!(pw.kind, WallpaperEngineImportKind::Web(web_file));

        // Scene project with uncompressed PKGV0001 .pkg media extraction
        let sc_dir = base.join("scene");
        std::fs::create_dir_all(&sc_dir).unwrap();
        let payload = b"FAKE_MP4_PAYLOAD_0123456789";
        let mut pkg = Vec::new();
        let magic = b"PKGV0001";
        pkg.extend_from_slice(&(magic.len() as u32).to_le_bytes());
        pkg.extend_from_slice(magic);
        pkg.extend_from_slice(&1u32.to_le_bytes());
        let name = b"materials/bg.mp4";
        pkg.extend_from_slice(&(name.len() as u32).to_le_bytes());
        pkg.extend_from_slice(name);
        pkg.extend_from_slice(&0u32.to_le_bytes());
        pkg.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        pkg.extend_from_slice(payload);
        std::fs::write(sc_dir.join("scene.pkg"), &pkg).unwrap();
        let ps = parse_wallpaper_engine_project(
            &sc_dir,
            r#"{"title":"Pkg Scene","type":"scene","file":"scene.pkg"}"#,
        )
        .unwrap();
        match ps.kind {
            WallpaperEngineImportKind::SceneExtracted {
                media_path,
                from_pkg,
            } => {
                assert!(from_pkg);
                assert_eq!(std::fs::read(&media_path).unwrap(), payload);
            }
            other => panic!("unexpected kind: {other:?}"),
        }

        // Shader-only scene falls back to preview.*
        let fb_dir = base.join("scene_fb");
        std::fs::create_dir_all(&fb_dir).unwrap();
        let prev = fb_dir.join("preview.gif");
        std::fs::write(&prev, b"GIF89a").unwrap();
        let pf = parse_wallpaper_engine_project(
            &fb_dir,
            r#"{"title":"Shader Only","type":"scene","file":"scene.pkg","preview":"preview.gif"}"#,
        )
        .unwrap();
        assert_eq!(
            pf.kind,
            WallpaperEngineImportKind::SceneExtracted {
                media_path: prev,
                from_pkg: false
            }
        );

        // Path traversal rejected
        assert!(parse_wallpaper_engine_project(
            &vid_dir,
            r#"{"title":"Bad","type":"video","file":"../secret.mp4"}"#
        )
        .is_err());

        let _ = std::fs::remove_dir_all(&base);
    }
}

