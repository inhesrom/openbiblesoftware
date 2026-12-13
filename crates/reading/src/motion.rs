//! Reduce motion (#225): the operating system's setting, which the app's own Reduce motion
//! Setting joins; with either on, nothing moves. The durations and easings are
//! [`crate::reading_tokens::motion`].

/// The operating system's reduce motion setting, as the desktop app reads it.
pub trait SystemMotion: Send + Sync {
    /// Whether the user asked the system for less motion, as last read.
    fn reduce_motion(&self) -> bool;
    /// Read it again: the window came back to the front, so the user may have changed it.
    fn refresh(&self) {}
}

/// No system setting to read (the web, tests): motion is the app's choice alone.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoSystemMotion;

impl SystemMotion for NoSystemMotion {
    fn reduce_motion(&self) -> bool {
        false
    }
}
