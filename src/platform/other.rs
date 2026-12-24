//! What neither Linux nor Windows needs, but macOS does.

/// Keys for text fields come from the system.
pub fn edit_keys() {}

/// Nothing slows FleetStrip down while it has no window in front.
pub fn keep_awake() -> Option<Box<dyn std::any::Any>> {
    None
}
