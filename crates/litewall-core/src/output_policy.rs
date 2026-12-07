use crate::policy::{APP_RULE, FOCUSED_APP, FULLSCREEN, SAVER};
use crate::settings::BehaviorSettings;

#[derive(Debug, Clone, Copy, Default)]
pub struct PolicyObservation {
    pub fullscreen: bool,
    pub focused: bool,
    pub conserving: bool,
    pub app_rule: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct OutputPolicyDecision {
    pub local: u32,
    pub release: bool,
}

/// Each source controls only its own bit; global/session/coverage leases are
/// merged by admission. Keep never authorizes clearing another source.
pub fn output_policy(
    behavior: &BehaviorSettings,
    observed: &PolicyObservation,
) -> OutputPolicyDecision {
    let mut result = OutputPolicyDecision::default();
    if observed.fullscreen && behavior.fullscreen != "keep" {
        result.local |= FULLSCREEN;
    }
    if observed.focused && behavior.focus == "pause" {
        result.local |= FOCUSED_APP;
    }
    if observed.conserving && behavior.power == "pause" {
        result.local |= SAVER;
    }
    if observed.app_rule {
        result.local |= APP_RULE;
    }
    result.release = observed.fullscreen && behavior.fullscreen == "release";
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_rule_sets_app_rule_gate_independently_of_fullscreen() {
        let behavior = BehaviorSettings::default();
        let obs = PolicyObservation {
            app_rule: true,
            ..Default::default()
        };
        let dec = output_policy(&behavior, &obs);
        assert_eq!(dec.local & APP_RULE, APP_RULE);
        assert!(!dec.release);
    }
}
