//! A local backend with one input, one action and a result that expires on edit.
use rustidian::sidebar::{egui, probe, run};

fn count_words(text: &str) -> usize {
    text.split_whitespace().count()
}

fn main() -> Result<(), String> {
    let mut text = String::new();
    let mut result = None;
    run(move |ui| {
        ui.heading("Word count");
        let input = ui.add(
            egui::TextEdit::singleline(&mut text)
                .hint_text("Type or paste text")
                .desired_width(f32::INFINITY),
        );
        probe(&input, "word-count:input");
        if input.changed() {
            result = None;
        }
        ui.horizontal(|ui| {
            let count = ui.button("Count");
            probe(&count, "word-count:count");
            if count.clicked()
                || (input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
            {
                result = Some(count_words(&text));
            }
            if let Some(n) = result {
                let noun = if n == 1 { "word" } else { "words" };
                let label = ui.strong(format!("{n} {noun}"));
                probe(&label, format!("word-count:result:{n}"));
            }
        });
        ui.weak("Words are separated by whitespace.");
    })
}
