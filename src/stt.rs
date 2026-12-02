use std::collections::VecDeque;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use webrtc_vad::{SampleRate, Vad, VadMode};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

const VAD_FRAME_SIZE: usize = 160;       // 10 мс при 16 кГц
const PRE_ROLL_FRAMES: usize = 30;       // 300 мс до начала речи
const SILENCE_END_FRAMES: usize = 35;    // 350 мс тишины = конец фразы
const TAIL_KEEP_FRAMES: usize = 10;      // 100 мс тишины в конце записи
const MIN_WHISPER_SAMPLES: usize = 17_600; // 1.1 сек (минимальный порог для Whisper)

const YOUTUBE_JUNK: &[&str] = &[
    "субтитры сделал",
    "субтитры создавал",
    "продолжение следует",
    "спасибо за просмотр",
    "подписывайтесь на канал",
    "редактор субтитров",
    "дима торзок",
    "amara.org",
];

pub fn start_listening<F>(rx: Receiver<Vec<f32>>, mut on_phrase: F)
where
    F: FnMut(String),
{
    let mut ctx_params = WhisperContextParameters::default();
    ctx_params.use_gpu(true);
    ctx_params.gpu_device(0);

    let ctx = WhisperContext::new_with_params("assets/models/ggml-small-q5_1.bin", ctx_params)
        .expect("Не удалось загрузить модель ggml-small-q5_1.bin");
    let mut state = ctx.create_state().expect("Не удалось создать WhisperState");

    let mut vad = Vad::new_with_rate_and_mode(SampleRate::Rate16kHz, VadMode::Aggressive);

    let mut vad_buffer: Vec<f32> = Vec::new();
    let mut pre_roll: VecDeque<Vec<f32>> = VecDeque::with_capacity(PRE_ROLL_FRAMES + 1);
    let mut speech_audio: Vec<f32> = Vec::new();

    let mut is_speaking = false;
    let mut silence_frames = 0usize;
    let mut voice_frames = 0usize;
    let mut last_voice_time = Instant::now();

    let mut active_until: Option<Instant> = None;

    // Лёгкий High-Pass фильтр (срезает низкий гул турбин < 130 Гц)
    let mut prev_in: f32 = 0.0;
    let mut prev_out: f32 = 0.0;
    let hp_alpha: f32 = 0.95;

    println!("🎙️ Ордис слушает...");

    while let Ok(chunk) = rx.recv() {
        for &sample in &chunk {
            let filtered = hp_alpha * (prev_out + sample - prev_in);
            prev_in = sample;
            prev_out = filtered;
            vad_buffer.push(filtered);
        }

        while vad_buffer.len() >= VAD_FRAME_SIZE {
            let frame_f32: Vec<f32> = vad_buffer.drain(..VAD_FRAME_SIZE).collect();
            let frame_i16: Vec<i16> = frame_f32
                .iter()
                .map(|&s| (s.clamp(-1.0, 1.0) * 32767.0) as i16)
                .collect();

            let is_voice = vad.is_voice_segment(&frame_i16).unwrap_or(false);

            if is_voice {
                if !is_speaking {
                    is_speaking = true;
                    speech_audio.extend(pre_roll.drain(..).flatten());
                }
                silence_frames = 0;
                voice_frames += 1;
                last_voice_time = Instant::now();
                speech_audio.extend(frame_f32);
            } else if !is_speaking {
                pre_roll.push_back(frame_f32);
                if pre_roll.len() > PRE_ROLL_FRAMES {
                    pre_roll.pop_front();
                }
            } else {
                silence_frames += 1;

                if silence_frames <= TAIL_KEEP_FRAMES {
                    speech_audio.extend(frame_f32);
                }

                if silence_frames >= SILENCE_END_FRAMES {
                    let in_window = active_until.map_or(false, |t| Instant::now() < t);
                    let min_frames = if in_window { 15 } else { 30 };

                    if voice_frames >= min_frames {
                        if speech_audio.len() < MIN_WHISPER_SAMPLES {
                            speech_audio.resize(MIN_WHISPER_SAMPLES, 0.0);
                        }

                        if let Some((text, whisper_ms)) = transcribe(&mut state, &speech_audio) {
                            let total_ms = last_voice_time.elapsed().as_millis();
                            println!(
                                "⏱️ Задержка: {} мс (пауза: ~{} мс + GPU Whisper: {} мс)",
                                total_ms,
                                total_ms.saturating_sub(whisper_ms),
                                whisper_ms
                            );

                            if text.to_lowercase().contains("ордис") {
                                active_until = Some(Instant::now() + Duration::from_secs(10));
                                println!("🟢 Окно диалога открыто на 10 сек!");
                            } else if in_window {
                                active_until = Some(Instant::now() + Duration::from_secs(10));
                            }

                            on_phrase(text);
                        }
                    }

                    speech_audio.clear();
                    pre_roll.clear();
                    is_speaking = false;
                    silence_frames = 0;
                    voice_frames = 0;
                }
            }
        }
    }
}

fn transcribe(state: &mut whisper_rs::WhisperState, audio: &[f32]) -> Option<(String, u128)> {
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    params.set_n_threads(4);
    params.set_language(Some("ru"));
    params.set_initial_prompt("Ордис, да, нет, спасибо, открой браузер.");
    params.set_print_special(false);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(false);
    params.set_no_context(true);
    params.set_no_speech_thold(0.6);
    params.set_suppress_blank(true);
    params.set_suppress_non_speech_tokens(true);

    let start = Instant::now();
    state.full(params, audio).ok()?;
    let whisper_ms = start.elapsed().as_millis();

    let n = state.full_n_segments().unwrap_or(0);
    let mut result = String::new();

    for i in 0..n {
        if let Ok(seg) = state.full_get_segment_text(i) {
            result.push_str(&seg);
        }
    }

    let cleaned = result.trim().to_string();
    let lower = cleaned.to_lowercase();

    // Отсекаем пустоту, субтитровый мусор и латинские зацикливания
    let has_cyrillic = lower.chars().any(|c| ('а'..='я').contains(&c) || c == 'ё');
    if !has_cyrillic || YOUTUBE_JUNK.iter().any(|&j| lower.contains(j)) {
        return None;
    }

    Some((cleaned, whisper_ms))
}
