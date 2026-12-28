use crate::{
    pdf::{Chapter, PdfDocument},
    theme::Palette,
    ui::widgets,
};
use eframe::egui::{self, Align, Context, Layout, Rect, RichText, Ui};
use std::{
    collections::HashMap,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

enum Event {
    List(Vec<Chapter>, &'static str),
    Summary(usize, String),
    Error(String),
}
#[derive(Default)]
pub struct Chapters {
    pub visible: bool,
    started: bool,
    entries: Vec<Chapter>,
    note: String,
    rx: Option<mpsc::Receiver<Event>>,
    cancel: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Drop for Chapters {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn heading(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(6)
        .find(|l| {
            let mut words = l.split_whitespace();
            let first = words.next().unwrap_or("").to_lowercase();
            let second = words.next().unwrap_or("");
            l.len() <= 120
                && !l.ends_with('.')
                && !l.contains("...")
                && (matches!(
                    first.as_str(),
                    "chapter" | "part" | "section" | "appendix" | "unit"
                ) && !second.is_empty()
                    || matches!(
                        l.to_lowercase().as_str(),
                        "introduction"
                            | "preface"
                            | "conclusion"
                            | "bibliography"
                            | "references"
                            | "index"
                            | "prologue"
                            | "epilogue"
                    ))
        })
        .map(str::to_owned)
}

// Extract a representative sentence from a small sample. No network or model required.
fn summarize(text: &str) -> String {
    let plain = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let words = |s: &str| {
        s.split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.chars().count() > 4)
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
    };
    let mut counts = HashMap::new();
    for word in words(&plain) {
        *counts.entry(word).or_insert(0usize) += 1;
    }
    let mut best = "";
    let mut score = 0.;
    for sentence in plain.split_inclusive(['.', '!', '?', '。', '！', '？']) {
        let sentence = sentence.trim();
        if !(35..=260).contains(&sentence.chars().count()) {
            continue;
        }
        let keys = words(sentence);
        let weight = keys
            .iter()
            .map(|w| counts.get(w).copied().unwrap_or(1).min(8))
            .sum::<usize>() as f32
            / (1. + keys.len() as f32).sqrt();
        if weight > score {
            best = sentence;
            score = weight;
        }
    }
    if plain.is_empty() {
        return "No selectable text on sampled pages.".into();
    }
    let chosen = if best.is_empty() {
        plain.as_str()
    } else {
        best
    };
    if chosen.chars().count() > 210 {
        format!(
            "{}…",
            chosen.chars().take(207).collect::<String>().trim_end()
        )
    } else {
        chosen.to_owned()
    }
}

fn index(doc: PdfDocument, cancel: &AtomicBool, send: impl Fn(Event) -> bool) {
    let mut entries = doc.outline();
    let n = doc.page_count();
    let mut note = "PDF bookmarks · local summaries";
    if entries.is_empty() {
        note = "Detected headings · local summaries";
        for page in 0..n {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            if let Ok(text) = doc.text(page)
                && let Some(title) = heading(&text)
                && !entries.last().is_some_and(|e| e.title == title)
            {
                entries.push(Chapter {
                    title,
                    page,
                    depth: 0,
                    summary: String::new(),
                });
            }
        }
        if entries.is_empty() {
            note = "No outline found · page groups";
            let size = if n <= 12 { 1 } else { 10 };
            for page in (0..n).step_by(size) {
                let title = if size == 1 {
                    format!("Page {}", page + 1)
                } else {
                    format!("Pages {}–{}", page + 1, (page + size).min(n))
                };
                entries.push(Chapter {
                    title,
                    page,
                    depth: 0,
                    summary: String::new(),
                });
            }
        }
    }
    if !send(Event::List(entries.clone(), note)) {
        return;
    }
    for (i, e) in entries.iter().enumerate() {
        let end = entries
            .get(i + 1)
            .map_or(n, |c| c.page)
            .max(e.page + 1)
            .min(n);
        let mut sample = String::new();
        let mut last = None;
        for page in [e.page, (e.page + end - 1) / 2, end - 1] {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            if last == Some(page) {
                continue;
            }
            last = Some(page);
            if let Ok(text) = doc.text(page) {
                sample.push(' ');
                sample.extend(
                    text.trim_start()
                        .trim_start_matches(&e.title)
                        .chars()
                        .take(3500),
                );
            }
        }
        if !send(Event::Summary(i, summarize(&sample))) {
            return;
        }
    }
}

impl Chapters {
    fn load(&mut self, path: &Path, ctx: &Context) {
        self.started = true;
        self.note = "Reading document structure…".into();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let (path, ctx, cancel) = (path.to_owned(), ctx.clone(), self.cancel.clone());
        match thread::Builder::new()
            .name("rust-read-chapters".into())
            .spawn(move || {
                let send = |event| {
                    let sent = tx.send(event).is_ok();
                    ctx.request_repaint();
                    sent
                };
                match PdfDocument::open(&path) {
                    Ok(doc) => index(doc, &cancel, send),
                    Err(error) => {
                        send(Event::Error(error));
                    }
                }
            }) {
            Ok(worker) => self.worker = Some(worker),
            Err(error) => self.note = error.to_string(),
        }
    }
    pub fn show(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        pal: &Palette,
        path: &Path,
        page: usize,
    ) -> Option<usize> {
        if !self.started {
            self.load(path, ui.ctx());
        }
        if let Some(rx) = &self.rx {
            for event in rx.try_iter() {
                match event {
                    Event::List(entries, note) => {
                        self.entries = entries;
                        self.note = note.into();
                    }
                    Event::Summary(i, text) => self.entries[i].summary = text,
                    Event::Error(error) => self.note = error,
                }
            }
        }
        ui.painter().rect_filled(rect, 0, pal.surface);
        let mut panel = widgets::child_ui(ui, rect.shrink(14.), Layout::top_down(Align::Min));
        panel.set_clip_rect(rect);
        panel.horizontal(|ui| {
            ui.heading(RichText::new("Chapters").color(pal.text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    self.visible = false;
                }
            });
        });
        panel.label(RichText::new(&self.note).small().color(pal.muted));
        panel.add_space(8.);
        let active = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.page <= page)
            .max_by_key(|(_, e)| e.page)
            .map(|(i, _)| i);
        let mut jump = None;
        egui::ScrollArea::vertical()
            .id_salt(("chapters", path))
            .show(&mut panel, |ui| {
                for (i, e) in self.entries.iter().enumerate() {
                    let current = active == Some(i);
                    egui::Frame::NONE
                        .inner_margin(9)
                        .corner_radius(7)
                        .fill(if current {
                            pal.accent_soft
                        } else {
                            pal.surface
                        })
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let title = format!(
                                "{}{}   ·   {}",
                                "   ".repeat(e.depth.min(3)),
                                e.title,
                                e.page + 1
                            );
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(title).strong().color(if current {
                                            pal.accent
                                        } else {
                                            pal.text
                                        }),
                                    )
                                    .wrap()
                                    .frame(false),
                                )
                                .clicked()
                            {
                                jump = Some(e.page);
                            }
                            ui.label(
                                RichText::new(if e.summary.is_empty() {
                                    "Summarizing…"
                                } else {
                                    &e.summary
                                })
                                .size(12.5)
                                .color(pal.muted),
                            );
                        });
                    ui.add_space(4.);
                }
            });
        jump
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn extracts_heading_and_readable_sentence() {
        assert_eq!(
            heading("2\nChapter 3: Forests\nText").as_deref(),
            Some("Chapter 3: Forests")
        );
        assert!(heading("Chapter 1 .... 12").is_none());
        assert_eq!(
            summarize("Forests store carbon and support many species."),
            "Forests store carbon and support many species."
        );
        assert!(summarize("  ").contains("No selectable"));
    }
}
