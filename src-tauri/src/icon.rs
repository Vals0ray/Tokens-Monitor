//! Іконка панелі: кільце, заповнене на відсоток ліміту.

use tauri::image::Image;

const SIZE: u32 = 44;
const TRACK_ALPHA: f64 = 0.3;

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

    /// Звичайну іконку macOS сама фарбує під світлу чи темну панель.
    pub fn is_template(self) -> bool {
        cfg!(target_os = "macos") && self == Tone::Normal
    }

    fn rgb(self) -> [u8; 3] {
        match self {
            Tone::Normal if cfg!(target_os = "macos") => [0, 0, 0],
            Tone::Normal => [130, 150, 170],
            Tone::Warning => [240, 160, 20],
            Tone::Critical => [225, 60, 50],
        }
    }
}

pub fn ring(percent: f64, tone: Tone) -> Image<'static> {
    let filled = percent.clamp(0.0, 100.0) / 100.0;
    let center = f64::from(SIZE) / 2.0;
    let (radius, half_width) = (center - 7.0, 3.5);
    let [r, g, b] = tone.rgb();

    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = f64::from(x) + 0.5 - center;
            let dy = f64::from(y) + 0.5 - center;
            let coverage = (half_width + 0.5 - (dx.hypot(dy) - radius).abs()).clamp(0.0, 1.0);
            // Частка кола за годинниковою стрілкою від верхньої точки.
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
        let quarter = ring(25.0, Tone::Normal);
        assert_eq!(alpha(&quarter, 32, 11), 255);
        assert!(alpha(&quarter, 11, 32) < 100);
        assert_eq!(alpha(&quarter, 22, 22), 0);
    }
}
