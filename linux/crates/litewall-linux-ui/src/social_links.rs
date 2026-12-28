//! Immutable registry for official social profiles and curated wallpaper download sites.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SocialPlatform {
    Github,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SupportLink {
    pub name: &'static str,
    pub label: &'static str,
    pub subtitle: &'static str,
    pub url: &'static str,
}

pub const SUPPORT_LINK: SupportLink = SupportLink {
    name: "Support Lite Wallpaper",
    label: "Support ↗",
    subtitle: "buymeacoffee.com/Lite.Wallpaper",
    url: "https://buymeacoffee.com/Lite.Wallpaper",
};

#[allow(dead_code)]
pub const YOUTUBE_CHANNEL_LINK: SupportLink = SupportLink {
    name: "Help & YouTube Guides",
    label: "Help ↗",
    subtitle: "youtube.com/@Hasib_on",
    url: "https://www.youtube.com/@Hasib_on",
};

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
    pub const all: [SocialLink; 5] = [
        SocialLink {
            platform: SocialPlatform::Github,
            name: "GitHub",
            subtitle: "@HM-dev3",
            url: "https://github.com/HM-dev3",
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
    use super::{SocialLinks, WallpaperSources, SUPPORT_LINK};

    #[test]
    fn all_external_urls_are_safe() {
        for link in SocialLinks::all {
            assert!(litewall_core::build::safe_link(link.url));
        }
        for src in WallpaperSources::all {
            assert!(litewall_core::build::safe_link(src.url));
        }
    }

    #[test]
    fn support_link_is_exact_safe_and_separate_from_social_links() {
        assert_eq!(SUPPORT_LINK.url, "https://buymeacoffee.com/Lite.Wallpaper");
        assert!(litewall_core::build::safe_link(SUPPORT_LINK.url));
        assert!(!SocialLinks::all.iter().any(|link| link.url == SUPPORT_LINK.url));
    }

    #[test]
    fn registry_has_all_five_profiles_in_order() {
        assert_eq!(SocialLinks::all.len(), 5);
        let names = SocialLinks::all.map(|link| link.name);
        assert_eq!(names, ["GitHub", "X", "Instagram", "TikTok", "Facebook"]);
    }

    #[test]
    fn youtube_channel_link_is_exact_safe_and_separate_from_social_links() {
        use super::YOUTUBE_CHANNEL_LINK;
        assert_eq!(
            YOUTUBE_CHANNEL_LINK.url,
            "https://www.youtube.com/@Hasib_on"
        );
        assert!(litewall_core::build::safe_link(YOUTUBE_CHANNEL_LINK.url));
        assert!(!SocialLinks::all
            .iter()
            .any(|link| link.url == YOUTUBE_CHANNEL_LINK.url));
    }
}
