use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::audio::events::AudioCue;

pub const DEFAULT_BEEP_FREQUENCY_HZ: f32 = 880.0;
pub const DEFAULT_BEEP_DURATION_SECONDS: f32 = 0.10;
pub const DEFAULT_BEEP_GAIN: f32 = 0.35;

pub const MAX_PENDING_SOUNDS: usize = 128;

/// Maximum pending mono voice samples held by the audio engine.
///
/// At 48kHz, this is 120ms of voice. This is intentionally low because voice
/// chat must avoid accumulating stale delayed audio.
pub const MAX_PENDING_VOICE_STREAM_SAMPLES: usize = 5_760;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioEngineError {
    NoDefaultOutputDevice,
    DefaultOutputConfigUnavailable(String),
    UnsupportedSampleFormat(String),
    BuildOutputStreamFailed(String),
    PlayOutputStreamFailed(String),
}

impl fmt::Display for AudioEngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoDefaultOutputDevice => write!(f, "No default output device available"),
            Self::DefaultOutputConfigUnavailable(error) => {
                write!(f, "Default output config unavailable: {}", error)
            }
            Self::UnsupportedSampleFormat(format) => {
                write!(f, "Unsupported output sample format: {}", format)
            }
            Self::BuildOutputStreamFailed(error) => {
                write!(f, "Failed to build output stream: {}", error)
            }
            Self::PlayOutputStreamFailed(error) => {
                write!(f, "Failed to start output stream: {}", error)
            }
        }
    }
}

impl std::error::Error for AudioEngineError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioOutputDeviceInfo {
    pub name: String,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub sample_format: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioVoiceStreamStatus {
    pub buffered_samples: usize,
    pub submitted_samples: u64,
    pub drained_samples: u64,
    pub trimmed_samples: u64,
    pub underrun_events: u64,
}

#[derive(Debug, Clone)]
struct ActiveSound {
    samples: Vec<f32>,
    cursor: usize,
    volume: f32,
}

impl ActiveSound {
    fn new(samples: Vec<f32>, volume: f32) -> Self {
        Self {
            samples,
            cursor: 0,
            volume: volume.clamp(0.0, 1.0),
        }
    }

    fn next_sample(&mut self) -> Option<f32> {
        let sample = self.samples.get(self.cursor).copied()? * self.volume;
        self.cursor += 1;
        Some(clamp_sample(sample))
    }

    fn finished(&self) -> bool {
        self.cursor >= self.samples.len()
    }
}

#[derive(Debug, Clone)]
struct VoiceStreamBuffer {
    samples: VecDeque<f32>,
    max_samples: usize,
    submitted_samples: u64,
    drained_samples: u64,
    trimmed_samples: u64,
    underrun_events: u64,
}

impl VoiceStreamBuffer {
    fn new(max_samples: usize) -> Self {
        Self {
            samples: VecDeque::new(),
            max_samples: max_samples.max(1),
            submitted_samples: 0,
            drained_samples: 0,
            trimmed_samples: 0,
            underrun_events: 0,
        }
    }

    fn append_samples(&mut self, samples: Vec<f32>, volume: f32) {
        let volume = volume.clamp(0.0, 1.0);

        for sample in samples {
            self.samples.push_back(clamp_sample(sample * volume));
            self.submitted_samples = self.submitted_samples.saturating_add(1);
        }

        while self.samples.len() > self.max_samples {
            self.samples.pop_front();
            self.trimmed_samples = self.trimmed_samples.saturating_add(1);
        }
    }

    fn pop_sample_for_output(&mut self) -> Option<f32> {
        let sample = self.samples.pop_front()?;
        self.drained_samples = self.drained_samples.saturating_add(1);
        Some(sample)
    }

    fn record_underrun_event(&mut self) {
        self.underrun_events = self.underrun_events.saturating_add(1);
    }

    fn clear(&mut self) {
        self.samples.clear();
    }

    fn status(&self) -> AudioVoiceStreamStatus {
        AudioVoiceStreamStatus {
            buffered_samples: self.samples.len(),
            submitted_samples: self.submitted_samples,
            drained_samples: self.drained_samples,
            trimmed_samples: self.trimmed_samples,
            underrun_events: self.underrun_events,
        }
    }
}

pub struct AudioEngine {
    _stream: cpal::Stream,
    pending_sounds: Arc<Mutex<VecDeque<ActiveSound>>>,
    pending_voice_stream: Arc<Mutex<VoiceStreamBuffer>>,
    output_info: AudioOutputDeviceInfo,
}

impl AudioEngine {
    pub fn start_default_output() -> Result<Self, AudioEngineError> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or(AudioEngineError::NoDefaultOutputDevice)?;

        let device_name = output_device_name(&device);
        let supported_config = device
            .default_output_config()
            .map_err(|error| AudioEngineError::DefaultOutputConfigUnavailable(error.to_string()))?;

        let sample_format = supported_config.sample_format();
        let config = supported_config.config();

        let sample_rate_hz = config.sample_rate;
        let channels = config.channels;

        let pending_sounds = Arc::new(Mutex::new(VecDeque::new()));
        let pending_voice_stream = Arc::new(Mutex::new(VoiceStreamBuffer::new(
            MAX_PENDING_VOICE_STREAM_SAMPLES,
        )));

        let stream = match sample_format {
            cpal::SampleFormat::F32 => {
                let callback_sounds = Arc::clone(&pending_sounds);
                let callback_voice_stream = Arc::clone(&pending_voice_stream);

                device
                    .build_output_stream(
                        config.clone(),
                        move |data: &mut [f32], _| {
                            fill_output_f32(
                                data,
                                channels,
                                &callback_sounds,
                                &callback_voice_stream,
                            )
                        },
                        move |error| {
                            println!("[AUDIO ENGINE] Output stream error: {:?}", error);
                        },
                        None,
                    )
                    .map_err(|error| AudioEngineError::BuildOutputStreamFailed(error.to_string()))?
            }
            cpal::SampleFormat::I16 => {
                let callback_sounds = Arc::clone(&pending_sounds);
                let callback_voice_stream = Arc::clone(&pending_voice_stream);

                device
                    .build_output_stream(
                        config.clone(),
                        move |data: &mut [i16], _| {
                            fill_output_i16(
                                data,
                                channels,
                                &callback_sounds,
                                &callback_voice_stream,
                            )
                        },
                        move |error| {
                            println!("[AUDIO ENGINE] Output stream error: {:?}", error);
                        },
                        None,
                    )
                    .map_err(|error| AudioEngineError::BuildOutputStreamFailed(error.to_string()))?
            }
            cpal::SampleFormat::U16 => {
                let callback_sounds = Arc::clone(&pending_sounds);
                let callback_voice_stream = Arc::clone(&pending_voice_stream);

                device
                    .build_output_stream(
                        config.clone(),
                        move |data: &mut [u16], _| {
                            fill_output_u16(
                                data,
                                channels,
                                &callback_sounds,
                                &callback_voice_stream,
                            )
                        },
                        move |error| {
                            println!("[AUDIO ENGINE] Output stream error: {:?}", error);
                        },
                        None,
                    )
                    .map_err(|error| AudioEngineError::BuildOutputStreamFailed(error.to_string()))?
            }
            other => {
                return Err(AudioEngineError::UnsupportedSampleFormat(format!(
                    "{:?}",
                    other
                )));
            }
        };

        stream
            .play()
            .map_err(|error| AudioEngineError::PlayOutputStreamFailed(error.to_string()))?;

        let output_info = AudioOutputDeviceInfo {
            name: device_name,
            sample_rate_hz,
            channels,
            sample_format: format!("{:?}", sample_format),
        };

        println!(
            "[AUDIO ENGINE] Default output device detected: '{}' sample_rate={}Hz channels={} format={}",
            output_info.name,
            output_info.sample_rate_hz,
            output_info.channels,
            output_info.sample_format
        );
        println!("[AUDIO ENGINE] CPAL output stream started");
        println!(
            "[AUDIO ENGINE] Mono voice stream enabled max_buffered_samples={} (~{}ms at 48kHz)",
            MAX_PENDING_VOICE_STREAM_SAMPLES,
            ((MAX_PENDING_VOICE_STREAM_SAMPLES as f32 / 48_000.0) * 1000.0).round() as u32
        );

        Ok(Self {
            _stream: stream,
            pending_sounds,
            pending_voice_stream,
            output_info,
        })
    }

    pub fn output_info(&self) -> &AudioOutputDeviceInfo {
        &self.output_info
    }

    pub fn play_cue(&mut self, cue: AudioCue, volume: f32) {
        let samples = match cue {
            AudioCue::Beep => generate_beep_samples(
                self.output_info.sample_rate_hz,
                DEFAULT_BEEP_FREQUENCY_HZ,
                DEFAULT_BEEP_DURATION_SECONDS,
            ),
        };

        self.queue_mono_samples(samples, volume * DEFAULT_BEEP_GAIN);
    }

    pub fn queue_mono_samples(&mut self, samples: Vec<f32>, volume: f32) {
        if samples.is_empty() {
            return;
        }

        let Ok(mut queue) = self.pending_sounds.lock() else {
            println!("[AUDIO ENGINE] Failed to queue sound: output queue lock poisoned");
            return;
        };

        queue.push_back(ActiveSound::new(samples, volume));

        while queue.len() > MAX_PENDING_SOUNDS {
            queue.pop_front();
        }
    }

    pub fn queue_voice_samples(&mut self, samples: Vec<f32>, volume: f32) {
        if samples.is_empty() {
            return;
        }

        let Ok(mut stream) = self.pending_voice_stream.lock() else {
            println!("[AUDIO ENGINE] Failed to queue voice samples: voice stream lock poisoned");
            return;
        };

        stream.append_samples(samples, volume);
    }

    pub fn pending_sound_count(&self) -> usize {
        self.pending_sounds
            .lock()
            .map(|queue| queue.len())
            .unwrap_or(0)
    }

    pub fn voice_stream_status(&self) -> AudioVoiceStreamStatus {
        self.pending_voice_stream
            .lock()
            .map(|stream| stream.status())
            .unwrap_or(AudioVoiceStreamStatus {
                buffered_samples: 0,
                submitted_samples: 0,
                drained_samples: 0,
                trimmed_samples: 0,
                underrun_events: 0,
            })
    }

    pub fn voice_stream_buffered_sample_count(&self) -> usize {
        self.voice_stream_status().buffered_samples
    }

    pub fn clear_voice_stream(&mut self) {
        if let Ok(mut stream) = self.pending_voice_stream.lock() {
            stream.clear();
        }
    }
}

fn output_device_name(device: &cpal::Device) -> String {
    device
        .description()
        .map(|description| description.name().to_string())
        .unwrap_or_else(|_| "Unknown output device".to_string())
}

pub fn generate_beep_samples(
    sample_rate_hz: u32,
    frequency_hz: f32,
    duration_seconds: f32,
) -> Vec<f32> {
    let sample_count = ((sample_rate_hz as f32 * duration_seconds).round() as usize).max(1);
    let sample_rate = sample_rate_hz.max(1) as f32;
    let frequency = frequency_hz.max(1.0);
    let fade_samples = (sample_count / 10).max(1);

    (0..sample_count)
        .map(|index| {
            let t = index as f32 / sample_rate;
            let raw = (std::f32::consts::TAU * frequency * t).sin();
            let envelope = fade_envelope(index, sample_count, fade_samples);
            clamp_sample(raw * envelope)
        })
        .collect()
}

fn fade_envelope(index: usize, sample_count: usize, fade_samples: usize) -> f32 {
    if sample_count <= fade_samples * 2 {
        return 1.0;
    }

    if index < fade_samples {
        return index as f32 / fade_samples as f32;
    }

    let remaining = sample_count.saturating_sub(index + 1);
    if remaining < fade_samples {
        return remaining as f32 / fade_samples as f32;
    }

    1.0
}

fn fill_output_f32(
    output: &mut [f32],
    channels: u16,
    pending_sounds: &Arc<Mutex<VecDeque<ActiveSound>>>,
    pending_voice_stream: &Arc<Mutex<VoiceStreamBuffer>>,
) {
    fill_output(
        output,
        channels,
        pending_sounds,
        pending_voice_stream,
        |sample| sample,
    );
}

fn fill_output_i16(
    output: &mut [i16],
    channels: u16,
    pending_sounds: &Arc<Mutex<VecDeque<ActiveSound>>>,
    pending_voice_stream: &Arc<Mutex<VoiceStreamBuffer>>,
) {
    fill_output(
        output,
        channels,
        pending_sounds,
        pending_voice_stream,
        f32_to_i16,
    );
}

fn fill_output_u16(
    output: &mut [u16],
    channels: u16,
    pending_sounds: &Arc<Mutex<VecDeque<ActiveSound>>>,
    pending_voice_stream: &Arc<Mutex<VoiceStreamBuffer>>,
) {
    fill_output(
        output,
        channels,
        pending_sounds,
        pending_voice_stream,
        f32_to_u16,
    );
}

fn fill_output<T, F>(
    output: &mut [T],
    channels: u16,
    pending_sounds: &Arc<Mutex<VecDeque<ActiveSound>>>,
    pending_voice_stream: &Arc<Mutex<VoiceStreamBuffer>>,
    convert: F,
) where
    T: Copy,
    F: Fn(f32) -> T,
{
    let channels = channels.max(1) as usize;

    let Ok(mut sound_queue) = pending_sounds.lock() else {
        for sample in output.iter_mut() {
            *sample = convert(0.0);
        }
        return;
    };

    let Ok(mut voice_stream) = pending_voice_stream.lock() else {
        for sample in output.iter_mut() {
            *sample = convert(0.0);
        }
        return;
    };

    let mut voice_samples_drained_this_callback = 0usize;
    let mut underrun_recorded_this_callback = false;

    for frame in output.chunks_mut(channels) {
        let mut mixed_sample = 0.0;

        for sound in sound_queue.iter_mut() {
            if let Some(sample) = sound.next_sample() {
                mixed_sample += sample;
            }
        }

        if let Some(voice_sample) = voice_stream.pop_sample_for_output() {
            mixed_sample += voice_sample;
            voice_samples_drained_this_callback += 1;
        } else if voice_samples_drained_this_callback > 0 && !underrun_recorded_this_callback {
            voice_stream.record_underrun_event();
            underrun_recorded_this_callback = true;
        }

        let mixed_sample = clamp_sample(mixed_sample);

        for channel_sample in frame.iter_mut() {
            *channel_sample = convert(mixed_sample);
        }

        sound_queue.retain(|sound| !sound.finished());
    }
}

fn f32_to_i16(sample: f32) -> i16 {
    let sample = clamp_sample(sample);

    if sample <= -1.0 {
        i16::MIN
    } else {
        (sample * i16::MAX as f32).round() as i16
    }
}

fn f32_to_u16(sample: f32) -> u16 {
    let sample = clamp_sample(sample);
    (((sample + 1.0) * 0.5) * u16::MAX as f32).round() as u16
}

pub fn clamp_sample(sample: f32) -> f32 {
    if sample.is_nan() {
        0.0
    } else {
        sample.clamp(-1.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_beep_has_expected_length() {
        let samples = generate_beep_samples(48_000, 880.0, 0.10);
        assert_eq!(samples.len(), 4_800);
    }

    #[test]
    fn generated_beep_is_clamped() {
        let samples = generate_beep_samples(48_000, 880.0, 0.10);
        assert!(samples.iter().all(|sample| (-1.0..=1.0).contains(sample)));
    }

    #[test]
    fn sample_conversion_clamps_i16() {
        assert_eq!(f32_to_i16(2.0), i16::MAX);
        assert_eq!(f32_to_i16(-2.0), i16::MIN);
        assert_eq!(f32_to_i16(0.0), 0);
    }

    #[test]
    fn sample_conversion_clamps_u16() {
        assert_eq!(f32_to_u16(1.0), u16::MAX);
        assert_eq!(f32_to_u16(-1.0), 0);
    }

    #[test]
    fn fill_output_mixes_and_clears_finished_sounds() {
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let voice_stream = Arc::new(Mutex::new(VoiceStreamBuffer::new(32)));

        {
            let mut guard = queue.lock().unwrap();
            guard.push_back(ActiveSound::new(vec![0.25, 0.25], 1.0));
            guard.push_back(ActiveSound::new(vec![0.25, 0.25], 1.0));
        }

        let mut output = vec![0.0f32; 4];
        fill_output_f32(&mut output, 2, &queue, &voice_stream);

        assert_eq!(output, vec![0.5, 0.5, 0.5, 0.5]);
        assert!(queue.lock().unwrap().is_empty());
    }

    #[test]
    fn voice_stream_appends_drains_and_reports_status() {
        let mut stream = VoiceStreamBuffer::new(8);

        stream.append_samples(vec![0.1, 0.2, 0.3], 1.0);

        assert_eq!(stream.status().buffered_samples, 3);
        assert_eq!(stream.status().submitted_samples, 3);
        assert_eq!(stream.pop_sample_for_output(), Some(0.1));
        assert_eq!(stream.pop_sample_for_output(), Some(0.2));
        assert_eq!(stream.status().buffered_samples, 1);
        assert_eq!(stream.status().drained_samples, 2);
    }

    #[test]
    fn voice_stream_applies_volume_then_clamps_samples() {
        let mut stream = VoiceStreamBuffer::new(8);

        stream.append_samples(vec![2.0, -2.0, 0.5], 0.5);

        assert_eq!(stream.pop_sample_for_output(), Some(1.0));
        assert_eq!(stream.pop_sample_for_output(), Some(-1.0));
        assert_eq!(stream.pop_sample_for_output(), Some(0.25));
    }

    #[test]
    fn voice_stream_trims_oldest_samples_when_over_capacity() {
        let mut stream = VoiceStreamBuffer::new(3);

        stream.append_samples(vec![0.1, 0.2, 0.3, 0.4, 0.5], 1.0);

        assert_eq!(stream.status().buffered_samples, 3);
        assert_eq!(stream.status().trimmed_samples, 2);
        assert_eq!(stream.pop_sample_for_output(), Some(0.3));
        assert_eq!(stream.pop_sample_for_output(), Some(0.4));
        assert_eq!(stream.pop_sample_for_output(), Some(0.5));
    }

    #[test]
    fn fill_output_mixes_voice_stream_with_sound_effects() {
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let voice_stream = Arc::new(Mutex::new(VoiceStreamBuffer::new(32)));

        {
            let mut guard = queue.lock().unwrap();
            guard.push_back(ActiveSound::new(vec![0.25, 0.25], 1.0));
        }

        {
            let mut voice = voice_stream.lock().unwrap();
            voice.append_samples(vec![0.50, 0.25], 1.0);
        }

        let mut output = vec![0.0f32; 4];
        fill_output_f32(&mut output, 2, &queue, &voice_stream);

        assert_eq!(output, vec![0.75, 0.75, 0.50, 0.50]);
        assert_eq!(voice_stream.lock().unwrap().status().buffered_samples, 0);
    }

    #[test]
    fn fill_output_records_single_voice_underrun_event_when_stream_empties_mid_callback() {
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let voice_stream = Arc::new(Mutex::new(VoiceStreamBuffer::new(32)));

        {
            let mut voice = voice_stream.lock().unwrap();
            voice.append_samples(vec![0.50], 1.0);
        }

        let mut output = vec![0.0f32; 8];
        fill_output_f32(&mut output, 2, &queue, &voice_stream);

        let status = voice_stream.lock().unwrap().status();
        assert_eq!(status.drained_samples, 1);
        assert_eq!(status.underrun_events, 1);
    }

    #[test]
    fn clear_voice_stream_removes_buffered_samples() {
        let mut stream = VoiceStreamBuffer::new(8);

        stream.append_samples(vec![0.1, 0.2, 0.3], 1.0);
        assert_eq!(stream.status().buffered_samples, 3);

        stream.clear();

        assert_eq!(stream.status().buffered_samples, 0);
    }
}
