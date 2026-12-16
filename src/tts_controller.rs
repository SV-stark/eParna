use crate::{ReaderView, notify_simple};
use gpui_kit::*;

impl ReaderView {
    pub(crate) fn stop_tts(&mut self) {
        if let Some(engine) = &mut self.tts_engine {
            let _ = engine.stop();
        }
        self.tts_speaking = false;
        self.tts_active_snippet = None;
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
        if self.tts_engine.is_none() {
            match tts::Tts::default() {
                Ok(engine) => self.tts_engine = Some(engine),
                Err(e) => {
                    notify_simple(window, cx, "TTS Unavailable", format!("{e}"));
                    return;
                }
            }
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
                self.tts_active_snippet = None;
                notify_simple(window, cx, "TTS Error", format!("{e}"));
            } else {
                self.tts_speaking = true;
                self.tts_active_snippet = snippet;
            }
        }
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
            self.stop_tts();
            self.toggle_tts(window, cx);
        } else {
            cx.notify();
        }
    }
}
