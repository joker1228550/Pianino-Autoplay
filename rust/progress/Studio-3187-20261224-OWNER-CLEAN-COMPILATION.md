# Exact lint and formatting correction

Windows owned UIA run 51662594324 failed on the obsolete PhysicalKey import after introducing the explicit menu. Run 51663507622 supplied one exact rustfmt hunk in game.rs. Removed the unused import and applied the actual formatter hunk. No lint suppression, no test exclusion. Native and complete Rust gates still mandatory.
