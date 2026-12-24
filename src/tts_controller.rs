use crate::{ReaderView, notify_simple};
use gpui_kit::*;
use std::time::Duration;

impl ReaderView {
    pub(crate) fn stop_tts(&mut self) {
        if let Some(engine) = &mut self.tts_engine {
            let _ = engine.stop();
        }
        self.tts_speaking = false;
        self.tts_paused = false;
        self.tts_sleep_epoch = self.tts_sleep_epoch.wrapping_add(1);
        self.tts_sleep_minutes = 0;
        self.tts_active_snippet = None;
    }

    fn ensure_tts_engine(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.tts_engine.is_some() {
            return true;
        }
        match tts::Tts::default() {
            Ok(mut engine) => {
                if !self.state.tts_voice_name.is_empty()
                    && let Ok(voices) = engine.voices()
                    && let Some(voice) = voices
                        .into_iter()
                        .find(|v| v.name() == self.state.tts_voice_name)
                {
                    let _ = engine.set_voice(&voice);
                }
                self.tts_engine = Some(engine);
                true
            }
            Err(e) => {
                notify_simple(window, cx, "TTS Unavailable", format!("{e}"));
                false
            }
        }
    }

    pub(crate) fn apply_tts_rate(engine: &mut tts::Tts, mult: f32) {
        let normal = engine.normal_rate();
        let min = engine.min_rate();
        let max = engine.max_rate();
        let rate = if mult <= 1.0 {
            let t = ((mult - 0.5) / 0.5).clamp(0.0, 1.0);
            min + t * (normal - min)
        } else {
            let t = ((mult - 1.0) / 1.5).clamp(0.0, 1.0);
            normal + t * (max - normal)
        };
        let _ = engine.set_rate(rate);
    }

    pub(crate) fn toggle_tts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tts_speaking {
            self.stop_tts();
            cx.notify();
            return;
        }
        let selected = Self::selected_text(window, cx);
        let text = if !selected.is_empty() {
            selected
        } else {
            self.tts_text.trim().to_string()
        };
        if text.is_empty() {
            notify_simple(
                window,
                cx,
                "Read Aloud",
                "No text to speak in this section.".into(),
            );
            return;
        }
        if !self.ensure_tts_engine(window, cx) {
            return;
        }
        if let Some(engine) = &mut self.tts_engine {
            Self::apply_tts_rate(engine, self.tts_rate);
            let snippet = text
                .split(['.', '!', '?', '\n'])
                .map(str::trim)
                .find(|s| s.len() >= 4)
                .map(|s| s.chars().take(120).collect::<String>());
            if let Err(e) = engine.speak(text, true) {
                self.tts_speaking = false;
                self.tts_paused = false;
                self.tts_active_snippet = None;
                notify_simple(window, cx, "TTS Error", format!("{e}"));
            } else {
                self.tts_speaking = true;
                self.tts_paused = false;
                self.tts_active_snippet = snippet;
            }
        }
        cx.notify();
    }

    pub(crate) fn toggle_tts_pause(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tts_speaking {
            if let Some(engine) = &mut self.tts_engine {
                let _ = engine.stop();
            }
            self.tts_speaking = false;
            self.tts_paused = true;
            cx.notify();
        } else if self.tts_paused {
            self.toggle_tts(window, cx);
        }
    }

    pub(crate) fn cycle_tts_voice(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ensure_tts_engine(window, cx) {
            return;
        }
        let voices = match self.tts_engine.as_ref().and_then(|e| e.voices().ok()) {
            Some(v) if !v.is_empty() => v,
            _ => {
                notify_simple(window, cx, "TTS Voices", "No OS voices available.".into());
                return;
            }
        };
        let cur_idx = voices
            .iter()
            .position(|v| v.name() == self.state.tts_voice_name)
            .map(|i| (i + 1) % voices.len())
            .unwrap_or(0);
        let chosen = &voices[cur_idx];
        let name = chosen.name();
        if let Some(engine) = &mut self.tts_engine {
            let _ = engine.set_voice(chosen);
        }
        self.state.tts_voice_name = name.clone();
        self.save_state();
        notify_simple(window, cx, "TTS Voice", name);
        if self.tts_speaking {
            let saved_sleep = self.tts_sleep_minutes;
            self.stop_tts();
            self.toggle_tts(window, cx);
            if saved_sleep > 0 {
                self.set_tts_sleep_timer(saved_sleep, cx);
            }
        } else {
            cx.notify();
        }
    }

    pub(crate) fn cycle_tts_sleep_timer(&mut self, cx: &mut Context<Self>) {
        let next = match self.tts_sleep_minutes {
            0 => 15,
            15 => 30,
            30 => 60,
            _ => 0,
        };
        self.set_tts_sleep_timer(next, cx);
    }

    pub(crate) fn set_tts_sleep_timer(&mut self, minutes: u32, cx: &mut Context<Self>) {
        self.tts_sleep_epoch = self.tts_sleep_epoch.wrapping_add(1);
        self.tts_sleep_minutes = minutes;
        if minutes == 0 {
            cx.notify();
            return;
        }
        let epoch = self.tts_sleep_epoch;
        let bg = cx.background_executor().clone();
        cx.spawn(async move |view, cx| {
            bg.timer(Duration::from_secs(u64::from(minutes) * 60)).await;
            let _ = view.update(cx, |view, cx| {
                if view.tts_sleep_epoch == epoch {
                    view.stop_tts();
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn adjust_tts_rate(
        &mut self,
        delta: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tts_rate = (self.tts_rate + delta).clamp(0.5, 2.5);
        if let Some(engine) = &mut self.tts_engine {
            Self::apply_tts_rate(engine, self.tts_rate);
        }
        if self.tts_speaking {
            let saved_sleep = self.tts_sleep_minutes;
            self.stop_tts();
            self.toggle_tts(window, cx);
            if saved_sleep > 0 {
                self.set_tts_sleep_timer(saved_sleep, cx);
            }
        } else {
            cx.notify();
        }
    }
}
