//! A light tap from the trackpad (on Macs with a Force Touch trackpad),
//! or the phone, felt when the pointer moves onto another part of the wheel. Elsewhere,
//! and on mice, it does nothing; the wheel's own pop shows the same moment.

/// One soft tap.
pub fn tick() {
    #[cfg(target_os = "macos")]
    mac::tick();
    #[cfg(target_os = "android")]
    crate::android::tick();
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2_app_kit::{
        NSHapticFeedbackManager, NSHapticFeedbackPattern, NSHapticFeedbackPerformanceTime,
        NSHapticFeedbackPerformer,
    };

    pub fn tick() {
        let performer = NSHapticFeedbackManager::defaultPerformer();
        performer.performFeedbackPattern_performanceTime(
            NSHapticFeedbackPattern::Alignment,
            NSHapticFeedbackPerformanceTime::Now,
        );
    }
}
