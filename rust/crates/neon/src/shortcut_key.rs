//! Shared unchanged virtual-key encoding and labels for ordinary shortcuts.
//! The local Studio and MIDI-only physical mapping use the same wire values.
pub const CTRL: u16 = 256;
pub fn name(key: u16) -> String {
    let vk = key & 255;
    let s = match vk {
        0 => return String::new(),
        8 => "Backspace".into(),
        13 if key == CTRL + 13 => "Enter".into(),
        33 => "PgUp".into(),
        34 => "PgDn".into(),
        35 => "End".into(),
        36 => "Home".into(),
        45 => "Ins".into(),
        0x30..=0x39 | 0x41..=0x5a => (vk as u8 as char).to_string(),
        0x70..=0x87 => format!("F{}", vk - 111),
        _ => return String::new(),
    };
    if key & CTRL != 0 {
        format!("Ctrl+{s}")
    } else {
        s
    }
}
