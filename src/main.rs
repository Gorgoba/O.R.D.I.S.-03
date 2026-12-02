mod dsp;
mod llm;
mod parser;
mod stt;
mod tts;

fn main() {
    let (_stream, rx) = dsp::start_audio_capture();
    stt::start_listening(rx, |phrase| {
        println!("Распознано: {}", phrase);
    });

    let ai_response = "";

    let chunks = parser::parse_response(ai_response);

    for (i, chunk) in chunks.iter().enumerate() {
        println!(
            "#{} | Настроение: {:?} | Текст: '{}'",
            i + 1,
            chunk.mood,
            chunk.text
        );
    }
}
