// Cloudflare Worker — Lite Wallpaper Release Update Feed
// Deploy to Cloudflare Workers (free tier) and point release/identity.json
// ("update_url") at your deployed *.workers.dev or custom domain URL.
//
// Optional Cloudflare environment variables for instant override / announcement testing:
//   OVERRIDE_VERSION = "2.2.0"
//   OVERRIDE_URL     = "https://github.com/HM-dev3/lite-wallpaper/releases/latest"
//   OVERRIDE_NOTES   = "Optional release summary shown inside the Windows tray toast"

const GITHUB_LATEST =
  "https://api.github.com/repos/HM-dev3/lite-wallpaper/releases/latest";
const FALLBACK_DOWNLOAD_URL =
  "https://github.com/HM-dev3/lite-wallpaper/releases/latest";

export default {
  async fetch(request, env) {
    if (request.method !== "GET" && request.method !== "HEAD") {
      return new Response("Method Not Allowed", { status: 405 });
    }

    if (env && env.OVERRIDE_VERSION) {
      return jsonResponse({
        version: String(env.OVERRIDE_VERSION).trim(),
        url: String(env.OVERRIDE_URL || FALLBACK_DOWNLOAD_URL).trim(),
        notes: String(env.OVERRIDE_NOTES || "New release available.").trim(),
      });
    }

    const res = await fetch(GITHUB_LATEST, {
      headers: {
        "User-Agent": "LiteWallpaper-Cloudflare-Update-Worker",
        Accept: "application/vnd.github+json",
      },
      cf: { cacheEverything: true, cacheTtl: 300 },
    });

    if (!res.ok) {
      return new Response(JSON.stringify({ error: `Upstream HTTP ${res.status}` }), {
        status: 502,
        headers: { "content-type": "application/json; charset=utf-8" },
      });
    }

    const gh = await res.json();
    if (!gh || gh.draft || gh.prerelease) {
      return new Response(JSON.stringify({ error: "No public release" }), {
        status: 404,
        headers: { "content-type": "application/json; charset=utf-8" },
      });
    }

    const version = String(gh.tag_name || "").replace(/^[vV]/, "").trim();
    const url = String(gh.html_url || FALLBACK_DOWNLOAD_URL).trim();
    const firstLine = String(gh.body || "")
      .split(/\r?\n/)
      .map((l) => l.replace(/^[#*\->\s]+/, "").trim())
      .find(Boolean) || "";

    return jsonResponse({
      version,
      url,
      notes: firstLine.slice(0, 120),
      published_at: gh.published_at || null,
    });
  },
};

function jsonResponse(payload) {
  return new Response(JSON.stringify(payload), {
    status: 200,
    headers: {
      "content-type": "application/json; charset=utf-8",
      "cache-control": "public, max-age=300",
    },
  });
}
