# Tranche 1B Error Log

## Summary
- Total errors encountered: 4
- Total fixes applied: 4
- Final cargo check status: PASS

## Errors and Fixes

### Error 1: Mutable borrow conflict in `send_client_lobby_messages_if_needed`
- **Type:** E0502 - borrow checker
- **File:** `src/network/game_flow/client_send.rs`
- **Line:** 140
- **Description:** In `send_client_lobby_messages_if_needed`, the local variable `transport` holds an immutable reference to `self.udp_client_transport` via `as_ref()`. When `is_key_pressed(KeyCode::V)` triggers, the call to `send_client_debug_voice_packet` passes `transport` (immutable borrow) while also needing to pass `voice_seq_for_v` which was computed from `self.next_client_voice_frame_sequence()` (mutable borrow). The immutable borrow of `transport` overlaps with subsequent mutable operations.

- **Related Code:**
```rust
let Some(transport) = self.udp_client_transport.as_ref() else {
    return;
};
// ... later ...
if is_key_pressed(KeyCode::V) {
    send_client_debug_voice_packet(
        transport,       // ^ immutable borrow later used here
        client_runtime,
        voice_seq_for_v, // mutable context overlap
        "lobby",
    );
}
```

- **Fix Applied:** Extract `voice_seq_for_v` before the immutable borrow on `transport`:
```rust
let voice_seq_for_v = self.next_client_voice_frame_sequence();

let Some(transport) = self.udp_client_transport.as_ref() else {
    return;
};
```

### Error 2: Mutable borrow conflict in `send_client_match_messages_if_needed`
- **Type:** E0502 - borrow checker
- **File:** `src/network/game_flow/client_send.rs`
- **Line:** 210
- **Description:** Same pattern as Error 1. In `send_client_match_messages_if_needed`, the `transport` immutable reference from `self.udp_client_transport.as_ref()` overlaps with the mutable call to `next_client_voice_frame_sequence()` needed for voice packet sequencing.

- **Related Code:**
```rust
let Some(transport) = self.udp_client_transport.as_ref() else {
    return;
};
// ... later ...
if is_key_pressed(KeyCode::V) {
    send_client_debug_voice_packet(
        transport,           // ^ immutable borrow later used here
        client_runtime,
        voice_seq_for_v,
        "match",
    );
}
```

- **Fix Applied:** Extract `voice_seq_for_v` before the immutable borrow:
```rust
let voice_seq_for_v = self.next_client_voice_frame_sequence();

let Some(transport) = self.udp_client_transport.as_ref() else {
    return;
};
```

### Error 3: Mutable borrow conflict in `send_client_live_voice_frames_if_needed`
- **Type:** E0502 - borrow checker
- **File:** `src/network/game_flow/client_send.rs`
- **Line:** 375
- **Description:** In `send_client_live_voice_frames_if_needed`, the `transport` immutable reference overlaps with the mutable call to `next_client_voice_frame_sequence()`. The issue occurs when `voice_seq` is used inside `send_live_voice_frame` which is called after `transport` is borrowed.

- **Related Code:**
```rust
let Some(transport) = self.udp_client_transport.as_ref() else {
    return;
};
// ... later ...
send_live_voice_frame(
    transport,           // ^ immutable borrow later used here
    client_runtime,
    local_player_id,
    voice_seq,           // needs mutable context
    report,
    context_label,
    &mut summary,
);
```

- **Fix Applied:** Extract `voice_seq` before the immutable borrow:
```rust
let voice_seq = self.next_client_voice_frame_sequence();

let Some(transport) = self.udp_client_transport.as_ref() else {
    return;
};
```

### Error 4: Mutable borrow conflict in `send_host_live_voice_frames_if_needed`
- **Type:** E0502 - borrow checker
- **File:** `src/network/game_flow/voice_flow.rs`
- **Line:** 133
- **Description:** In `send_host_live_voice_frames_if_needed`, the local variable `transport` holds an immutable reference to `self.udp_host_transport`. The call to `next_host_voice_frame_sequence()` requires a mutable borrow of `self`, but the immutable borrow from `transport.as_ref()` extends beyond this call site.

- **Related Code:**
```rust
let Some(transport) = self.udp_host_transport.as_ref() else {
    return;
};

let voice_frame_sequence = self.next_host_voice_frame_sequence();  // ^ mutable borrow here
```

- **Fix Applied:** Extract `voice_frame_sequence` before the immutable borrow:
```rust
let voice_frame_sequence = self.next_host_voice_frame_sequence();

let Some(transport) = self.udp_host_transport.as_ref() else {
    return;
};
```

## Root Cause Pattern

All 4 errors share the same root cause: an immutable borrow of a transport field (`self.udp_client_transport.as_ref()` or `self.udp_host_transport.as_ref()`) is stored in a local variable (`transport`), and that borrow outlives a subsequent mutable method call on `self` (e.g., `next_client_voice_frame_sequence()` or `next_host_voice_frame_sequence()`).

## Fix Pattern Applied

The consistent fix across all errors was to **call the mutable method before creating the immutable reference**:

```rust
// Before (broken):
let Some(transport) = self.udp_client_transport.as_ref() else { return; };
let seq = self.next_client_voice_frame_sequence(); // ERROR: mutable borrow

// After (fixed):
let seq = self.next_client_voice_frame_sequence();
let Some(transport) = self.udp_client_transport.as_ref() else { return; };
```

This breaks the borrow overlap by ensuring the mutable call completes before the immutable reference is created.
