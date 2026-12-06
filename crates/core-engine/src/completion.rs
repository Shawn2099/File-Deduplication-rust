//! Completion rules: a scan is Completed only if every root existed at the start and still
//! exists at the end, the engine reported no critical error, it was not cancelled and no
//! worker panicked; also the post-check of result files and the `CompletionReport`
//! (production plan WP1.B, WP2.0 and WP2.D). Empty until those packages land.
