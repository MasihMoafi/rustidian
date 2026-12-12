use crate::read_aloud_service::Status;
use rustidian::voice_account::{Route, Settings};
use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize)]
pub struct Speech {
    pub chunks: Vec<String>,
    pub settings: Settings,
    pub route: Option<Route>,
}
#[derive(Serialize, Deserialize)]
pub enum Request {
    Speak(Box<Speech>),
    Speed(Option<f32>),
    Restart,
    Pause,
    Stop,
    Poll,
}
#[derive(Default, Serialize, Deserialize)]
pub struct Reply {
    pub status: Status,
    pub paused: bool,
    pub setup: bool,
    pub fallback: Option<Vec<String>>,
}
