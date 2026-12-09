//! Pure DIP geometry: no HWND, settings, IPC or library operations.

use crate::social_links::{SocialLinks, WallpaperSources};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        self.w > 0.0
            && self.h > 0.0
            && x >= self.x
            && y >= self.y
            && x < self.right()
            && y < self.bottom()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Shell,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy)]
pub struct Placement {
    pub id: i32,
    pub pane: Pane,
    pub rect: Rect,
    pub visible: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Scene {
    pub width: f32,
    pub height: f32,
    pub footer_y: f32,
    pub preview_height: f32,
    pub center_height: f32,
    pub right_height: f32,
    pub library_title_y: f32,
    pub search_y: f32,
    pub list_y: f32,
    pub list_h: f32,
    pub playlist_list_rect: Rect,
    pub sidebar: Rect,
    pub center: Rect,
    pub right: Rect,
    pub footer: Rect,
    pub preview: Rect,
    pub information: Rect,
    pub controls: Vec<Placement>,
}

pub const PAGE_WALLPAPER: i32 = 0;
pub const PAGE_PLAYLISTS: i32 = 1;
pub const PAGE_PREFERENCES: i32 = 2;
pub const INSPECTOR_TAB_PLAYBACK: i32 = 0;
pub const INSPECTOR_TAB_ADJUST: i32 = 1;
pub const SOCIAL_BUTTON_BASE: i32 = 300;
pub const WALLPAPER_SOURCE_BASE: i32 = 320;
pub const UPDATE_BUTTON: i32 = 295;
pub const LIBRARY_ROW_HEIGHT: f32 = 68.0;
pub const PLAYLIST_ROW_HEIGHT: f32 = 36.0;

pub fn layout(width: f32, height: f32, page: i32, inspector_tab: i32) -> Scene {
    let footer_h = 72.0;
    let margin = 20.0;
    let col_gap = 16.0;
    let content_top = 56.0;
    let side = (width * 0.19).clamp(248.0, 286.0);
    let footer_y = height - footer_h;
    let content_h = footer_y - content_top - 14.0;
    let main_x = side + margin;
    let main_w = width - side - 2.0 * margin;
    let rw = if page == PAGE_WALLPAPER {
        (width * 0.25).clamp(316.0, 360.0)
    } else if page == PAGE_PLAYLISTS {
        (main_w * 0.37).clamp(290.0, 380.0)
    } else {
        (main_w - col_gap) / 2.0
    };
    let cw = main_w - col_gap - rw;

    let mut scene = Scene {
        width,
        height,
        footer_y,
        sidebar: Rect::new(0.0, 0.0, side, footer_y),
        center: Rect::new(main_x, content_top, cw, content_h),
        right: Rect::new(main_x + cw + col_gap, content_top, rw, content_h),
        footer: Rect::new(0.0, footer_y, width, footer_h),
        ..Default::default()
    };

    let mut put = |id: i32, pane: Pane, x: f32, y: f32, w: f32, h: f32| {
        scene.controls.push(Placement {
            id,
            pane,
            rect: Rect::new(x, y, w, h),
            visible: id != UPDATE_BUTTON,
        });
    };

    // Left sidebar navigation
    let nav_y = 66.0;
    let nav_h = 34.0;
    for index in 0..3 {
        put(
            180 + index,
            Pane::Shell,
            12.0,
            nav_y + index as f32 * (nav_h + 4.0),
            side - 24.0,
            nav_h,
        );
    }

    // Library header + compact search/sort row + 3-way filter bar
    scene.library_title_y = 200.0;
    scene.search_y = 224.0;
    let inner_side = side - 28.0;
    let sort_w = (inner_side * 0.37).clamp(80.0, 98.0);
    let search_w = inner_side - sort_w - 6.0;
    put(140, Pane::Shell, 14.0, scene.search_y, search_w, 32.0);
    put(
        141,
        Pane::Shell,
        14.0 + search_w + 6.0,
        scene.search_y,
        sort_w,
        32.0,
    );

    let filter_y = scene.search_y + 38.0;
    let filter_w = (inner_side - 8.0) / 3.0;
    for index in 0..3 {
        put(
            196 + index,
            Pane::Shell,
            14.0 + index as f32 * (filter_w + 4.0),
            filter_y,
            filter_w,
            28.0,
        );
    }

    // Library list + bottom action bar + primary Add button
    let list_y = filter_y + 36.0;
    let utility_y = footer_y - 92.0;
    let list_room = (utility_y - 8.0 - list_y).max(68.0);
    let full_rows = (list_room / LIBRARY_ROW_HEIGHT) as i32;
    let list_h = if full_rows > 0 {
        full_rows as f32 * LIBRARY_ROW_HEIGHT
    } else {
        list_room
    };
    scene.list_y = list_y;
    scene.list_h = list_h;
    put(110, Pane::Shell, 14.0, list_y, inner_side, list_h);

    let util_w = (inner_side - 24.0) / 5.0;
    for (idx, id) in [142, 143, 144, 145, 111].into_iter().enumerate() {
        put(
            id,
            Pane::Shell,
            14.0 + idx as f32 * (util_w + 6.0),
            utility_y,
            util_w,
            28.0,
        );
    }
    put(100, Pane::Shell, 14.0, footer_y - 54.0, inner_side, 38.0);
    // Optional glowing update notification badge positioned dynamically in top header
    put(UPDATE_BUTTON, Pane::Shell, main_x + main_w - 118.0, 17.0, 118.0, 26.0);

    // Center & Right panes per page (aligned top and bottom across both columns)
    let panel_h = (content_h - 4.0).max(200.0);
    if page == PAGE_WALLPAPER {
        let info_h = 68.0;
        let gap_v = 12.0;
        let preview_h = (panel_h - info_h - gap_v).max(200.0);
        scene.preview_height = preview_h;
        scene.preview = Rect::new(0.0, 0.0, cw - 2.0, preview_h);
        scene.information = Rect::new(0.0, preview_h + gap_v, cw - 2.0, info_h);
        scene.center_height = content_h;

        // Unified full-height right inspector card with top segmented switcher
        let pad = 16.0;
        let iw = (rw - 2.0) - 2.0 * pad;
        let tab_w = (iw - 8.0) / 2.0;
        put(270, Pane::Right, pad + 3.0, 17.0, tab_w, 26.0);
        put(271, Pane::Right, pad + 5.0 + tab_w, 17.0, tab_w, 26.0);

        if inspector_tab == INSPECTOR_TAB_ADJUST {
            for index in 0..5 {
                let row_y = 96.0 + index as f32 * 34.0;
                put(
                    130 + index,
                    Pane::Right,
                    pad + 80.0,
                    row_y,
                    iw - 128.0,
                    26.0,
                );
                put(
                    225 + index,
                    Pane::Right,
                    pad + iw - 42.0,
                    row_y,
                    42.0,
                    26.0,
                );
            }
            put(135, Pane::Right, pad, 268.0, iw, 30.0);

            put(260, Pane::Right, pad, 354.0, iw, 28.0);
            put(262, Pane::Right, pad + iw - 54.0, 388.0, 54.0, 20.0);
            put(261, Pane::Right, pad, 408.0, iw, 24.0);
            put(263, Pane::Right, pad, 438.0, iw, 28.0);
            put(264, Pane::Right, pad, 472.0, iw, 28.0);
        } else {
            put(104, Pane::Right, pad, 110.0, iw, 32.0);
            put(255, Pane::Right, pad, 168.0, iw, 32.0);
            let fit_w = (iw - 18.0) / 4.0;
            for (index, id) in [245, 246, 247, 254].into_iter().enumerate() {
                put(
                    id,
                    Pane::Right,
                    pad + index as f32 * (fit_w + 6.0),
                    226.0,
                    fit_w,
                    50.0,
                );
            }

            put(272, Pane::Right, pad + iw - 108.0, 332.0, 38.0, 24.0);
            put(249, Pane::Right, pad + iw - 64.0, 332.0, 64.0, 24.0);
            put(248, Pane::Right, pad, 362.0, iw, 26.0);
            let fps_w = (iw - 18.0) / 4.0;
            for index in 0..4 {
                put(
                    256 + index,
                    Pane::Right,
                    pad + index as f32 * (fps_w + 6.0),
                    426.0,
                    fps_w,
                    30.0,
                );
            }
            let dl_w = (iw - 8.0) / 2.0;
            for index in 0..WallpaperSources::all.len() as i32 {
                put(
                    WALLPAPER_SOURCE_BASE + index,
                    Pane::Right,
                    pad + index as f32 * (dl_w + 8.0),
                    484.0,
                    dl_w,
                    26.0,
                );
            }
        }
        scene.right_height = content_h;
    } else if page == PAGE_PLAYLISTS {
        let pad = 18.0;
        let iw = (cw - 2.0) - 2.0 * pad;
        let third = (iw - 16.0) / 3.0;
        put(148, Pane::Center, pad, 60.0, iw * 0.54 - 4.0, 32.0);
        put(
            149,
            Pane::Center,
            pad + iw * 0.54 + 4.0,
            60.0,
            iw * 0.46 - 4.0,
            32.0,
        );
        put(150, Pane::Center, pad, 100.0, third, 32.0);
        put(151, Pane::Center, pad + third + 8.0, 100.0, third, 32.0);
        put(
            152,
            Pane::Center,
            pad + 2.0 * (third + 8.0),
            100.0,
            third,
            32.0,
        );
        let items_btn_y = panel_h - 50.0;
        let list_rect = Rect::new(pad, 144.0, iw, (items_btn_y - 12.0 - 144.0).max(120.0));
        scene.playlist_list_rect = list_rect;
        put(
            153,
            Pane::Center,
            list_rect.x,
            list_rect.y,
            list_rect.w,
            list_rect.h,
        );
        let quarter = (iw - 18.0) / 4.0;
        for (idx, id) in [154, 155, 156, 157].into_iter().enumerate() {
            put(
                id,
                Pane::Center,
                pad + idx as f32 * (quarter + 6.0),
                items_btn_y,
                quarter,
                32.0,
            );
        }
        scene.center_height = content_h;

        // Right column: full-height Playback & Rotation workbench aligned top and bottom
        let rpad = 18.0;
        let riw = (rw - 2.0) - 2.0 * rpad;
        put(158, Pane::Right, rpad, 168.0, 108.0, 32.0);
        put(159, Pane::Right, rpad + 116.0, 168.0, riw - 116.0, 32.0);
        put(160, Pane::Right, rpad, 230.0, riw, 32.0);
        put(161, Pane::Right, rpad, 268.0, riw, 32.0);

        let prev_next_y = panel_h - 50.0;
        let play_y = prev_next_y - 46.0;
        let half = (riw - 8.0) / 2.0;
        put(162, Pane::Right, rpad, play_y, riw, 38.0);
        put(163, Pane::Right, rpad, prev_next_y, half, 32.0);
        put(164, Pane::Right, rpad + half + 8.0, prev_next_y, half, 32.0);
        scene.right_height = content_h;
    } else {
        let _ = PAGE_PREFERENCES;
        let pad = 18.0;
        let iw = (cw - 2.0) - 2.0 * pad;
        let chalf = (iw - 10.0) / 2.0;
        // Card 1: Behavior, Hotkeys & Startup (0..240)
        put(146, Pane::Center, pad, 50.0, chalf, 28.0);
        put(147, Pane::Center, pad + chalf + 10.0, 50.0, chalf, 28.0);
        put(114, Pane::Center, pad, 98.0, chalf, 28.0);
        put(115, Pane::Center, pad + chalf + 10.0, 98.0, chalf, 28.0);
        put(116, Pane::Center, pad, 146.0, chalf, 28.0);
        put(117, Pane::Center, pad + chalf + 10.0, 146.0, chalf, 28.0);
        let hk_w = ((iw - 8.0) * 0.58).round();
        let scheme_w = iw - 8.0 - hk_w;
        put(280, Pane::Center, pad, 203.0, hk_w, 28.0);
        put(286, Pane::Center, pad + hk_w + 8.0, 203.0, scheme_w, 28.0);

        // Card 2: Smart Automation (250..514)
        let edit_w = (iw - 144.0).max(120.0);
        put(287, Pane::Center, pad, 302.0, edit_w, 28.0);
        put(288, Pane::Center, pad + edit_w + 6.0, 302.0, 64.0, 28.0);
        put(281, Pane::Center, pad + edit_w + 76.0, 302.0, 68.0, 28.0);

        let mode_w = ((iw - 16.0) * 0.46).round();
        let hour_w = (iw - mode_w - 16.0) / 2.0;
        put(282, Pane::Center, pad, 353.0, mode_w, 28.0);
        put(285, Pane::Center, pad + mode_w + 8.0, 353.0, hour_w, 28.0);
        put(
            289,
            Pane::Center,
            pad + mode_w + 16.0 + hour_w,
            353.0,
            hour_w,
            28.0,
        );

        let slot_btn_w = (chalf - 34.0).max(80.0);
        put(283, Pane::Center, pad, 404.0, slot_btn_w, 28.0);
        put(290, Pane::Center, pad + slot_btn_w + 6.0, 404.0, 28.0, 28.0);
        let night_x = pad + chalf + 10.0;
        put(284, Pane::Center, night_x, 404.0, slot_btn_w, 28.0);
        put(
            291,
            Pane::Center,
            night_x + slot_btn_w + 6.0,
            404.0,
            28.0,
            28.0,
        );
        scene.center_height = 514.0;

        let rpad = 18.0;
        let riw = (rw - 2.0) - 2.0 * rpad;
        put(190, Pane::Right, rpad, 56.0, riw, 30.0);
        put(168, Pane::Right, rpad, 92.0, riw, 36.0);
        let third = (riw - 16.0) / 3.0;
        for (idx, id) in [165, 166, 170].into_iter().enumerate() {
            put(
                id,
                Pane::Right,
                rpad + idx as f32 * (third + 8.0),
                136.0,
                third,
                30.0,
            );
        }
        let quarter = (riw - 18.0) / 4.0;
        for (idx, id) in [171, 172, 173, 174].into_iter().enumerate() {
            put(
                id,
                Pane::Right,
                rpad + idx as f32 * (quarter + 6.0),
                174.0,
                quarter,
                30.0,
            );
        }

        let item_w = (riw - 10.0) / 2.0;
        for (index, _) in SocialLinks::all.iter().enumerate() {
            let col = (index % 2) as f32;
            let row = (index / 2) as f32;
            put(
                SOCIAL_BUTTON_BASE + index as i32,
                Pane::Right,
                rpad + col * (item_w + 10.0),
                274.0 + row * 44.0,
                item_w,
                38.0,
            );
        }
        for (index, _) in WallpaperSources::all.iter().enumerate() {
            let col = (index % 2) as f32;
            put(
                WALLPAPER_SOURCE_BASE + index as i32,
                Pane::Right,
                rpad + col * (item_w + 10.0),
                460.0,
                item_w,
                40.0,
            );
        }
        scene.right_height = 510.0;
    }

    // Footer transport bar (aligned cleanly right-to-left)
    let foot_btn_y = footer_y + 17.0;
    let refresh_x = width - 20.0 - 38.0;
    let stop_x = refresh_x - 8.0 - 96.0;
    let pause_x = stop_x - 8.0 - 92.0;
    let apply_x = pause_x - 8.0 - 118.0;
    let status_w = (apply_x - 16.0 - 100.0).max(120.0);

    put(108, Pane::Shell, 100.0, footer_y + 15.0, status_w, 20.0);
    put(109, Pane::Shell, 100.0, footer_y + 37.0, status_w, 20.0);
    put(101, Pane::Shell, apply_x, foot_btn_y, 118.0, 38.0);
    put(102, Pane::Shell, pause_x, foot_btn_y, 92.0, 38.0);
    put(103, Pane::Shell, stop_x, foot_btn_y, 96.0, 38.0);
    put(175, Pane::Shell, refresh_x, foot_btn_y, 38.0, 38.0);

    scene
}

#[cfg(test)]
mod tests {
    use super::{layout, Pane, INSPECTOR_TAB_ADJUST, INSPECTOR_TAB_PLAYBACK, PAGE_WALLPAPER};

    #[test]
    fn panes_fit_default_minimum_and_large_windows() {
        for (width, height) in [(1100.0, 660.0), (1580.0, 900.0), (1920.0, 1080.0)] {
            for page in 0..3 {
                let tabs = if page == PAGE_WALLPAPER {
                    &[INSPECTOR_TAB_PLAYBACK, INSPECTOR_TAB_ADJUST][..]
                } else {
                    &[0][..]
                };
                for &tab in tabs {
                    let scene = layout(width, height, page, tab);
                    assert!(scene.sidebar.right() <= width);
                    assert!(scene.center.x >= scene.sidebar.right());
                    assert!(scene.center.w > 0.0);
                    assert_eq!(scene.center.y, scene.right.y);
                    assert_eq!(scene.center.h, scene.right.h);
                    assert!(scene.right.right() <= width + 0.01);
                    assert!(scene.right.w > 0.0);
                    assert_eq!(scene.footer.bottom(), height);
                    for placement in &scene.controls {
                        if placement.pane == Pane::Shell {
                            assert!(
                                placement.rect.right() <= width + 0.01,
                                "{width}x{height} page {page} tab {tab} id {}",
                                placement.id
                            );
                            assert!(
                                placement.rect.bottom() <= height + 0.01,
                                "{width}x{height} page {page} tab {tab} id {}",
                                placement.id
                            );
                        } else if placement.pane == Pane::Center {
                            assert!(
                                placement.rect.right() <= scene.center.w + 0.01,
                                "{width}x{height} page {page} tab {tab} center id {}",
                                placement.id
                            );
                            assert!(
                                placement.rect.bottom() <= scene.center_height + 0.01,
                                "{width}x{height} page {page} tab {tab} center id {}",
                                placement.id
                            );
                        } else if placement.pane == Pane::Right {
                            assert!(
                                placement.rect.right() <= scene.right.w + 0.01,
                                "{width}x{height} page {page} tab {tab} right id {}",
                                placement.id
                            );
                            assert!(
                                placement.rect.bottom() <= scene.right_height + 0.01,
                                "{width}x{height} page {page} tab {tab} right id {}",
                                placement.id
                            );
                        }
                    }
                    for (i, a) in scene.controls.iter().enumerate() {
                        if !a.visible {
                            continue;
                        }
                        for b in &scene.controls[i + 1..] {
                            if !b.visible || a.pane != b.pane {
                                continue;
                            }
                            let overlap_x =
                                a.rect.x < b.rect.right() - 0.5 && b.rect.x < a.rect.right() - 0.5;
                            let overlap_y =
                                a.rect.y < b.rect.bottom() - 0.5 && b.rect.y < a.rect.bottom() - 0.5;
                            assert!(
                                !(overlap_x && overlap_y),
                                "{width}x{height} page {page} tab {tab} overlap between {} and {}",
                                a.id,
                                b.id
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn all_pages_fit_without_scrolling() {
        for (width, height) in [(1100.0, 660.0), (1580.0, 900.0), (1920.0, 1080.0)] {
            for page in 0..3 {
                let tabs = if page == PAGE_WALLPAPER {
                    &[INSPECTOR_TAB_PLAYBACK, INSPECTOR_TAB_ADJUST][..]
                } else {
                    &[0][..]
                };
                for &tab in tabs {
                    let scene = layout(width, height, page, tab);
                    assert!(
                        scene.center_height <= scene.center.h + 0.01,
                        "{width}x{height} page {page} tab {tab} overflows center: {} > {}",
                        scene.center_height,
                        scene.center.h
                    );
                    assert!(
                        scene.right_height <= scene.right.h + 0.01,
                        "{width}x{height} page {page} tab {tab} overflows right: {} > {}",
                        scene.right_height,
                        scene.right.h
                    );
                }
            }
        }
    }
}
