pub mod hosts;
pub mod ports;

/// macOS hides the local network from programs until the user allows it. Apple's own Terminal is
/// always allowed; other terminals may not be.
const BLOCKED_ON_MAC: &str = "\
macOS may be hiding your local network from this terminal. Allow it in System Settings,
Privacy & Security, Local Network, or run krampus in Apple's Terminal.";
