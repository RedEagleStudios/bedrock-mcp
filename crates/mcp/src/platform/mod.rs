#[cfg(unix)]
mod desktop;
#[cfg(unix)]
mod linux;
#[cfg(unix)]
pub use desktop::current as desktop;
#[cfg(all(unix, test))]
pub use desktop::generic as generic_desktop;
#[cfg(unix)]
pub use linux::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(not(any(unix, windows)))]
compile_error!("bedrock-mcp runs on Linux or Windows.");

use std::path::Path;

use protocol::Status;
use serde_json::{Value, json};

use crate::error::Result;

pub trait Desktop: Sync {
    fn name(&self) -> &'static str;

    fn window(&self, pid: u32) -> Result<Option<Window>>;

    fn resize(&self, pid: u32, width: u32, height: u32) -> Result<Window>;

    fn keep_rendering(&self, pid: u32) -> Result<()>;

    fn open_on_workspace(&self, workspace: &str) -> Result<()>;

    fn move_to_workspace(&self, pid: u32, workspace: &str) -> Result<()>;

    fn screenshot(
        &self,
        window: &Window,
        path: &Path,
        max_width: Option<u32>,
    ) -> Option<Result<Option<Vec<u8>>>>;

    fn raise_hidden_fps(&self, fps: i64) -> std::result::Result<Option<i64>, String>;

    fn restore_hidden_fps(&self, previous: i64);

    fn refresh_rate(&self) -> Option<i64> {
        None
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
    pub scale: f64,
    pub floating: bool,
    pub visible: bool,
    pub workspace: Option<String>,
    pub toplevel: Option<String>,
    pub desktop: &'static str,
}

impl Window {
    pub fn from_agent(status: &Status, desktop: &'static str) -> Self {
        Self {
            x: 0,
            y: 0,
            width: i64::from(status.width),
            height: i64::from(status.height),
            scale: 1.0,
            floating: false,
            visible: true,
            workspace: None,
            toplevel: None,
            desktop,
        }
    }

    pub fn physical(&self) -> [i64; 2] {
        [
            (self.width as f64 * self.scale).round() as i64,
            (self.height as f64 * self.scale).round() as i64,
        ]
    }

    pub fn to_json(&self) -> Value {
        json!({
            "at": [self.x, self.y],
            "size": [self.width, self.height],
            "physical_size": self.physical(),
            "scale": self.scale,
            "floating": self.floating,
            "visible": self.visible,
            "workspace": self.workspace,
            "desktop": self.desktop,
        })
    }
}

pub fn inline_scale(window: &Window, max_width: u32) -> f64 {
    let full = window.physical()[0].max(1) as f64;
    window.scale * (f64::from(max_width) / full).min(1.0)
}

#[derive(Clone, Debug, PartialEq)]
pub struct VideoEncoder {
    pub global: Vec<String>,
    pub upload: String,
    pub codec: Vec<String>,
}
