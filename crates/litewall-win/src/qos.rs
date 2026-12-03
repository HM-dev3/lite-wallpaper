use litewall_core::Json;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QosMode {
    Managed,
    Eco,
    Deadline,
}

impl QosMode {
    fn name(self) -> &'static str {
        match self {
            QosMode::Eco => "EcoQoS",
            QosMode::Deadline => "HighQoS",
            QosMode::Managed => "System managed",
        }
    }
}

/// Optional scheduler hint on existing owners. No priority, timer-resolution,
/// memory-priority or working-set manipulation. API failure disables the hint.
pub struct ThreadQos {
    capable: bool,
    failed: bool,
    error: u32,
    transitions: u32,
    requested: QosMode,
    applied: QosMode,
    initialized: bool,
}

impl Default for ThreadQos {
    fn default() -> Self {
        Self::new()
    }
}

impl ThreadQos {
    pub fn new() -> Self {
        Self {
            capable: crate::session::windows_build() >= 22000,
            failed: false,
            error: 0,
            transitions: 0,
            requested: QosMode::Managed,
            applied: QosMode::Managed,
            initialized: false,
        }
    }

    pub fn unsupported() -> Self {
        Self {
            capable: false,
            ..Self::new()
        }
    }

    pub fn set(&mut self, mode: QosMode) -> bool {
        self.requested = mode;
        if !self.capable || self.failed || (self.initialized && mode == self.applied) {
            return false;
        }
        let state = windows::Win32::System::Threading::THREAD_POWER_THROTTLING_STATE {
            Version: windows::Win32::System::Threading::THREAD_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: if mode == QosMode::Managed {
                0
            } else {
                windows::Win32::System::Threading::THREAD_POWER_THROTTLING_EXECUTION_SPEED
            },
            StateMask: if mode == QosMode::Eco {
                windows::Win32::System::Threading::THREAD_POWER_THROTTLING_EXECUTION_SPEED
            } else {
                0
            },
        };
        let result = unsafe {
            windows::Win32::System::Threading::SetThreadInformation(
                windows::Win32::System::Threading::GetCurrentThread(),
                windows::Win32::System::Threading::ThreadPowerThrottling,
                &state as *const _ as *const core::ffi::c_void,
                std::mem::size_of::<windows::Win32::System::Threading::THREAD_POWER_THROTTLING_STATE>(
                ) as u32,
            )
        };
        if let Err(error) = result {
            self.error = error.code().0 as u32;
            self.failed = true;
            return false;
        }
        self.applied = mode;
        self.initialized = true;
        self.transitions += 1;
        true
    }

    pub fn requested(&self) -> QosMode {
        self.requested
    }

    pub fn json(&self) -> Json {
        let mut value = Json::object();
        value
            .set("supported", self.capable)
            .set("api_failed", self.failed)
            .set("error", f64::from(self.error))
            .set("transitions", f64::from(self.transitions))
            .set("requested", self.requested.name())
            .set("applied", self.applied.name());
        value
    }
}
