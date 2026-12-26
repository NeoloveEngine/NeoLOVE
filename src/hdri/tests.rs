use super::*;
use crate::render3d::Vec3;

/// A Radiance file with plain pixels, from a colour for every column and row.
pub(crate) fn radiance(
    width: usize,
    height: usize,
    color: impl Fn(usize, usize) -> [f32; 3],
) -> Vec<u8> {
    let mut file =
        format!("#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y {height} +X {width}\n").into_bytes();
    for y in 0..height {
        for x in 0..width {
            file.extend(rgbe(color(x, y)));
        }
    }
    file
}

fn rgbe(color: [f32; 3]) -> [u8; 4] {
    let largest = color[0].max(color[1]).max(color[2]);
    if largest < 1.0e-30 {
        return [0; 4];
    }
    let exponent = largest.log2().floor() as i32 + 1;
    let scale = 256.0 / (exponent as f32).exp2();
    let [r, g, b] = color.map(|value| (value * scale) as u8);
    [r, g, b, (exponent + 128) as u8]
}

/// A row in the newer run-length encoding, with one run or plain bytes for
/// every channel.
fn encoded_row(row: &[[u8; 4]]) -> Vec<u8> {
    let mut bytes = vec![2, 2, (row.len() >> 8) as u8, row.len() as u8];
    for channel in 0..4 {
        for part in row.chunks(127) {
            if part.iter().all(|pixel| pixel[channel] == part[0][channel]) {
                bytes.extend([128 + part.len() as u8, part[0][channel]]);
            } else {
                bytes.push(part.len() as u8);
                bytes.extend(part.iter().map(|pixel| pixel[channel]));
            }
        }
    }
    bytes
}

fn header(size: &str) -> Vec<u8> {
    format!("#?RGBE\n# made by a test\nEXPOSURE=1\nFORMAT=32-bit_rle_rgbe\n\n{size}\n").into_bytes()
}

fn close(a: [f32; 3], b: [f32; 3], tolerance: f32) -> bool {
    a.iter()
        .zip(b)
        .all(|(a, b)| (a - b).abs() <= tolerance * b.abs().max(0.01))
}

/// A dim sky with a sun of 4x4 pixels in the direction +X, 45 degrees up.
pub(crate) fn sunny_sky(width: usize) -> Vec<u8> {
    let height = width / 2;
    radiance(width, height, |x, y| {
        let sun = (width / 2 - 2..width / 2 + 2).contains(&x)
            && (height / 4 - 2..height / 4 + 2).contains(&y);
        if sun {
            [20_000.0, 18_000.0, 14_000.0]
        } else if y < height / 2 {
            [0.2, 0.35, 0.7]
        } else {
            [0.12, 0.1, 0.08]
        }
    })
}

#[test]
fn pixels_keep_light_and_never_hold_nonsense() {
    for color in [
        [0.0; 3],
        [1.0, 0.5, 0.25],
        [65_408.0, 1.0, 0.0],
        [0.001, 0.0005, 0.0],
        [511.9, 0.0, 3.0],
    ] {
        let kept = unpack(pack(color));
        let largest = color.into_iter().fold(0.0f32, f32::max);
        for (kept, value) in kept.into_iter().zip(color) {
            assert!(
                (kept - value).abs() <= largest / 256.0,
                "{color:?} became {kept:?}"
            );
        }
    }
    assert_eq!(unpack(pack([f32::NAN, -1.0, 0.0])), [0.0; 3]);
    assert_eq!(
        unpack(pack([f32::INFINITY, 1.0e30, 0.0])),
        [MAX_RADIANCE, MAX_RADIANCE, 0.0]
    );
}

#[test]
fn every_radiance_encoding_gives_the_same_image() {
    let color = |x: usize, y: usize| {
        [
            x as f32 * 0.5,
            y as f32 * 100.0,
            if x < 20 { 3.0 } else { 0.01 },
        ]
    };
    let flat = radiance(200, 3, color);
    let expected = decode(&flat).expect("plain pixels").base;
    assert!(close(
        unpack(expected.pixels[2 * 200 + 7]),
        [3.5, 200.0, 3.0],
        0.3
    ));

    let pixels = |y: usize| (0..200).map(|x| rgbe(color(x, y))).collect::<Vec<_>>();
    let mut newer = header("-Y 3 +X 200");
    let mut flipped = header("+Y 3 -X 200");
    for y in 0..3 {
        newer.extend(encoded_row(&pixels(y)));
        let mut row = pixels(2 - y);
        row.reverse();
        flipped.extend(encoded_row(&row));
    }
    assert_eq!(decode(&newer).expect("newer").base, expected);
    assert_eq!(decode(&flipped).expect("flipped").base, expected);

    // The older encoding repeats the last pixel, here 256 + 43 times.
    let mut older = header("-Y 1 +X 300");
    older.extend([128, 64, 32, 130, 1, 1, 1, 43, 1, 1, 1, 1]);
    let older = decode(&older).expect("older").base;
    assert_eq!((older.width, older.height), (300, 1));
    assert!(
        older
            .pixels
            .iter()
            .all(|&pixel| unpack(pixel) == [2.0, 1.0, 0.5])
    );
}

#[test]
fn broken_files_are_errors() {
    let good = {
        let mut file = header("-Y 4 +X 64");
        for y in 0..4 {
            let row: Vec<_> = (0..64).map(|x| rgbe([x as f32, y as f32, 1.0])).collect();
            file.extend(encoded_row(&row));
        }
        file
    };
    assert!(decode(&good).is_ok());
    for length in 0..good.len() {
        assert!(
            decode(&good[..length]).is_err(),
            "{length} bytes were enough"
        );
    }
    // Changed bytes may give another image, but never a crash.
    for index in 0..good.len() {
        for value in [0, 1, 2, 127, 128, 129, 255] {
            let mut bad = good.clone();
            bad[index] = value;
            let _ = decode(&bad);
        }
    }
    for (size, message) in [
        ("-Y 0 +X 4", "empty"),
        ("-Y 100000000 +X 100000000", "too large"),
        ("-Y 32000 +X 32000", "too large"),
        ("-Y 99999999999999999999999 +X 4", "unusable size"),
        ("-Y -4 +X 4", "unusable size"),
        ("+X 4 -Y 4", "columns"),
        ("-Y 8192 +X 16384", "too early"),
        ("nonsense", "unusable size"),
    ] {
        let error = decode(&header(size)).expect_err(size);
        assert!(error.contains(message), "{size}: {error}");
    }
    let mut run = header("-Y 1 +X 4");
    run.extend([9, 9, 9, 130, 1, 1, 1, 200]);
    assert!(decode(&run).expect_err("run").contains("doesn't fit"));
    assert!(
        decode(b"#?RADIANCE\nFORMAT=8-bit\n\n-Y 1 +X 1\nabcd")
            .expect_err("format")
            .contains("8-bit")
    );
}

#[test]
fn a_wide_image_is_halved_while_it_loads() {
    let mut file = header("-Y 4 +X 16384");
    for y in 0..4 {
        file.extend(encoded_row(&vec![
            rgbe([
                if y < 2 { 2.0 } else { 8.0 },
                0.0,
                0.0
            ]);
            16384
        ]));
    }
    let image = decode(&file).expect("wide");
    assert_eq!((image.width(), image.height()), (8192, 2));
    assert_eq!(unpack(image.base.pixels[0])[0], 2.0);
    assert_eq!(unpack(image.base.pixels[8192])[0], 8.0);
}

#[cfg(feature = "exr")]
#[test]
fn openexr_files_load_and_broken_ones_are_errors() {
    use exr::prelude::*;
    let mut file = Vec::new();
    Image::from_channels(
        (64, 32),
        SpecificChannels::rgb(|at: Vec2<usize>| (at.0 as f32, 100.0f32, at.1 as f32 * 0.5)),
    )
    .write()
    .to_buffered(std::io::Cursor::new(&mut file))
    .expect("write");
    assert!(is_hdr(&file));
    let image = decode(&file).expect("exr");
    assert_eq!((image.width(), image.height()), (64, 32));
    assert!(close(
        unpack(image.base.pixels[10 * 64 + 40]),
        [40.0, 100.0, 5.0],
        0.05
    ));
    for length in 0..file.len() {
        assert!(
            decode(&file[..length]).is_err(),
            "{length} bytes were enough"
        );
    }
    for index in 0..file.len().min(400) {
        for value in [0, 1, 127, 255] {
            let mut bad = file.clone();
            bad[index] = value;
            let _ = decode(&bad);
        }
    }
}

#[test]
fn an_even_sky_lights_every_level_evenly() {
    for (width, height) in [(1024, 512), (100, 50), (3, 7)] {
        let sky = decode(&radiance(width, height, |_, _| [4.0, 2.0, 1.0])).expect("sky");
        let roughest = sky.roughest_level();
        assert_eq!(
            (sky.level(roughest).width, sky.level(roughest).height),
            (64, 32)
        );
        assert_eq!(sky.level(roughest + 1).width, 32);
        for index in 0..=roughest + 1 {
            for &pixel in &sky.level(index).pixels {
                assert!(
                    close(unpack(pixel), [4.0, 2.0, 1.0], 0.02),
                    "level {index}: {:?}",
                    unpack(pixel)
                );
            }
        }
    }
}

#[test]
fn a_sun_lights_surfaces_that_face_it() {
    let sky = decode(&sunny_sky(1024)).expect("sky");
    let diffuse = |x, y, z| sky.sample(direction_uv([x, y, z]), sky.roughest_level() as f32 + 1.0);
    let facing = diffuse(1.0, 1.0, 0.0);
    // The sun covers 16 pixels of (2 pi / 1024)^2, foreshortened at 45 degrees.
    let sun = 20_000.0
        * 16.0
        * (std::f32::consts::TAU / 1024.0).powi(2)
        * std::f32::consts::FRAC_1_SQRT_2
        / std::f32::consts::PI;
    assert!(
        (facing[0] - sun - 0.2).abs() < sun * 0.05,
        "{facing:?}, expected {sun}"
    );
    // Half as much light at 60 degrees, and none from behind.
    let turned = Vec3::new(1.0, 1.0, 0.0)
        .normalized()
        .scale(0.5)
        .add(Vec3::new(0.0, 0.0, 1.0).scale(0.75f32.sqrt()));
    let half = diffuse(turned.x, turned.y, turned.z);
    assert!(
        (half[0] - 0.2 - sun * 0.5).abs() < sun * 0.06,
        "{half:?}, expected {}",
        sun * 0.5
    );
    assert!(diffuse(-1.0, -1.0, 0.0)[0] < 0.3);

    // Straight up, where every longitude meets, it's as bright from all of them.
    let up: Vec<f32> = (0..8)
        .map(|side| sky.sample([side as f32 / 8.0, 0.0], sky.roughest_level() as f32 + 1.0)[0])
        .collect();
    assert!(
        up.iter()
            .all(|&light| (light - 0.2 - sun * std::f32::consts::FRAC_1_SQRT_2).abs() < sun * 0.02),
        "{up:?}"
    );

    // A rougher material spreads the sun's reflection.
    let reflected = |level: usize| sky.sample(direction_uv([1.0, 1.0, 0.0]), level as f32)[0];
    let levels: Vec<f32> = (0..=sky.roughest_level()).map(reflected).collect();
    assert!(
        levels.windows(2).all(|pair| pair[0] > pair[1] * 1.2),
        "{levels:?}"
    );
    // In one spot: the light falls all the way around from it.
    for index in 1..=sky.roughest_level() {
        let Level {
            width,
            height,
            pixels,
        } = sky.level(index);
        let row = height / 4 * width;
        let around: Vec<f32> = pixels[row..row + width / 2 + 1]
            .iter()
            .map(|&pixel| unpack(pixel)[0])
            .collect();
        let bright = around
            .windows(2)
            .filter(|pair| pair[0] > pair[1] * 1.02)
            .count();
        assert_eq!(bright, 0, "level {index}: {around:?}");
    }
    // And keeps nearly all of its light.
    let energy = |index: usize| {
        let level = sky.level(index);
        let mut sum = 0.0f64;
        for (row, pixels) in level.pixels.chunks_exact(level.width).enumerate() {
            let area = ((row as f64 + 0.5) / level.height as f64 * std::f64::consts::PI).sin()
                / (level.width * level.height) as f64;
            sum += pixels
                .iter()
                .map(|&pixel| f64::from(unpack(pixel)[0]))
                .sum::<f64>()
                * area;
        }
        sum
    };
    let all: Vec<f64> = (0..=sky.roughest_level()).map(energy).collect();
    assert!(
        all.iter()
            .all(|energy| (energy / all[0] - 1.0).abs() < 0.12),
        "{all:?}"
    );
}

#[test]
fn eight_bit_code_sees_display_colours() {
    let image = decode(&radiance(2, 1, |x, _| {
        if x == 0 { [0.25, 1.0, 9.0] } else { [0.0; 3] }
    }));
    let pixels = image.expect("image").to_rgba8();
    assert_eq!(pixels.get_pixel(0, 0).0, [136, 255, 255, 255]);
    assert_eq!(pixels.get_pixel(1, 0).0, [0, 0, 0, 255]);
    let preview = decode(&sunny_sky(256)).expect("sky").preview(100);
    assert_eq!(preview.dimensions(), (64, 32));
}

#[test]
#[ignore = "prints how long a 4K sky takes; run in release mode with --ignored --nocapture"]
fn benchmark_4k() {
    let mut file = header("-Y 2048 +X 4096");
    for y in 0..2048 {
        let row: Vec<_> = (0..4096)
            .map(|x| rgbe([(x * y % 97) as f32, x as f32 * 0.01, y as f32]))
            .collect();
        file.extend(encoded_row(&row));
    }
    let started = std::time::Instant::now();
    let image = decode(&file).expect("sky");
    let decoded = started.elapsed();
    image.level(1);
    let lit = started.elapsed() - decoded;
    image.to_rgba8();
    let shown = started.elapsed() - decoded - lit;
    println!("decode {decoded:?}, light {lit:?}, 8-bit copy {shown:?}");
}
