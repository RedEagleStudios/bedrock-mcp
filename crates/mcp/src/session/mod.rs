mod bds;
mod events;
mod files;
mod framing;
mod hud;
mod lifecycle;
mod lock;
mod observe;
mod play;
mod reload;
mod render;
mod scene;
mod sequences;
#[cfg(test)]
mod tests;
mod timeline;
mod ui;
mod unstable;
pub(crate) mod world_state;
mod worlds;

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use serde_json::Value;

use crate::{
    agent::AgentConnection,
    camera::CameraPath,
    clock::{Clock, poll},
    content_log::Cursor,
    drivers::Background,
    error::{Error, Result, bail},
    events::EventHub,
    game_files, inject,
    input::Controller,
    install::Install,
    keys::{self, Bindings},
    packs::GlobalPack,
    recorder::Recording,
    rpc::{Content, Pump, ToolServer},
    tools::{self, Toolsets},
    unstable::{Host, InstallHost, Unstable, live},
    world::World,
    ws::GameSocket,
};

use lifecycle::LocalServer;
use lock::InputLock;

const WEBSOCKET_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const TRUST_POLL: Duration = Duration::from_secs(1);
const TRUST_FOCUS_SETTLE: Duration = Duration::from_millis(300);
const TRUST_FOCUS_DEPTH: usize = 4;
const TRUST_TITLE: &str = "Websocket Server Request";
const TRUST_BUTTON: &str = "I trust this server";
const SCREEN_CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
const CLOSABLE_SCREENS: [&str; 3] = ["pause", "chat", "content_log_history"];

pub struct Session {
    install: Install,
    clock: Arc<dyn Clock>,
    agent: Option<AgentConnection>,
    controller: Controller,
    world: Result<World, String>,
    camera: Option<CameraPath>,
    recording: Option<Recording>,
    local_server: Option<LocalServer>,
    last_in_world: Option<bool>,
    world_loads: u64,
    content_errors: u64,
    content_cursor: Option<Cursor>,
    staged_packs: Option<Vec<GlobalPack>>,
    unstable: Unstable,
    toolsets: Toolsets,
    events: EventHub,
    background: Background,
    client_gone: Option<Arc<AtomicBool>>,
    timeline: crate::timeline::Timeline,
    lock: InputLock,
}

impl Session {
    pub fn new(install: Install, clock: Arc<dyn Clock>, toolsets: Toolsets) -> Self {
        let host = InstallHost {
            install: install.clone(),
            clock: Arc::clone(&clock),
        };
        let mut session = Self::with_unstable_host(install, clock, Box::new(host));
        session.toolsets = toolsets;
        session
    }

    fn with_unstable_host(install: Install, clock: Arc<dyn Clock>, host: Box<dyn Host>) -> Self {
        let world = GameSocket::bind()
            .map(|socket| World::new(Arc::new(socket)))
            .map_err(|error| format!("The WebSocket server could not listen: {error}"));
        Self {
            timeline: crate::timeline::Timeline::new(&install.agent_dir(), clock.wall()),
            install,
            clock,
            agent: None,
            controller: Controller::default(),
            world,
            camera: None,
            recording: None,
            local_server: None,
            last_in_world: None,
            world_loads: 0,
            content_errors: 0,
            content_cursor: None,
            staged_packs: None,
            unstable: Unstable::new(host),
            toolsets: Toolsets::all(),
            events: EventHub::default(),
            background: Background::default(),
            client_gone: None,
            lock: InputLock::from_env(),
        }
    }

    pub(crate) fn world(&self) -> Result<World> {
        self.world.clone().map_err(Error::Message)
    }

    pub(crate) fn install(&self) -> &Install {
        &self.install
    }

    fn running_pid(&self) -> Result<u32> {
        self.install
            .game_pid()
            .ok_or_else(|| Error::msg("Minecraft is not running; call game_launch first."))
    }

    fn bindings(&self) -> Bindings {
        game_files::options_path(&self.install.prefix)
            .and_then(|path| game_files::read_options(&path))
            .map(|options| keys::bindings(&options))
            .unwrap_or_default()
    }

    fn in_world(&mut self, notes: &mut Vec<String>) -> (Option<bool>, Option<&'static str>) {
        let (in_world, source) = self.read_in_world(notes);
        if in_world == Some(true) && self.last_in_world != Some(true) {
            self.world_loads += 1;
        }
        if in_world.is_some() {
            self.last_in_world = in_world;
        }
        (in_world, source)
    }

    fn read_in_world(&mut self, notes: &mut Vec<String>) -> (Option<bool>, Option<&'static str>) {
        if self.unstable_capability("screens", notes) {
            match self.unstable.screens() {
                Ok(stacks) => {
                    return (Some(live::gameplay_top(&stacks).is_some()), Some("screens"));
                }
                Err(error) => notes.push(format!("unstable screens failed ({error})")),
            }
        }
        match self.world() {
            Ok(world) if world.connected() => match world.test("testfor @s") {
                Ok(in_world) => return (Some(in_world), Some("websocket")),
                Err(error) => notes.push(format!("the WebSocket did not answer ({error})")),
            },
            _ => notes.push("the WebSocket is not connected".to_owned()),
        }
        (None, None)
    }

    fn with_agent<T>(
        &mut self,
        mut action: impl FnMut(&mut AgentConnection, &mut Controller) -> Result<T>,
    ) -> Result<T> {
        let mut attempt = 0;
        loop {
            if self.agent.is_none() {
                self.agent = Some(inject::attach(&self.install, &*self.clock)?);
                self.lock.forget();
            }
            let agent = self.agent.as_mut().expect("attached above");
            match action(agent, &mut self.controller) {
                Err(Error::Disconnected(message)) => {
                    self.agent = None;
                    self.controller.forget();
                    attempt += 1;
                    if attempt == 2 {
                        return Err(Error::Disconnected(message));
                    }
                }
                other => return other,
            }
        }
    }

    pub(crate) fn ensure_world(&mut self) -> Result<World> {
        let world = self.world()?;
        if world.connected() {
            return Ok(world);
        }
        self.running_pid()?;
        let mut notes = Vec::new();
        let (in_world, _) = self.in_world(&mut notes);
        if in_world == Some(false) {
            bail!(
                "Minecraft's WebSocket is not connected and the player is not in a world. Join a \
                 world (with cheats for commands) first; the server connects it from there."
            );
        }
        self.clear_gameplay_screen()?;
        let address = format!("127.0.0.1:{}", world.socket().port());
        let command = format!("/connect {address}");
        let bindings = self.bindings();
        let clock = Arc::clone(&self.clock);
        self.with_input(|agent, controller| {
            controller.send_chat(agent, &*clock, &bindings, &command)
        })?;
        if !self.wait_trusted_connection(&world, &address)? {
            let unsure = if in_world.is_none() {
                format!(
                    " Nothing confirmed that the player is in a world ({}), so the server typed \
                     it anyway.",
                    notes.join("; ")
                )
            } else {
                String::new()
            };
            let settings = game_files::websocket_hint(&self.install.prefix).unwrap_or_else(|| {
                "Check Settings → General in the running game. Enable WebSockets must be on \
                 and Require Encrypted WebSockets off."
                    .to_owned()
            });
            bail!(
                "Minecraft did not connect to ws://{address}. {settings} Make sure the world \
                 has cheats enabled. Retry {command} in chat and accept the trust prompt only for {address}.{unsure}"
            );
        }
        self.lock.chat_until = Some(self.clock.now() + Duration::from_secs(12));
        Ok(world)
    }

    fn wait_trusted_connection(&mut self, world: &World, address: &str) -> Result<bool> {
        let deadline = self.clock.now() + WEBSOCKET_CONNECT_TIMEOUT;
        let left = |session: &Self| deadline.saturating_duration_since(session.clock.now());
        let mut trusted = false;
        for _ in 0..WEBSOCKET_CONNECT_TIMEOUT.as_secs() / TRUST_POLL.as_secs() {
            if world.socket().wait_connected(TRUST_POLL.min(left(self))) {
                return Ok(true);
            }
            if trusted || left(self).is_zero() || self.trust_prompt(address, deadline).is_none() {
                continue;
            }
            self.input(serde_json::from_value(
                serde_json::json!({ "press": ["ArrowUp"] }),
            )?)?;
            self.clock.sleep(TRUST_FOCUS_SETTLE.min(left(self)));
            if left(self).is_zero() {
                break;
            }
            if self.trust_prompt(address, deadline) != Some(Some(false)) {
                self.input(serde_json::from_value(
                    serde_json::json!({ "press": ["Enter"] }),
                )?)?;
                trusted = true;
            }
        }
        Ok(world.socket().wait_connected(Duration::ZERO))
    }

    fn trust_prompt(&mut self, address: &str, deadline: Instant) -> Option<Option<bool>> {
        let mut notes = Vec::new();
        if self.unstable_requestable(ui::CAPABILITY, &mut notes)
            && let Ok(screens) = self.unstable.ui_tree(None, None, true)
        {
            return screens.iter().find_map(|screen| {
                let nodes = &screen.nodes;
                let shows = |wanted: &dyn Fn(&str) -> bool| {
                    nodes
                        .iter()
                        .any(|node| node.text.as_deref().is_some_and(wanted))
                };
                if !(shows(&|text| text == TRUST_TITLE) && shows(&|text| text.contains(address))) {
                    return None;
                }
                let label = nodes
                    .iter()
                    .position(|node| node.text.as_deref() == Some(TRUST_BUTTON))?;
                let mut focused = false;
                let mut at = Some(label as u32);
                for _ in 0..TRUST_FOCUS_DEPTH {
                    let Some(node) = at.and_then(|index| nodes.get(index as usize)) else {
                        break;
                    };
                    focused |= node.hover;
                    at = node.parent;
                }
                Some(Some(focused))
            });
        }
        self.screen_lines(Some(deadline))
            .is_ok_and(|lines| {
                lines.iter().any(|line| line == TRUST_TITLE)
                    && lines.iter().any(|line| line == TRUST_BUTTON)
            })
            .then_some(None)
    }

    fn clear_gameplay_screen(&mut self) -> Result<()> {
        let Some(screen) = self.covering_screen() else {
            return Ok(());
        };
        if !CLOSABLE_SCREENS
            .iter()
            .any(|closable| screen.contains(closable))
        {
            bail!(
                "{screen} is open over the game, so the server cannot type /connect into chat. \
                 Close it (frame_capture shows what it asks), then try again."
            );
        }
        let escape = keys::resolve("Escape", &self.bindings())?;
        let clock = Arc::clone(&self.clock);
        let attempts = if screen == "chat_screen" { 2 } else { 1 };
        let mut still = screen.clone();
        for _ in 0..attempts {
            self.with_input(|agent, controller| {
                controller.press(agent, &*clock, std::slice::from_ref(&escape), 1)
            })?;
            let closed = poll(
                &*clock,
                SCREEN_CLOSE_TIMEOUT,
                Duration::from_millis(100),
                || Ok(self.covering_screen().is_none().then_some(())),
            )?;
            if closed.is_some() {
                return Ok(());
            }
            let Some(current) = self.covering_screen() else {
                return Ok(());
            };
            still = current;
            if still != screen {
                break;
            }
        }
        bail!(
            "{still} stayed open after Escape, so the server did not type /connect. Close \
             it, then try again."
        )
    }
}

impl ToolServer for Session {
    fn tools(&self) -> Vec<Value> {
        tools::definitions(&self.toolsets)
    }

    fn offers(&self, name: &str) -> bool {
        tools::offers(&self.toolsets, name)
    }

    fn call(&mut self, name: &str, arguments: Value) -> Result<Vec<Content>> {
        let call = self.call_started(name, &arguments);
        let nested = self.background.nested;
        if !nested {
            self.lock.call_started();
        }
        let allowed = if nested {
            self.background.conflict(name, &arguments)
        } else {
            Ok(())
        };
        let result = allowed.and_then(|()| {
            let toolsets = self.toolsets.clone();
            tools::call(&toolsets, self, name, arguments)
        });
        if !nested && self.background.active().is_none() {
            self.unlock_input();
        }
        self.call_finished(call, &result);
        result
    }

    fn close(&mut self) {
        self.unlock_input();
        self.release_session();
    }

    fn work(&mut self, pump: &mut dyn Pump) {
        let run = self.background.active().map(|log| log.borrow().id.clone());
        if run.is_some() {
            self.background_busy(true);
        }
        if self.background.driving_self().is_some() {
            self.lock_input();
        }
        self.run_background(pump);
        if let Some(run) = run {
            if self.unlock_input() {
                self.background.take_over(&run);
            }
            self.background_busy(false);
            self.mark(&format!("{run} ended"));
        }
    }

    fn attach_client(&mut self, gone: Arc<AtomicBool>) {
        self.client_gone = Some(gone);
    }
}

impl Session {
    pub(crate) fn client_gone(&self) -> bool {
        self.client_gone
            .as_ref()
            .is_some_and(|gone| gone.load(Ordering::SeqCst))
    }
}
