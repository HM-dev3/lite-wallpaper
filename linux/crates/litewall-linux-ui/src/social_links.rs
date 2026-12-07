//! Immutable registry for official social profiles and curated wallpaper download sites.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SocialPlatform {
    Github,
    Telegram,
    X,
    Instagram,
    Tiktok,
    Facebook,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SocialLink {
    pub platform: SocialPlatform,
    pub name: &'static str,
    pub subtitle: &'static str,
    pub url: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WallpaperSource {
    pub name: &'static str,
    pub subtitle: &'static str,
    pub url: &'static str,
}

pub struct WallpaperSources;

impl WallpaperSources {
    #[allow(non_upper_case_globals)]
    pub const all: [WallpaperSource; 2] = [
        WallpaperSource {
            name: "WallpaperWaves",
            subtitle: "wallpaperwaves.com",
            url: "https://wallpaperwaves.com/",
        },
        WallpaperSource {
            name: "MotionBGs",
            subtitle: "motionbgs.com",
            url: "https://motionbgs.com/",
        },
    ];
}

pub struct SocialLinks;

impl SocialLinks {
    #[allow(non_upper_case_globals)]
    pub const all: [SocialLink; 6] = [
        SocialLink {
            platform: SocialPlatform::Github,
            name: "GitHub",
            subtitle: "@HM-dev3",
            url: "https://github.com/HM-dev3",
        },
        SocialLink {
            platform: SocialPlatform::Telegram,
            name: "Telegram",
            subtitle: "@hasib_on",
            url: "https://t.me/hasib_on",
        },
        SocialLink {
            platform: SocialPlatform::X,
            name: "X",
            subtitle: "@hasib_on",
            url: "https://x.com/hasib_on",
        },
        SocialLink {
            platform: SocialPlatform::Instagram,
            name: "Instagram",
            subtitle: "@hasib_on_",
            url: "https://www.instagram.com/hasib_on_?jplx=MTV6bnNvMDF1c3V1cA==",
        },
        SocialLink {
            platform: SocialPlatform::Tiktok,
            name: "TikTok",
            subtitle: "@hasib_on",
            url: "https://tiktok.com/@hasib_on",
        },
        SocialLink {
            platform: SocialPlatform::Facebook,
            name: "Facebook",
            subtitle: "Facebook",
            url: "https://www.facebook.com/share/19vHjuY2Ys/",
        },
    ];
}

#[cfg(test)]
mod tests {
    use super::{SocialLinks, WallpaperSources};

    #[test]
    fn all_external_urls_are_safe() {
        for link in SocialLinks::all {
            assert!(litewall_core::build::safe_link(link.url));
        }
        for src in WallpaperSources::all {
            assert!(litewall_core::build::safe_link(src.url));
        }
    }
}
