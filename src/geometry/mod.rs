/// Shared geometry utilities for line traversal.
///
/// This module provides primitives that are consumed by both the rendering
/// FOV system and the audio propagation system. The key design principle is
/// **exact sampling sequence preservation** — the traversal produces identical
/// samples to what the original FOV algorithm produced, guaranteeing no
/// behavioral divergence.

pub mod traversal;
