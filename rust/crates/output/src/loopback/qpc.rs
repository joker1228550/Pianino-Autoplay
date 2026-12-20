//! The same 100 ns clock domain as IAudioCaptureClient::GetBuffer.
//! https://learn.microsoft.com/windows/win32/api/audioclient/nf-audioclient-iaudiocaptureclient-getbuffer

pub fn convert(counter: i64, frequency: i64) -> Option<u64> {
    if counter <= 0 || frequency <= 0 {
        return None;
    }
    u64::try_from(counter as u128 * 10_000_000 / frequency as u128).ok()
}

#[cfg(windows)]
pub fn now() -> Option<u64> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryPerformanceCounter(value: *mut i64) -> i32;
        fn QueryPerformanceFrequency(value: *mut i64) -> i32;
    }
    let (mut counter, mut frequency) = (0, 0);
    // SAFETY: both pointers address initialized, live 64-bit output scalars.
    if unsafe { QueryPerformanceCounter(&mut counter) } == 0
        || unsafe { QueryPerformanceFrequency(&mut frequency) } == 0
    {
        return None;
    }
    convert(counter, frequency)
}

#[cfg(not(windows))]
pub fn now() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conversion_uses_frequency_and_a_wide_intermediate() {
        assert_eq!(convert(24_000_003, 24_000_000), Some(10_000_001));
        assert_eq!(convert(i64::MAX, i64::MAX), Some(10_000_000));
        assert_eq!(convert(0, 1), None);
        assert_eq!(convert(1, 0), None);
        assert_eq!(convert(i64::MAX, 1), None);
    }
}
