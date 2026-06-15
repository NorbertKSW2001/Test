# Tranche 1 Compilation Errors

## Summary

`cargo check` returned **4 compilation errors** and **24 warnings**.

---

## Error 1: Mutable borrow conflict in `client_send.rs`

- **File:** [`src/network/game_flow/client_send.rs`](src/network/game_flow/client_send.rs:140)
- **Line:** 140
- **Error Code:** `E0502`
- **Message:** `cannot borrow *self as mutable because it is also borrowed as immutable`

### Details

```
--> src\network\game_flow\client_send.rs:140:13
   |
110 |         let Some(transport) = self.udp_client_transport.as_ref() else {
   |                               ------------------------- immutable borrow occurs here
...
140 |             self.next_client_voice_frame_sequence(),
   |             ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ mutable borrow occurs here
...
163 |             match transport.send_to_host(&ready_message) {
   |                   --------- immutable borrow later used here
```

**Root Cause:** `transport` is an immutable reference to `self.udp_client_transport`, but `self.next_client_voice_frame_sequence()` requires a mutable borrow of `self`. The immutable borrow from `transport` extends beyond the mutable call site.

---

## Error 2: Mutable borrow conflict in `client_send.rs` (second occurrence)

- **File:** [`src/network/game_flow/client_send.rs`](src/network/game_flow/client_send.rs:210)
- **Line:** 210
- **Error Code:** `E0502`
- **Message:** `cannot borrow *self as mutable because it is also borrowed as immutable`

### Details

```
--> src\network\game_flow\client_send.rs:210:13
   |
180 |         let Some(transport) = self.udp_client_transport.as_ref() else {
   |                               ------------------------- immutable borrow occurs here
...
210 |             self.next_client_voice_frame_sequence(),
   |             ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ mutable borrow occurs here
...
267 |                 transport,
   |                 --------- immutable borrow later used here
```

**Root Cause:** Same pattern as Error 1. The `transport` reference lives longer than intended, preventing the mutable call to `next_client_voice_frame_sequence()`.

---

## Error 3: Mutable borrow conflict in `client_send.rs` (third occurrence)

- **File:** [`src/network/game_flow/client_send.rs`](src/network/game_flow/client_send.rs:375)
- **Line:** 375
- **Error Code:** `E0502`
- **Message:** `cannot borrow *self as mutable because it is also borrowed as immutable`

### Details

```
--> src\network\game_flow\client_send.rs:375:17
   |
333 |         let Some(transport) = self.udp_client_transport.as_ref() else {
   |                               ------------------------- immutable borrow occurs here
...
372 |                 transport,
   |                 --------- immutable borrow later used here
...
375 |                 self.next_client_voice_frame_sequence(),
   |                 ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ mutable borrow occurs here
```

**Root Cause:** Same pattern. The `transport` immutable borrow overlaps with the mutable call to `next_client_voice_frame_sequence()`.

---

## Error 4: Mutable borrow conflict in `voice_flow.rs`

- **File:** [`src/network/game_flow/voice_flow.rs`](src/network/game_flow/voice_flow.rs:133)
- **Line:** 133
- **Error Code:** `E0502`
- **Message:** `cannot borrow *self as mutable because it is also borrowed as immutable`

### Details

```
--> src\network\game_flow\voice_flow.rs:133:40
   |
119 |         let Some(transport) = self.udp_host_transport.as_ref() else {
   |                               ----------------------- immutable borrow occurs here
...
133 |             let voice_frame_sequence = self.next_host_voice_frame_sequence();
   |                                        ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ mutable borrow occurs here
...
140 |                         transport,
   |                         --------- immutable borrow later used here
```

**Root Cause:** Same pattern. `transport` (immutable reference to `self.udp_host_transport`) overlaps with mutable call to `next_host_voice_frame_sequence()`.

---

## Warnings Summary (24 total)

### Unused Imports (21 warnings)

| File | Line | Unused Import |
|------|------|---------------|
| `src/entities/mod.rs` | 14 | `vote_target::VoteTarget` |
| `src/entities/mod.rs` | 15 | `vote_tally::VoteTally` |
| `src/entities/mod.rs` | 16 | `meeting_outcome::MeetingOutcome` |
| `src/systems/slot_verification.rs` | 5 | `interaction_target::InteractionTarget` |
| `src/audio/voice_io/debug.rs` | 7 | `decode_pcm_i16_le` |
| `src/audio/voice_io/debug.rs` | 15-18 | `DEFAULT_VOICE_ACTIVITY_PEAK_THRESHOLD`, `DEFAULT_VOICE_ACTIVITY_RMS_THRESHOLD`, `DEFAULT_VOICE_FRAME_MS`, `DEFAULT_VOICE_SAMPLE_RATE_HZ` |
| `src/audio/voice_io/mod.rs` | 9 | `analyse_voice_activity` |
| `src/audio/voice_io/mod.rs` | 14-16 | `VoiceCaptureError`, `VoiceCaptureRuntime`, `VoiceInputDeviceInfo` |
| `src/audio/voice_io/mod.rs` | 24-25 | `encode_pcm_f32_le`, `encode_pcm_i16_le` |
| `src/audio/voice_io/mod.rs` | 30-31 | `generate_debug_voice_frame`, `generate_debug_voice_payload` |
| `src/audio/voice_io/mod.rs` | 39-41 | `VoiceAudioFrame`, `VoiceFrameChunker`, `frame_sample_count_for_sample_rate` |
| `src/network/game_flow/state.rs` | 5 | `VoiceAudioFrame` |
| `src/network/game_flow/voice_flow.rs` | 28 | `VoicePacketFreshness` |
| `src/network/game_flow/mod.rs` | 27 | `role_kind_from_dto` |
| `src/network/voice/runtime.rs` | 2-3 | `DEFAULT_VOICE_FRAME_MS`, `DEFAULT_VOICE_SAMPLE_RATE_HZ` |
| `src/network/voice/runtime.rs` | 7 | `VoicePayloadFormatDto` |
| `src/network/voice/mod.rs` | 11-12 | `DEFAULT_PROXIMITY_FALLOFF_START_TILES`, `DEFAULT_PROXIMITY_RADIUS_TILES` |
| `src/network/voice/mod.rs` | 17, 20 | `QueuedVoicePacket`, `VoiceRouteMetadata` |
| `src/network/voice/mod.rs` | 25 | `VoicePlaybackQueueDrainError` |
| `src/network/voice/mod.rs` | 32 | `VoiceRouteDecision` |
| `src/network/voice/mod.rs` | 36-45 | Multiple jitter buffer constants and types |

### Unused Variables (2 warnings)

| File | Line | Variable |
|------|------|----------|
| `src/systems/navigation.rs` | 229 | `player_pos` (suggest: `_player_pos`) |
| `src/systems/navigation.rs` | 452 | `interactable_tile` (suggest: `_interactable_tile`) |

### Unreachable Pattern (1 warning)

| File | Line | Issue |
|------|------|-------|
| `src/network/game_flow/client_receive.rs` | 312 | `other =>` arm is unreachable because earlier patterns (`HostToClientMessage::JoinAccepted`, `JoinRejected`, `LobbySnapshot`, `StartMatch`, etc.) collectively cover all cases |

---

## All Errors Are Borrowing Conflicts

All 4 errors share the same root cause pattern: an immutable borrow of a transport field (`self.udp_client_transport.as_ref()` or `self.udp_host_transport.as_ref()`) is stored in a local variable (`transport`), and that borrow outlives a subsequent mutable method call on `self` (e.g., `next_client_voice_frame_sequence()`).

**Common fix pattern:** Call the mutable method before creating the immutable reference, or clone/copy the needed value to break the borrow overlap.
