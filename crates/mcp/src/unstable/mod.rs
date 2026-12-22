mod client;
pub mod live;

use std::{sync::Arc, time::Duration};

use protocol::unstable::{
    CameraState, Capability, CapabilityState, DLL_NAME, EntitySnapshot, HudState, LOG_FILE,
    LogBatch, NativePlayer, OreUiView, Perf, PlayerRender, PropertySnapshot, PropertyTarget, Reply,
    Request, SceneStack, Status, UiScreen,
};
use serde_json::{Value, json};

use crate::{
    clock::Clock,
    error::{Error, Result},
    inject,
    install::Install,
};
pub use client::Link;

pub const SETTING: &str = "BEDROCK_MCP_UNSTABLE";

const ENDPOINT_TIMEOUT: Duration = Duration::from_secs(15);

pub trait Host {
    fn game_pid(&self) -> Option<u32>;
    fn setting(&self) -> Option<String>;
    fn attach(&self, pid: u32) -> Result<Box<dyn Link>>;
}

pub struct InstallHost {
    pub install: Install,
    pub clock: Arc<dyn Clock>,
}

impl Host for InstallHost {
    fn game_pid(&self) -> Option<u32> {
        self.install.select(None).ok()?.game_pid()
    }

    fn setting(&self) -> Option<String> {
        std::env::var(SETTING).ok()
    }

    fn attach(&self, pid: u32) -> Result<Box<dyn Link>> {
        let install = self.install.select(Some(pid))?;
        let dir = install.agent_dir();
        if let Some(connection) = client::try_connect(&dir)? {
            return Ok(Box::new(connection));
        }
        let connection = inject::inject_and_connect(
            &install,
            pid,
            DLL_NAME,
            LOG_FILE,
            ENDPOINT_TIMEOUT,
            &*self.clock,
            || client::try_connect(&dir),
        )?;
        Ok(Box::new(connection))
    }
}

enum Load {
    Idle,
    Loaded { link: Box<dyn Link>, status: Status },
    Failed(String),
}

pub struct Unstable {
    host: Box<dyn Host>,
    pid: Option<u32>,
    load: Load,
    note: Option<String>,
}

impl Unstable {
    pub fn new(host: Box<dyn Host>) -> Self {
        Self {
            host,
            pid: None,
            load: Load::Idle,
            note: None,
        }
    }

    fn disabled(&self) -> bool {
        self.host.setting().as_deref().map(str::trim) == Some("0")
    }

    pub fn ensure(&mut self, agent_attached: bool) -> bool {
        if self.disabled() {
            self.note = Some(format!("unstable layer not loaded: {SETTING}=0"));
            return false;
        }
        let pid = self.host.game_pid();
        if pid != self.pid {
            self.pid = pid;
            self.load = Load::Idle;
        }
        let Some(pid) = pid else {
            self.note = Some("Minecraft is not running".into());
            return false;
        };
        match &self.load {
            Load::Loaded { .. } => return true,
            Load::Failed(reason) => {
                self.note = Some(format!(
                    "unstable layer failed for this game process: {reason}"
                ));
                return false;
            }
            Load::Idle => {}
        }
        if !agent_attached {
            self.note = Some("unstable layer waits for the stable agent to be attached".into());
            return false;
        }
        let loaded =
            self.host
                .attach(pid)
                .and_then(|mut link| match link.request(&Request::Status)? {
                    Reply::Status(status) => Ok(Load::Loaded { link, status }),
                    other => Err(Error::msg(format!("unexpected status reply {other:?}"))),
                });
        self.load = loaded.unwrap_or_else(|error| Load::Failed(error.to_string()));
        if let Load::Failed(reason) = &self.load {
            self.note = Some(format!("unstable layer failed to load: {reason}"));
            return false;
        }
        self.note = None;
        true
    }

    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    fn request(&mut self, request: &Request) -> Result<Reply> {
        let Load::Loaded { link, .. } = &mut self.load else {
            return Err(Error::msg("the unstable layer is not loaded"));
        };
        match link.request(request) {
            Ok(Reply::Error { message }) => Err(Error::msg(format!("unstable layer: {message}"))),
            Ok(reply) => Ok(reply),
            Err(error) => {
                let reason = error.to_string();
                self.load = Load::Failed(reason.clone());
                self.note = Some(format!("unstable layer failed: {reason}"));
                Err(Error::msg(reason))
            }
        }
    }

    pub fn active(&mut self, name: &str) -> bool {
        fn find<'a>(load: &'a Load, name: &str) -> Option<&'a Capability> {
            match load {
                Load::Loaded { status, .. } => status
                    .capabilities
                    .iter()
                    .find(|capability| capability.name == name),
                _ => None,
            }
        }
        if find(&self.load, name).is_some_and(|found| found.state != CapabilityState::Active)
            && let Ok(Reply::Status(fresh)) = self.request(&Request::Status)
            && let Load::Loaded { status, .. } = &mut self.load
        {
            *status = fresh;
        }
        if !matches!(self.load, Load::Loaded { .. }) {
            return false;
        }
        let note = match find(&self.load, name) {
            Some(found) if found.state == CapabilityState::Active => return true,
            Some(found) => {
                let state = json!(found.state);
                let state = state.as_str().unwrap_or_default();
                if found.detail.is_empty() {
                    format!("unstable capability {name} is {state}")
                } else {
                    format!("unstable capability {name} is {state}: {}", found.detail)
                }
            }
            None => format!("unstable capability {name} is not reported by the loaded DLL"),
        };
        self.note = Some(note);
        false
    }

    pub fn requestable(&mut self, name: &str) -> bool {
        if self.active(name) {
            return true;
        }
        let Load::Loaded { status, .. } = &self.load else {
            return false;
        };
        let pending = status.capabilities.iter().any(|capability| {
            capability.name == name && capability.state == CapabilityState::Pending
        });
        if pending {
            self.note = None;
        }
        pending
    }

    pub fn content_log(&mut self, since: u64, limit: u32) -> Result<LogBatch> {
        match self.request(&Request::ContentLog { since, limit })? {
            Reply::ContentLog(batch) => Ok(batch),
            other => Err(Error::msg(format!(
                "unexpected content log reply {other:?}"
            ))),
        }
    }

    pub fn screens(&mut self) -> Result<Vec<SceneStack>> {
        match self.request(&Request::Screens)? {
            Reply::Screens { stacks } => Ok(stacks),
            other => Err(Error::msg(format!("unexpected screens reply {other:?}"))),
        }
    }

    pub fn ui_tree(
        &mut self,
        stack: Option<u64>,
        max_depth: Option<u32>,
        visible_only: bool,
    ) -> Result<Vec<UiScreen>> {
        let request = Request::UiTree {
            stack,
            max_depth,
            visible_only,
        };
        match self.request(&request)? {
            Reply::UiTree { screens } => Ok(screens),
            other => Err(Error::msg(format!("unexpected ui tree reply {other:?}"))),
        }
    }

    pub fn camera(&mut self) -> Result<CameraState> {
        match self.request(&Request::Camera)? {
            Reply::Camera(camera) => Ok(camera),
            other => Err(Error::msg(format!("unexpected camera reply {other:?}"))),
        }
    }

    pub fn hud(&mut self, chat_limit: Option<u32>) -> Result<HudState> {
        match self.request(&Request::Hud { chat_limit })? {
            Reply::Hud(hud) => Ok(hud),
            other => Err(Error::msg(format!("unexpected hud reply {other:?}"))),
        }
    }

    pub fn oreui(&mut self, url: Option<String>) -> Result<Vec<OreUiView>> {
        match self.request(&Request::OreUi { url })? {
            Reply::OreUi { views } => Ok(views),
            other => Err(Error::msg(format!("unexpected oreui reply {other:?}"))),
        }
    }

    pub fn capabilities(&self) -> Option<Value> {
        let Load::Loaded { status, .. } = &self.load else {
            return None;
        };
        Some(
            status
                .capabilities
                .iter()
                .map(|capability| (capability.name.clone(), json!(capability.state)))
                .collect::<serde_json::Map<_, _>>()
                .into(),
        )
    }

    pub fn report(&mut self) -> Value {
        if matches!(self.load, Load::Loaded { .. })
            && let Ok(Reply::Status(fresh)) = self.request(&Request::Status)
            && let Load::Loaded { status, .. } = &mut self.load
        {
            *status = fresh;
        }
        let load = match &self.load {
            Load::Idle => json!({ "state": "not_loaded", "detail": self.note }),
            Load::Loaded { .. } => json!({ "state": "loaded" }),
            Load::Failed(reason) => json!({ "state": "failed", "detail": reason }),
        };
        let status = match &self.load {
            Load::Loaded { status, .. } => json!(status),
            _ => Value::Null,
        };
        json!({
            "setting": self.host.setting(),
            "enabled": !self.disabled(),
            "pid": self.pid,
            "load": load,
            "status": status,
        })
    }

    pub fn world_entities(&mut self, request: Request) -> Result<EntitySnapshot> {
        match self.request(&request)? {
            Reply::WorldEntities(snapshot) => Ok(snapshot),
            other => Err(Error::msg(format!("unexpected entities reply {other:?}"))),
        }
    }

    pub fn world_player(&mut self, name: Option<String>) -> Result<NativePlayer> {
        match self.request(&Request::WorldPlayer { name })? {
            Reply::WorldPlayer(player) => Ok(player),
            other => Err(Error::msg(format!("unexpected player reply {other:?}"))),
        }
    }

    pub fn dynamic_properties(
        &mut self,
        target: PropertyTarget,
        collection: Option<String>,
    ) -> Result<PropertySnapshot> {
        match self.request(&Request::DynamicProperties { target, collection })? {
            Reply::DynamicProperties(snapshot) => Ok(snapshot),
            other => Err(Error::msg(format!(
                "unexpected dynamic properties reply {other:?}"
            ))),
        }
    }

    pub fn player_render(
        &mut self,
        wait_ms: Option<u32>,
        actor: Option<i64>,
    ) -> Result<PlayerRender> {
        match self.request(&Request::PlayerRender { wait_ms, actor })? {
            Reply::PlayerRender(render) => Ok(render),
            other => Err(Error::msg(format!(
                "unexpected player render reply {other:?}"
            ))),
        }
    }

    pub fn perf(&mut self) -> Result<Perf> {
        match self.request(&Request::Perf)? {
            Reply::Perf(perf) => Ok(perf),
            other => Err(Error::msg(format!("unexpected perf reply {other:?}"))),
        }
    }
}

#[cfg(test)]
pub mod fake;

#[cfg(test)]
mod tests;
