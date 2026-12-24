//! Names shared by the package schema and the compiler.
pub const PACKAGE_ID: &str = "@exact/media";
pub const START: &str = "startAudioRecording";
pub const STOP: &str = "stopAudioRecording";
pub const AUDIO: &str = "audio";
pub const LEVEL: &str = "audioLevel";
pub const VIDEO: &str = "video";
pub const START_VIDEO: &str = "startVideoRecording";
pub const STOP_VIDEO: &str = "stopVideoRecording";
pub const MUTE_VIDEO: &str = "setVideoRecordingMuted";
pub const VIDEO_CALLS: &[&str] = &[START_VIDEO, STOP_VIDEO, MUTE_VIDEO];
