use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex};

use cpal::traits::{
    DeviceTrait,
    HostTrait,
    StreamTrait,
};

use super::codec::clamp_sample;
use super::debug::VoiceDebugFrameReport;
use super::frame::frame_sample_count_for_sample_rate;
use super::{
    VoiceAudioFrame,
    DEFAULT_CAPTURE_BUFFER_MAX_SAMPLES,
    DEFAULT_VOICE_FRAME_MS,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceCaptureError {
    NoDefaultInputDevice,
    DefaultInputConfigUnavailable(String),
    UnsupportedSampleFormat(String),
    BuildInputStreamFailed(String),
    PlayInputStreamFailed(String),
    CaptureLockPoisoned,
}

impl fmt::Display for VoiceCaptureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoDefaultInputDevice => write!(f, "No default input device available"),
            Self::DefaultInputConfigUnavailable(error) => {
                write!(f, "Default input config unavailable: {}", error)
            }
            Self::UnsupportedSampleFormat(format) => {
                write!(f, "Unsupported input sample format: {}", format)
            }
            Self::BuildInputStreamFailed(error) => {
                write!(f, "Failed to build input stream: {}", error)
            }
            Self::PlayInputStreamFailed(error) => {
                write!(f, "Failed to start input stream: {}", error)
            }
            Self::CaptureLockPoisoned => write!(f, "Capture buffer lock poisoned"),
        }
    }
}

impl std::error::Error for VoiceCaptureError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceInputDeviceInfo {
    pub name: String,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub sample_format: String,
}

pub struct VoiceCaptureRuntime {
    stream: cpal::Stream,
    captured_samples: Arc<Mutex<VecDeque<f32>>>,
    device_info: VoiceInputDeviceInfo,
    frame_sample_count: usize,
}

impl fmt::Debug for VoiceCaptureRuntime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let buffered_sample_count = self
            .captured_samples
            .lock()
            .map(|samples| samples.len())
            .unwrap_or(0);

        f.debug_struct("VoiceCaptureRuntime")
            .field("device_info", &self.device_info)
            .field("frame_sample_count", &self.frame_sample_count)
            .field("buffered_sample_count", &buffered_sample_count)
            .finish_non_exhaustive()
    }
}

impl VoiceCaptureRuntime {
    pub fn start_default_input() -> Result<Self, VoiceCaptureError> {
        let host = cpal::default_host();

        let device = host
            .default_input_device()
            .ok_or(VoiceCaptureError::NoDefaultInputDevice)?;

        let device_name = input_device_name(&device);

        let supported_config = device
            .default_input_config()
            .map_err(|error| VoiceCaptureError::DefaultInputConfigUnavailable(error.to_string()))?;

        let sample_format = supported_config.sample_format();
        let config = supported_config.config();
        let sample_rate_hz = config.sample_rate;
        let channels = config.channels;

        let frame_sample_count =
            frame_sample_count_for_sample_rate(sample_rate_hz, DEFAULT_VOICE_FRAME_MS);

        let captured_samples = Arc::new(Mutex::new(VecDeque::new()));

        let stream = match sample_format {
            cpal::SampleFormat::F32 => {
                let stream_samples = Arc::clone(&captured_samples);

                device
                    .build_input_stream(
                        config.clone(),
                        move |data: &[f32], _| {
                            push_mono_f32_samples(&stream_samples, data, channels);
                        },
                        move |error| {
                            println!("[VOICE AUDIO] Input stream error: {:?}", error);
                        },
                        None,
                    )
                    .map_err(|error| VoiceCaptureError::BuildInputStreamFailed(error.to_string()))?
            }
            cpal::SampleFormat::I16 => {
                let stream_samples = Arc::clone(&captured_samples);

                device
                    .build_input_stream(
                        config.clone(),
                        move |data: &[i16], _| {
                            push_mono_i16_samples(&stream_samples, data, channels);
                        },
                        move |error| {
                            println!("[VOICE AUDIO] Input stream error: {:?}", error);
                        },
                        None,
                    )
                    .map_err(|error| VoiceCaptureError::BuildInputStreamFailed(error.to_string()))?
            }
            cpal::SampleFormat::U16 => {
                let stream_samples = Arc::clone(&captured_samples);

                device
                    .build_input_stream(
                        config.clone(),
                        move |data: &[u16], _| {
                            push_mono_u16_samples(&stream_samples, data, channels);
                        },
                        move |error| {
                            println!("[VOICE AUDIO] Input stream error: {:?}", error);
                        },
                        None,
                    )
                    .map_err(|error| VoiceCaptureError::BuildInputStreamFailed(error.to_string()))?
            }
            other => {
                return Err(VoiceCaptureError::UnsupportedSampleFormat(format!(
                    "{:?}",
                    other
                )));
            }
        };

        stream
            .play()
            .map_err(|error| VoiceCaptureError::PlayInputStreamFailed(error.to_string()))?;

        Ok(Self {
            stream,
            captured_samples,
            device_info: VoiceInputDeviceInfo {
                name: device_name,
                sample_rate_hz,
                channels,
                sample_format: format!("{:?}", sample_format),
            },
            frame_sample_count,
        })
    }

    pub fn device_info(&self) -> &VoiceInputDeviceInfo {
        &self.device_info
    }

    pub fn frame_sample_count(&self) -> usize {
        self.frame_sample_count
    }

    pub fn buffered_sample_count(&self) -> usize {
        self.captured_samples
            .lock()
            .map(|samples| samples.len())
            .unwrap_or(0)
    }

    pub fn drain_debug_frames(&mut self) -> Result<Vec<VoiceDebugFrameReport>, VoiceCaptureError> {
        let _keep_stream_alive = &self.stream;

        let mut guard = self
            .captured_samples
            .lock()
            .map_err(|_| VoiceCaptureError::CaptureLockPoisoned)?;

        let mut frames = Vec::new();

        while guard.len() >= self.frame_sample_count {
            let mut samples = Vec::with_capacity(self.frame_sample_count);

            for _ in 0..self.frame_sample_count {
                if let Some(sample) = guard.pop_front() {
                    samples.push(sample);
                }
            }

            let frame = VoiceAudioFrame::new(samples, self.device_info.sample_rate_hz);
            let activity = frame.activity();
            let payload = frame.encode_payload();
            let payload_len = payload.len();

            frames.push(VoiceDebugFrameReport {
                frame,
                activity,
                payload,
                payload_len,
            });
        }

        Ok(frames)
    }
}

fn input_device_name(device: &cpal::Device) -> String {
    device
        .description()
        .map(|description| description.name().to_string())
        .unwrap_or_else(|_| "Unknown input device".to_string())
}

fn push_mono_f32_samples(
    captured_samples: &Arc<Mutex<VecDeque<f32>>>,
    data: &[f32],
    channels: u16,
) {
    push_interleaved_samples(captured_samples, data, channels, |sample| sample);
}

fn push_mono_i16_samples(
    captured_samples: &Arc<Mutex<VecDeque<f32>>>,
    data: &[i16],
    channels: u16,
) {
    push_interleaved_samples(captured_samples, data, channels, |sample| {
        if sample == i16::MIN {
            -1.0
        } else {
            sample as f32 / i16::MAX as f32
        }
    });
}

fn push_mono_u16_samples(
    captured_samples: &Arc<Mutex<VecDeque<f32>>>,
    data: &[u16],
    channels: u16,
) {
    push_interleaved_samples(captured_samples, data, channels, |sample| {
        (sample as f32 / u16::MAX as f32) * 2.0 - 1.0
    });
}

fn push_interleaved_samples<T, F>(
    captured_samples: &Arc<Mutex<VecDeque<f32>>>,
    data: &[T],
    channels: u16,
    mut convert: F,
) where
    T: Copy,
    F: FnMut(T) -> f32,
{
    let channels = channels.max(1) as usize;

    let Ok(mut guard) = captured_samples.lock() else {
        return;
    };

    for frame in data.chunks(channels) {
        let mut sum = 0.0;

        for sample in frame {
            sum += convert(*sample);
        }

        guard.push_back(clamp_sample(sum / frame.len().max(1) as f32));
    }

    while guard.len() > DEFAULT_CAPTURE_BUFFER_MAX_SAMPLES {
        guard.pop_front();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 0.0001,
            "actual={} expected={}",
            actual,
            expected
        );
    }

    #[test]
    fn interleaved_f32_samples_are_averaged_to_mono() {
        let target = Arc::new(Mutex::new(VecDeque::new()));

        push_mono_f32_samples(&target, &[1.0, -1.0, 0.5, 0.5], 2);

        let guard = target.lock().unwrap();

        assert_eq!(guard.len(), 2);
        assert_close(guard[0], 0.0);
        assert_close(guard[1], 0.5);
    }

    #[test]
    fn interleaved_i16_samples_convert_to_mono_f32() {
        let target = Arc::new(Mutex::new(VecDeque::new()));

        push_mono_i16_samples(&target, &[i16::MAX, i16::MAX], 2);

        let guard = target.lock().unwrap();

        assert_eq!(guard.len(), 1);
        assert_close(guard[0], 1.0);
    }

    #[test]
    fn interleaved_i16_min_converts_to_negative_one() {
        let target = Arc::new(Mutex::new(VecDeque::new()));

        push_mono_i16_samples(&target, &[i16::MIN, i16::MIN], 2);

        let guard = target.lock().unwrap();

        assert_eq!(guard.len(), 1);
        assert_close(guard[0], -1.0);
    }

    #[test]
    fn interleaved_u16_samples_convert_to_mono_f32() {
        let target = Arc::new(Mutex::new(VecDeque::new()));

        push_mono_u16_samples(&target, &[u16::MAX, u16::MAX], 2);

        let guard = target.lock().unwrap();

        assert_eq!(guard.len(), 1);
        assert_close(guard[0], 1.0);
    }

    #[test]
    fn capture_buffer_is_capped_to_default_max_samples() {
        let target = Arc::new(Mutex::new(VecDeque::new()));
        let samples = vec![0.25f32; DEFAULT_CAPTURE_BUFFER_MAX_SAMPLES + 128];

        push_mono_f32_samples(&target, &samples, 1);

        let guard = target.lock().unwrap();

        assert_eq!(guard.len(), DEFAULT_CAPTURE_BUFFER_MAX_SAMPLES);
    }
}