use cpal::{BufferSize, StreamConfig, traits::{DeviceTrait, HostTrait, StreamTrait}};
use rubato::{FftFixedIn, Resampler};

pub fn start_audio_capture() -> (cpal::Stream, std::sync::mpsc::Receiver<Vec<f32>>) {
    let (raw_tx, raw_rx) = std::sync::mpsc::sync_channel::<Vec<f32>>(64);
    let (out_tx, out_rx) = std::sync::mpsc::sync_channel::<Vec<f32>>(64);

    let host = cpal::default_host();
    let device = host.default_input_device().unwrap();
    let config = device.default_input_config().unwrap();

    let in_rate = config.sample_rate().0 as usize;
    let channels = config.channels() as usize;

    let stream_config = StreamConfig {
        channels: config.channels(),
        sample_rate: config.sample_rate(),
        buffer_size: BufferSize::Default,
    };

    let stream = device.build_input_stream(
        &stream_config,
        move |data: &[f32], _| {
            let mono = if channels == 1 {
                data.to_vec()
            } else {
                data.chunks_exact(channels).map(|frame| frame.iter().sum::<f32>() / channels as f32).collect()
            };
            let _ = raw_tx.try_send(mono);
        },
        |err| eprintln!("Ошибка микрофона {}", err),
        None
    ).unwrap();

    stream.play().unwrap();
    std::thread::spawn(move || {
        let chunk_size = 1024usize;
        let mut resampler = FftFixedIn::<f32>::new(in_rate, 16000, chunk_size, 2, 1).unwrap();
        let mut accumulator: Vec<f32> = Vec::with_capacity(chunk_size * 2);

        while let Ok(incoming) = raw_rx.recv() {
            accumulator.extend_from_slice(&incoming);
            while accumulator.len() >= chunk_size {
                let chunk: Vec<f32> = accumulator.drain(..chunk_size).collect();
                let input_frames = vec![chunk];
                
                if let Ok(mut out_frames) = resampler.process(&input_frames, None) {
                    let pcm_16k = out_frames.remove(0);
                    if out_tx.send(pcm_16k).is_err() { break; }
                }
            }
        }
    });
    (stream, out_rx)
}

fn apply_glitch(_samples: &mut [f32]) {}
