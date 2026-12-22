mod background;
mod condition;
mod fight;
mod gametest;
mod input;
mod native;
mod path;
mod refs;
mod spawn;
mod summary;
mod terrain;
#[cfg(test)]
mod tests;
mod view;
mod walk;
mod warm;

use std::{
    cell::RefCell,
    collections::HashMap,
    fmt,
    rc::Rc,
    thread,
    time::{Duration, Instant},
};

use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::{
    bridge::{Actor, INSTALL_HINT, quoted},
    error::{Error, Result, bail},
    events::{EventCursor, HubEvent, Source},
    gametest::{Face, Vec3},
    input::InputRequest,
    session::Session,
    world::{World, distance},
};

pub use background::{Background, RunLog, StatusArgs, StopArgs, run_queued};
use condition::{Check, Probe, Watch};
use gametest::GameTestDriver;
use input::InputDriver;
pub use native::{NativeRead, Vitals};
pub use warm::{warm_summary, warm_up};

const CONFIRM_TIMEOUT: Duration = Duration::from_secs(2);
const TICK: Duration = Duration::from_millis(50);
const DEFAULT_BREAK_MS: u64 = 10_000;
const MAX_WAIT_MS: u64 = 300_000;
const DEFAULT_SEQUENCE_MS: u64 = 60_000;
const MAX_STEPS: usize = 64;
const MAX_RUNS: u32 = 1000;
const MAX_DROP: u32 = 64;
const TICK_POLL: Duration = Duration::from_millis(10);
const SEND_AHEAD: u64 = 20;
const AIM_LEAD: u64 = 8;
const TURN_LEAD: u64 = 3;
const SERVICE_SLACK: u64 = 4;
const DEFAULT_APPROACH_MS: u64 = 5_000;

pub const ACTIONS: [&str; 13] = [
    "item_use",
    "item_use_on",
    "attack",
    "entity_interact",
    "block_break",
    "block_place",
    "item_drop",
    "movement_set",
    "fight",
    "look",
    "hotbar_select",
    "spawn",
    "stop",
];

pub trait Game {
    fn world(&mut self) -> Result<World>;
    fn cursor(&mut self) -> Result<EventCursor>;
    fn wait_event(
        &mut self,
        after: &EventCursor,
        timeout: Duration,
        matches: &dyn Fn(&HubEvent) -> bool,
    ) -> Result<(Option<HubEvent>, Vec<String>)>;
    fn input(&mut self, request: InputRequest) -> Result<()>;
    fn pause(&mut self, duration: Duration) {
        thread::sleep(duration);
    }
    fn abandoned(&mut self) -> bool {
        false
    }
    fn record_start(&mut self, _args: Value) -> Result<Value> {
        bail!("This game cannot record.")
    }
    fn record_stop(&mut self) -> Result<Value> {
        bail!("This game cannot record.")
    }
    fn mark(&mut self, _title: &str) {}
    fn world_key(&mut self) -> Option<String> {
        None
    }
    fn warm_key(&mut self) -> Option<String> {
        None
    }
    fn set_warm_key(&mut self, _key: Option<String>) {}
    fn native_entity(&mut self, _id: &str) -> NativeRead {
        NativeRead::Unavailable("this game has no unstable layer".to_owned())
    }
    fn push_native(&mut self, _name: &str, _tick: u64, _body: Value) {}
    fn attachable(&mut self) -> Result<Option<Value>> {
        Ok(None)
    }
    fn native_player(&mut self) -> Result<protocol::unstable::NativePlayer> {
        bail!("this game has no unstable layer")
    }
    fn native_list(&mut self, radius: f64, entity_type: Option<&str>) -> Result<Vec<Value>>;
}

impl Game for Session {
    fn world(&mut self) -> Result<World> {
        self.ensure_world()
    }

    fn cursor(&mut self) -> Result<EventCursor> {
        self.event_cursor()
    }

    fn wait_event(
        &mut self,
        after: &EventCursor,
        timeout: Duration,
        matches: &dyn Fn(&HubEvent) -> bool,
    ) -> Result<(Option<HubEvent>, Vec<String>)> {
        let waited = Session::wait_event(self, after, timeout, matches)?;
        Ok((waited.event, waited.notes))
    }

    fn input(&mut self, request: InputRequest) -> Result<()> {
        Session::input(self, request).map(drop)
    }

    fn abandoned(&mut self) -> bool {
        self.client_gone()
    }

    fn record_start(&mut self, args: Value) -> Result<Value> {
        let args = serde_json::from_value(args)
            .map_err(|error| Error::msg(format!("Invalid record: {error}")))?;
        Session::record_start(self, args)
    }

    fn record_stop(&mut self) -> Result<Value> {
        Session::record_stop(self)
    }

    fn mark(&mut self, title: &str) {
        Session::mark(self, title);
    }

    fn world_key(&mut self) -> Option<String> {
        self.world_load_key()
    }

    fn warm_key(&mut self) -> Option<String> {
        self.last_warm_key()
    }

    fn set_warm_key(&mut self, key: Option<String>) {
        self.remember_warm_key(key);
    }

    fn native_entity(&mut self, id: &str) -> NativeRead {
        self.native_vitals(id)
    }

    fn push_native(&mut self, name: &str, tick: u64, body: Value) {
        self.push_native_event(name, tick, body);
    }

    fn attachable(&mut self) -> Result<Option<Value>> {
        self.held_attachable()
    }

    fn native_player(&mut self) -> Result<protocol::unstable::NativePlayer> {
        Session::native_player(self, &crate::bridge::Actor::Me)
    }

    fn native_list(&mut self, radius: f64, entity_type: Option<&str>) -> Result<Vec<Value>> {
        let mut notes = Vec::new();
        if !self.native_world(&mut notes) {
            bail!("{}", notes.join("; "));
        }
        let filter = crate::session::world_state::EntityFilter {
            player: None,
            radius,
            entity_type,
        };
        Ok(self.native_entities(&filter)?.0)
    }
}

pub trait Pending {
    fn poll(&mut self, game: &mut dyn Game) -> Result<Option<Outcome>>;
    fn holds(&self) -> Controls {
        Controls::NONE
    }
}

impl<F> Pending for F
where
    F: FnMut(&mut dyn Game) -> Result<Option<Outcome>>,
{
    fn poll(&mut self, game: &mut dyn Game) -> Result<Option<Outcome>> {
        self(game)
    }
}

impl fmt::Debug for dyn Pending {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("Pending")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Controls(u8);

impl Controls {
    pub const NONE: Self = Self(0);
    pub const VIEW: Self = Self(1);
    pub const USE: Self = Self(2);
    pub const ATTACK: Self = Self(4);
    pub const MOVE: Self = Self(8);

    pub fn overlaps(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}

impl std::ops::BitOr for Controls {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

#[derive(Clone, Default)]
pub struct Presses {
    inputs: Rc<RefCell<Vec<(&'static str, u64)>>>,
    item: Rc<RefCell<Option<String>>>,
}

impl Presses {
    fn record(&self, control: &'static str, tick: u64) {
        self.inputs.borrow_mut().push((control, tick));
    }

    fn next_after(&self, control: &str, tick: u64) -> Option<u64> {
        self.inputs
            .borrow()
            .iter()
            .filter(|(pressed, at)| *pressed == control && *at > tick)
            .map(|(_, at)| *at)
            .min()
    }

    fn used(&self, item: &str) {
        *self.item.borrow_mut() = Some(item.to_owned());
    }

    fn last_item(&self) -> Option<String> {
        self.item.borrow().clone()
    }
}

#[derive(Debug)]
pub struct Outcome {
    pub actor: String,
    pub driver: &'static str,
    pub confirmed: bool,
    pub source: &'static str,
    pub evidence: Value,
    pub tick: Option<u64>,
    pub notes: Vec<String>,
    pub reason: Option<(&'static str, String)>,
    pub pending: Option<Box<dyn Pending>>,
}

fn actor_name(actor: &Actor) -> String {
    match actor {
        Actor::Me => "self".to_owned(),
        Actor::Named(name) => name.clone(),
    }
}

impl Outcome {
    fn new(actor: &Actor, driver: &'static str) -> Self {
        Self {
            actor: actor_name(actor),
            driver,
            confirmed: false,
            source: driver,
            evidence: json!({}),
            tick: None,
            notes: Vec::new(),
            reason: None,
            pending: None,
        }
    }

    fn confirm_with(&mut self, found: Confirmation) {
        self.notes.extend(found.notes);
        let Some(first) = found.events.first() else {
            self.confirmed = false;
            return;
        };
        self.confirmed = true;
        self.source = "event";
        self.tick = first.tick;
        self.evidence["event"] = first.to_json();
        if found.events.len() > 1 {
            self.evidence["events"] = found.events.iter().map(HubEvent::to_json).collect();
        }
    }

    pub fn to_json(&self) -> Value {
        let mut value = json!({
            "actor": self.actor,
            "driver": self.driver,
            "confirmed": self.confirmed,
            "source": self.source,
            "evidence": self.evidence,
            "notes": self.notes,
        });
        if let Some(tick) = self.tick {
            value["tick"] = tick.into();
        }
        if let Some((class, detail)) = self.reason.as_ref().filter(|_| !self.confirmed) {
            value["reason"] = json!({ "class": class, "detail": detail });
        }
        value
    }
}

pub struct Expect<'a> {
    pub bridge: &'a [&'a str],
    pub ws: &'a [&'a str],
    pub player: Option<&'a str>,
    pub matches: &'a dyn Fn(&HubEvent) -> bool,
}

pub struct Confirmation {
    pub events: Vec<HubEvent>,
    pub notes: Vec<String>,
}

fn first(found: &[HubEvent]) -> bool {
    !found.is_empty()
}

fn actor_field(event: &str) -> Option<&'static str> {
    match event {
        "entity_hit_entity" | "entity_hit_block" => Some("attacker"),
        "entity_spawn" | "entity_remove" => None,
        _ => Some("player"),
    }
}

fn listen(world: &World, bridge: bool, ws: &[&str]) {
    if !bridge && !ws.is_empty() {
        let names: Vec<String> = ws.iter().map(|name| (*name).to_owned()).collect();
        world.socket().subscribe(&names);
    }
}

fn confirm_after(
    game: &mut dyn Game,
    bridge: bool,
    after: &EventCursor,
    timeout: Duration,
    waited: Duration,
    expect: &Expect,
    enough: &dyn Fn(&[HubEvent]) -> bool,
) -> Result<Confirmation> {
    let (source, names) = if bridge {
        (Source::Bridge, expect.bridge)
    } else {
        (Source::Ws, expect.ws)
    };
    if names.is_empty() {
        let note = if bridge {
            "No Bridge event reports this action, so it is unconfirmed."
        } else {
            "No WebSocket event reports this action, so it is unconfirmed. Add the Bridge pack to \
             confirm it with script events."
        };
        return Ok(Confirmation {
            events: Vec::new(),
            notes: vec![note.to_owned()],
        });
    }
    let others = RefCell::new(Vec::new());
    let test = |event: &HubEvent| {
        if event.source != source
            || !names.contains(&event.name.as_str())
            || !(expect.matches)(event)
        {
            return false;
        }
        if let (Source::Bridge, Some(player), Some(field)) =
            (source, expect.player, actor_field(&event.name))
        {
            let by = event.body[field]["name"]
                .as_str()
                .unwrap_or("an unnamed entity");
            if by != player {
                others.borrow_mut().push(format!("{} by {by}", event.name));
                return false;
            }
        }
        true
    };
    let deadline = Instant::now() + timeout;
    let mut cursor = after.clone();
    let mut events = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let (event, skipped) = game.wait_event(&cursor, remaining, &test)?;
        for note in skipped {
            if !notes.contains(&note) {
                notes.push(note);
            }
        }
        let Some(event) = event else { break };
        cursor = event.cursor.clone();
        events.push(event);
        if enough(&events) {
            break;
        }
    }
    if events.is_empty() {
        let by = expect
            .player
            .map(|player| format!(" from {player}"))
            .unwrap_or_default();
        notes.push(format!(
            "No {} event{by} arrived within {} ms.",
            names.join(" or "),
            waited.as_millis()
        ));
        let others = others.into_inner();
        if !others.is_empty() {
            notes.push(format!(
                "Events from others did not count: {}.",
                others.join(", ")
            ));
        }
    }
    Ok(Confirmation { events, notes })
}

fn point_of(value: &Value) -> Option<[f64; 3]> {
    Some([
        value["x"].as_f64()?,
        value["y"].as_f64()?,
        value["z"].as_f64()?,
    ])
}

fn block_of(value: &Value) -> Option<[i64; 3]> {
    point_of(value).map(|point| point.map(|axis| axis.floor() as i64))
}

fn block(at: Vec3) -> [i64; 3] {
    [at.x, at.y, at.z].map(|axis| axis.floor() as i64)
}

fn vec3([x, y, z]: [f64; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn block_vec3(at: [i64; 3]) -> Vec3 {
    vec3(at.map(|axis| axis as f64))
}

fn normal(face: Face) -> [i64; 3] {
    match face {
        Face::Down => [0, -1, 0],
        Face::Up => [0, 1, 0],
        Face::North => [0, 0, -1],
        Face::South => [0, 0, 1],
        Face::East => [1, 0, 0],
        Face::West => [-1, 0, 0],
    }
}

fn beside(at: [i64; 3], face: Face) -> [i64; 3] {
    let step = normal(face);
    [at[0] + step[0], at[1] + step[1], at[2] + step[2]]
}

fn face_point(at: [i64; 3], face: Option<Face>) -> [f64; 3] {
    let step = face.map_or([0, 0, 0], normal);
    [0, 1, 2].map(|axis| at[axis] as f64 + 0.5 + 0.5 * step[axis] as f64)
}

fn face_named(name: &str) -> Option<Face> {
    serde_json::from_value(name.to_ascii_lowercase().into()).ok()
}

fn horizontal(a: [f64; 3], b: [f64; 3]) -> f64 {
    distance([a[0], 0.0, a[2]], [b[0], 0.0, b[2]])
}

fn rounded(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn entity_point(world: &World, bridge: bool, id: &str) -> Result<[f64; 3]> {
    if bridge {
        let entity = world.bridge_command(&format!("re_mcp:entity {}", quoted(id)?))?;
        let feet = point_of(&entity["location"])
            .ok_or_else(|| Error::msg(format!("Entity {id} has no location.")))?;
        let eye = point_of(&entity["eye"]).unwrap_or(feet);
        return Ok([0, 1, 2].map(|axis| (feet[axis] + eye[axis]) / 2.0));
    }
    world
        .targets("@e")?
        .into_iter()
        .find(|target| target.unique_id == id)
        .map(|target| target.position)
        .ok_or_else(|| Error::msg(format!("No entity with id {id} matched querytarget @e.")))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Aim {
    Position([f64; 3]),
    Entity(String),
    Block([i64; 3], Option<Face>),
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UseMode {
    #[default]
    Instant,
    Hold,
    Release,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Hand {
    #[default]
    Mainhand,
    Offhand,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Whole {
    Stack,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum Quantity {
    Count(u32),
    Whole(Whole),
}

impl Default for Quantity {
    fn default() -> Self {
        Self::Count(1)
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Destination {
    Position(Vec3),
    Entity(String),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemUse {
    #[serde(default)]
    actor: Actor,
    #[serde(default)]
    mode: UseMode,
    ms: Option<u64>,
    ticks: Option<u64>,
    #[serde(default)]
    hand: Hand,
}

impl ItemUse {
    fn hold_ms(&self) -> Result<Option<u64>> {
        let held = match (self.ms, self.ticks) {
            (Some(_), Some(_)) => bail!("Give ms or ticks, not both."),
            (Some(ms), None) => Some(ms),
            (None, Some(ticks)) => Some(ticks.saturating_mul(TICK.as_millis() as u64)),
            (None, None) => None,
        };
        if held.is_some() && self.mode != UseMode::Hold {
            bail!("ms and ticks only apply to mode hold.");
        }
        if held.is_some_and(|ms| ms > MAX_WAIT_MS) {
            bail!("A hold lasts at most {MAX_WAIT_MS} ms.");
        }
        Ok(held)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemUseOn {
    #[serde(default)]
    actor: Actor,
    location: Vec3,
    face: Option<Face>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntityTarget {
    #[serde(default)]
    actor: Actor,
    entity_id: Option<String>,
    #[serde(default)]
    approach: bool,
    approach_ms: Option<u64>,
}

impl EntityTarget {
    fn approach(&self) -> Result<Option<Duration>> {
        if !self.approach {
            if self.approach_ms.is_some() {
                bail!("approach_ms only applies with approach: true.");
            }
            return Ok(None);
        }
        if self.entity_id.is_none() {
            bail!("approach needs entity_id: the entity to walk toward.");
        }
        let ms = self.approach_ms.unwrap_or(DEFAULT_APPROACH_MS);
        if ms > MAX_WAIT_MS {
            bail!("approach_ms is at most {MAX_WAIT_MS}.");
        }
        Ok(Some(Duration::from_millis(ms)))
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlockBreak {
    #[serde(default)]
    actor: Actor,
    location: Option<Vec3>,
    timeout_ms: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlockPlace {
    #[serde(default)]
    actor: Actor,
    location: Vec3,
    face: Face,
    slot: Option<u8>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemDrop {
    #[serde(default)]
    actor: Actor,
    #[serde(default)]
    quantity: Quantity,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Movement {
    #[serde(default)]
    actor: Actor,
    to: Option<Destination>,
    sprint: Option<bool>,
    jump: Option<bool>,
    arrival_radius: Option<f64>,
    timeout_ms: Option<u64>,
    forward: Option<f64>,
    strafe: Option<f64>,
    sneak: Option<bool>,
    duration_ms: Option<u64>,
    avoid_water: Option<bool>,
}

impl Movement {
    fn check(&self) -> Result<()> {
        let manual = self.forward.is_some()
            || self.strafe.is_some()
            || self.sneak.is_some()
            || self.duration_ms.is_some();
        if self.to.is_some() && manual {
            bail!("Give to, or the manual fields (forward, strafe, sneak, duration_ms), not both.");
        }
        if self.to.is_none()
            && (self.arrival_radius.is_some()
                || self.timeout_ms.is_some()
                || self.avoid_water.is_some())
        {
            bail!("arrival_radius, timeout_ms and avoid_water only apply with to.");
        }
        if self.to.is_none() && !manual && self.sprint.is_none() && self.jump.is_none() {
            bail!(
                "movement_set needs to, or at least one of forward, strafe, jump, sneak and sprint."
            );
        }
        if self.arrival_radius.is_some_and(|radius| radius <= 0.0) {
            bail!("arrival_radius must be above 0.");
        }
        if self.timeout_ms.unwrap_or(0) > MAX_WAIT_MS || self.duration_ms.unwrap_or(0) > MAX_WAIT_MS
        {
            bail!("timeout_ms and duration_ms are at most {MAX_WAIT_MS}.");
        }
        Ok(())
    }

    fn moves(&self) -> bool {
        self.forward.is_some_and(|value| value != 0.0)
            || self.strafe.is_some_and(|value| value != 0.0)
            || self.jump == Some(true)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Look {
    #[serde(default)]
    actor: Actor,
    position: Option<Vec3>,
    entity_id: Option<String>,
    block: Option<Vec3>,
    face: Option<Face>,
}

impl Look {
    fn aim(&self) -> Result<Aim> {
        match (&self.position, &self.entity_id, &self.block) {
            (Some(position), None, None) => Ok(Aim::Position([position.x, position.y, position.z])),
            (None, Some(id), None) => Ok(Aim::Entity(id.clone())),
            (None, None, Some(at)) => Ok(Aim::Block(block(*at), self.face)),
            _ => bail!("look needs exactly one of position, entity_id and block."),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActorOnly {
    #[serde(default)]
    actor: Actor,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HotbarSelect {
    #[serde(default)]
    actor: Actor,
    slot: u8,
}

#[derive(Debug)]
pub enum Request {
    ItemUse(ItemUse),
    ItemUseOn(ItemUseOn),
    Attack(EntityTarget),
    Interact(EntityTarget),
    BlockBreak(BlockBreak),
    BlockPlace(BlockPlace),
    ItemDrop(ItemDrop),
    Movement(Movement),
    Fight(fight::Fight),
    Look(Look),
    Hotbar(HotbarSelect),
    Spawn(spawn::Spawn),
    Stop(ActorOnly),
}

fn parsed<T: DeserializeOwned>(action: &str, args: Value) -> Result<T> {
    serde_json::from_value(args)
        .map_err(|error| Error::msg(format!("Invalid arguments for {action}: {error}")))
}

impl Request {
    pub fn parse(action: &str, args: Value) -> Result<Self> {
        let args = if args.is_null() { json!({}) } else { args };
        Ok(match action {
            "item_use" => Self::ItemUse(parsed(action, args)?),
            "item_use_on" => Self::ItemUseOn(parsed(action, args)?),
            "attack" => Self::Attack(parsed(action, args)?),
            "entity_interact" => Self::Interact(parsed(action, args)?),
            "block_break" => Self::BlockBreak(parsed(action, args)?),
            "block_place" => Self::BlockPlace(parsed(action, args)?),
            "item_drop" => Self::ItemDrop(parsed(action, args)?),
            "movement_set" => Self::Movement(parsed(action, args)?),
            "fight" => Self::Fight(parsed(action, args)?),
            "look" => Self::Look(parsed(action, args)?),
            "hotbar_select" => Self::Hotbar(parsed(action, args)?),
            "spawn" => Self::Spawn(parsed(action, args)?),
            "stop" => Self::Stop(parsed(action, args)?),
            other => bail!(
                "Unknown action {other:?}; use one of {}.",
                ACTIONS.join(", ")
            ),
        })
    }

    fn actor(&self) -> &Actor {
        match self {
            Self::ItemUse(args) => &args.actor,
            Self::ItemUseOn(args) => &args.actor,
            Self::Attack(args) | Self::Interact(args) => &args.actor,
            Self::BlockBreak(args) => &args.actor,
            Self::BlockPlace(args) => &args.actor,
            Self::ItemDrop(args) => &args.actor,
            Self::Movement(args) => &args.actor,
            Self::Fight(args) => &args.actor,
            Self::Look(args) => &args.actor,
            Self::Hotbar(args) => &args.actor,
            Self::Spawn(args) => &args.actor,
            Self::Stop(args) => &args.actor,
        }
    }

    fn target(&self) -> Option<&str> {
        match self {
            Self::Attack(args) | Self::Interact(args) => args.entity_id.as_deref(),
            Self::Look(args) => args.entity_id.as_deref(),
            Self::Movement(Movement {
                to: Some(Destination::Entity(id)),
                ..
            }) => Some(id),
            Self::Fight(args) => args.target.as_deref().filter(|target| {
                matches!(fight::Wanted::parse(Some(target)), Ok(fight::Wanted::Id(_)))
            }),
            _ => None,
        }
    }

    fn controls(&self) -> Controls {
        let walks = |args: &EntityTarget| {
            if args.approach {
                Controls::MOVE
            } else {
                Controls::NONE
            }
        };
        match self {
            Self::Look(_) => Controls::VIEW,
            Self::Attack(args) => Controls::VIEW | Controls::ATTACK | walks(args),
            Self::Interact(args) => Controls::VIEW | Controls::USE | walks(args),
            Self::ItemUse(args) if args.mode == UseMode::Release => Controls::USE,
            Self::ItemUse(_) | Self::ItemUseOn(_) | Self::BlockPlace(_) => {
                Controls::VIEW | Controls::USE
            }
            Self::BlockBreak(_) => Controls::VIEW | Controls::ATTACK,
            Self::Movement(args) if args.to.is_some() => Controls::VIEW | Controls::MOVE,
            Self::Movement(_) => Controls::MOVE,
            Self::Fight(_) => Controls::VIEW | Controls::MOVE | Controls::ATTACK,
            Self::Hotbar(_) => Controls::USE,
            Self::ItemDrop(_) | Self::Spawn(_) | Self::Stop(_) => Controls::NONE,
        }
    }

    fn lead(&self) -> u64 {
        if self.aims() {
            AIM_LEAD
        } else if matches!(self, Self::Look(_)) {
            TURN_LEAD
        } else {
            0
        }
    }

    fn aims(&self) -> bool {
        match self {
            Self::Attack(args) | Self::Interact(args) => args.entity_id.is_some(),
            Self::ItemUseOn(_) | Self::BlockPlace(_) => true,
            Self::BlockBreak(args) => args.location.is_some(),
            _ => false,
        }
    }
}

pub trait Driver {
    fn look(&self, game: &mut dyn Game, aim: &Aim) -> Result<Outcome>;
    fn move_to(&self, game: &mut dyn Game, movement: &Movement) -> Result<Outcome>;
    fn select_slot(&self, game: &mut dyn Game, slot: u8) -> Result<Outcome>;
    fn use_item(
        &self,
        game: &mut dyn Game,
        mode: UseMode,
        hold_ms: Option<u64>,
        hand: Hand,
    ) -> Result<Outcome>;
    fn use_on(&self, game: &mut dyn Game, at: [i64; 3], face: Option<Face>) -> Result<Outcome>;
    fn attack(
        &self,
        game: &mut dyn Game,
        entity: Option<&str>,
        approach: Option<Duration>,
    ) -> Result<Outcome>;
    fn interact(
        &self,
        game: &mut dyn Game,
        entity: Option<&str>,
        approach: Option<Duration>,
    ) -> Result<Outcome>;
    fn break_block(
        &self,
        game: &mut dyn Game,
        at: Option<[i64; 3]>,
        timeout: Duration,
    ) -> Result<Outcome>;
    fn place(
        &self,
        game: &mut dyn Game,
        at: [i64; 3],
        face: Face,
        slot: Option<u8>,
    ) -> Result<Outcome>;
    fn drop_item(&self, game: &mut dyn Game, quantity: Quantity) -> Result<Outcome>;
    fn stop(&self, game: &mut dyn Game) -> Result<Outcome>;
    fn fight(&self, game: &mut dyn Game, args: &fight::Fight) -> Result<Outcome>;
}

#[derive(Clone, Default)]
struct Start {
    defer: bool,
    at: Option<(u64, Duration)>,
    tick: Option<u64>,
    presses: Presses,
    cursor: Option<EventCursor>,
}

fn driver(actor: &Actor, confirm: Duration, start: Start) -> Box<dyn Driver> {
    match actor {
        Actor::Me => Box::new(InputDriver {
            confirm,
            defer: start.defer,
            tick: start.tick,
            presses: start.presses,
            cursor: start.cursor,
        }),
        Actor::Named(name) => Box::new(GameTestDriver {
            name: name.clone(),
            confirm,
            defer: start.defer,
            at: start.at,
        }),
    }
}

pub fn perform(game: &mut dyn Game, request: &Request, confirm: Duration) -> Result<Outcome> {
    perform_with(game, request, confirm, Start::default())
}

fn perform_with(
    game: &mut dyn Game,
    request: &Request,
    confirm: Duration,
    start: Start,
) -> Result<Outcome> {
    let driver = driver(request.actor(), confirm, start);
    match request {
        Request::ItemUse(args) => driver.use_item(game, args.mode, args.hold_ms()?, args.hand),
        Request::ItemUseOn(args) => driver.use_on(game, block(args.location), args.face),
        Request::Attack(args) => driver.attack(game, args.entity_id.as_deref(), args.approach()?),
        Request::Interact(args) => {
            driver.interact(game, args.entity_id.as_deref(), args.approach()?)
        }
        Request::BlockBreak(args) => {
            let timeout = args.timeout_ms.unwrap_or(DEFAULT_BREAK_MS);
            if timeout > MAX_WAIT_MS {
                bail!("timeout_ms is at most {MAX_WAIT_MS}.");
            }
            driver.break_block(
                game,
                args.location.map(block),
                Duration::from_millis(timeout),
            )
        }
        Request::BlockPlace(args) => {
            if args.slot.is_some_and(|slot| slot > 8) {
                bail!("slot must be 0 to 8.");
            }
            driver.place(game, block(args.location), args.face, args.slot)
        }
        Request::ItemDrop(args) => {
            if let Quantity::Count(count) = args.quantity
                && !(1..=MAX_DROP).contains(&count)
            {
                bail!("quantity must be 1 to {MAX_DROP}, or \"stack\".");
            }
            driver.drop_item(game, args.quantity)
        }
        Request::Movement(args) => {
            args.check()?;
            driver.move_to(game, args)
        }
        Request::Fight(args) => driver.fight(game, args),
        Request::Look(args) => driver.look(game, &args.aim()?),
        Request::Hotbar(args) => driver.select_slot(game, args.slot),
        Request::Spawn(args) => spawn::spawn(game, args, confirm),
        Request::Stop(_) => driver.stop(game),
    }
}

pub fn run(game: &mut dyn Game, action: &str, args: Value) -> Result<Value> {
    Ok(perform(game, &Request::parse(action, args)?, CONFIRM_TIMEOUT)?.to_json())
}

pub fn look_simulated(
    game: &mut dyn Game,
    name: &str,
    yaw: f64,
    pitch: f64,
) -> Result<Option<Outcome>> {
    gametest::look_toward(game, name, CONFIRM_TIMEOUT, yaw, pitch)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    action: String,
    #[serde(default)]
    args: Value,
    at_tick: Option<u64>,
    after_ms: Option<u64>,
    wait_for: Option<Check>,
    wait_ms: Option<u64>,
    #[serde(rename = "if")]
    only_if: Option<Check>,
    repeat: Option<Repeat>,
    expect: Option<StepExpect>,
    #[serde(rename = "as")]
    label: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepExpect {
    confirmed: Option<bool>,
    holds: Option<Check>,
}

impl StepExpect {
    fn validate(&self) -> Result<()> {
        match (self.confirmed, &self.holds) {
            (None, None) => bail!("expect needs confirmed, holds or both."),
            (Some(false), _) => bail!("expect confirmed can only be true."),
            (_, Some(check)) => check.validate(),
            _ => Ok(()),
        }
    }

    fn check(
        &self,
        outcome: &Outcome,
        since: &EventCursor,
        game: &mut dyn Game,
        probe: &Probe,
    ) -> Value {
        let mut met = true;
        let mut report = json!({});
        if self.confirmed.is_some() {
            met &= outcome.confirmed;
            report["confirmed"] = outcome.confirmed.into();
        }
        if let Some(check) = &self.holds {
            match Watch::new(check.clone(), since.clone()).holds(game, probe) {
                Ok(detail) => {
                    met &= detail.is_some();
                    report["holds"] = detail.unwrap_or(Value::Null);
                }
                Err(error) => {
                    met = false;
                    report["error"] = format!("expect holds could not be checked: {error}").into();
                }
            }
        }
        report["met"] = met.into();
        report
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Repeat {
    times: Option<u32>,
    until: Option<Check>,
    every_ticks: Option<u64>,
    every_ms: Option<u64>,
}

impl Repeat {
    fn plan(self, by_tick: bool) -> Result<Runs> {
        if self.times.is_none() && self.until.is_none() {
            bail!("repeat needs times, until or both.");
        }
        if self
            .times
            .is_some_and(|times| !(1..=MAX_RUNS).contains(&times))
        {
            bail!("repeat times must be 1 to {MAX_RUNS}.");
        }
        let every = match (self.every_ticks, self.every_ms) {
            (Some(_), Some(_)) => bail!("Give repeat every_ticks or every_ms, not both."),
            (Some(every), None) | (None, Some(every)) => every,
            (None, None) if by_tick => 1,
            (None, None) => TICK.as_millis() as u64,
        };
        if every == 0 {
            bail!("repeat every_ticks and every_ms must be at least 1.");
        }
        if let Some(until) = &self.until {
            until.validate()?;
        }
        Ok(Runs {
            times: self.times.unwrap_or(MAX_RUNS),
            every,
            until: self.until,
        })
    }
}

struct Runs {
    times: u32,
    every: u64,
    until: Option<Check>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SequenceArgs {
    actor: Option<String>,
    steps: Vec<Step>,
    timeout_ms: Option<u64>,
    stop_when: Option<Check>,
    #[serde(default)]
    pub background: bool,
    #[serde(default)]
    fail_fast: bool,
    max_failures: Option<u32>,
    record: Option<Value>,
    blocking_limit_ms: Option<u64>,
    warm_up: Option<Value>,
    #[serde(default)]
    pub verbose: bool,
}

const DEFAULT_BLOCKING_LIMIT_MS: u64 = 25_000;

impl SequenceArgs {
    pub fn blocking_limit(&self) -> Option<Duration> {
        match self.blocking_limit_ms.unwrap_or(DEFAULT_BLOCKING_LIMIT_MS) {
            0 => None,
            ms => Some(Duration::from_millis(ms)),
        }
    }

    fn recording(&self) -> Result<Option<Value>> {
        Ok(match &self.record {
            None | Some(Value::Bool(false)) => None,
            Some(Value::Bool(true)) => Some(json!({})),
            Some(fields @ Value::Object(_)) => Some(fields.clone()),
            Some(other) => {
                bail!("record must be true, false or video_start's arguments, not {other}.")
            }
        })
    }
}

struct Planned {
    index: usize,
    action: String,
    at: u64,
    request: Request,
    args: Value,
    refs: bool,
    label: Option<String>,
    wait_for: Option<(Check, Duration)>,
    only_if: Option<Check>,
    repeat: Option<Runs>,
    expect: Option<StepExpect>,
    lead: u64,
}

impl Planned {
    fn checks(&self) -> impl Iterator<Item = &Check> {
        let wait_for = self.wait_for.as_ref().map(|(check, _)| check);
        let until = self.repeat.as_ref().and_then(|runs| runs.until.as_ref());
        let expect = self
            .expect
            .as_ref()
            .and_then(|expect| expect.holds.as_ref());
        wait_for
            .into_iter()
            .chain(&self.only_if)
            .chain(until)
            .chain(expect)
    }

    fn conditional(&self) -> bool {
        self.wait_for.is_some() || self.only_if.is_some() || self.repeat.is_some()
    }

    fn references(&self) -> Vec<String> {
        let mut found = Vec::new();
        refs::in_value(&self.args, &mut found);
        for check in self.checks() {
            refs::in_check(check, &mut found);
        }
        found
    }

    fn resolve(&mut self, ids: &HashMap<String, String>) -> Result<()> {
        if !self.refs {
            return Ok(());
        }
        let mut args = self.args.clone();
        refs::substitute(&mut args, ids)?;
        self.request = Request::parse(&self.action, args)?;
        let until = self.repeat.as_mut().and_then(|runs| runs.until.as_mut());
        let holds = self
            .expect
            .as_mut()
            .and_then(|expect| expect.holds.as_mut());
        let wait_for = self.wait_for.as_mut().map(|(check, _)| check);
        for check in wait_for
            .into_iter()
            .chain(self.only_if.as_mut())
            .chain(until)
            .chain(holds)
        {
            refs::substitute_check(check, ids)?;
        }
        Ok(())
    }
}

pub fn prepare_sequence(game: &mut dyn Game, args: SequenceArgs) -> Result<Prepared> {
    prepare(game, args, CONFIRM_TIMEOUT)
}

fn current_tick(world: &World) -> Result<u64> {
    world.bridge_command("re_mcp:ping")?["tick"]
        .as_u64()
        .ok_or_else(|| Error::msg("re_mcp:ping answered without a tick."))
}

#[derive(Clone, Copy)]
struct Slot {
    entry: usize,
    run: Option<usize>,
}

struct Started {
    slot: Slot,
    pending: Box<dyn Pending>,
    since: EventCursor,
}

struct Running {
    steps: Vec<Started>,
    turn: usize,
    entries: Vec<Value>,
    expects: Vec<Option<StepExpect>>,
    start: Option<u64>,
    failures: u32,
    failed_step: Value,
    log: Option<Rc<RefCell<RunLog>>>,
    published: Vec<bool>,
}

impl Running {
    fn new(start: Option<u64>, log: Option<Rc<RefCell<RunLog>>>) -> Self {
        Self {
            steps: Vec::new(),
            turn: 0,
            entries: Vec::new(),
            expects: Vec::new(),
            start,
            failures: 0,
            failed_step: Value::Null,
            log,
            published: Vec::new(),
        }
    }

    fn push(&mut self, entry: Value, expect: Option<StepExpect>) -> usize {
        self.entries.push(entry);
        self.expects.push(expect);
        self.published.push(false);
        self.entries.len() - 1
    }

    fn settle(&mut self, entry: Value) {
        let failed = entry.get("error").is_some();
        let index = self.push(entry, None);
        if failed {
            self.fail(index);
        }
        self.publish(index);
    }

    fn slot(&mut self, slot: Slot) -> &mut Value {
        let entry = &mut self.entries[slot.entry];
        match slot.run {
            Some(run) => &mut entry["runs"][run],
            None => entry,
        }
    }

    fn fail(&mut self, entry: usize) {
        self.failures += 1;
        self.failed_step = self.entries[entry]["index"].clone();
        if let Some(log) = &self.log {
            log.borrow_mut().failures = self.failures;
        }
    }

    fn publish(&mut self, entry: usize) {
        if std::mem::replace(&mut self.published[entry], true) {
            return;
        }
        if let Some(log) = &self.log {
            log.borrow_mut().results.push(self.entries[entry].clone());
        }
        self.sync();
    }

    fn publish_slot(&mut self, slot: Slot) {
        let Some(run) = slot.run else {
            return self.publish(slot.entry);
        };
        if let Some(log) = &self.log {
            let entry = &self.entries[slot.entry];
            let mut partial = json!({ "index": entry["index"], "action": entry["action"] });
            for clock in ["at_tick", "after_ms"] {
                if let Some(at) = entry.get(clock) {
                    partial[clock] = at.clone();
                }
            }
            partial["runs"] = json!([entry["runs"][run]]);
            log.borrow_mut().results.push(partial);
        }
        self.settle_repeat(slot.entry);
    }

    fn settle_repeat(&mut self, entry: usize) {
        if self.entries[entry].get("ended").is_some()
            && !self.steps.iter().any(|started| started.slot.entry == entry)
        {
            self.publish(entry);
        } else {
            self.sync();
        }
    }

    fn sync(&self) {
        let Some(log) = &self.log else {
            return;
        };
        log.borrow_mut().current = self.steps.last().map_or(Value::Null, |started| {
            let entry = &self.entries[started.slot.entry];
            let action = match started.slot.run {
                Some(run) => &entry["runs"][run],
                None => entry,
            };
            let mut current = json!({
                "index": entry["index"],
                "started_tick": action.get("started_tick").or(entry.get("started_tick")),
                "started_ms": action.get("started_ms").or(entry.get("started_ms")),
            });
            if let Some(run) = started.slot.run {
                current["run"] = run.into();
            }
            current
        });
    }

    fn holding(&self) -> Controls {
        self.steps.iter().fold(Controls::NONE, |held, started| {
            held | started.pending.holds()
        })
    }

    fn record(
        &mut self,
        slot: Slot,
        result: Result<Outcome>,
        since: &EventCursor,
        game: &mut dyn Game,
        probe: &Probe,
    ) {
        let expected = match (&result, &self.expects[slot.entry]) {
            (Ok(outcome), Some(expect)) => Some(expect.check(outcome, since, game, probe)),
            _ => None,
        };
        let start = self.start;
        let entry = self.slot(slot);
        let failed = match result {
            Ok(outcome) => {
                if let (Some(start), Some(acted)) = (start, outcome.evidence["acted_tick"].as_u64())
                {
                    entry["started_tick"] = acted.saturating_sub(start).into();
                }
                entry["outcome"] = outcome.to_json();
                let mut failed = !outcome.confirmed;
                if let Some(expected) = expected {
                    failed |= expected["met"] == false;
                    entry["expect"] = expected;
                }
                failed
            }
            Err(error) if gone(&error) => {
                entry["skipped"] =
                    "Its target died or went away before it acted, so it did not run.".into();
                entry["reason"] = json!({ "class": TARGET_DEAD, "detail": error.to_string() });
                false
            }
            Err(error) => {
                entry["error"] = error.to_string().into();
                true
            }
        };
        if failed {
            self.fail(slot.entry);
        }
        self.publish_slot(slot);
    }

    fn service(&mut self, game: &mut dyn Game, probe: &Probe) {
        if self.steps.is_empty() {
            return;
        }
        let index = self.turn % self.steps.len();
        let finished = match self.steps[index].pending.poll(game) {
            Ok(None) => None,
            Ok(Some(outcome)) => Some(Ok(outcome)),
            Err(error) => Some(Err(error)),
        };
        match finished {
            None => self.turn = index + 1,
            Some(result) => {
                let started = self.steps.remove(index);
                self.turn = index;
                self.record(started.slot, result, &started.since, game, probe);
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Clock {
    Tick { start: u64 },
    Wall { start: Instant, unit: Duration },
}

enum Due {
    Now(Option<u64>),
    Expired,
    Stopped,
}

enum Held {
    Yes(Value),
    Expired,
    Stopped,
}

const STOPPED_SKIP: &str = "stop_when held before this step started.";

const TARGET_DEAD: &str = "target_dead";

fn gone(error: &Error) -> bool {
    let text = error.to_string();
    text.contains("No loaded entity with id") || text.contains("No entity with id")
}

struct Run {
    world: World,
    bridge: bool,
    actor: Actor,
    clock: Clock,
    started: Instant,
    deadline: Instant,
    running: Running,
    stop_when: Option<Watch>,
    stopped: Option<Value>,
    checked: Option<Instant>,
    presses: Presses,
    cursor: Option<EventCursor>,
    idle_cost: Duration,
    cause: &'static str,
    limit: Option<(u32, &'static str)>,
    native: Option<native::Tracker>,
}

impl Run {
    fn probe(&self) -> Probe<'_> {
        Probe {
            world: &self.world,
            bridge: self.bridge,
            actor: &self.actor,
        }
    }

    fn observe(&mut self, game: &mut dyn Game) {
        if let Some(tracker) = self.native.as_mut() {
            tracker.poll(game, false);
        }
    }

    fn track(&mut self, game: &mut dyn Game, id: &str) {
        if let Some(tracker) = self.native.as_mut() {
            tracker.track(game, id);
        }
    }

    fn elapsed_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    fn restart(&mut self, ahead: u64, timeout: Duration) -> Result<()> {
        self.started = Instant::now();
        self.deadline = self.started + timeout;
        self.clock = match self.clock {
            Clock::Tick { .. } => {
                let start = current_tick(&self.world)? + ahead;
                self.running.start = Some(start);
                Clock::Tick { start }
            }
            Clock::Wall { unit, .. } => Clock::Wall {
                start: self.started,
                unit,
            },
        };
        Ok(())
    }

    fn service(&mut self, game: &mut dyn Game) {
        let probe = Probe {
            world: &self.world,
            bridge: self.bridge,
            actor: &self.actor,
        };
        self.running.service(game, &probe);
    }

    fn skip_note(&self) -> String {
        match self.cause {
            "stop_when" => STOPPED_SKIP.to_owned(),
            "disconnect" => "The MCP client disconnected before this step started.".to_owned(),
            "take_over" => "The player took over with F9 before this step started.".to_owned(),
            cause => format!("{cause} ended the sequence before this step started."),
        }
    }

    fn interrupt_note(&self) -> String {
        match self.cause {
            "disconnect" => {
                "The MCP client disconnected while this ran; its actor got the stop action."
                    .to_owned()
            }
            "take_over" => {
                "The player took over with F9 while this ran; its actor got the stop action."
                    .to_owned()
            }
            cause => {
                format!("{cause} ended the sequence while this ran; its actor got the stop action.")
            }
        }
    }

    fn over_limit(&mut self) -> bool {
        let Some((limit, by)) = self.limit else {
            return false;
        };
        if self.running.failures < limit {
            return false;
        }
        self.cause = by;
        self.stopped = Some(json!({
            "at_ms": self.elapsed_ms(),
            "by": by,
            "failures": self.running.failures,
            "step": self.running.failed_step,
        }));
        true
    }

    fn stopping(&mut self, game: &mut dyn Game, now: bool) -> bool {
        if self.stopped.is_some() {
            return true;
        }
        self.observe(game);
        let at_ms = self.elapsed_ms();
        let requested = match &self.running.log {
            _ if game.abandoned() => Some("disconnect"),
            Some(log) if log.borrow().taken_over => Some("take_over"),
            Some(log) if log.borrow().stop_requested => Some("sequence_stop"),
            _ => None,
        };
        if let Some(by) = requested {
            self.cause = by;
            self.stopped = Some(json!({ "at_ms": at_ms, "by": by }));
            return true;
        }
        if self.over_limit() {
            return true;
        }
        let Some(watch) = self.stop_when.as_mut() else {
            return false;
        };
        if !now && self.checked.is_some_and(|at| at.elapsed() < TICK) {
            return false;
        }
        self.checked = Some(Instant::now());
        let probe = Probe {
            world: &self.world,
            bridge: self.bridge,
            actor: &self.actor,
        };
        self.stopped = match watch.holds(game, &probe) {
            Ok(None) => None,
            Ok(Some(detail)) => Some(json!({ "at_ms": at_ms, "detail": detail })),
            Err(error) => Some(json!({
                "at_ms": at_ms,
                "error": format!("stop_when could not be checked: {error}"),
            })),
        };
        self.stopped.is_some()
    }

    fn idle(&mut self, game: &mut dyn Game) -> bool {
        let began = Instant::now();
        self.service(game);
        if self.cursor.is_some()
            && let Ok(cursor) = game.cursor()
        {
            self.cursor = Some(cursor);
        }
        let stop = self.stopping(game, false);
        self.idle_cost = began.elapsed().max(self.idle_cost * 3 / 4);
        stop
    }

    fn has_slack(&self, left: Duration) -> bool {
        left >= (TICK * SERVICE_SLACK as u32).max(self.idle_cost + TICK * 2)
    }

    fn wait_due(&mut self, game: &mut dyn Game, at: u64, lead: u64) -> Result<Due> {
        loop {
            match self.clock {
                Clock::Tick { start } => {
                    let now = current_tick(&self.world)?;
                    let target = (start + at).saturating_sub(lead);
                    if now >= target {
                        return Ok(Due::Now(Some(now)));
                    }
                    if Instant::now() >= self.deadline {
                        return Ok(Due::Expired);
                    }
                    let left = TICK * u32::try_from(target - now).unwrap_or(u32::MAX);
                    if self.has_slack(left) && self.idle(game) {
                        return Ok(Due::Stopped);
                    }
                }
                Clock::Wall { start, unit } => {
                    let due = start + unit.saturating_mul(u32::try_from(at).unwrap_or(u32::MAX));
                    if due > self.deadline {
                        return Ok(Due::Expired);
                    }
                    let left = due.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Ok(Due::Now(None));
                    }
                    if !self.has_slack(left) {
                        game.pause(left);
                        continue;
                    }
                    if self.idle(game) {
                        return Ok(Due::Stopped);
                    }
                }
            }
            game.pause(TICK_POLL);
        }
    }

    fn wait_check(
        &mut self,
        game: &mut dyn Game,
        watch: &mut Watch,
        until: Instant,
    ) -> Result<Held> {
        loop {
            self.observe(game);
            let polled = Instant::now();
            if let Some(detail) = watch.holds(game, &self.probe())? {
                return Ok(Held::Yes(detail));
            }
            if self.stopping(game, false) {
                return Ok(Held::Stopped);
            }
            if Instant::now() >= until {
                return Ok(Held::Expired);
            }
            self.service(game);
            game.pause(TICK.saturating_sub(polled.elapsed()));
        }
    }

    fn position(&self) -> Result<u64> {
        Ok(match self.clock {
            Clock::Tick { start } => current_tick(&self.world)?.saturating_sub(start),
            Clock::Wall { start, unit } => {
                (start.elapsed().as_nanos() / unit.as_nanos().max(1)) as u64
            }
        })
    }

    fn launch(
        &mut self,
        game: &mut dyn Game,
        request: &Request,
        confirm: Duration,
        start: Start,
        slot: Slot,
    ) {
        let counts_events = self.running.expects[slot.entry]
            .as_ref()
            .and_then(|expect| expect.holds.as_ref())
            .is_some_and(Check::reads_events);
        let since = match counts_events {
            true => game.cursor().unwrap_or_default(),
            false => EventCursor::default(),
        };
        match perform_with(game, request, confirm, start) {
            Ok(Outcome {
                pending: Some(pending),
                ..
            }) => {
                self.running.steps.push(Started {
                    slot,
                    pending,
                    since,
                });
                self.running.sync();
            }
            result => {
                let probe = Probe {
                    world: &self.world,
                    bridge: self.bridge,
                    actor: &self.actor,
                };
                self.running.record(slot, result, &since, game, &probe);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn start_action(
        &mut self,
        game: &mut dyn Game,
        request: &Request,
        confirm: Duration,
        mut start: Start,
        slot: Slot,
        at: u64,
        mut now: Option<u64>,
    ) -> Result<bool> {
        start.defer = true;
        start.presses = self.presses.clone();
        start.cursor = self.cursor.clone();
        if *request.actor() == Actor::Me {
            let needs = request.controls();
            let mut waited = false;
            while self.running.holding().overlaps(needs) {
                if self.idle(game) {
                    return Ok(true);
                }
                game.pause(TICK_POLL);
                waited = true;
            }
            if let Clock::Tick { start: zero } = self.clock {
                if waited {
                    now = Some(current_tick(&self.world)?);
                }
                start.tick = Some(match now {
                    Some(now) if !request.aims() => now,
                    _ => zero + at,
                });
            }
        }
        self.launch(game, request, confirm, start, slot);
        Ok(false)
    }

    #[allow(clippy::too_many_arguments)]
    fn repeat(
        &mut self,
        game: &mut dyn Game,
        request: &Request,
        runs: &Runs,
        entry: usize,
        since: EventCursor,
        confirm: Duration,
        first: u64,
        lead: u64,
        mut now: Option<u64>,
    ) -> Result<()> {
        let mut until = runs.until.clone().map(|check| Watch::new(check, since));
        let ticks = matches!(self.clock, Clock::Tick { .. });
        let mut count: u32 = 0;
        let ended = loop {
            if count >= runs.times {
                break "times";
            }
            let at = first + u64::from(count) * runs.every;
            if count > 0 {
                match self.wait_due(game, at, lead)? {
                    Due::Now(tick) => now = tick,
                    Due::Expired => break "timeout",
                    Due::Stopped => break self.cause,
                }
                if Instant::now() > self.deadline {
                    break "timeout";
                }
            }
            self.observe(game);
            if let Some(watch) = until.as_mut() {
                match watch.holds(game, &self.probe()) {
                    Ok(Some(detail)) => {
                        self.running.entries[entry]["until"] = detail;
                        break "until";
                    }
                    Ok(None) => {}
                    Err(error) => {
                        self.running.entries[entry]["error"] =
                            format!("repeat until could not be checked: {error}").into();
                        self.running.fail(entry);
                        break "error";
                    }
                }
            }
            if self.stopping(game, true) {
                break self.cause;
            }
            let mut run = json!({ "run": count });
            if ticks {
                run["at_tick"] = at.into();
            }
            if let (Some(now), Clock::Tick { start }, 0) = (now, self.clock, lead) {
                run["started_tick"] = now.saturating_sub(start).into();
            }
            run["started_ms"] = self.elapsed_ms().into();
            if let Some(list) = self.running.entries[entry]["runs"].as_array_mut() {
                list.push(run);
            }
            let slot = Slot {
                entry,
                run: Some(count as usize),
            };
            if self.start_action(game, request, confirm, Start::default(), slot, at, now)? {
                break self.cause;
            }
            count += 1;
            if self.running.entries[entry]["runs"][count as usize - 1]["reason"]["class"]
                == TARGET_DEAD
            {
                break TARGET_DEAD;
            }
        };
        self.running.entries[entry]["ended"] = ended.into();
        self.running.settle_repeat(entry);
        Ok(())
    }
}

#[cfg(test)]
fn sequence_with(game: &mut dyn Game, args: SequenceArgs, confirm: Duration) -> Result<Value> {
    let prepared = prepare(game, args, confirm)?;
    execute(game, prepared)
}

pub struct Prepared {
    run: Run,
    planned: Vec<Planned>,
    by_tick: bool,
    by_ms: bool,
    ticks: bool,
    reads_events: bool,
    previous: EventCursor,
    notes: Vec<String>,
    confirm: Duration,
    record: Option<Value>,
    ahead: u64,
    timeout: Duration,
    summary_from: EventCursor,
    warm: bool,
}

impl Prepared {
    pub fn actors(&self) -> Vec<Actor> {
        let mut actors: Vec<Actor> = Vec::new();
        for step in &self.planned {
            if !actors.contains(step.request.actor()) {
                actors.push(step.request.actor().clone());
            }
        }
        actors
    }

    pub fn clock(&self) -> &'static str {
        if self.ticks { "tick" } else { "wall" }
    }

    pub fn plan(&self) -> Vec<Value> {
        let mut plan: Vec<(usize, Value)> = self
            .planned
            .iter()
            .map(|step| {
                let mut entry = json!({ "index": step.index, "action": step.action });
                if self.by_tick {
                    entry["at_tick"] = step.at.into();
                } else if self.by_ms {
                    entry["after_ms"] = step.at.into();
                }
                (step.index, entry)
            })
            .collect();
        plan.sort_by_key(|(index, _)| *index);
        plan.into_iter().map(|(_, entry)| entry).collect()
    }

    pub fn attach(&mut self, log: Rc<RefCell<RunLog>>) {
        self.run.running.log = Some(log);
    }
}

fn prepare(game: &mut dyn Game, args: SequenceArgs, confirm: Duration) -> Result<Prepared> {
    if args.steps.is_empty() {
        bail!("action_sequence needs at least one step.");
    }
    if args.steps.len() > MAX_STEPS {
        bail!("action_sequence takes at most {MAX_STEPS} steps.");
    }
    let limit = match (args.fail_fast, args.max_failures) {
        (true, Some(_)) => bail!("Give fail_fast or max_failures, not both."),
        (_, Some(0)) => bail!("max_failures must be at least 1."),
        (_, Some(limit)) => Some((limit, "max_failures")),
        (true, None) => Some((1, "fail_fast")),
        (false, None) => None,
    };
    let repeats_every = |step: &Step, ticks: bool| {
        step.repeat.as_ref().is_some_and(|repeat| {
            if ticks {
                repeat.every_ticks.is_some()
            } else {
                repeat.every_ms.is_some()
            }
        })
    };
    let by_tick = args
        .steps
        .iter()
        .any(|step| step.at_tick.is_some() || repeats_every(step, true));
    let by_ms = args
        .steps
        .iter()
        .any(|step| step.after_ms.is_some() || repeats_every(step, false));
    if by_tick && by_ms {
        bail!(
            "Schedule every step with at_tick (and repeat every_ticks) or every step with after_ms \
             (and repeat every_ms), not both."
        );
    }
    let timeout_ms = args.timeout_ms.unwrap_or(DEFAULT_SEQUENCE_MS);
    if timeout_ms > MAX_WAIT_MS {
        bail!("timeout_ms is at most {MAX_WAIT_MS}.");
    }
    let record = args.recording()?;
    let warm_mode = warm::WarmUp::parse(args.warm_up.as_ref())?;
    let actor = match &args.actor {
        Some(name) => Actor::try_from(name.clone()).map_err(Error::msg)?,
        None => Actor::Me,
    };
    if let Some(check) = &args.stop_when {
        check
            .validate()
            .map_err(|error| Error::msg(format!("stop_when: {error}")))?;
    }
    let mut planned = Vec::with_capacity(args.steps.len());
    let mut at = 0;
    for (index, step) in args.steps.into_iter().enumerate() {
        let failed = |error: Error| Error::msg(format!("Step {index}: {error}"));
        if step.action == "action_sequence" {
            bail!("Step {index}: a sequence cannot contain another sequence.");
        }
        if step.wait_ms.is_some() && step.wait_for.is_none() {
            bail!("Step {index}: wait_ms only applies with wait_for.");
        }
        if step.wait_ms.is_some_and(|ms| ms > MAX_WAIT_MS) {
            bail!("Step {index}: wait_ms is at most {MAX_WAIT_MS}.");
        }
        for check in step.wait_for.iter().chain(&step.only_if) {
            check.validate().map_err(failed)?;
        }
        if let Some(expect) = &step.expect {
            expect.validate().map_err(failed)?;
        }
        let repeat = step
            .repeat
            .map(|repeat| repeat.plan(by_tick))
            .transpose()
            .map_err(failed)?;
        let mut step_args = if step.args.is_null() {
            json!({})
        } else {
            step.args
        };
        if let (Some(actor), Some(fields)) = (&args.actor, step_args.as_object_mut()) {
            fields
                .entry("actor")
                .or_insert_with(|| actor.as_str().into());
        }
        if let Some(label) = &step.label {
            if step.action != "spawn" {
                bail!(
                    "Step {index}: as names a spawn step's entity; this step is {}.",
                    step.action
                );
            }
            if label.is_empty() || !label.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                bail!("Step {index}: as must be letters, digits and underscores, such as A.");
            }
            if planned
                .iter()
                .any(|earlier: &Planned| earlier.label.as_ref() == Some(label))
            {
                bail!("Step {index}: another step already has as: {label}.");
            }
        }
        let request = Request::parse(&step.action, step_args.clone()).map_err(failed)?;
        if let Request::Spawn(spawn) = &request {
            spawn.check().map_err(failed)?;
        }
        at = step.at_tick.or(step.after_ms).unwrap_or(at);
        let wait = Duration::from_millis(step.wait_ms.unwrap_or(timeout_ms));
        let mut step = Planned {
            index,
            action: step.action,
            at,
            request,
            args: step_args,
            refs: false,
            label: step.label,
            wait_for: step.wait_for.map(|check| (check, wait)),
            only_if: step.only_if,
            repeat,
            expect: step.expect,
            lead: 0,
        };
        let references = step.references();
        for name in &references {
            let spawned = planned.iter().any(|earlier| {
                earlier.action == "spawn"
                    && earlier.at <= step.at
                    && (earlier.label.as_deref() == Some(name.as_str())
                        || *name == format!("spawn:{}", earlier.index))
            });
            if !spawned {
                bail!(
                    "Step {index}: ${name} names no earlier spawn step; give a spawn step as: \
                     {name}, or use $spawn:<its index>."
                );
            }
        }
        step.refs = !references.is_empty();
        planned.push(step);
    }
    if let Some(check) = &args.stop_when {
        let mut references = Vec::new();
        refs::in_check(check, &mut references);
        for name in references {
            let spawned = planned.iter().any(|step| {
                step.action == "spawn"
                    && (step.label.as_deref() == Some(name.as_str())
                        || name == format!("spawn:{}", step.index))
            });
            if !spawned {
                bail!("stop_when: ${name} names no spawn step.");
            }
        }
    }
    let checks: Vec<&Check> = planned
        .iter()
        .flat_map(Planned::checks)
        .chain(&args.stop_when)
        .collect();
    let reads_events = checks.iter().any(|check| check.reads_events());
    let reads_state = checks.iter().any(|check| check.reads_state());
    let world = game.world()?;
    let bridge = (by_tick || !checks.is_empty()) && world.bridge(true)?;
    let world_bridge = bridge || world.bridge(false)?;
    if reads_state && !bridge {
        bail!("state conditions read the Bridge pack's player state. {INSTALL_HINT}");
    }
    let ticks = by_tick && bridge;
    planned.sort_by_key(|step| step.at);
    let mut last_self: Option<u64> = None;
    let mut last_spawn: Option<u64> = None;
    for step in &mut planned {
        let waits = step.wait_for.is_some() || step.only_if.is_some();
        step.lead = match step.request.actor() {
            _ if !ticks => 0,
            Actor::Named(_) if !step.conditional() => SEND_AHEAD,
            Actor::Named(_) => 0,
            Actor::Me => {
                let room = last_self.map_or(AIM_LEAD, |before| step.at - before);
                last_self = Some(step.at);
                if waits {
                    0
                } else {
                    step.request.lead().min(room)
                }
            }
        };
        if step.refs
            && let Some(spawned) = last_spawn
        {
            step.lead = step.lead.min(step.at - spawned);
        }
        if step.action == "spawn" {
            last_spawn = Some(step.at);
        }
    }
    planned.sort_by_key(|step| (step.at as i64 - step.lead as i64, step.at));
    let ahead = planned.iter().map(|step| step.lead).max().unwrap_or(0);

    let mut notes = Vec::new();
    if by_tick && !ticks {
        notes.push(
            "at_tick needs the Bridge pack's tick (re_mcp:ping); without it each tick counts as 50 \
             ms of wall clock time."
                .to_owned(),
        );
    }
    let previous = if reads_events {
        game.cursor()?
    } else {
        EventCursor::default()
    };
    let summary_from = if reads_events {
        previous.clone()
    } else {
        game.cursor()?
    };
    let started = Instant::now();
    let clock = if ticks {
        Clock::Tick {
            start: current_tick(&world)? + ahead,
        }
    } else {
        Clock::Wall {
            start: started,
            unit: if by_tick {
                TICK
            } else {
                Duration::from_millis(1)
            },
        }
    };
    let run = Run {
        world,
        bridge,
        actor,
        clock,
        started,
        deadline: started + Duration::from_millis(timeout_ms),
        running: Running::new(
            match clock {
                Clock::Tick { start } => Some(start),
                Clock::Wall { .. } => None,
            },
            None,
        ),
        stop_when: args
            .stop_when
            .map(|check| Watch::new(check, previous.clone())),
        stopped: None,
        checked: None,
        presses: Presses::default(),
        cursor: ticks.then(|| summary_from.clone()),
        idle_cost: Duration::ZERO,
        cause: "stop_when",
        limit,
        native: (!world_bridge).then(native::Tracker::default),
    };
    let plays_self = planned
        .iter()
        .any(|step| *step.request.actor() == Actor::Me && step.action != "spawn");
    let warm =
        (warm_mode != warm::WarmUp::Auto || plays_self) && warm_mode.wanted(game, record.is_some());
    Ok(Prepared {
        run,
        planned,
        by_tick,
        by_ms,
        ticks,
        reads_events,
        previous,
        notes,
        confirm,
        record,
        ahead,
        timeout: Duration::from_millis(timeout_ms),
        summary_from,
        warm,
    })
}

fn execute(game: &mut dyn Game, mut prepared: Prepared) -> Result<Value> {
    let warmed = prepared.warm.then(|| warm::warm_up(game));
    let record = prepared.record.take();
    let started = match record {
        Some(record) => Some(game.record_start(record).map_err(|error| {
            Error::msg(format!("record: the recording did not start: {error}"))
        })?),
        None => None,
    };
    if warmed.is_some() || started.is_some() {
        prepared.run.restart(prepared.ahead, prepared.timeout)?;
    }
    let result = execute_steps(game, prepared);
    let stopped = started.as_ref().map(|_| game.record_stop());
    let mut result = result?;
    if let Some(warmed) = warmed {
        result["warm_up"] = warmed;
    }
    if let (Some(started), Some(stopped)) = (started, stopped) {
        result["recording"] = match stopped {
            Ok(mut report) => {
                if let (Some(report), Some(notes)) =
                    (report.as_object_mut(), started["notes"].as_array())
                    && !notes.is_empty()
                {
                    report.insert("start_notes".to_owned(), notes.clone().into());
                }
                report
            }
            Err(error) => {
                json!({ "error": format!("The recording did not stop cleanly: {error}") })
            }
        };
    }
    Ok(result)
}

fn execute_steps(game: &mut dyn Game, prepared: Prepared) -> Result<Value> {
    let Prepared {
        mut run,
        planned,
        by_tick,
        by_ms,
        ticks,
        reads_events,
        mut previous,
        mut notes,
        confirm,
        summary_from: events_from,
        ..
    } = prepared;
    let mut acted: Vec<Actor> = Vec::new();
    let mut aimed: Vec<(Actor, String)> = Vec::new();
    let mut spawned: Vec<summary::Spawned> = Vec::new();
    let mut ids: HashMap<String, String> = HashMap::new();
    let mut planned = planned.into_iter();
    for mut step in planned.by_ref() {
        let mut entry = json!({ "index": step.index, "action": step.action });
        if by_tick {
            entry["at_tick"] = step.at.into();
        } else if by_ms {
            entry["after_ms"] = step.at.into();
        }
        if run.stopping(game, true) {
            entry["skipped"] = run.skip_note().into();
            run.running.settle(entry);
            break;
        }
        let lead = step.lead;
        let mut start = Start::default();
        let mut now = None;
        let ready = match (run.wait_due(game, step.at, lead)?, run.clock) {
            (Due::Now(Some(tick)), Clock::Tick { start: zero }) => {
                now = Some(tick);
                let act = zero + step.at;
                if lead == 0 {
                    entry["started_tick"] = tick.saturating_sub(zero).into();
                } else if matches!(step.request.actor(), Actor::Named(_)) {
                    start.at = Some((act, TICK * act.saturating_sub(tick) as u32));
                }
                Instant::now() + TICK * act.saturating_sub(tick) as u32 <= run.deadline
            }
            (Due::Now(_), _) => true,
            (Due::Expired, _) => false,
            (Due::Stopped, _) => {
                entry["skipped"] = run.skip_note().into();
                run.running.settle(entry);
                break;
            }
        };
        if !ready || Instant::now() > run.deadline {
            entry["skipped"] = "The sequence timeout passed before this step's time.".into();
            run.running.settle(entry);
            continue;
        }
        if let Err(error) = step.resolve(&ids) {
            entry["error"] = error.to_string().into();
            run.running.settle(entry);
            continue;
        }
        if let Some((check, wait)) = step.wait_for.take() {
            let mut watch = Watch::new(check, previous.clone());
            let waited = Instant::now();
            let until = (waited + wait).min(run.deadline);
            match run.wait_check(game, &mut watch, until) {
                Ok(Held::Yes(detail)) => {
                    entry["wait_for"] = json!({
                        "waited_ms": waited.elapsed().as_millis() as u64,
                        "detail": detail,
                    });
                    if let Clock::Tick { start: zero } = run.clock {
                        let tick = current_tick(&run.world)?;
                        now = Some(tick);
                        entry["started_tick"] = tick.saturating_sub(zero).into();
                    }
                }
                Ok(Held::Expired) => {
                    entry["skipped"] = format!(
                        "wait_for did not hold within {} ms.",
                        waited.elapsed().as_millis()
                    )
                    .into();
                    run.running.settle(entry);
                    continue;
                }
                Ok(Held::Stopped) => {
                    entry["skipped"] = run.skip_note().into();
                    run.running.settle(entry);
                    break;
                }
                Err(error) => {
                    entry["error"] = format!("wait_for could not be checked: {error}").into();
                    run.running.settle(entry);
                    continue;
                }
            }
        }
        run.observe(game);
        if let Some(check) = step.only_if.take() {
            match Watch::new(check, previous.clone()).holds(game, &run.probe()) {
                Ok(Some(detail)) => entry["if"] = detail,
                Ok(None) => {
                    entry["skipped"] = "Its if condition did not hold.".into();
                    run.running.settle(entry);
                    continue;
                }
                Err(error) => {
                    entry["error"] = format!("if could not be checked: {error}").into();
                    run.running.settle(entry);
                    continue;
                }
            }
        }
        let since = previous.clone();
        if reads_events {
            previous = game.cursor()?;
        }
        let actor = step.request.actor();
        if !acted.contains(actor) {
            acted.push(actor.clone());
        }
        let target = match (&step.request, step.request.target()) {
            (Request::Spawn(_), _) => None,
            (_, Some(id)) => {
                aimed.retain(|(by, _)| by != actor);
                aimed.push((actor.clone(), id.to_owned()));
                Some(id.to_owned())
            }
            (Request::ItemUse(_) | Request::ItemUseOn(_), None) => aimed
                .iter()
                .find(|(by, _)| by == actor)
                .map(|(_, id)| id.clone()),
            _ => None,
        };
        if let Some(target) = target {
            run.track(game, &target);
            entry["target"] = target.into();
        }
        entry["started_ms"] = run.elapsed_ms().into();
        game.mark(&format!("step {} {}", step.index, step.action));
        let index = run.running.push(entry, step.expect.take());
        match &step.repeat {
            Some(runs) => {
                run.running.entries[index]["runs"] = json!([]);
                let first = match (now, run.clock) {
                    (Some(tick), Clock::Tick { start: zero }) => {
                        tick.saturating_sub(zero).max(step.at)
                    }
                    _ => run.position()?.max(step.at),
                };
                let request = &step.request;
                run.repeat(game, request, runs, index, since, confirm, first, lead, now)?;
            }
            None => {
                let slot = Slot {
                    entry: index,
                    run: None,
                };
                if run.start_action(game, &step.request, confirm, start, slot, step.at, now)? {
                    run.running.entries[index]["skipped"] = run.skip_note().into();
                    break;
                }
            }
        }
        if step.action == "spawn" {
            let entry = &run.running.entries[index];
            let last = match entry["runs"].as_array() {
                Some(runs) => runs.last().unwrap_or(&Value::Null),
                None => entry,
            };
            if let Some(id) = last["outcome"]["evidence"]["id"].as_str() {
                ids.insert(format!("spawn:{}", step.index), id.to_owned());
                if let Some(label) = &step.label {
                    ids.insert(label.clone(), id.to_owned());
                }
                spawned.push(summary::Spawned {
                    id: id.to_owned(),
                    label: step.label.clone(),
                    step: step.index,
                    kind: last["outcome"]["evidence"]["type"].clone(),
                });
                if let Some(watch) = run.stop_when.as_mut() {
                    let mut names = Vec::new();
                    refs::in_check(watch.check_mut(), &mut names);
                    if names.iter().all(|name| ids.contains_key(name)) {
                        refs::substitute_check(watch.check_mut(), &ids)?;
                    }
                }
            }
            if let Some(spawn) = spawned.last().filter(|spawn| spawn.step == step.index) {
                let id = spawn.id.clone();
                run.track(game, &id);
            }
        }
    }
    for step in planned {
        let mut entry =
            json!({ "index": step.index, "action": step.action, "skipped": run.skip_note() });
        if by_tick {
            entry["at_tick"] = step.at.into();
        } else if by_ms {
            entry["after_ms"] = step.at.into();
        }
        run.running.settle(entry);
    }
    while !run.running.steps.is_empty() && !run.stopping(game, false) {
        for _ in 0..run.running.steps.len() {
            run.service(game);
        }
        game.pause(TICK_POLL);
    }
    if let Some(tracker) = run.native.as_mut() {
        tracker.poll(game, true);
        if let Some(reason) = tracker.stopped() {
            notes.push(format!(
                "Without the Bridge pack, deaths and hurts come from native health reads, which \
                 stopped: {reason}. killed_by, final and entity_die conditions may miss them."
            ));
        }
    }
    if run.stopped.is_none() {
        run.over_limit();
    }
    let mut stopped = run.stopped.take();
    if let Some(stopped) = stopped.as_mut() {
        let note = run.interrupt_note();
        for started in std::mem::take(&mut run.running.steps) {
            run.running.slot(started.slot)["interrupted"] = note.as_str().into();
        }
        stopped["actors_stopped"] = acted
            .into_iter()
            .map(|actor| {
                match perform(
                    game,
                    &Request::Stop(ActorOnly {
                        actor: actor.clone(),
                    }),
                    confirm,
                ) {
                    Ok(outcome) => outcome.to_json(),
                    Err(error) => json!({
                        "actor": actor_name(&actor),
                        "error": error.to_string(),
                    }),
                }
            })
            .collect();
    }
    for entry in 0..run.running.entries.len() {
        run.running.publish(entry);
    }
    let failures = run.running.failures;
    let wall_ms = run.elapsed_ms();
    let steps = std::mem::take(&mut run.running.entries);
    let mut late: Vec<(u64, String)> = steps
        .iter()
        .filter(|step| step.get("wait_for").is_none())
        .flat_map(|step| {
            let runs = step["runs"].as_array().map_or_else(Vec::new, |runs| {
                runs.iter()
                    .map(|run| (format!("step {} run {}", step["index"], run["run"]), run))
                    .collect()
            });
            std::iter::once((format!("step {}", step["index"]), step)).chain(runs)
        })
        .filter_map(|(name, action)| {
            let (at, started) = (
                action["at_tick"].as_u64()?,
                action["started_tick"].as_u64()?,
            );
            (started > at + 1).then(|| (started - at, format!("{name} by {} ticks", started - at)))
        })
        .collect();
    if !late.is_empty() {
        late.sort_by_key(|(delay, _)| std::cmp::Reverse(*delay));
        let latest: Vec<&str> = late.iter().take(3).map(|(_, name)| name.as_str()).collect();
        notes.push(format!(
            "{} actions started more than a tick after their at_tick (latest: {}): an earlier \
             action of the same player still held a control they need (a hold, a walk or \
             breaking a block), a wait_for or the step before took that long, or the game \
             answered slowly. Each step's at_tick and started_tick (verbose: true) show them all.",
            late.len(),
            latest.join(", ")
        ));
    }
    let confirmed = steps
        .iter()
        .flat_map(|step| match step["runs"].as_array() {
            Some(runs) => runs.iter().collect(),
            None => vec![step],
        })
        .filter(|action| action["outcome"]["confirmed"] == true)
        .count();
    let mut result = json!({
        "clock": if ticks { "tick" } else { "wall" },
        "confirmed": confirmed,
        "steps": steps,
        "stopped": stopped,
        "notes": notes,
    });
    if run.limit.is_some() {
        result["failures"] = failures.into();
    }
    let ends = match &run.native {
        Some(tracker) => summary::Ends::Native(tracker),
        None => summary::Ends::Bridge,
    };
    let summary = summary::summarize(
        game,
        &run.world,
        &result["steps"],
        &spawned,
        &events_from,
        ends,
    );
    result["timing"] = json!({
        "wall_ms": wall_ms,
        "first_tick": summary["first_tick"],
        "last_tick": summary["last_tick"],
    });
    result["summary"] = summary;
    Ok(result)
}
