pub mod capture;
pub mod context;
pub mod packet;
pub mod playback;
pub mod routing;
pub mod runtime;
pub mod codec;

pub use capture::{
    VoiceCaptureDiagnosticsSnapshot,
    VoiceCaptureProcessor,
    VoiceCaptureTuningConfig,
    DEFAULT_VOICE_CAPTURE_DIAGNOSTIC_INTERVAL_FRAMES,
    DEFAULT_VOICE_CAPTURE_HANGOVER_FRAMES,
    DEFAULT_VOICE_CAPTURE_MAX_GAIN,
    DEFAULT_VOICE_CAPTURE_MIN_RMS_FOR_GAIN,
    DEFAULT_VOICE_CAPTURE_TARGET_RMS,
};

pub use context::{
    VoiceChatMode,
    VoiceGameContext,
    VoiceRoutingPolicy,
    DEFAULT_PROXIMITY_FALLOFF_START_TILES,
    DEFAULT_PROXIMITY_RADIUS_TILES,
};

pub use packet::{
    packet_with_route_metadata,
    QueuedVoicePacket,
    VoicePacketFreshness,
    VoicePacketRecordResult,
    VoiceRouteMetadata,
};

pub use playback::{
    drain_runtime_packets_to_playback_queue,
    drain_runtime_packets_to_playback_queue_with_smoother,
    drain_runtime_packets_to_playback_queue_with_smoother_and_concealer,
    drain_runtime_packets_to_playback_queue_with_smoother_concealer_and_decoder,
    VoicePlaybackConcealer,
    VoicePlaybackConcealmentKind,
    VoicePlaybackQueueDrainError,
    VoicePlaybackQueueDrainReport,
    VoicePlaybackSmoother,
};

pub use routing::{
    route_voice_packet,
    route_voice_packet_with_environment,
    voice_route_gain_breakdown_for_listener,
    VoiceParticipant,
    VoiceRouteDecision,
    VoiceRouteEnvironment,
};

pub use runtime::{
    VoiceJitterBufferDrainSummary,
    VoicePlayoutItem,
    VoiceReceiveTracker,
    VoiceRuntime,
    VoiceSpeakerBuffer,
    DEFAULT_MAX_QUEUED_VOICE_PACKETS_PER_SPEAKER,
    DEFAULT_MAX_VOICE_PACKET_AGE_SECONDS,
    DEFAULT_VOICE_JITTER_MAX_CONCEALMENTS_PER_DRAIN,
    DEFAULT_VOICE_JITTER_MISSING_PACKET_GRACE_SECONDS,
    DEFAULT_VOICE_JITTER_TARGET_DELAY_SECONDS,
};

pub use codec::{
    encode_voice_report_with_encoder,
    voice_codec_kind_from_payload_format,
    voice_payload_format_from_codec_kind,
    VoiceCodecConfig,
    VoiceCodecDecoder,
    VoiceCodecEncoder,
    VoiceCodecError,
    VoiceCodecFrame,
    VoiceCodecKind,
    VoicePlaybackDecoderRuntime,
    DEFAULT_OPUS_BITRATE_BPS,
    DEFAULT_OPUS_MAX_PACKET_BYTES,
};
