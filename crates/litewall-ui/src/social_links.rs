//! Central, immutable registry for the official social profiles.
//!
//! This is the single source of truth for profile names, handles and URLs.
//! The UI maps `platform` to a monochrome icon; the registry stores no icons.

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
    label: "Support",
    subtitle: "buymeacoffee.com/Lite.Wallpaper",
    url: "https://buymeacoffee.com/Lite.Wallpaper",
};

pub const YOUTUBE_CHANNEL_LINK: SupportLink = SupportLink {
    name: "Subscribe on YouTube",
    label: "Subscribe on YouTube",
    subtitle: "youtube.com/@Hasib_on",
    url: "https://www.youtube.com/@Hasib_on",
};

pub const DISCORD_COMMUNITY_LINK: SupportLink = SupportLink {
    name: "Discord Community",
    label: "Join Discord",
    subtitle: "discord.gg/mwfHqfJZp",
    url: "https://discord.gg/mwfHqfJZp",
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
    // Kept as `all` to match the requested registry API; the array is immutable.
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

    #[cfg(test)]
    pub fn find(platform: SocialPlatform) -> Option<&'static SocialLink> {
        Self::all.iter().find(|link| link.platform == platform)
    }
}

#[cfg(test)]
mod tests {
    use super::{SocialLink, SocialLinks, SocialPlatform};

    fn expected() -> [(&'static str, &'static str, &'static str); 5] {
        [
            ("GitHub", "@HM-dev3", "https://github.com/HM-dev3"),
            ("X", "@hasib_on", "https://x.com/hasib_on"),
            (
                "Instagram",
                "@hasib_on_",
                "https://www.instagram.com/hasib_on_?jplx=MTV6bnNvMDF1c3V1cA==",
            ),
            ("TikTok", "@hasib_on", "https://tiktok.com/@hasib_on"),
            (
                "Facebook",
                "Facebook",
                "https://www.facebook.com/share/19vHjuY2Ys/",
            ),
        ]
    }

    #[test]
    fn registry_has_all_five_profiles_in_order_with_exact_data() {
        assert_eq!(SocialLinks::all.len(), 5);
        for (index, (name, subtitle, url)) in expected().into_iter().enumerate() {
            let link = SocialLinks::all[index];
            assert_eq!(link.name, name);
            assert_eq!(link.subtitle, subtitle);
            assert_eq!(link.url, url);
        }
    }

    #[test]
    fn registry_is_immutable_by_construction_and_find_is_consistent() {
        // The registry is a const array of Copy values; there is no mutable
        // global or setter. A local copy can be inspected without changing it.
        let copy: [SocialLink; 5] = SocialLinks::all;
        assert_eq!(copy, SocialLinks::all);
        for link in SocialLinks::all {
            assert_eq!(SocialLinks::find(link.platform), Some(&link));
        }
    }

    #[test]
    fn profile_urls_are_unique() {
        let mut urls = SocialLinks::all.map(|link| link.url);
        urls.sort_unstable();
        for pair in urls.windows(2) {
            assert_ne!(pair[0], pair[1]);
        }
    }

    #[test]
    fn every_profile_url_passes_the_external_link_guard() {
        for link in SocialLinks::all {
            assert!(litewall_core::build::safe_link(link.url), "{}", link.url);
        }
    }

    #[test]
    fn instagram_query_parameter_is_preserved_exactly() {
        let link = SocialLinks::find(SocialPlatform::Instagram).expect("instagram");
        assert_eq!(
            link.url,
            "https://www.instagram.com/hasib_on_?jplx=MTV6bnNvMDF1c3V1cA=="
        );
    }

    #[test]
    fn wallpaper_download_sources_are_exact_and_safe() {
        use super::WallpaperSources;
        assert_eq!(WallpaperSources::all.len(), 2);
        assert_eq!(
            WallpaperSources::all[0].url,
            "https://wallpaperwaves.com/"
        );
        assert_eq!(WallpaperSources::all[1].url, "https://motionbgs.com/");
        for src in WallpaperSources::all {
            assert!(litewall_core::build::safe_link(src.url), "{}", src.url);
        }
        assert_ne!(WallpaperSources::all[0].url, WallpaperSources::all[1].url);
    }

    #[test]
    fn support_link_is_exact_safe_and_separate_from_social_links() {
        use super::SUPPORT_LINK;
        assert_eq!(SUPPORT_LINK.url, "https://buymeacoffee.com/Lite.Wallpaper");
        assert!(litewall_core::build::safe_link(SUPPORT_LINK.url));
        assert!(!SocialLinks::all.iter().any(|link| link.url == SUPPORT_LINK.url));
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

    #[test]
    fn discord_community_link_is_exact_safe_and_separate_from_social_links() {
        use super::DISCORD_COMMUNITY_LINK;
        assert_eq!(
            DISCORD_COMMUNITY_LINK.url,
            "https://discord.gg/mwfHqfJZp"
        );
        assert!(litewall_core::build::safe_link(DISCORD_COMMUNITY_LINK.url));
        assert!(!SocialLinks::all
            .iter()
            .any(|link| link.url == DISCORD_COMMUNITY_LINK.url));
    }
}
