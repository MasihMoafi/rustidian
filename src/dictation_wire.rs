use crate::dictation_service::Transcriber;
use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize)]
pub enum Request {
    Poll,
    Start(Transcriber),
    Finish,
    Stop,
}
#[derive(Default, Serialize, Deserialize)]
pub struct Reply {
    pub available: bool,
    pub recording: bool,
    pub transcribing: bool,
    pub result: Option<Result<String, String>>,
    pub error: Option<String>,
}
