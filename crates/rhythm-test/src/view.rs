use engine_rhythm::{BeatMatch, BeatPhase, TimingError, TimingGrade};
use font8x8::{BASIC_FONTS, UnicodeFonts};

pub const WIDTH: u32 = 680;
pub const HEIGHT: u32 = 428;

const BACKGROUND: u32 = 0x10_1816;
const PANEL: u32 = 0x19_2520;
const BORDER: u32 = 0x36_4940;
const INK: u32 = 0xec_f1df;
const MUTED: u32 = 0xa2_b7a7;
const GOLD: u32 = 0xf0_cb6e;
const GREEN: u32 = 0xae_d8a0;
const RED: u32 = 0xff_b49e;

pub enum PlaybackView {
    Starting,
    Playing(BeatPhase),
    Unavailable,
}

#[derive(Clone, Copy)]
pub struct Tap {
    pub beat: BeatMatch,
    pub grade: TimingGrade,
}

pub struct Frame {
    pub playback: PlaybackView,
    pub tap: Option<Tap>,
    pub bpm: u32,
    pub perfect_ms: u64,
    pub on_beat_ms: u64,
}

pub fn draw(pixels: &mut [u32], width: u32, height: u32, frame: Frame) {
    let mut canvas = Canvas::new(pixels, width, height);
    canvas.text(32, 25, "GINKGO BILOBA", 1, GREEN);
    canvas.text(31, 48, "Rhythm test", 3, INK);
    canvas.card(521, 42, 127, 36);
    canvas.text(533, 53, &format!("{} BPM", frame.bpm), 2, GOLD);

    canvas.card(32, 106, 616, 126);
    match frame.playback {
        PlaybackView::Starting => canvas.text(52, 128, "Waiting for the first beat", 2, MUTED),
        PlaybackView::Unavailable => {
            canvas.text(52, 128, "Audio unavailable. Press R to retry.", 1, RED)
        }
        PlaybackView::Playing(phase) => draw_pulse(&mut canvas, phase),
    }

    canvas.card(32, 246, 616, 88);
    canvas.text(52, 261, "LAST TAP", 1, MUTED);
    if let Some(tap) = frame.tap {
        let (label, color) = match tap.grade {
            TimingGrade::Perfect => ("Perfect", GOLD),
            TimingGrade::OnBeat => ("On beat", GREEN),
            TimingGrade::OffBeat => ("Off beat", RED),
        };
        canvas.text(52, 282, label, 3, color);
        let offset = match tap.beat.error {
            TimingError::Early(value) => format!("{:.1} ms early", value.as_secs_f64() * 1_000.0),
            TimingError::Late(value) => format!("{:.1} ms late", value.as_secs_f64() * 1_000.0),
            TimingError::Exact => String::from("0.0 ms offset"),
        };
        canvas.text(348, 287, &offset, 2, INK);
    } else {
        canvas.text(52, 286, "Press Space on a click", 2, INK);
    }

    canvas.text(
        32,
        353,
        &format!("PERFECT +/- {} ms", frame.perfect_ms),
        2,
        GOLD,
    );
    canvas.text(32, 375, "LEFT / RIGHT", 1, MUTED);
    canvas.text(
        356,
        353,
        &format!("ON BEAT +/- {} ms", frame.on_beat_ms),
        2,
        GREEN,
    );
    canvas.text(356, 375, "DOWN / UP", 1, MUTED);
    canvas.rect(32, 395, 616, 1, BORDER);
    canvas.text(
        32,
        407,
        "SPACE TAP     R RESTART AUDIO     ESC CLOSE",
        1,
        MUTED,
    );
}

fn draw_pulse(canvas: &mut Canvas<'_>, phase: BeatPhase) {
    let active = (phase.index % 4) as i32;
    let fraction = phase.progress;
    canvas.text(
        52,
        121,
        &format!("BAR {}    BEAT {} / 4", phase.index / 4 + 1, active + 1),
        1,
        MUTED,
    );
    for beat in 0..4 {
        let center_x = 114 + beat * 149;
        let marker = if beat == 0 { GOLD } else { GREEN };
        canvas.disc(center_x, 171, 17, BORDER);
        if beat == active {
            let radius = if fraction < 0.18 { 15 } else { 9 };
            canvas.disc(center_x, 171, radius, marker);
        } else {
            canvas.disc(center_x, 171, 5, MUTED);
        }
    }
    canvas.rect(56, 207, 568, 4, BORDER);
    let progress = (f64::from(active) + fraction) / 4.0;
    canvas.rect(56, 207, (568.0 * progress).round() as i32, 4, GOLD);
}

struct Canvas<'a> {
    pixels: &'a mut [u32],
    width: u32,
    height: u32,
    scale: f64,
    left: f64,
    top: f64,
}

impl<'a> Canvas<'a> {
    fn new(pixels: &'a mut [u32], width: u32, height: u32) -> Self {
        pixels.fill(BACKGROUND);
        let scale =
            (f64::from(width) / f64::from(WIDTH)).min(f64::from(height) / f64::from(HEIGHT));
        Self {
            pixels,
            width,
            height,
            scale,
            left: (f64::from(width) - f64::from(WIDTH) * scale) / 2.0,
            top: (f64::from(height) - f64::from(HEIGHT) * scale) / 2.0,
        }
    }

    fn rect(&mut self, x: i32, y: i32, width: i32, height: i32, color: u32) {
        let column = |value: i32| {
            (self.left + f64::from(value) * self.scale)
                .round()
                .clamp(0.0, f64::from(self.width)) as usize
        };
        let row = |value: i32| {
            (self.top + f64::from(value) * self.scale)
                .round()
                .clamp(0.0, f64::from(self.height)) as usize
        };
        let start = column(x);
        let end = column(x + width);
        let stride = self.width as usize;
        for y in row(y)..row(y + height) {
            self.pixels[y * stride + start..y * stride + end].fill(color);
        }
    }

    fn card(&mut self, x: i32, y: i32, width: i32, height: i32) {
        self.rect(x, y, width, height, BORDER);
        self.rect(x + 1, y + 1, width - 2, height - 2, PANEL);
    }

    fn disc(&mut self, x: i32, y: i32, radius: i32, color: u32) {
        for dy in -radius..=radius {
            let dx = f64::from(radius * radius - dy * dy).sqrt() as i32;
            self.rect(x - dx, y + dy, dx * 2 + 1, 1, color);
        }
    }

    fn text(&mut self, x: i32, y: i32, text: &str, size: i32, color: u32) {
        for (column, char) in text.chars().enumerate() {
            if let Some(glyph) = BASIC_FONTS.get(char) {
                for (row, bits) in glyph.into_iter().enumerate() {
                    for bit in 0..8 {
                        if bits & (1 << bit) != 0 {
                            self.rect(
                                x + (column as i32 * 8 + bit) * size,
                                y + row as i32 * size,
                                size,
                                size,
                                color,
                            );
                        }
                    }
                }
            }
        }
    }
}
