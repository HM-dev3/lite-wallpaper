use std::sync::atomic::AtomicPtr;
use std::sync::Arc;
use windows::core::{implement, BSTR, HRESULT};
use windows::Win32::Foundation::POINT;
use windows::Win32::System::Com::{IDispatch, IDispatch_Impl, ITypeInfo, DISPPARAMS, EXCEPINFO};
use windows::Win32::System::Variant::{VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_I4};
use windows::Win32::UI::Accessibility::{
    IAccessible, IAccessible_Impl, ROLE_SYSTEM_CHECKBUTTON, ROLE_SYSTEM_CLIENT,
    ROLE_SYSTEM_COMBOBOX, ROLE_SYSTEM_LIST, ROLE_SYSTEM_PUSHBUTTON, ROLE_SYSTEM_SLIDER,
    ROLE_SYSTEM_STATICTEXT, ROLE_SYSTEM_TEXT,
};

use super::{App, Kind, Pane};

const E_NOTIMPL: i32 = 0x8000_4001u32 as i32;
const E_FAIL: i32 = 0x8000_4005u32 as i32;
const E_INVALIDARG: i32 = 0x8007_0057u32 as i32;
const STATE_SYSTEM_UNAVAILABLE: i32 = 1;
const STATE_SYSTEM_FOCUSED: i32 = 4;
const STATE_SYSTEM_CHECKED: i32 = 16;
const STATE_SYSTEM_EXPANDED: i32 = 0x200;
const STATE_SYSTEM_COLLAPSED: i32 = 0x400;
const STATE_SYSTEM_READONLY: i32 = 0x40;
const STATE_SYSTEM_FOCUSABLE: i32 = 0x0010_0000;
const SELFLAG_TAKEFOCUS: i32 = 1;
const NAVDIR_NEXT: i32 = 5;
const NAVDIR_PREVIOUS: i32 = 6;
const NAVDIR_FIRSTCHILD: i32 = 7;
const NAVDIR_LASTCHILD: i32 = 8;

pub(super) struct AccessibilityState {
    pub(super) app: AtomicPtr<App>,
}

impl Default for AccessibilityState {
    fn default() -> Self {
        Self {
            app: AtomicPtr::new(std::ptr::null_mut()),
        }
    }
}

#[implement(IAccessible)]
pub(super) struct Accessible {
    state: Arc<AccessibilityState>,
}

impl Accessible {
    pub(super) fn new(state: Arc<AccessibilityState>) -> Self {
        Self { state }
    }

    fn app(&self) -> Option<&'static mut App> {
        if super::ui_active() {
            return None;
        }
        let pointer = self.state.app.load(std::sync::atomic::Ordering::Acquire);
        (!pointer.is_null()).then(|| unsafe { &mut *pointer })
    }

    fn ids(app: &App) -> Vec<i32> {
        app.scene
            .controls
            .iter()
            .filter(|placement| placement.visible && app.control(placement.id).is_some())
            .map(|placement| placement.id)
            .collect()
    }

    fn is_root(value: &VARIANT) -> bool {
        let inner = unsafe { &*value.Anonymous.Anonymous };
        inner.vt == VT_I4 && unsafe { inner.Anonymous.lVal } == 0
    }

    fn child<'a>(app: &'a App, value: &VARIANT) -> Option<&'a super::Widget> {
        let index = child_index(value)?;
        let id = *Accessible::ids(app).get(index.checked_sub(1)?)?;
        app.control(id)
    }

    fn name(_app: &App, widget: Option<&super::Widget>) -> String {
        match widget {
            None => "Lite Wallpaper".into(),
            Some(widget) => {
                let mut name = if !widget.name.is_empty() {
                    widget.name.clone()
                } else if !widget.hint.is_empty() {
                    widget.hint.clone()
                } else {
                    widget.text.clone()
                };
                if matches!(widget.kind, Kind::Label | Kind::Button) {
                    name = widget.text.clone();
                }
                if let Some(stripped) = name
                    .strip_prefix("[x] ")
                    .or_else(|| name.strip_prefix("[ ] "))
                {
                    name = stripped.to_string();
                }
                if (super::VISUAL_BRIGHTNESS..=super::VISUAL_SHARPNESS).contains(&widget.id) {
                    name = [
                        "Brightness",
                        "Contrast",
                        "Saturation",
                        "Hue / Color",
                        "Sharpness",
                    ][(widget.id - super::VISUAL_BRIGHTNESS) as usize]
                        .into();
                }
                match widget.id {
                    248 => "Playback speed".into(),
                    super::SEARCH_BOX => "Wallpaper library search".into(),
                    super::LIBRARY_LIST => "Wallpaper library".into(),
                    super::PLAYLIST_ITEMS => "Playlist items".into(),
                    super::REFRESH_STATUS => "Refresh status".into(),
                    super::INSPECTOR_PLAYBACK => "Playback controls".into(),
                    super::INSPECTOR_ADJUST => "Visual and audio adjustments".into(),
                    super::SPEED_RESET => "Reset playback speed to 1x".into(),
                    super::FAVORITE_BUTTON => "Favorite wallpaper".into(),
                    super::PIN_BUTTON => "Pin wallpaper".into(),
                    super::LIBRARY_UP => "Move wallpaper up".into(),
                    super::LIBRARY_DOWN => "Move wallpaper down".into(),
                    super::REMOVE_ITEM => "Remove wallpaper".into(),
                    _ => name,
                }
            }
        }
    }

    fn value(_app: &App, widget: Option<&super::Widget>) -> String {
        let Some(widget) = widget else {
            return String::new();
        };
        if widget.text.starts_with("[x] ") {
            return "On".into();
        }
        if widget.text.starts_with("[ ] ") {
            return "Off".into();
        }
        match widget.kind {
            Kind::Slider => widget.value.to_string(),
            Kind::Combo | Kind::List => widget
                .selected
                .checked_sub(0)
                .and_then(|index| widget.items.get(index as usize))
                .cloned()
                .unwrap_or_default(),
            _ => widget.text.clone(),
        }
    }

    fn role(widget: Option<&super::Widget>) -> i32 {
        match widget.map(|widget| widget.kind) {
            None => ROLE_SYSTEM_CLIENT as i32,
            Some(Kind::Button) => {
                if widget.is_some_and(|widget| {
                    widget.text.starts_with("[x] ") || widget.text.starts_with("[ ] ")
                }) {
                    ROLE_SYSTEM_CHECKBUTTON as i32
                } else {
                    ROLE_SYSTEM_PUSHBUTTON as i32
                }
            }
            Some(Kind::Combo) => ROLE_SYSTEM_COMBOBOX as i32,
            Some(Kind::Edit) => ROLE_SYSTEM_TEXT as i32,
            Some(Kind::Slider) => ROLE_SYSTEM_SLIDER as i32,
            Some(Kind::List) => ROLE_SYSTEM_LIST as i32,
            Some(Kind::Label) => ROLE_SYSTEM_STATICTEXT as i32,
        }
    }

    fn state(app: &App, widget: Option<&super::Widget>) -> i32 {
        let Some(widget) = widget else {
            return 0;
        };
        let mut state = if widget.kind == Kind::Label {
            STATE_SYSTEM_READONLY
        } else {
            STATE_SYSTEM_FOCUSABLE
        };
        if !widget.enabled {
            state |= STATE_SYSTEM_UNAVAILABLE;
        }
        if widget.text.starts_with("[x] ") {
            state |= STATE_SYSTEM_CHECKED;
        }
        if app.focused == widget.id {
            state |= STATE_SYSTEM_FOCUSED;
        }
        if widget.kind == Kind::Combo {
            state |= if app.popup == widget.id {
                STATE_SYSTEM_EXPANDED
            } else {
                STATE_SYSTEM_COLLAPSED
            };
        }
        let viewport = app.viewport(widget.pane);
        let rect = app.screen_rect(widget);
        if widget.pane != Pane::Shell
            && (rect.y + rect.h <= viewport.y || rect.y >= viewport.y + viewport.h)
        {
            state |= 0x0000_8000; // STATE_SYSTEM_OFFSCREEN
        }
        state
    }
}

fn variant_i4(value: i32) -> VARIANT {
    let inner = VARIANT_0_0 {
        vt: VT_I4,
        wReserved1: 0,
        wReserved2: 0,
        wReserved3: 0,
        Anonymous: VARIANT_0_0_0 { lVal: value },
    };
    let mut outer = VARIANT_0::default();
    outer.Anonymous = core::mem::ManuallyDrop::new(inner);
    VARIANT { Anonymous: outer }
}

fn child_index(value: &VARIANT) -> Option<usize> {
    let inner = unsafe { &*value.Anonymous.Anonymous };
    if inner.vt != VT_I4 {
        return None;
    }
    let index = unsafe { inner.Anonymous.lVal };
    (index > 0).then_some(index as usize)
}

fn failure(code: i32) -> windows::core::Error {
    windows::core::Error::from_hresult(HRESULT(code))
}

impl IAccessible_Impl for Accessible_Impl {
    fn accParent(&self) -> windows::core::Result<IDispatch> {
        Err(failure(E_NOTIMPL))
    }

    fn accChildCount(&self) -> windows::core::Result<i32> {
        let Some(app) = self.app() else {
            return Err(failure(E_FAIL));
        };
        Ok(Accessible::ids(app).len() as i32)
    }

    fn get_accChild(&self, _varchild: &VARIANT) -> windows::core::Result<IDispatch> {
        // Simple MSAA children are addressed by their one-based index.
        Err(windows::core::Error::from_hresult(HRESULT(1)))
    }

    fn get_accName(&self, varchild: &VARIANT) -> windows::core::Result<BSTR> {
        let Some(app) = self.app() else {
            return Err(failure(E_FAIL));
        };
        Ok(BSTR::from(Accessible::name(
            app,
            Accessible::child(app, varchild),
        )))
    }

    fn get_accValue(&self, varchild: &VARIANT) -> windows::core::Result<BSTR> {
        let Some(app) = self.app() else {
            return Err(failure(E_FAIL));
        };
        Ok(BSTR::from(Accessible::value(
            app,
            Accessible::child(app, varchild),
        )))
    }

    fn get_accDescription(&self, _varchild: &VARIANT) -> windows::core::Result<BSTR> {
        Ok(BSTR::new())
    }

    fn get_accRole(&self, varchild: &VARIANT) -> windows::core::Result<VARIANT> {
        let Some(app) = self.app() else {
            return Err(failure(E_FAIL));
        };
        Ok(variant_i4(Accessible::role(Accessible::child(
            app, varchild,
        ))))
    }

    fn get_accState(&self, varchild: &VARIANT) -> windows::core::Result<VARIANT> {
        let Some(app) = self.app() else {
            return Err(failure(E_FAIL));
        };
        Ok(variant_i4(Accessible::state(
            app,
            Accessible::child(app, varchild),
        )))
    }

    fn get_accHelp(&self, _varchild: &VARIANT) -> windows::core::Result<BSTR> {
        Ok(BSTR::new())
    }

    fn get_accHelpTopic(
        &self,
        pszhelpfile: *mut BSTR,
        _varchild: &VARIANT,
    ) -> windows::core::Result<i32> {
        if pszhelpfile.is_null() {
            return Err(failure(E_INVALIDARG));
        }
        Ok(0)
    }

    fn get_accKeyboardShortcut(&self, _varchild: &VARIANT) -> windows::core::Result<BSTR> {
        Ok(BSTR::new())
    }

    fn accFocus(&self) -> windows::core::Result<VARIANT> {
        let Some(app) = self.app() else {
            return Err(failure(E_FAIL));
        };
        let index = Accessible::ids(app)
            .iter()
            .position(|id| *id == app.focused)
            .map(|index| index as i32 + 1)
            .unwrap_or(0);
        Ok(variant_i4(index))
    }

    fn accSelection(&self) -> windows::core::Result<VARIANT> {
        Ok(variant_i4(0))
    }

    fn get_accDefaultAction(&self, varchild: &VARIANT) -> windows::core::Result<BSTR> {
        let Some(app) = self.app() else {
            return Err(failure(E_FAIL));
        };
        let Some(widget) = Accessible::child(app, varchild) else {
            return Err(failure(E_INVALIDARG));
        };
        if widget.kind == Kind::Label {
            return Err(failure(E_INVALIDARG));
        }
        Ok(BSTR::from(if widget.kind == Kind::Combo {
            "Expand"
        } else {
            "Activate"
        }))
    }

    fn accSelect(&self, flagsselect: i32, varchild: &VARIANT) -> windows::core::Result<()> {
        let Some(app) = self.app() else {
            return Err(failure(E_FAIL));
        };
        let Some(widget) = Accessible::child(app, varchild) else {
            return Err(failure(E_INVALIDARG));
        };
        if !widget.enabled {
            return Err(failure(E_INVALIDARG));
        }
        if flagsselect & SELFLAG_TAKEFOCUS != 0 {
            app.focused = widget.id;
            unsafe {
                let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(app.window));
            }
            app.focus_visible();
            app.notify_accessibility_focus();
        }
        Ok(())
    }

    fn accLocation(
        &self,
        pxleft: *mut i32,
        pytop: *mut i32,
        pcxwidth: *mut i32,
        pcyheight: *mut i32,
        varchild: &VARIANT,
    ) -> windows::core::Result<()> {
        let Some(app) = self.app() else {
            return Err(failure(E_FAIL));
        };
        if [pxleft, pytop, pcxwidth, pcyheight]
            .iter()
            .any(|ptr| ptr.is_null())
        {
            return Err(failure(E_INVALIDARG));
        }
        let scale = app.dpi as f32 / 96.0;
        let rect = match Accessible::child(app, varchild) {
            Some(widget) => app.screen_rect(widget),
            None if Accessible::is_root(varchild) => {
                super::Rect::new(0.0, 0.0, app.scene.width, app.scene.height)
            }
            None => return Err(failure(E_INVALIDARG)),
        };
        let mut origin = POINT::default();
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::ClientToScreen(app.window, &mut origin);
            pxleft.write(origin.x + (rect.x * scale).round() as i32);
            pytop.write(origin.y + (rect.y * scale).round() as i32);
            pcxwidth.write((rect.w * scale).round() as i32);
            pcyheight.write((rect.h * scale).round() as i32);
        }
        Ok(())
    }

    fn accNavigate(&self, navdir: i32, varstart: &VARIANT) -> windows::core::Result<VARIANT> {
        let Some(app) = self.app() else {
            return Err(failure(E_FAIL));
        };
        let count = Accessible::ids(app).len() as i32;
        if count == 0 {
            return Ok(variant_i4(0));
        }
        let start = child_index(varstart).unwrap_or(0) as i32;
        let next = match navdir {
            NAVDIR_FIRSTCHILD => 1,
            NAVDIR_LASTCHILD => count,
            NAVDIR_NEXT => start + 1,
            NAVDIR_PREVIOUS => start - 1,
            _ => 0,
        };
        Ok(variant_i4(if (1..=count).contains(&next) {
            next
        } else {
            0
        }))
    }

    fn accHitTest(&self, xleft: i32, ytop: i32) -> windows::core::Result<VARIANT> {
        let Some(app) = self.app() else {
            return Err(failure(E_FAIL));
        };
        let mut point = POINT { x: xleft, y: ytop };
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(app.window, &mut point);
        }
        let id = app.hit(
            point.x as f32 * 96.0 / app.dpi as f32,
            point.y as f32 * 96.0 / app.dpi as f32,
        );
        let index = Accessible::ids(app)
            .iter()
            .position(|candidate| *candidate == id)
            .map(|index| index as i32 + 1)
            .unwrap_or(0);
        Ok(variant_i4(index))
    }

    fn accDoDefaultAction(&self, varchild: &VARIANT) -> windows::core::Result<()> {
        let Some(app) = self.app() else {
            return Err(failure(E_FAIL));
        };
        let Some(widget) = Accessible::child(app, varchild) else {
            return Err(failure(E_INVALIDARG));
        };
        if !widget.enabled || widget.kind == Kind::Label {
            return Err(failure(E_INVALIDARG));
        }
        let id = widget.id;
        let kind = widget.kind;
        app.focused = id;
        app.notify_accessibility_focus();
        if kind == Kind::Combo {
            app.popup = id;
            app.popup_selected = app
                .control(id)
                .map(|widget| widget.selected.max(0))
                .unwrap_or(0);
            app.popup_top = 0;
            app.popup_layout();
            app.repaint();
        } else {
            app.activate(id, windows::Win32::UI::WindowsAndMessaging::BN_CLICKED);
        }
        Ok(())
    }

    fn put_accName(&self, _varchild: &VARIANT, _szname: &BSTR) -> windows::core::Result<()> {
        Err(failure(E_NOTIMPL))
    }

    fn put_accValue(&self, _varchild: &VARIANT, _szvalue: &BSTR) -> windows::core::Result<()> {
        Err(failure(E_NOTIMPL))
    }
}

impl IDispatch_Impl for Accessible_Impl {
    fn GetTypeInfoCount(&self) -> windows::core::Result<u32> {
        Ok(0)
    }

    fn GetTypeInfo(&self, _itinfo: u32, _lcid: u32) -> windows::core::Result<ITypeInfo> {
        Err(failure(E_NOTIMPL))
    }

    fn GetIDsOfNames(
        &self,
        _riid: *const windows::core::GUID,
        _rgsznames: *const windows::core::PCWSTR,
        _cnames: u32,
        _lcid: u32,
        _rgdispid: *mut i32,
    ) -> windows::core::Result<()> {
        Err(failure(E_NOTIMPL))
    }

    fn Invoke(
        &self,
        _dispidmember: i32,
        _riid: *const windows::core::GUID,
        _lcid: u32,
        _wflags: windows::Win32::System::Com::DISPATCH_FLAGS,
        _pdispparams: *const DISPPARAMS,
        _pvarresult: *mut VARIANT,
        _pexcepinfo: *mut EXCEPINFO,
        _puargerr: *mut u32,
    ) -> windows::core::Result<()> {
        Err(failure(E_NOTIMPL))
    }
}
