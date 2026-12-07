//! Out-of-context WinEvent hook registrations for the two runtime consumers
//! that observe desktop change. The overlap is intentional and measured.
//! `platform/windows/event_hooks.h` remains the reviewed source of truth.

pub const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
pub const EVENT_OBJECT_CREATE: u32 = 0x8000;
pub const EVENT_OBJECT_DESTROY: u32 = 0x8001;
pub const EVENT_OBJECT_SHOW: u32 = 0x8002;
pub const EVENT_OBJECT_HIDE: u32 = 0x8003;
pub const EVENT_OBJECT_REORDER: u32 = 0x8004;
pub const EVENT_OBJECT_LOCATIONCHANGE: u32 = 0x800B;
pub const EVENT_OBJECT_STATECHANGE: u32 = 0x800A;
pub const EVENT_OBJECT_CLOAKED: u32 = 0x8017;
pub const EVENT_OBJECT_UNCLOAKED: u32 = 0x8018;
pub const EVENT_SYSTEM_MINIMIZESTART: u32 = 0x0016;
pub const EVENT_SYSTEM_MINIMIZEEND: u32 = 0x0017;
pub const EVENT_SYSTEM_MOVESIZESTART: u32 = 0x000A;
pub const EVENT_SYSTEM_MOVESIZEEND: u32 = 0x000B;

#[derive(Debug, Clone, Copy)]
pub struct HookRange {
    pub first: u32,
    pub last: u32,
}

pub fn hook_range_contains(range: &HookRange, event: u32) -> bool {
    event >= range.first && event <= range.last
}

pub const CONTROLLER_VISIBILITY_HOOKS: [HookRange; 2] = [
    HookRange {
        first: EVENT_SYSTEM_FOREGROUND,
        last: EVENT_SYSTEM_FOREGROUND,
    },
    HookRange {
        first: EVENT_OBJECT_STATECHANGE,
        last: EVENT_OBJECT_LOCATIONCHANGE,
    },
];

pub const BETA_SESSION_HOOKS: [HookRange; 6] = [
    HookRange {
        first: EVENT_SYSTEM_FOREGROUND,
        last: EVENT_SYSTEM_FOREGROUND,
    },
    HookRange {
        first: EVENT_SYSTEM_MOVESIZESTART,
        last: EVENT_SYSTEM_MOVESIZEEND,
    },
    HookRange {
        first: EVENT_SYSTEM_MINIMIZESTART,
        last: EVENT_SYSTEM_MINIMIZEEND,
    },
    HookRange {
        first: EVENT_OBJECT_CREATE,
        last: EVENT_OBJECT_REORDER,
    },
    HookRange {
        first: EVENT_OBJECT_STATECHANGE,
        last: EVENT_OBJECT_LOCATIONCHANGE,
    },
    HookRange {
        first: EVENT_OBJECT_CLOAKED,
        last: EVENT_OBJECT_UNCLOAKED,
    },
];

pub const SHARED_HOOK_EVENTS: [u32; 3] = [
    EVENT_SYSTEM_FOREGROUND,
    EVENT_OBJECT_STATECHANGE,
    EVENT_OBJECT_LOCATIONCHANGE,
];
