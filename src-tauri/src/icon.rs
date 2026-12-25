//! Tray icons: a ring for the macOS menu bar, which has text next to it, and
//! a badge with the number itself for the Windows taskbar, which has none.

use tauri::image::Image;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Normal,
    Warning,
    Critical,
}

impl Tone {
    pub fn from_severity(severity: &str) -> Self {
        match severity {
            "warning" => Tone::Warning,
            "critical" => Tone::Critical,
            _ => Tone::Normal,
        }
    }
}

#[cfg_attr(windows, allow(dead_code))]
pub mod ring {
    use super::{Image, Tone};

    const SIZE: u32 = 44;
    const TRACK_ALPHA: f64 = 0.3;

    /// macOS tints the normal icon itself to match a light or dark menu bar.
    pub fn is_template(tone: Tone) -> bool {
        cfg!(target_os = "macos") && tone == Tone::Normal
    }

    fn rgb(tone: Tone) -> [u8; 3] {
        match tone {
            Tone::Normal if cfg!(target_os = "macos") => [0, 0, 0],
            Tone::Normal => [130, 150, 170],
            Tone::Warning => [240, 160, 20],
            Tone::Critical => [225, 60, 50],
        }
    }

    pub fn draw(percent: f64, tone: Tone) -> Image<'static> {
        let filled = percent.clamp(0.0, 100.0) / 100.0;
        let center = f64::from(SIZE) / 2.0;
        let (radius, half_width) = (center - 7.0, 3.5);
        let [r, g, b] = rgb(tone);

        let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let dx = f64::from(x) + 0.5 - center;
                let dy = f64::from(y) + 0.5 - center;
                let coverage = (half_width + 0.5 - (dx.hypot(dy) - radius).abs()).clamp(0.0, 1.0);
                // Fraction of the circle, clockwise from the top.
                let turn = dx.atan2(-dy).rem_euclid(std::f64::consts::TAU) / std::f64::consts::TAU;
                let strength = if turn < filled { 1.0 } else { TRACK_ALPHA };
                rgba.extend([r, g, b, (coverage * strength * 255.0).round() as u8]);
            }
        }
        Image::new_owned(rgba, SIZE, SIZE)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn alpha(image: &Image, x: u32, y: u32) -> u8 {
            image.rgba()[((y * SIZE + x) * 4 + 3) as usize]
        }

        #[test]
        fn fills_clockwise_from_the_top() {
            let quarter = draw(25.0, Tone::Normal);
            assert_eq!(alpha(&quarter, 32, 11), 255);
            assert!(alpha(&quarter, 11, 32) < 100);
            assert_eq!(alpha(&quarter, 22, 22), 0);
        }
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
pub mod badge {
    use super::{Image, Tone};

    /// Twice the 16 px tray slot, and every shape sits on even pixels, so the
    /// icon stays sharp when Windows halves it at 100% scaling.
    const SIZE: usize = 32;
    const WHITE: [u8; 3] = [255, 255, 255];
    const STALE: [u8; 3] = [110, 113, 118];

    const DIGITS: [[u8; 5]; 10] = [
        [0b111, 0b101, 0b101, 0b101, 0b111],
        [0b010, 0b110, 0b010, 0b010, 0b111],
        [0b111, 0b001, 0b111, 0b100, 0b111],
        [0b111, 0b001, 0b111, 0b001, 0b111],
        [0b101, 0b101, 0b111, 0b001, 0b001],
        [0b111, 0b100, 0b111, 0b001, 0b111],
        [0b111, 0b100, 0b111, 0b101, 0b111],
        [0b111, 0b001, 0b010, 0b010, 0b010],
        [0b111, 0b101, 0b111, 0b101, 0b111],
        [0b111, 0b101, 0b111, 0b001, 0b111],
    ];
    const DASH: [u8; 5] = [0, 0, 0b111, 0, 0];
    /// "100" only fits with a one-pixel-wide digit one.
    const HUNDRED: [u16; 5] = [
        0b1_0111_0111,
        0b1_0101_0101,
        0b1_0101_0101,
        0b1_0101_0101,
        0b1_0111_0111,
    ];

    /// What the badge shows: the main limit as a number, the second as a bar.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct Reading {
        pub number: Option<f64>,
        pub bar: Option<f64>,
        pub tone: Tone,
        pub stale: bool,
    }

    struct Canvas(Vec<u8>);

    impl Canvas {
        fn fill(&mut self, x: usize, y: usize, width: usize, height: usize, [r, g, b]: [u8; 3]) {
            for row in y..y + height {
                for column in x..x + width {
                    let at = (row * SIZE + column) * 4;
                    self.0[at..at + 4].copy_from_slice(&[r, g, b, 255]);
                }
            }
        }

        fn glyphs(&mut self, rows: [u16; 5], columns: usize, dot: (usize, usize), top: usize) {
            let left = (SIZE - columns * dot.0) / 2;
            for (y, row) in rows.into_iter().enumerate() {
                for x in (0..columns).filter(|x| row >> (columns - 1 - x) & 1 == 1) {
                    self.fill(left + x * dot.0, top + y * dot.1, dot.0, dot.1, WHITE);
                }
            }
        }
    }

    fn background(reading: &Reading) -> [u8; 3] {
        match reading.tone {
            _ if reading.stale => STALE,
            Tone::Normal => [38, 92, 160],
            Tone::Warning => [176, 98, 0],
            Tone::Critical => [190, 40, 34],
        }
    }

    fn mix(base: [u8; 3], amount: f64) -> [u8; 3] {
        base.map(|c| (f64::from(c) + (255.0 - f64::from(c)) * amount) as u8)
    }

    pub fn draw(reading: Reading) -> Image<'static> {
        let color = background(&reading);
        let mut canvas = Canvas(vec![0; SIZE * SIZE * 4]);
        // A square with the corners cut by one tray pixel.
        canvas.fill(2, 0, SIZE - 4, SIZE, color);
        canvas.fill(0, 2, SIZE, SIZE - 4, color);

        let has_bar = reading.bar.is_some();
        let top = if has_bar { 2 } else { 6 };
        match reading.number.map(|n| n.round().clamp(0.0, 100.0) as usize) {
            Some(100) => canvas.glyphs(HUNDRED, 9, (3, 4), top),
            Some(n) if n >= 10 => {
                let (tens, ones) = (DIGITS[n / 10], DIGITS[n % 10]);
                let rows = std::array::from_fn(|i| u16::from(tens[i]) << 4 | u16::from(ones[i]));
                canvas.glyphs(rows, 7, (4, 4), top);
            }
            Some(n) => canvas.glyphs(DIGITS[n].map(u16::from), 3, (4, 4), top),
            None => canvas.glyphs(DASH.map(u16::from), 3, (4, 4), top),
        }

        if let Some(bar) = reading.bar {
            let width = SIZE - 4;
            let filled = (bar.clamp(0.0, 100.0) / 100.0 * width as f64).round() as usize;
            canvas.fill(2, 24, width, 4, mix(color, 0.3));
            canvas.fill(2, 24, filled, 4, WHITE);
        }
        Image::new_owned(canvas.0, SIZE as u32, SIZE as u32)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn reading(number: Option<f64>, bar: Option<f64>) -> Reading {
            Reading {
                number,
                bar,
                tone: Tone::Normal,
                stale: false,
            }
        }

        fn white(image: &Image, x: usize, y: usize) -> bool {
            image.rgba()[(y * SIZE + x) * 4..][..3] == WHITE
        }

        #[test]
        fn every_percentage_fits() {
            for n in 0..=100 {
                draw(reading(Some(f64::from(n)), Some(f64::from(n))));
            }
        }

        #[test]
        fn bar_length_follows_the_second_limit() {
            let half = draw(reading(Some(7.0), Some(50.0)));
            assert!(white(&half, 2, 25) && white(&half, 15, 25));
            assert!(!white(&half, 16, 25));
        }

        #[test]
        fn different_numbers_look_different() {
            let images: std::collections::HashSet<Vec<u8>> = (0..=100)
                .map(|n| draw(reading(Some(f64::from(n)), None)).rgba().to_vec())
                .chain([draw(reading(None, None)).rgba().to_vec()])
                .collect();
            assert_eq!(images.len(), 102);
        }
    }
}
