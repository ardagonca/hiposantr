//! Origin-time window and playback. The knowledge cut stays fixed while this moves.
use crate::{catalog, ingest::Event};
use eframe::egui;

const DAY: i64 = 86_400_000;
const FIRST_DAY: i64 = -25_567; // 1900-01-01
const SPEEDS: [(i64, &str, &str); 4] = [
    (1, "1 gün/sn", "1 day/s"),
    (7, "7 gün/sn", "7 days/s"),
    (30, "30 gün/sn", "30 days/s"),
    (365, "1 yıl/sn", "1 year/s"),
];
pub const MARK: egui::Color32 = egui::Color32::from_rgb(0xF0, 0xE4, 0x42);

/// Indices of time-sorted events inside an inclusive window.
pub fn range(events: &[Event], (start, end): (i64, i64)) -> std::ops::Range<usize> {
    let first = events.partition_point(|event| event.origin_time_ms < start);
    first
        ..events
            .partition_point(|event| event.origin_time_ms <= end)
            .max(first)
}

fn speed_name(i: usize) -> &'static str {
    let (_, tr, en) = SPEEDS[i];
    if crate::lang::english() {
        en
    } else {
        tr
    }
}

/// Marked on the timeline.
pub fn is_large(event: &Event) -> bool {
    event.magnitude.is_some_and(|m| m >= 6.5)
}

pub struct Timeline {
    start_day: i64,
    end_day: i64,
    cursor: i64,
    playing: bool,
    speed: usize,
}

impl Timeline {
    pub fn new(now: i64) -> Self {
        let end_day = now.div_euclid(DAY);
        Self {
            start_day: FIRST_DAY,
            end_day,
            cursor: (end_day + 1) * DAY - 1,
            playing: false,
            speed: 3,
        }
    }

    /// Whole selected range, regardless of the cursor.
    pub fn bounds(&self) -> (i64, i64) {
        (self.start_day * DAY, (self.end_day + 1) * DAY - 1)
    }

    /// Visible and analysed window: from the start of the range to the cursor.
    pub fn window(&self) -> (i64, i64) {
        (self.bounds().0, self.cursor)
    }

    pub fn toggle(&mut self) {
        let (start, end) = self.bounds();
        self.playing = !self.playing;
        if self.playing && self.cursor >= end {
            self.cursor = start;
        }
    }

    fn advance(&mut self, seconds: f64) {
        let (start, end) = self.bounds();
        if self.playing {
            self.cursor += (seconds * (SPEEDS[self.speed].0 * DAY) as f64) as i64;
            self.playing = self.cursor < end;
        }
        self.cursor = self.cursor.clamp(start, end);
    }

    /// `large` holds only the events to mark, sorted by time.
    pub fn show(&mut self, ui: &mut egui::Ui, large: &[Event]) {
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(if self.playing {
                    t!("Durdur", "Stop")
                } else {
                    t!("Oynat", "Play")
                })
                .on_hover_text(t!("Boşluk tuşu", "Space key"))
                .clicked()
            {
                self.toggle();
            }
            egui::ComboBox::from_id_salt("speed")
                .width(90.0)
                .selected_text(speed_name(self.speed))
                .show_ui(ui, |ui| {
                    for i in 0..SPEEDS.len() {
                        ui.selectable_value(&mut self.speed, i, speed_name(i));
                    }
                });
            let today = catalog::now_ms().div_euclid(DAY).max(self.end_day);
            let limits = [FIRST_DAY..=self.end_day, self.start_day..=today];
            for ((label, day), limits) in [
                (t!("Başlangıç", "Start"), &mut self.start_day),
                (t!("Bitiş", "End"), &mut self.end_day),
            ]
            .into_iter()
            .zip(limits)
            {
                ui.label(label);
                ui.add(
                    egui::DragValue::new(day)
                        .range(limits)
                        .custom_formatter(|day, _| catalog::utc(day as i64 * DAY)[..10].into())
                        .custom_parser(|text| parse_day(text).map(|day| day as f64)),
                )
                .on_hover_text(t!(
                    "Sürükleyin veya tıklayıp YYYY-AA-GG yazın",
                    "Drag, or click and type YYYY-MM-DD"
                ));
            }
            ui.label(t!(
                "İmleç: {} UTC",
                "Cursor: {} UTC",
                catalog::utc(self.cursor)[..16].replace('T', " ")
            ));
        });
        self.advance(f64::from(ui.input(|input| input.stable_dt)));
        if self.playing {
            ui.ctx().request_repaint();
        }
        let (start, end) = self.bounds();
        ui.spacing_mut().slider_width = ui.available_width();
        let slider = ui.add(egui::Slider::new(&mut self.cursor, start..=end).show_value(false));
        // Marks for large events, laid out like the slider's own track.
        let track = slider.rect.x_range().shrink(slider.rect.height() / 2.5);
        let pointer = slider.interact_pointer_pos().or(slider.hover_pos());
        let mut near: Option<(f32, &Event)> = None;
        for event in &large[range(large, (start, end))] {
            let m = event.magnitude.unwrap_or_default();
            let part = (event.origin_time_ms - start) as f64 / (end - start) as f64;
            let x = track.min + track.span() * part as f32;
            let height = if m >= 7.5 { 10.0 } else { 5.0 };
            let top = slider.rect.top();
            ui.painter()
                .vline(x, top..=top + height, egui::Stroke::new(1.5_f32, MARK));
            let distance = pointer.map_or(f32::INFINITY, |pos| (pos.x - x).abs());
            if distance <= 4.0 && near.is_none_or(|(best, _)| distance < best) {
                near = Some((distance, event));
            }
        }
        if let Some((_, event)) = near {
            // The slider senses drags only, so a click also ends as a drag.
            if slider.drag_stopped() {
                self.cursor = event.origin_time_ms;
            }
            slider.on_hover_text(t!(
                "M{:.1} · {} · {:.2}°K, {:.2}°D",
                "M{:.1} · {} · {:.2}°N, {:.2}°E",
                event.magnitude.unwrap_or_default(),
                &catalog::utc(event.origin_time_ms)[..10],
                event.latitude,
                event.longitude
            ));
        }
    }
}

fn parse_day(text: &str) -> Option<i64> {
    let date = chrono::NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d").ok()?;
    Some(date.and_hms_opt(0, 0, 0)?.and_utc().timestamp() / 86_400)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_stays_in_range_stops_at_the_end_and_restarts() {
        assert_eq!(parse_day("1900-01-01"), Some(FIRST_DAY));
        assert_eq!(parse_day("2023-02-30"), None);
        let mut time = Timeline::new(10 * DAY + 5);
        assert_eq!(time.window(), (FIRST_DAY * DAY, 11 * DAY - 1));
        time.start_day = 9;
        time.speed = 0;
        time.toggle();
        assert_eq!(time.window(), (9 * DAY, 9 * DAY));
        time.advance(0.5);
        assert_eq!((time.cursor, time.playing), (9 * DAY + DAY / 2, true));
        time.advance(5.0);
        assert_eq!((time.cursor, time.playing), (11 * DAY - 1, false));
        // Moving the range keeps the cursor inside it, also while stopped.
        time.end_day = 9;
        time.advance(1.0);
        assert_eq!(time.cursor, 10 * DAY - 1);
    }

    #[test]
    fn mouse_starts_playback_and_jumps_to_a_large_event() {
        let events: Vec<_> = crate::ingest::parse_batch(
            &include_bytes!("../tests/fixtures/turkey_2023_02_06_08.geojson")[..],
        )
        .unwrap()
        .events
        .into_iter()
        .filter(|event| event.id == "us6000jllz")
        .collect();
        let quake = events[0].origin_time_ms;
        let mut time = Timeline::new(quake);
        // Three days, so the event is away from the slider handle at the end.
        time.start_day = time.end_day - 2;
        time.speed = 0;
        let ctx = egui::Context::default();
        let frame = |time: &mut Timeline, events_in| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 100.0),
                )),
                events: events_in,
                ..Default::default()
            };
            let mut row = egui::Rect::NOTHING;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    time.show(ui, &events);
                    row = ui.min_rect();
                    row.max.y = ui.cursor().top() - ui.spacing().item_spacing.y;
                });
            });
            row
        };
        let press = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let click = |time: &mut Timeline, pos| {
            frame(time, vec![egui::Event::PointerMoved(pos)]);
            frame(time, vec![press(pos, true)]);
            frame(time, vec![press(pos, false)])
        };
        let area = click(&mut time, egui::pos2(500.0, 95.0));
        let (start, end) = time.bounds();
        let part = (quake - start) as f32 / (end - start) as f32;
        let y = area.bottom() - 9.0;
        click(
            &mut time,
            egui::pos2(area.left() + 7.0 + (area.width() - 14.0) * part, y),
        );
        assert_eq!(time.cursor, quake);
        click(&mut time, egui::pos2(area.left() + 12.0, area.top() + 9.0));
        assert!(time.playing && time.cursor > quake);
    }
}
