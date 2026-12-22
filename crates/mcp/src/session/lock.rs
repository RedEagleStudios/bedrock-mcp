use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::Session;
use crate::{
    agent::{Agent, AgentConnection},
    error::{Error, Result},
    input::Controller,
    world::World,
};

pub const SETTING: &str = "BEDROCK_MCP_INPUT_LOCK";
const BANNER: &str = "bedrock-mcp is playing - your input is locked - F9 to take over";
const BANNER_EVERY: Duration = Duration::from_secs(2);
const BANNER_DELAY: Duration = Duration::from_secs(1);
const BANNER_TIMEOUT: Duration = Duration::from_secs(1);
const POLL_EVERY: Duration = Duration::from_millis(250);
const NO_BANNER: &str = "No banner shows that input is locked: Minecraft's WebSocket is not \
                         connected (it needs a world with cheats on). F9 still takes over.";
const TAKEN_OVER: &str = "The player pressed F9 to take over, so the server sent no more input in \
                          this call. Ask the user before you play on; the next tool call locks \
                          the input again.";

pub struct InputLock {
    enabled: bool,
    engaged: bool,
    takeovers: u64,
    suspended: bool,
    taken_over: bool,
    polled: Option<Instant>,
    banner_due: Option<Instant>,
    quiet: bool,
    pub(super) chat_until: Option<Instant>,
    banner_shown: Option<Instant>,
    note: Option<String>,
}

impl InputLock {
    pub fn from_env() -> Self {
        Self::new(std::env::var(SETTING).map_or(true, |value| value.trim() != "0"))
    }

    fn new(enabled: bool) -> Self {
        Self {
            enabled,
            engaged: false,
            takeovers: 0,
            suspended: false,
            taken_over: false,
            polled: None,
            banner_due: None,
            quiet: false,
            chat_until: None,
            banner_shown: None,
            note: None,
        }
    }

    pub fn call_started(&mut self) {
        self.suspended = false;
    }

    pub fn forget(&mut self) {
        self.engaged = false;
    }

    fn wanted(&self) -> bool {
        self.enabled && !self.suspended && !self.engaged
    }

    fn engage(&mut self, agent: &mut dyn Agent, world: Option<&World>, now: Instant) -> Result<()> {
        if !self.wanted() {
            return Ok(());
        }
        match agent.lock_input(true) {
            Ok(status) => {
                self.engaged = true;
                self.takeovers = status.takeovers;
                self.taken_over = false;
                self.note = None;
                self.polled = Some(now);
                self.banner_shown = None;
                self.banner_due = Some(now + BANNER_DELAY);
                if !world.is_some_and(World::connected) {
                    self.note = Some(NO_BANNER.to_owned());
                }
                Ok(())
            }
            Err(error @ Error::Disconnected(_)) => Err(error),
            Err(error) => {
                self.note = Some(format!("The input lock is off: {error}"));
                Ok(())
            }
        }
    }

    fn check(&mut self, agent: &mut dyn Agent, world: Option<&World>, now: Instant) -> bool {
        if !self.engaged || self.polled.is_some_and(|at| now - at < POLL_EVERY) {
            return false;
        }
        self.polled = Some(now);
        let Ok(status) = agent.status() else {
            return false;
        };
        if status.takeovers > self.takeovers {
            self.engaged = false;
            self.suspended = true;
            self.taken_over = true;
            self.clear_banner(world);
            return true;
        }
        if !status.input_locked {
            match agent.lock_input(true) {
                Ok(status) => self.takeovers = status.takeovers,
                Err(error) => {
                    self.note = Some(format!("The input lock could not lock again: {error}"))
                }
            }
        }
        let due = match self.banner_shown {
            Some(shown) => now - shown >= BANNER_EVERY,
            None => self.banner_due.is_some_and(|due| now >= due),
        };
        if due && !self.quiet {
            self.show_banner(world, now);
        }
        false
    }

    fn release(&mut self, agent: Option<&mut dyn Agent>, world: Option<&World>) -> bool {
        if !std::mem::take(&mut self.engaged) {
            return false;
        }
        let taken = agent
            .and_then(|agent| agent.lock_input(false).ok())
            .is_some_and(|status| status.takeovers > self.takeovers);
        self.taken_over |= taken;
        self.clear_banner(world);
        taken
    }

    fn show_banner(&mut self, world: Option<&World>, now: Instant) {
        let Some(world) = world.filter(|world| world.connected()) else {
            self.note = Some(NO_BANNER.to_owned());
            return;
        };
        match command(world, &action_bar(BANNER)) {
            Ok(()) => self.banner_shown = Some(now),
            Err(error) => {
                self.banner_due = Some(now + BANNER_DELAY);
                self.note = Some(format!("The input lock banner failed: {error}"));
            }
        }
    }

    fn clear_banner(&mut self, world: Option<&World>) {
        if self.banner_shown.take().is_some()
            && let Some(world) = world
            && let Err(error) = command(world, &action_bar("§r"))
        {
            self.note = Some(format!("The input lock banner did not clear: {error}"));
        }
    }

    pub fn report(&self) -> Value {
        json!({
            "enabled": self.enabled,
            "locked": self.engaged,
            "taken_over": self.taken_over,
            "banner": self.banner_shown.is_some(),
            "note": if self.enabled {
                self.note.clone()
            } else {
                Some(format!("{SETTING}=0 turns the input lock off."))
            },
        })
    }
}

fn action_bar(text: &str) -> String {
    format!(
        "titleraw @s actionbar {}",
        json!({ "rawtext": [{ "text": text }] })
    )
}

fn command(world: &World, command: &str) -> Result<()> {
    let body = world.socket().command(command, BANNER_TIMEOUT)?;
    match body["statusCode"].as_i64().unwrap_or(0) {
        0 => Ok(()),
        _ => Err(Error::msg(
            body["statusMessage"]
                .as_str()
                .unwrap_or("failed")
                .to_owned(),
        )),
    }
}

impl Session {
    // Only the outermost capture owns the banner. A recording may already
    // be suppressing it when a picture or a set of angles is requested.
    pub(super) fn with_clean_capture<T>(
        &mut self,
        capture: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        if self.lock.quiet {
            return capture(self);
        }
        self.quiet_capture();
        let result = capture(self);
        self.resume_banner();
        result
    }

    // Bedrock ignores /title clear for action bars. A blank replacement
    // leaves a black rectangle. Stop refreshing and let our last notice fade.
    pub(super) fn quiet_capture(&mut self) {
        self.wait_for_chat();
        self.lock.quiet = true;
        if let Some(shown) = self.lock.banner_shown.take() {
            let remaining =
                (shown + Duration::from_millis(3500)).saturating_duration_since(self.clock.now());
            self.clock.sleep(remaining);
        }
    }

    pub(super) fn resume_banner(&mut self) {
        self.lock.quiet = false;
        self.lock.polled = None;
        self.check_lock();
    }

    fn wait_for_chat(&mut self) {
        // /hud does not control the connection notice. Let it expire without
        // clearing player messages or changing the user's chat settings.
        if let Some(until) = self.lock.chat_until.take() {
            self.clock
                .sleep(until.saturating_duration_since(self.clock.now()));
        }
    }

    pub(super) fn with_input<T>(
        &mut self,
        action: impl FnMut(&mut AgentConnection, &mut Controller) -> Result<T>,
    ) -> Result<T> {
        self.check_lock();
        if self.lock.suspended && self.lock.taken_over {
            return Err(Error::msg(TAKEN_OVER));
        }
        self.lock_input();
        self.with_agent(action)
    }

    pub(super) fn lock_input(&mut self) {
        if !self.lock.wanted() {
            return;
        }
        let world = self.world().ok();
        for _ in 0..2 {
            if self.with_agent(|_, _| Ok(())).is_err() {
                return;
            }
            let agent = self.agent.as_mut().expect("attached above");
            match self.lock.engage(agent, world.as_ref(), self.clock.now()) {
                Err(Error::Disconnected(_)) => {
                    self.agent = None;
                    self.controller.forget();
                }
                _ => return,
            }
        }
    }

    pub(super) fn check_lock(&mut self) {
        let world = self.world().ok();
        let Some(agent) = self.agent.as_mut() else {
            return;
        };
        if self.lock.check(agent, world.as_ref(), self.clock.now())
            && let Some(id) = self.background.driving_self()
        {
            self.background.take_over(&id);
        }
    }

    pub(super) fn unlock_input(&mut self) -> bool {
        let world = self.world().ok();
        let agent = self.agent.as_mut().map(|agent| agent as &mut dyn Agent);
        self.lock.release(agent, world.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::{
        agent::fake::{FakeAgent, shared_endpoint},
        clock::SystemClock,
        events::fake::FakeGame,
        install::Install,
        rpc::{Content, Pump, ToolServer},
        testdir::{TestDir, roaming},
        unstable::fake::{FakeHost, Script},
    };

    struct Fixture {
        session: Session,
        agent: Arc<Mutex<FakeAgent>>,
        game: FakeGame,
        _dir: TestDir,
    }

    fn fixture() -> Fixture {
        let dir = TestDir::new("lock");
        let prefix = dir.path().join("pfx");
        let options =
            roaming(&prefix).join("Minecraft Bedrock/Users/1/games/com.mojang/minecraftpe");
        std::fs::create_dir_all(&options).unwrap();
        std::fs::write(
            options.join("options.txt"),
            "keyboard_type_0_key.forward:87\nkeyboard_type_0_key.back:83\n\
             keyboard_type_0_key.left:65\nkeyboard_type_0_key.right:68\n\
             keyboard_type_0_key.jump:32\nkeyboard_type_0_key.sneak:16\n\
             keyboard_type_0_key.sprint:17\n",
        )
        .unwrap();
        let install = Install {
            profile: dir.path().join("profile"),
            prefix,
        };
        let host = Box::new(FakeHost(Arc::new(Mutex::new(Script::working()))));
        let mut session = Session::with_unstable_host(install, Arc::new(SystemClock), host);
        let agent = Arc::new(Mutex::new(FakeAgent::new()));
        session.agent = Some(AgentConnection::open(&shared_endpoint(Arc::clone(&agent))).unwrap());
        let game = FakeGame::start(false);
        session.world = Ok(game.world.clone());
        Fixture {
            session,
            agent,
            game,
            _dir: dir,
        }
    }

    fn call(session: &mut Session, name: &str, arguments: Value) -> Value {
        let content = session.call(name, arguments).unwrap();
        let [Content::Text(text)] = content.as_slice() else {
            panic!("one text item")
        };
        serde_json::from_str(text).unwrap()
    }

    struct Player {
        agent: Arc<Mutex<FakeAgent>>,
        press_at: Option<Instant>,
    }

    impl Pump for Player {
        fn pump(&mut self, _server: &mut dyn ToolServer, wait: Duration) {
            std::thread::sleep(wait);
            if self.press_at.is_some_and(|at| Instant::now() >= at) {
                self.agent.lock().unwrap().take_over();
            }
        }
    }

    fn walk(fixture: &mut Fixture, ms: u64, press_after: Option<Duration>) -> Value {
        let queued = call(
            &mut fixture.session,
            "action_sequence",
            json!({"background": true, "warm_up": false, "steps": [
                {"action": "movement_set", "args": {"forward": 1, "duration_ms": ms}}
            ]}),
        );
        let mut player = Player {
            agent: Arc::clone(&fixture.agent),
            press_at: press_after.map(|after| Instant::now() + after),
        };
        fixture.session.work(&mut player);
        call(
            &mut fixture.session,
            "sequence_status",
            json!({"run_id": queued["run_id"], "verbose": true}),
        )
    }

    fn banners(game: &FakeGame) -> Vec<String> {
        game.commands
            .lock()
            .unwrap()
            .iter()
            .filter(|command| command.starts_with("titleraw"))
            .cloned()
            .collect()
    }

    #[test]
    fn text_polls_and_clicks_do_not_wait_for_the_banner() {
        use crate::clock::{Clock, fake::FakeClock};
        let mut f = fixture();
        let clock = Arc::new(FakeClock::new());
        let session = &mut f.session;
        session.clock = clock.clone();
        session.lock_input();
        session.lock.banner_due = Some(clock.now());
        session.lock.polled = None;
        session.check_lock();
        assert_eq!(banners(&f.game).len(), 1);

        // Exercise the capture paths up to the missing game frame.
        let status = session.agent.as_mut().unwrap().status().unwrap();
        let window = crate::platform::Window::from_agent(&status, "fake");
        // A file as the parent also stops desktop backends before capture.
        let file = f._dir.path().join("file");
        std::fs::write(&file, []).unwrap();
        let path = file.join("read.png");
        session.lock.chat_until = Some(clock.now() + Duration::from_secs(1));
        let deadline = clock.now() + Duration::from_millis(100);
        // wait_until text passes its deadline. ui_click reads once per scroll.
        let _ = session.capture_within(&window, &path, None, Some(deadline));
        assert_eq!(clock.elapsed(), Duration::ZERO);
        let _ = session.capture(&window, &path, None);
        assert_eq!(clock.elapsed(), Duration::ZERO);
        let _ = session.capture_screenshot(&window, &path, None, true);
        assert_eq!(clock.elapsed(), Duration::ZERO);

        let _ = session.capture_screenshot(&window, &path, None, false);
        assert_eq!(clock.elapsed(), Duration::from_millis(3500));
        assert_eq!(banners(&f.game).len(), 2);

        let result: Result<()> = session.with_clean_capture(|session| {
            for _ in 0..3 {
                let _ = session.capture(&window, &path, None);
                session.check_lock();
                assert_eq!(banners(&f.game).len(), 2);
            }
            Err(Error::msg("shot failed"))
        });
        assert!(result.is_err());
        assert_eq!(clock.elapsed(), Duration::from_secs(7));
        assert_eq!(banners(&f.game).len(), 3);

        // A still inside a recording leaves the recording in charge.
        session.quiet_capture();
        let _ = session.capture_screenshot(&window, &path, Some(960), true);
        assert!(session.lock.quiet);
        assert_eq!(banners(&f.game).len(), 3);
        session.resume_banner();
        assert_eq!(banners(&f.game).len(), 4);
    }

    #[test]
    fn capture_suppresses_the_banner_but_keeps_takeover_live() {
        let mut f = fixture();
        f.session.lock_input();
        f.session.lock.banner_due = Some(Instant::now());
        f.session.lock.polled = None;
        f.session.check_lock();
        assert!(banners(&f.game).last().unwrap().contains(BANNER));
        f.session.lock.banner_shown = Some(Instant::now() - Duration::from_secs(4));
        f.session.quiet_capture();
        f.session.lock.polled = None;
        f.session.check_lock();
        assert_eq!(banners(&f.game).len(), 1);
        assert!(f.session.lock.engaged);
        f.session.lock.polled = None;
        f.session.resume_banner();
        assert!(banners(&f.game).last().unwrap().contains(BANNER));
        f.session.lock.banner_shown = Some(Instant::now() - Duration::from_secs(4));
        f.session.quiet_capture();
        f.agent.lock().unwrap().take_over();
        f.session.lock.polled = None;
        f.session.check_lock();
        f.session.resume_banner();
        assert!(f.session.lock.taken_over);
        assert_eq!(banners(&f.game).len(), 2);
    }

    #[test]
    fn a_sequence_locks_for_its_whole_run_with_a_banner_once_it_runs_a_while() {
        let mut fixture = fixture();
        let result = walk(&mut fixture, 1_500, None);
        assert_eq!(result["state"], "finished", "{result}");
        assert!(result.get("taken_over").is_none(), "{result}");
        assert_eq!(fixture.agent.lock().unwrap().locks(), [true, false]);
        let banners = banners(&fixture.game);
        assert!(banners[0].contains(BANNER), "{banners:?}");
        assert_eq!(*banners.last().unwrap(), action_bar("§r"));
        let status = call(&mut fixture.session, "game_status", json!({}));
        assert_eq!(status["input_lock"]["locked"], false, "{status}");
    }

    #[test]
    fn a_short_call_locks_without_banner_commands() {
        let mut fixture = fixture();
        call(
            &mut fixture.session,
            "input_send",
            json!({"press": ["key.jump"]}),
        );
        assert_eq!(fixture.agent.lock().unwrap().locks(), [true, false]);
        assert!(banners(&fixture.game).is_empty());
    }

    #[test]
    fn f9_stops_the_sequence_and_the_lock_waits_for_the_next_call() {
        let mut fixture = fixture();
        let started = Instant::now();
        let result = walk(&mut fixture, 5_000, Some(Duration::from_millis(300)));
        assert!(started.elapsed() < Duration::from_secs(3));
        assert_eq!(result["state"], "stopped", "{result}");
        assert_eq!(result["stopped"]["by"], "take_over", "{result}");
        assert_eq!(result["taken_over"], true);
        assert!(result["notes"].to_string().contains("F9"), "{result}");
        assert_eq!(fixture.agent.lock().unwrap().locks(), [true]);
        let status = call(&mut fixture.session, "game_status", json!({}));
        assert_eq!(status["input_lock"]["taken_over"], true, "{status}");
        call(
            &mut fixture.session,
            "input_send",
            json!({"press": ["key.jump"]}),
        );
        assert_eq!(fixture.agent.lock().unwrap().locks(), [true, true, false]);
    }

    #[test]
    fn f9_during_a_foreground_call_stops_its_remaining_input() {
        let mut fixture = fixture();
        let session = &mut fixture.session;
        session.lock.call_started();
        session.with_input(|_, _| Ok(())).unwrap();
        fixture.agent.lock().unwrap().take_over();
        std::thread::sleep(POLL_EVERY + Duration::from_millis(50));
        let refused = session.with_input(|_, _| Ok(())).unwrap_err();
        assert!(refused.to_string().contains("F9"), "{refused}");
        assert!(session.with_input(|_, _| Ok(())).is_err());
        session.lock.call_started();
        session.with_input(|_, _| Ok(())).unwrap();
        assert_eq!(fixture.agent.lock().unwrap().locks(), [true, true]);
    }

    #[test]
    fn closing_the_session_unlocks() {
        let mut fixture = fixture();
        fixture.session.lock_input();
        assert!(fixture.agent.lock().unwrap().locked);
        fixture.session.close();
        assert!(!fixture.agent.lock().unwrap().locked);
    }

    fn locked(agent: &mut FakeAgent) -> (InputLock, Instant) {
        let mut lock = InputLock::new(true);
        let now = Instant::now();
        lock.engage(agent, None, now).unwrap();
        (lock, now)
    }

    #[test]
    fn a_lock_ends_with_its_call_and_says_why_no_banner_shows() {
        let mut agent = FakeAgent::new();
        let (mut lock, now) = locked(&mut agent);
        assert!(agent.locked);
        lock.engage(&mut agent, None, now).unwrap();
        assert_eq!(agent.locks(), [true]);
        assert_eq!(lock.report()["note"], NO_BANNER);
        assert!(!lock.release(Some(&mut agent), None));
        assert!(!agent.locked);
        assert_eq!(agent.locks(), [true, false]);
        assert_eq!(lock.report()["locked"], false);
    }

    #[test]
    fn the_setting_turns_the_lock_off() {
        let mut agent = FakeAgent::new();
        let mut lock = InputLock::new(false);
        lock.engage(&mut agent, None, Instant::now()).unwrap();
        assert!(!lock.release(Some(&mut agent), None));
        assert!(agent.requests.is_empty());
        assert!(lock.report()["note"].as_str().unwrap().contains(SETTING));
    }

    #[test]
    fn a_take_over_ends_the_lock_until_the_next_call() {
        let mut agent = FakeAgent::new();
        let (mut lock, now) = locked(&mut agent);
        assert!(!lock.check(&mut agent, None, now));
        agent.take_over();
        assert!(lock.check(&mut agent, None, now + POLL_EVERY));
        assert_eq!(lock.report()["taken_over"], true);
        lock.engage(&mut agent, None, now).unwrap();
        assert!(!lock.release(Some(&mut agent), None));
        assert_eq!(agent.locks(), [true]);
        lock.call_started();
        lock.engage(&mut agent, None, now).unwrap();
        assert!(agent.locked);
        assert_eq!(lock.report()["taken_over"], false);
    }

    #[test]
    fn a_take_over_seen_only_when_unlocking_is_reported() {
        let mut agent = FakeAgent::new();
        let (mut lock, _) = locked(&mut agent);
        agent.take_over();
        assert!(lock.release(Some(&mut agent), None));
        assert_eq!(lock.report()["taken_over"], true);
    }

    #[test]
    fn a_new_connection_is_locked_again() {
        let mut agent = FakeAgent::new();
        let (mut lock, now) = locked(&mut agent);
        agent.locked = false;
        assert!(!lock.check(&mut agent, None, now + POLL_EVERY));
        assert!(agent.locked);
    }

    #[test]
    fn without_a_connection_the_agent_has_unlocked_by_itself() {
        let mut agent = FakeAgent::new();
        let (mut lock, _) = locked(&mut agent);
        assert!(!lock.release(None, None));
        assert_eq!(lock.report()["locked"], false);
    }

    #[test]
    fn a_refused_lock_is_a_note_not_a_failure() {
        let mut agent = FakeAgent::new();
        agent.replies.push_back(protocol::Reply::Error {
            message: "unknown command".into(),
        });
        let mut lock = InputLock::new(true);
        lock.engage(&mut agent, None, Instant::now()).unwrap();
        let report = lock.report();
        assert_eq!(report["locked"], false);
        assert!(report["note"].as_str().unwrap().contains("unknown command"));
    }
}
