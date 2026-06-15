use std::net::SocketAddr;

use crate::audio::engine::AudioEngine;
use crate::audio::voice_io::{
    VoiceAudioFrame,
    VoicePlaybackQueue,
    VoiceSmoothingConfig,
};
use crate::network::dto::VoteTargetDto;
use crate::network::ids::NetworkPlayerId;
use crate::network::reliability::{
    ClientSequenceDedupe,
    HeartbeatTracker,
    ReliableClientLifecycleTracker,
    ReliableHostLifecycleTracker,
};
use crate::network::rendezvous::client::RendezvousClient;
use crate::network::udp_transport::{UdpClientTransport, UdpHostTransport};
use crate::network::voice::{
    drain_runtime_packets_to_playback_queue_with_smoother_concealer_and_decoder,
    VoiceCaptureProcessor,
    VoiceCodecEncoder,
    VoicePlaybackConcealer,
    VoicePlaybackDecoderRuntime,
    VoicePlaybackQueueDrainReport,
    VoicePlaybackSmoother,
    VoiceReceiveTracker,
    VoiceRuntime,
};

pub(super) const MATCH_MAP_ID: &str = "cluedo_mansion";

pub(super) const LOBBY_SNAPSHOT_HZ: f32 = 30.0;
pub(super) const LOBBY_SNAPSHOT_INTERVAL_SECONDS: f32 = 1.0 / LOBBY_SNAPSHOT_HZ;

pub(super) const MATCH_PLAYING_SNAPSHOT_HZ: f32 = 30.0;
pub(super) const MATCH_BODY_REPORTED_SNAPSHOT_HZ: f32 = 5.0;
pub(super) const MATCH_MEETING_SNAPSHOT_HZ: f32 = 5.0;
pub(super) const MATCH_VERDICT_SNAPSHOT_HZ: f32 = 5.0;
pub(super) const MATCH_ENDGAME_SNAPSHOT_HZ: f32 = 2.0;

pub(super) const VOICE_STREAM_STATUS_LOG_INTERVAL_SECONDS: f32 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct UdpHostClientRecord {
    pub(super) player_id: NetworkPlayerId,
    pub(super) addr: SocketAddr,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ClientNetworkPumpOutcome {
    pub joined_lobby: bool,
    pub started_match: bool,
    pub returned_to_lobby: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoicePlaybackAudioSubmitStatus {
    Submitted,
    DroppedNoAudioEngine,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoicePlaybackAudioSubmitReport {
    pub status: VoicePlaybackAudioSubmitStatus,
    pub sample_count: usize,
    pub sample_rate_hz: u32,
    pub queue_len_after: usize,
    pub voice_stream_buffered_samples_after: usize,
}

#[derive(Debug)]
pub struct GameNetwork {
    pub(super) udp_host_transport: Option<UdpHostTransport>,
    pub(super) udp_client_transport: Option<UdpClientTransport>,
    pub(super) udp_host_clients: Vec<UdpHostClientRecord>,
    pub(super) rendezvous_client: Option<RendezvousClient>,
    pub(super) pending_internet_join_requested_name: Option<String>,

    pub(super) lobby_snapshot_timer: f32,
    pub(super) match_snapshot_timer: f32,
    pub(super) network_match_start_sent: bool,

    pub(super) client_last_sent_vote_target: Option<VoteTargetDto>,

    pub(super) reliable_host_lifecycle: ReliableHostLifecycleTracker,
    pub(super) reliable_client_lifecycle: ReliableClientLifecycleTracker,
    pub(super) client_sequence_dedupe: ClientSequenceDedupe,
    pub(super) heartbeat_tracker: HeartbeatTracker,

    pub(super) voice_receive_tracker: VoiceReceiveTracker,
    pub(super) voice_runtime: VoiceRuntime,
    pub(super) voice_playback_queue: VoicePlaybackQueue,
    pub(super) voice_playback_smoother: VoicePlaybackSmoother,
    pub(super) voice_playback_concealer: VoicePlaybackConcealer,
    pub(super) voice_playback_decoder_runtime: VoicePlaybackDecoderRuntime,
    pub(super) client_voice_capture_processor: VoiceCaptureProcessor,
    pub(super) host_voice_capture_processor: VoiceCaptureProcessor,
    pub(super) client_voice_encoder: Option<VoiceCodecEncoder>,
    pub(super) host_voice_encoder: Option<VoiceCodecEncoder>,

    pub(super) client_voice_frame_sequence: u32,
    pub(super) host_voice_frame_sequence: u32,

    voice_stream_last_status_log_seconds: f32,
    voice_stream_last_logged_underrun_events: u64,
    voice_stream_last_logged_trimmed_samples: u64,
}

impl GameNetwork {
    pub fn new() -> Self {
        Self {
            udp_host_transport: None,
            udp_client_transport: None,
            udp_host_clients: Vec::new(),
            rendezvous_client: None,
            pending_internet_join_requested_name: None,

            lobby_snapshot_timer: 0.0,
            match_snapshot_timer: 0.0,
            network_match_start_sent: false,

            client_last_sent_vote_target: None,

            reliable_host_lifecycle: ReliableHostLifecycleTracker::new(),
            reliable_client_lifecycle: ReliableClientLifecycleTracker::new(),
            client_sequence_dedupe: ClientSequenceDedupe::new(),
            heartbeat_tracker: HeartbeatTracker::new(),

            voice_receive_tracker: VoiceReceiveTracker::new(),
            voice_runtime: VoiceRuntime::new(),
            voice_playback_queue: VoicePlaybackQueue::default(),
            voice_playback_smoother: VoicePlaybackSmoother::new(VoiceSmoothingConfig::disabled()),
            voice_playback_concealer: VoicePlaybackConcealer::default(),
            voice_playback_decoder_runtime: VoicePlaybackDecoderRuntime::default(),
            client_voice_capture_processor: VoiceCaptureProcessor::default(),
            host_voice_capture_processor: VoiceCaptureProcessor::default(),
            client_voice_encoder: None,
            host_voice_encoder: None,

            client_voice_frame_sequence: 0,
            host_voice_frame_sequence: 0,

            voice_stream_last_status_log_seconds: 0.0,
            voice_stream_last_logged_underrun_events: 0,
            voice_stream_last_logged_trimmed_samples: 0,
        }
    }

    pub fn reset(&mut self) {
        self.udp_host_transport = None;
        self.udp_client_transport = None;
        self.udp_host_clients.clear();
        self.rendezvous_client = None;
        self.pending_internet_join_requested_name = None;

        self.lobby_snapshot_timer = 0.0;
        self.match_snapshot_timer = 0.0;
        self.network_match_start_sent = false;

        self.client_last_sent_vote_target = None;

        self.reliable_host_lifecycle.reset();
        self.reliable_client_lifecycle.reset();
        self.client_sequence_dedupe.reset();
        self.heartbeat_tracker.reset();

        self.voice_receive_tracker.reset();
        self.voice_runtime.reset();
        self.voice_playback_queue.clear();
        self.voice_playback_smoother.reset();
        self.voice_playback_concealer.reset();
        self.voice_playback_decoder_runtime.reset();
        self.client_voice_capture_processor.reset();
        self.host_voice_capture_processor.reset();
        self.client_voice_encoder = None;
        self.host_voice_encoder = None;

        self.client_voice_frame_sequence = 0;
        self.host_voice_frame_sequence = 0;

        self.voice_stream_last_status_log_seconds = 0.0;
        self.voice_stream_last_logged_underrun_events = 0;
        self.voice_stream_last_logged_trimmed_samples = 0;
    }

    pub fn reset_match_start_guard(&mut self) {
        self.network_match_start_sent = false;
        self.match_snapshot_timer = 0.0;
        self.client_last_sent_vote_target = None;
        self.reliable_host_lifecycle.clear_pending();
        self.reliable_client_lifecycle.reset();
    }

    pub(super) fn next_client_voice_frame_sequence(&mut self) -> u32 {
        let sequence = self.client_voice_frame_sequence;
        self.client_voice_frame_sequence = self.client_voice_frame_sequence.wrapping_add(1);
        sequence
    }

    pub(super) fn next_host_voice_frame_sequence(&mut self) -> u32 {
        let sequence = self.host_voice_frame_sequence;
        self.host_voice_frame_sequence = self.host_voice_frame_sequence.wrapping_add(1);
        sequence
    }

    pub(super) fn drain_queued_voice_packets_to_playback_queue(
        &mut self,
        now_seconds: f32,
    ) -> Vec<VoicePlaybackQueueDrainReport> {
        let reports = drain_runtime_packets_to_playback_queue_with_smoother_concealer_and_decoder(
            &mut self.voice_runtime,
            &mut self.voice_playback_queue,
            &mut self.voice_playback_smoother,
            &mut self.voice_playback_concealer,
            &mut self.voice_playback_decoder_runtime,
            now_seconds,
        );

        for report in &reports {
            if report.concealed {
                println!(
                    "[VOICE PLAYBACK] Concealed missing voice frame speaker={} net_seq={:?} voice_seq={} context={:?} concealment={:?} payload_format={:?} sample_rate={}Hz frame_ms={} samples={} queue_len={}",
                    report.speaker_player_id.value(),
                    report.sequence,
                    report.voice_frame_sequence,
                    report.context,
                    report.concealment_kind,
                    report.payload_format,
                    report.sample_rate_hz,
                    report.frame_ms,
                    report.decoded_sample_count,
                    report.queue_len_after
                );
            } else if report.queued {
                println!(
                    "[VOICE PLAYBACK] Queued speaker={} net_seq={:?} voice_seq={} context={:?} gain={:.3} payload_format={:?} sample_rate={}Hz frame_ms={} payload_bytes={} samples={} queue_len={}",
                    report.speaker_player_id.value(),
                    report.sequence,
                    report.voice_frame_sequence,
                    report.context,
                    report.route_gain,
                    report.payload_format,
                    report.sample_rate_hz,
                    report.frame_ms,
                    report.payload_len,
                    report.decoded_sample_count,
                    report.queue_len_after
                );
            } else {
                println!(
                    "[VOICE PLAYBACK] Dropped speaker={} net_seq={:?} voice_seq={} context={:?} gain={:.3} payload_format={:?} sample_rate={}Hz frame_ms={} payload_bytes={} error={}",
                    report.speaker_player_id.value(),
                    report.sequence,
                    report.voice_frame_sequence,
                    report.context,
                    report.route_gain,
                    report.payload_format,
                    report.sample_rate_hz,
                    report.frame_ms,
                    report.payload_len,
                    report
                        .error
                        .as_ref()
                        .map(|error| error.to_string())
                        .unwrap_or_else(|| "unknown".to_string())
                );
            }
        }

        reports
    }

    pub fn drain_voice_playback_to_audio_engine(
        &mut self,
        mut audio_engine: Option<&mut AudioEngine>,
        now_seconds: f32,
    ) -> Vec<VoicePlaybackAudioSubmitReport> {
        let mut reports = Vec::new();

        while let Some(frame) = self.voice_playback_queue.pop() {
            let sample_count = frame.sample_count();
            let sample_rate_hz = frame.sample_rate_hz;

            let (status, voice_stream_buffered_samples_after) =
                if let Some(engine) = audio_engine.as_deref_mut() {
                    engine.queue_voice_samples(frame.samples, 1.0);
                    (
                        VoicePlaybackAudioSubmitStatus::Submitted,
                        engine.voice_stream_buffered_sample_count(),
                    )
                } else {
                    (VoicePlaybackAudioSubmitStatus::DroppedNoAudioEngine, 0)
                };

            let queue_len_after = self.voice_playback_queue.len();

            match status {
                VoicePlaybackAudioSubmitStatus::Submitted => {
                    println!(
                        "[VOICE PLAYBACK] Submitted frame to AudioEngine voice stream samples={} sample_rate={}Hz playback_queue_len_after={} voice_stream_buffered_samples={}",
                        sample_count,
                        sample_rate_hz,
                        queue_len_after,
                        voice_stream_buffered_samples_after
                    );
                }
                VoicePlaybackAudioSubmitStatus::DroppedNoAudioEngine => {
                    println!(
                        "[VOICE PLAYBACK] Dropped playback frame because audio output is unavailable samples={} sample_rate={}Hz queue_len_after={}",
                        sample_count,
                        sample_rate_hz,
                        queue_len_after
                    );
                }
            }

            reports.push(VoicePlaybackAudioSubmitReport {
                status,
                sample_count,
                sample_rate_hz,
                queue_len_after,
                voice_stream_buffered_samples_after,
            });
        }

        if let Some(engine) = audio_engine.as_deref_mut() {
            self.log_voice_stream_status_if_due(engine, now_seconds);
        }

        reports
    }

    fn log_voice_stream_status_if_due(
        &mut self,
        audio_engine: &AudioEngine,
        now_seconds: f32,
    ) {
        let status = audio_engine.voice_stream_status();

        let time_due = now_seconds - self.voice_stream_last_status_log_seconds
            >= VOICE_STREAM_STATUS_LOG_INTERVAL_SECONDS;
        let underrun_changed =
            status.underrun_events > self.voice_stream_last_logged_underrun_events;
        let trimmed_changed =
            status.trimmed_samples > self.voice_stream_last_logged_trimmed_samples;

        if !time_due && !underrun_changed && !trimmed_changed {
            return;
        }

        println!(
            "[VOICE STREAM] buffered_samples={} submitted={} drained={} trimmed={} underruns={}",
            status.buffered_samples,
            status.submitted_samples,
            status.drained_samples,
            status.trimmed_samples,
            status.underrun_events
        );

        self.voice_stream_last_status_log_seconds = now_seconds;
        self.voice_stream_last_logged_underrun_events = status.underrun_events;
        self.voice_stream_last_logged_trimmed_samples = status.trimmed_samples;
    }
}

impl Default for GameNetwork {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_frame_sequences_start_at_zero_and_increment_independently() {
        let mut network = GameNetwork::new();

        assert_eq!(network.next_client_voice_frame_sequence(), 0);
        assert_eq!(network.next_client_voice_frame_sequence(), 1);
        assert_eq!(network.next_host_voice_frame_sequence(), 0);
        assert_eq!(network.next_host_voice_frame_sequence(), 1);
        assert_eq!(network.next_client_voice_frame_sequence(), 2);
    }

    #[test]
    fn reset_resets_voice_frame_sequences_and_smoother_state() {
        let mut network = GameNetwork::new();

        assert_eq!(network.next_client_voice_frame_sequence(), 0);
        assert_eq!(network.next_host_voice_frame_sequence(), 0);

        network.voice_playback_smoother.process_frame(
            NetworkPlayerId::new(2),
            48_000,
            vec![0.25, 0.25],
        );
        assert_eq!(network.voice_playback_smoother.speaker_state_count(), 1);

        network.reset();

        assert_eq!(network.next_client_voice_frame_sequence(), 0);
        assert_eq!(network.next_host_voice_frame_sequence(), 0);
        assert_eq!(network.voice_playback_smoother.speaker_state_count(), 0);
    }

    #[test]
    fn drain_voice_playback_to_audio_engine_handles_empty_queue() {
        let mut network = GameNetwork::new();
        let reports = network.drain_voice_playback_to_audio_engine(None, 0.0);

        assert!(reports.is_empty());
        assert!(network.voice_playback_queue.is_empty());
    }

    #[test]
    fn drain_voice_playback_to_audio_engine_drops_frames_when_audio_engine_unavailable() {
        let mut network = GameNetwork::new();

        network
            .voice_playback_queue
            .push(VoiceAudioFrame::new(vec![0.25, -0.25], 48_000));

        let reports = network.drain_voice_playback_to_audio_engine(None, 0.0);

        assert_eq!(reports.len(), 1);
        assert_eq!(
            reports[0].status,
            VoicePlaybackAudioSubmitStatus::DroppedNoAudioEngine
        );
        assert_eq!(reports[0].sample_count, 2);
        assert_eq!(reports[0].sample_rate_hz, 48_000);
        assert_eq!(reports[0].queue_len_after, 0);
        assert_eq!(reports[0].voice_stream_buffered_samples_after, 0);
        assert!(network.voice_playback_queue.is_empty());
    }

    #[test]
    fn drain_voice_playback_to_audio_engine_drops_all_frames_when_audio_engine_unavailable() {
        let mut network = GameNetwork::new();

        network
            .voice_playback_queue
            .push(VoiceAudioFrame::new(vec![0.1], 48_000));
        network
            .voice_playback_queue
            .push(VoiceAudioFrame::new(vec![0.2, 0.3], 48_000));

        let reports = network.drain_voice_playback_to_audio_engine(None, 0.0);

        assert_eq!(reports.len(), 2);
        assert_eq!(reports[0].sample_count, 1);
        assert_eq!(reports[0].queue_len_after, 1);
        assert_eq!(reports[1].sample_count, 2);
        assert_eq!(reports[1].queue_len_after, 0);
        assert!(reports
            .iter()
            .all(|report| report.status == VoicePlaybackAudioSubmitStatus::DroppedNoAudioEngine));
        assert!(reports
            .iter()
            .all(|report| report.voice_stream_buffered_samples_after == 0));
        assert!(network.voice_playback_queue.is_empty());
    }
}