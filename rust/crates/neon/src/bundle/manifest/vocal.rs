//! An explicit, path-free v3 descriptor. No device, key or profile fields
//! are accepted here, and integer text never passes through floating point.
use super::*;
use pianino_neon::acapella::binding::Settings;

const REQUIRED: &[&str] = &[
    "FileName",
    "Bytes",
    "Sha256",
    "Enabled",
    "Volume",
    "OffsetMs",
    "Normalize",
];

pub(super) fn read(r: &mut Reader<'_>) -> Read<Portable> {
    let mut value = Portable {
        filename: String::new(),
        bytes: 0,
        digest: [0; 32],
        settings: Settings::default(),
    };
    r.object(REQUIRED, |r, key| {
        match key {
            "FileName" => value.filename = string(r, 255)?,
            "Bytes" => value.bytes = r.number()?.parse::<u64>().map_err(|_| BAD_TRACK)?,
            "Sha256" => value.digest = hash(&r.string()?, true)?,
            "Enabled" => value.settings.enabled = r.boolean()?,
            "Volume" => value.settings.volume = uint(r, 100)? as u8,
            "OffsetMs" => {
                value.settings.offset_ms = r.number()?.parse::<i64>().map_err(|_| BAD_TRACK)?
            }
            "Normalize" => value.settings.normalize = r.boolean()?,
            _ => return Err(BAD_TRACK),
        }
        Ok(())
    })?;
    value.validate()?;
    Ok(value)
}

pub(super) fn write(out: &mut String, value: &Portable) {
    out.push_str(r#","Vocal":{"FileName":"#);
    quote(out, &value.filename);
    write!(
        out,
        r#","Bytes":{},"Sha256":"{}","Enabled":{},"Volume":{},"OffsetMs":{},"Normalize":{}}}"#,
        value.bytes,
        hex(value.digest),
        value.settings.enabled,
        value.settings.volume,
        value.settings.offset_ms,
        value.settings.normalize,
    )
    .unwrap();
}
