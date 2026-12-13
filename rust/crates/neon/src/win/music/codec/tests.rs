use super::*;

// Tiny independent, solid-red test images. The PNG includes 50% alpha.
const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 1, 8, 6, 0,
    0, 0, 244, 34, 127, 138, 0, 0, 0, 17, 73, 68, 65, 84, 8, 215, 99, 252, 207, 192, 208, 192, 192,
    192, 192, 0, 0, 10, 138, 1, 129, 253, 71, 214, 10, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96,
    130,
];
const JPEG: &[u8] = &[
    255, 216, 255, 224, 0, 16, 74, 70, 73, 70, 0, 1, 1, 0, 0, 1, 0, 1, 0, 0, 255, 219, 0, 67, 0, 2,
    1, 1, 1, 1, 1, 2, 1, 1, 1, 2, 2, 2, 2, 2, 4, 3, 2, 2, 2, 2, 5, 4, 4, 3, 4, 6, 5, 6, 6, 6, 5, 6,
    6, 6, 7, 9, 8, 6, 7, 9, 7, 6, 6, 8, 11, 8, 9, 10, 10, 10, 10, 10, 6, 8, 11, 12, 11, 10, 12, 9,
    10, 10, 10, 255, 219, 0, 67, 1, 2, 2, 2, 2, 2, 2, 5, 3, 3, 5, 10, 7, 6, 7, 10, 10, 10, 10, 10,
    10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10,
    10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 255, 192,
    0, 17, 8, 0, 1, 0, 2, 3, 1, 17, 0, 2, 17, 1, 3, 17, 1, 255, 196, 0, 20, 0, 1, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 8, 255, 196, 0, 20, 16, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 255, 196, 0, 21, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 8, 9, 255, 196, 0,
    20, 17, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 218, 0, 12, 3, 1, 0, 2, 17, 3,
    17, 0, 63, 0, 23, 138, 107, 248, 255, 217,
];
const GIF: &[u8] = &[
    71, 73, 70, 56, 57, 97, 2, 0, 1, 0, 240, 0, 0, 255, 0, 0, 0, 0, 0, 33, 249, 4, 0, 0, 0, 0, 0,
    44, 0, 0, 0, 0, 2, 0, 1, 0, 0, 2, 2, 4, 10, 0, 59,
];

fn red_bmp(w: u32, h: u32) -> Vec<u8> {
    let stride = (3 * w).next_multiple_of(4);
    let n = 54 + h * stride;
    let mut b = Vec::with_capacity(n as usize);
    b.extend(b"BM");
    for v in [n, 0, 54, 40, w, h] {
        b.extend(v.to_le_bytes());
    }
    b.extend([1, 0, 24, 0]);
    for v in [0, h * stride, 0, 0, 0, 0] {
        b.extend(v.to_le_bytes());
    }
    let mut row = vec![0; stride as usize];
    for i in 0..w as usize {
        row[3 * i + 2] = 255;
    }
    for _ in 0..h {
        b.extend(&row);
    }
    b
}

#[test]
fn check_real_containers_before_starting_the_decoders() {
    for bytes in [PNG, JPEG, GIF, &red_bmp(2, 1)] {
        assert_eq!(inspect(bytes).ok().unwrap().1, (2, 1));
        for n in 0..14 {
            assert!(inspect(&bytes[..n]).is_err());
        }
    }
    assert!(inspect(&PNG[..PNG.len() - 1]).is_err());
    let mut damaged = PNG.to_vec();
    damaged[42] ^= 1;
    assert!(inspect(&damaged).is_err());
    let mut damaged = GIF.to_vec();
    damaged[32] = 3; // frame wider than its declared canvas
    assert!(inspect(&damaged).is_err());
    let mut invalid = red_bmp(2, 1);
    for end in 0..invalid.len() {
        assert!(inspect(&invalid[..end]).is_err());
    }
    invalid[30] = 5; // embedded stream, not a Windows bitmap raster
    assert!(inspect(&invalid).is_err());
    invalid[30] = 0;
    invalid[18..22].copy_from_slice(&40_000_001u32.to_le_bytes());
    assert!(inspect(&invalid).is_err());
    assert_eq!(image::dimensions(8000, 5000), Some((8000, 5000)));
    assert_eq!(image::dimensions(8001, 5000), None);
    assert_eq!(fit((40_000_000, 1), 512), (512, 1));
    assert_eq!(fit((1, 40_000_000), 96), (1, 96));
    assert!(inspect(&vec![0; 16 * 1024 * 1024 + 1]).is_err());
}

#[test]
fn four_native_decoders_produce_bounded_png_and_premultiplied_bgra() {
    for bytes in [PNG, JPEG, GIF, &red_bmp(2, 1)] {
        let preview = thumbnail(bytes).unwrap();
        let (w, h, pixels) = preview.data();
        assert_eq!((w, h), (2, 1));
        let p = pixels[0];
        assert_eq!(p, pixels[1]);
        if bytes == PNG {
            assert_eq!(p, 0x8080_0000);
        } else {
            assert_eq!(p >> 24, 255);
            assert!((p >> 16) & 255 > 240 && (p >> 8) & 255 < 16 && p & 255 < 16);
        }
        let saved = normalize(bytes).unwrap();
        assert!(saved.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(image::size(&saved), Some((2, 1)));
        assert_eq!(thumbnail(&saved).unwrap(), preview);
    }
}

#[test]
fn large_local_file_is_scaled_with_original_proportions_and_cannot_expand() {
    for (w, h) in [(1024, 512), (512, 1024)] {
        let bytes = red_bmp(w, h);
        let normalized = normalize(&bytes).unwrap();
        assert_eq!(image::size(&normalized), Some((w / 2, h / 2)));
        let (dw, dh) = fit((w, h), 96);
        let preview = thumbnail(&normalized).unwrap();
        let (width, height, pixels) = preview.data();
        assert_eq!((u32::from(width), u32::from(height)), (dw, dh));
        assert!(
            pixels
                .iter()
                .all(|p| (*p >> 16) & 255 > 245 && *p & 255 < 5)
        );
    }
}

#[test]
fn native_frame_size_is_verified_before_copying_pixels() {
    assert!(wic::decode(PNG, Format::Png, (1, 1), (1, 1)).is_err());
    assert!(thumbnail(b"\x89PNG\r\n\x1a\n").is_err());
    assert!(normalize(b"not a picture").is_err());
}
