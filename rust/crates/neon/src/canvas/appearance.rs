//! Forced colours for custom-drawn controls. Ordinary Neon RGB is left exact;
//! content images are deliberately outside this palette policy.
use super::*;

impl Canvas<'_> {
    /// Existing shared tokens already express the role. Other Neon shades are
    /// decorative surfaces, not guesses about luminance or OS theme. Content
    /// marks and selected states explicitly choose their role at the caller.
    pub(super) fn base_role(&self, neon: u32) -> Role {
        match neon {
            BG => Role::Background,
            SURFACE => Role::Surface,
            BORDER | WHITE | MUTED => Role::Border,
            CYAN | PURPLE => Role::Accent,
            _ => Role::Surface,
        }
    }
}
