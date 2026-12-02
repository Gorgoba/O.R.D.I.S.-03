#[derive(Debug)]
pub enum Mood {
    Glitch,
    Calm,
    Excited,
    Sad,
}

#[derive(Debug)]
pub struct SpeechChunk {
    pub text: String,
    pub mood: Mood,
}

pub fn parse_phrase(input: &str) -> SpeechChunk {
    let mut mood = Mood::Calm;
    let mut text = input.trim();

    if let Some(gh) = text.strip_prefix("[glitch]") {
        text = gh.trim();
        mood = Mood::Glitch;
    } else if text.ends_with("...") {
        mood = Mood::Sad;
    } else if text.ends_with("!") {
        mood = Mood::Excited;
    }

    SpeechChunk {
        text: text.to_string(),
        mood,
    }
}

pub fn parse_response(input: &str) -> Vec<SpeechChunk> {
    let mut chunks = Vec::new();
    let mut buffer = String::new();

    for c in input.chars() {
        if c.is_whitespace() && buffer.ends_with(['.', '!', '?']) {
            chunks.push(parse_phrase(&buffer));
            buffer.clear();
        } else {
            buffer.push(c)
        }
    }

    if !buffer.trim().is_empty() {
        chunks.push(parse_phrase(&buffer));
    }
    chunks
}
