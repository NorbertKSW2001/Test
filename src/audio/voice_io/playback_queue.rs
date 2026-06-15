use std::collections::VecDeque;

use super::{
    VoiceAudioFrame,
    DEFAULT_PLAYBACK_QUEUE_MAX_FRAMES,
};

#[derive(Debug, Clone)]
pub struct VoicePlaybackQueue {
    frames: VecDeque<VoiceAudioFrame>,
    max_frames: usize,
}

impl VoicePlaybackQueue {
    pub fn new(max_frames: usize) -> Self {
        Self {
            frames: VecDeque::new(),
            max_frames: max_frames.max(1),
        }
    }

    pub fn push(&mut self, frame: VoiceAudioFrame) {
        self.frames.push_back(frame);

        while self.frames.len() > self.max_frames {
            self.frames.pop_front();
        }
    }

    pub fn pop(&mut self) -> Option<VoiceAudioFrame> {
        self.frames.pop_front()
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    pub fn clear(&mut self) {
        self.frames.clear();
    }
}

impl Default for VoicePlaybackQueue {
    fn default() -> Self {
        Self::new(DEFAULT_PLAYBACK_QUEUE_MAX_FRAMES)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_queue_drains_fifo_and_trims_old_frames() {
        let mut queue = VoicePlaybackQueue::new(2);

        queue.push(VoiceAudioFrame::new(vec![0.1], 48_000));
        queue.push(VoiceAudioFrame::new(vec![0.2], 48_000));
        queue.push(VoiceAudioFrame::new(vec![0.3], 48_000));

        assert_eq!(queue.len(), 2);
        assert_eq!(queue.pop().unwrap().samples, vec![0.2]);
        assert_eq!(queue.pop().unwrap().samples, vec![0.3]);
        assert!(queue.pop().is_none());
    }

    #[test]
    fn playback_queue_clear_removes_all_frames() {
        let mut queue = VoicePlaybackQueue::new(4);

        queue.push(VoiceAudioFrame::new(vec![0.1], 48_000));
        queue.push(VoiceAudioFrame::new(vec![0.2], 48_000));

        assert_eq!(queue.len(), 2);

        queue.clear();

        assert!(queue.is_empty());
    }

    #[test]
    fn playback_queue_default_uses_default_limit() {
        let mut queue = VoicePlaybackQueue::default();

        for index in 0..(DEFAULT_PLAYBACK_QUEUE_MAX_FRAMES + 10) {
            queue.push(VoiceAudioFrame::new(vec![index as f32], 48_000));
        }

        assert_eq!(queue.len(), DEFAULT_PLAYBACK_QUEUE_MAX_FRAMES);
    }
}