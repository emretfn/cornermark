//! The Windows recording's pure side (W3): frame pacing, where a stream's picture is cut from
//! and where it goes, the camera's format and its fixed-size picture, WASAPI sample layouts and
//! the fragments of a cut-off MP4. Runs on every OS.

use std::io::Cursor;

use cornermark_platform::media::BgraFrame;
use cornermark_platform::windows_record::{
    CameraFormat, Pacer, PcmFormat, fill, fit, fragments, pick_camera_format, place, planar, readable, source_pixels,
};

// MARK: Pacing

#[test]
fn the_pacer_keeps_frames_at_least_092_of_a_frame_apart() {
    let mut p = Pacer::new(60);
    let frame = 1_000_000_000 / 60;
    assert!(p.admit(1_000), "the first frame always goes");
    assert!(!p.admit(1_000 + frame / 2), "half a frame later is too soon");
    // 0.92 / 60 s = 15.33 ms: 15.4 ms later is enough.
    assert!(p.admit(1_000 + 15_400_000));
    assert!(!p.admit(1_000 + 15_400_000 + 15_000_000));
    assert!(p.admit(1_000 + 15_400_000 + 15_400_000));
}

#[test]
fn the_pacer_lets_a_display_at_its_refresh_rate_through_at_60_fps() {
    // A 60 Hz display composes about every 16.67 ms with a little jitter.
    let mut p = Pacer::new(60);
    let mut kept = 0;
    for i in 0..600i64 {
        let jitter = if i % 2 == 0 { 300_000 } else { -300_000 };
        if p.admit(i * 16_666_667 + jitter) {
            kept += 1;
        }
    }
    assert_eq!(kept, 600);
}

#[test]
fn the_pacer_halves_a_120_hz_display_for_60_fps() {
    let mut p = Pacer::new(60);
    let kept = (0..1200i64).filter(|i| p.admit(i * 8_333_333)).count();
    assert_eq!(kept, 600);
}

#[test]
fn the_pacer_ignores_a_frame_from_the_past() {
    let mut p = Pacer::new(30);
    assert!(p.admit(100_000_000));
    assert!(!p.admit(50_000_000));
}

// MARK: Geometry

#[test]
fn a_display_area_in_points_is_cut_at_the_display_scale() {
    // 100 × 50 points at (10, 20) on a 150% display.
    assert_eq!(source_pixels(Some([10.0, 20.0, 100.0, 50.0]), 1.5, (3840, 2160)), [15, 30, 150, 75]);
    // The whole display.
    assert_eq!(source_pixels(None, 1.5, (3840, 2160)), [0, 0, 3840, 2160]);
}

#[test]
fn a_display_area_is_kept_inside_the_picture() {
    assert_eq!(source_pixels(Some([1900.0, 1000.0, 100.0, 200.0]), 1.0, (1920, 1080)), [1900, 1000, 20, 80]);
    assert_eq!(source_pixels(Some([5000.0, 0.0, 10.0, 10.0]), 1.0, (1920, 1080))[2], 0, "off the picture: nothing");
}

#[test]
fn fit_fills_the_frame_when_the_shape_matches() {
    assert_eq!(fit((1920, 1080), (1280, 720)), [0, 0, 1280, 720]);
    assert_eq!(fit((640, 360), (640, 360)), [0, 0, 640, 360]);
}

#[test]
fn fit_keeps_the_shape_and_centres_it() {
    // A window that became narrower: bars left and right.
    assert_eq!(fit((800, 1000), (1000, 1000)), [100, 0, 800, 1000]);
    // Wider: bars above and below.
    assert_eq!(fit((2000, 500), (1000, 1000)), [0, 375, 1000, 250]);
    assert_eq!(fit((0, 10), (100, 100)), [0, 0, 0, 0]);
}

#[test]
fn place_cuts_scales_and_centres_in_memory() {
    // The right half of a 8 × 4 quadrant picture (4 × 4: green above, grey below) into 8 × 4.
    let out = place(&quadrants(8, 4), [4, 0, 4, 4], 8, 4);
    assert_eq!((out.width, out.height), (8, 4));
    assert_eq!(out.pixel(0, 0), [0, 0, 0, 255], "black beside it");
    assert_eq!(out.pixel(7, 3), [0, 0, 0, 255]);
    assert_eq!(out.pixel(2, 0), [0, 200, 0, 255]);
    assert_eq!(out.pixel(5, 3), [200, 200, 200, 255]);
    // Same size: a plain cut.
    let same = place(&quadrants(8, 4), [0, 0, 8, 4], 8, 4);
    assert_eq!(&same.data[..], &quadrants(8, 4).data[..]);
}

// MARK: Camera

fn format(width: u32, height: u32, fps: f64) -> CameraFormat {
    CameraFormat { width, height, fps }
}

#[test]
fn the_camera_takes_the_smallest_format_that_covers_720p_at_30_fps() {
    let formats =
        [format(640, 480, 30.0), format(1920, 1080, 30.0), format(1280, 720, 30.0), format(1280, 720, 15.0), format(3840, 2160, 30.0)];
    assert_eq!(pick_camera_format(&formats, (1280, 720)), Some(2));
}

#[test]
fn the_camera_prefers_30_fps_to_a_bigger_picture() {
    let formats = [format(1920, 1080, 5.0), format(1280, 720, 10.0), format(1920, 1080, 30.0)];
    assert_eq!(pick_camera_format(&formats, (1280, 720)), Some(2));
}

#[test]
fn a_small_camera_gives_its_largest_picture() {
    let formats = [format(320, 240, 30.0), format(640, 480, 30.0), format(640, 360, 30.0)];
    assert_eq!(pick_camera_format(&formats, (1280, 720)), Some(1));
    assert_eq!(pick_camera_format(&[], (1280, 720)), None);
}

#[test]
fn the_camera_prefers_the_wanted_shape_among_covering_formats() {
    // 1280 × 960 (4:3) and 1600 × 900 (16:9) both cover 1280 × 720; the wide one needs no cut.
    let formats = [format(1280, 960, 30.0), format(1600, 900, 30.0)];
    assert_eq!(pick_camera_format(&formats, (1280, 720)), Some(1));
}

fn quadrants(w: u32, h: u32) -> BgraFrame {
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let q = usize::from(x >= w / 2) + 2 * usize::from(y >= h / 2);
            let c = [[0, 0, 200], [0, 200, 0], [200, 0, 0], [200, 200, 200]][q];
            data.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    BgraFrame::packed(w, h, data)
}

#[test]
fn fill_scales_a_picture_of_the_same_shape() {
    let out = fill(&quadrants(640, 360), 1280, 720);
    assert_eq!((out.width, out.height, out.stride), (1280, 720, 1280 * 4));
    assert_eq!(out.pixel(100, 100), [0, 0, 200, 255]);
    assert_eq!(out.pixel(1180, 100), [0, 200, 0, 255]);
    assert_eq!(out.pixel(100, 620), [200, 0, 0, 255]);
    assert_eq!(out.pixel(1180, 620), [200, 200, 200, 255]);
}

#[test]
fn fill_cuts_a_4_3_picture_to_16_9_from_its_middle() {
    // 640 × 480 filled into 640 × 360: 60 rows cut above and below, nothing at the sides.
    let mut data = vec![0u8; 640 * 480 * 4];
    for y in 0..480usize {
        let v = if (60..420).contains(&y) { 0 } else { 255 };
        for x in 0..640usize {
            data[(y * 640 + x) * 4..(y * 640 + x) * 4 + 4].copy_from_slice(&[v, v, v, 255]);
        }
    }
    let out = fill(&BgraFrame::packed(640, 480, data), 640, 360);
    for y in [0, 1, 180, 358, 359] {
        assert_eq!(out.pixel(320, y)[0], 0, "row {y} comes from the middle");
    }
}

#[test]
fn fill_reads_rows_with_padding() {
    let src = quadrants(4, 2);
    let mut padded = vec![9u8; 2 * 32];
    for y in 0..2 {
        padded[y * 32..y * 32 + 16].copy_from_slice(&src.data[y * 16..y * 16 + 16]);
    }
    let frame = BgraFrame { width: 4, height: 2, stride: 32, data: padded.into() };
    let out = fill(&frame, 4, 2);
    assert_eq!(&out.data[..], &src.data[..]);
}

// MARK: WASAPI samples

#[test]
fn float_and_integer_samples_read_as_planar_floats() {
    let f32le: Vec<u8> = [0.5f32, -0.25, 1.0, 0.0].iter().flat_map(|v| v.to_le_bytes()).collect();
    let planes = planar(&f32le, PcmFormat { channels: 2, float: true, bits: 32 }, 2);
    assert_eq!(planes, vec![vec![0.5, 1.0], vec![-0.25, 0.0]]);

    let i16le: Vec<u8> = [16384i16, -32768].iter().flat_map(|v| v.to_le_bytes()).collect();
    assert_eq!(planar(&i16le, PcmFormat { channels: 1, float: false, bits: 16 }, 2), vec![vec![0.5, -1.0]]);

    // 24-bit: 0x400000 = 0.5.
    let i24 = [0x00, 0x00, 0x40, 0x00, 0x00, 0xC0];
    assert_eq!(planar(&i24, PcmFormat { channels: 1, float: false, bits: 24 }, 2), vec![vec![0.5, -0.5]]);

    let i32le: Vec<u8> = [i32::MIN].iter().flat_map(|v| v.to_le_bytes()).collect();
    assert_eq!(planar(&i32le, PcmFormat { channels: 1, float: false, bits: 32 }, 1), vec![vec![-1.0]]);
}

#[test]
fn a_short_buffer_reads_what_it_has() {
    let bytes: Vec<u8> = [0.5f32].iter().flat_map(|v| v.to_le_bytes()).collect();
    let planes = planar(&bytes, PcmFormat { channels: 2, float: true, bits: 32 }, 2);
    assert_eq!(planes, vec![vec![0.5], vec![]]);
}

#[test]
fn only_layouts_we_can_read_are_opened() {
    assert!(readable(PcmFormat { channels: 2, float: true, bits: 32 }));
    assert!(readable(PcmFormat { channels: 1, float: false, bits: 16 }));
    assert!(readable(PcmFormat { channels: 8, float: false, bits: 24 }));
    assert!(!readable(PcmFormat { channels: 2, float: true, bits: 64 }));
    assert!(!readable(PcmFormat { channels: 2, float: false, bits: 8 }));
}

// MARK: Fragments

fn mp4_box(kind: &[u8; 4], body: usize) -> Vec<u8> {
    let mut b = ((8 + body) as u32).to_be_bytes().to_vec();
    b.extend_from_slice(kind);
    b.extend(std::iter::repeat_n(0u8, body));
    b
}

fn fragmented(fragments: usize) -> Vec<u8> {
    let mut file = mp4_box(b"ftyp", 16);
    file.extend(mp4_box(b"moov", 200));
    for _ in 0..fragments {
        file.extend(mp4_box(b"moof", 60));
        file.extend(mp4_box(b"mdat", 1000));
    }
    file
}

#[test]
fn a_whole_fragmented_file_is_complete_to_its_last_fragment() {
    let mut file = fragmented(3);
    let end = file.len();
    file.extend(mp4_box(b"mfra", 40));
    let f = fragments(&mut Cursor::new(&file)).unwrap();
    assert!(f.has_moov);
    assert_eq!(f.fragments, 3);
    assert_eq!(f.complete, end as u64);
}

#[test]
fn a_cut_off_fragment_is_left_out() {
    let whole = fragmented(3);
    let two = fragmented(2).len();
    for cut in [two + 4, two + 30, two + 68 + 10, whole.len() - 1] {
        let f = fragments(&mut Cursor::new(&whole[..cut])).unwrap();
        assert_eq!((f.fragments, f.complete), (2, two as u64), "cut at {cut}");
    }
}

#[test]
fn a_fragment_without_its_pictures_does_not_count() {
    let mut file = fragmented(1);
    let one = file.len();
    file.extend(mp4_box(b"moof", 60));
    file.extend(mp4_box(b"free", 8));
    let f = fragments(&mut Cursor::new(&file)).unwrap();
    assert_eq!((f.fragments, f.complete), (1, one as u64));
}

#[test]
fn a_plain_file_has_no_fragments() {
    let mut file = mp4_box(b"ftyp", 16);
    file.extend(mp4_box(b"mdat", 5000));
    file.extend(mp4_box(b"moov", 300));
    let f = fragments(&mut Cursor::new(&file)).unwrap();
    assert!(f.has_moov);
    assert_eq!(f.fragments, 0);
}

#[test]
fn large_and_open_ended_boxes_are_read() {
    let mut file = mp4_box(b"ftyp", 16);
    file.extend(mp4_box(b"moov", 20));
    file.extend(mp4_box(b"moof", 20));
    // A 64-bit size: size field 1, then the real size.
    file.extend(1u32.to_be_bytes());
    file.extend(b"mdat");
    file.extend((16u64 + 100).to_be_bytes());
    file.extend(std::iter::repeat_n(0u8, 100));
    let complete = file.len() as u64;
    // A box running to the end of the file (size 0) is one still being written.
    file.extend(mp4_box(b"moof", 20));
    file.extend(0u32.to_be_bytes());
    file.extend(b"mdat");
    file.extend([1, 2, 3]);
    let f = fragments(&mut Cursor::new(&file)).unwrap();
    assert_eq!((f.fragments, f.complete), (1, complete));
}

#[test]
fn garbage_is_not_a_movie() {
    let f = fragments(&mut Cursor::new(b"not an mp4 file at all".to_vec())).unwrap();
    assert!(!f.has_moov);
    assert_eq!(f.fragments, 0);
}
