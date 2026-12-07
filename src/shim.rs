//! Replaces the Tauri `AppHandle` the backend modules were written against. Events go to a sink
//! that the CPUI front end installs: it records messages for toasts and wakes the window.

use serde::Serialize;
use std::sync::Arc;

pub type Sink = Arc<dyn Fn(&str, String) + Send + Sync>;

#[derive(Clone)]
pub struct AppHandle {
    sink: Sink,
}

impl AppHandle {
    pub fn new(sink: Sink) -> Self {
        AppHandle { sink }
    }
}

pub trait Emitter {
    fn emit<S: Serialize + Clone>(&self, event: &str, payload: S) -> Result<(), String>;
}

impl Emitter for AppHandle {
    fn emit<S: Serialize + Clone>(&self, event: &str, payload: S) -> Result<(), String> {
        let body = serde_json::to_string(&payload).unwrap_or_default();
        (self.sink)(event, body);
        Ok(())
    }
}
