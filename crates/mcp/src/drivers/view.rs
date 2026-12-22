use std::{
    collections::VecDeque,
    sync::Mutex,
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use super::{Game, rounded};
use crate::{
    bridge::Actor,
    error::Result,
    input::{InputRequest, MouseMotion},
    world::{World, number, shortest_turn},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    ease: f64,
    cap: f64,
}

impl Pace {
    pub const WALK: Self = Self {
        ease: 0.4,
        cap: 15.0,
    };
}

const DEFAULT_READ_LAG: Duration = Duration::from_millis(150);
const BRIDGE_READ_LAG: Duration = Duration::from_millis(50);
const DEAD_ZONE: f64 = 0.5;
const PROBE_COUNTS: f64 = 60.0;
const PROBE_MIN_TURN: f64 = 0.3;
const PROBE_MAX_TURN: f64 = 45.0;
const PROBE_READS: u8 = 3;
const PROBE_TRIES: u8 = 3;
const LOOK_TOLERANCE: f64 = 15.0;

static MEASURED: Mutex<Option<f64>> = Mutex::new(None);
static MEASURED_LAG: Mutex<Option<Duration>> = Mutex::new(None);

pub fn eased(current: (f64, f64), target: (f64, f64), pace: Pace) -> (f64, f64) {
    let step = |left: f64| {
        if left.abs() < DEAD_ZONE {
            0.0
        } else {
            (left * pace.ease).clamp(-pace.cap, pace.cap)
        }
    };
    (
        step(shortest_turn(current.0, target.0)),
        step(target.1 - current.1),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exact {
    Sent,
    NotYet,
    NoMouse,
}

pub fn exact(world: &World, bridge: bool, yaw: f64, pitch: f64) -> Result<()> {
    if bridge {
        return world.look_as(&Actor::Me, yaw, pitch, false, 0, &mut || Ok(()));
    }
    world
        .command(&format!("tp @s ~ ~ ~ {} {}", number(yaw), number(pitch)))
        .map(drop)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Unknown {
        tries: u8,
    },
    Probing {
        yaw: f64,
        sign: f64,
        reads: u8,
        tries: u8,
    },
    Mouse(f64),
    Look,
}

pub struct Camera {
    mode: Mode,
    bridge: bool,
    pace: Pace,
    in_flight: VecDeque<(Instant, f64, f64)>,
    read_lag: Duration,
    pitch: Option<f64>,
    pub notes: Vec<String>,
}

impl Camera {
    pub fn new(bridge: bool) -> Self {
        let measured = *MEASURED.lock().unwrap_or_else(|poison| poison.into_inner());
        Self {
            mode: measured.map_or(Mode::Unknown { tries: 0 }, Mode::Mouse),
            bridge,
            pace: Pace::WALK,
            in_flight: VecDeque::new(),
            read_lag: if bridge {
                BRIDGE_READ_LAG
            } else {
                MEASURED_LAG
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner())
                    .unwrap_or(DEFAULT_READ_LAG)
            },
            pitch: None,
            notes: Vec::new(),
        }
    }

    #[cfg(test)]
    pub fn measured(per_degree: f64) -> Self {
        Self {
            mode: Mode::Mouse(per_degree),
            read_lag: DEFAULT_READ_LAG,
            ..Self::new(false)
        }
    }

    pub fn step(
        &mut self,
        game: &mut dyn Game,
        world: &World,
        yaw: f64,
        pitch: Option<f64>,
        target: (f64, f64),
    ) -> Result<f64> {
        if yaw.is_nan() {
            return Ok(f64::NAN);
        }
        let pitch = pitch.or(self.pitch).unwrap_or(target.1);
        let (yaw, pitch) = self.predicted(yaw, pitch);
        let left = shortest_turn(yaw, target.0);
        match self.mode {
            Mode::Unknown { tries } => {
                if left.abs() < DEAD_ZONE {
                    return Ok(left);
                }
                let sign = left.signum();
                self.mouse(game, sign * PROBE_COUNTS, 0.0)?;
                self.mode = Mode::Probing {
                    yaw,
                    sign,
                    reads: 0,
                    tries,
                };
                Ok(left)
            }
            Mode::Probing {
                yaw: before,
                sign,
                reads,
                tries,
            } => {
                let turned = shortest_turn(before, yaw) * sign;
                if turned < PROBE_MIN_TURN && reads + 1 < PROBE_READS {
                    self.mode = Mode::Probing {
                        yaw: before,
                        sign,
                        reads: reads + 1,
                        tries,
                    };
                    return Ok(left);
                }
                let measured_else = turned > PROBE_MAX_TURN;
                if measured_else && tries + 1 < PROBE_TRIES {
                    self.mode = Mode::Unknown { tries: tries + 1 };
                    return Ok(left);
                }
                if turned < PROBE_MIN_TURN || measured_else {
                    self.mode = Mode::Look;
                    self.notes.push(format!(
                        "Mouse motion did not turn the view measurably ({PROBE_COUNTS} counts \
                         turned it {} degrees), so the camera turned with exact looks, which \
                         snap and slow a walk for a moment.",
                        rounded(turned)
                    ));
                    return self.step(game, world, yaw, Some(pitch), target);
                }
                let per_degree = PROBE_COUNTS / turned;
                *MEASURED.lock().unwrap_or_else(|poison| poison.into_inner()) = Some(per_degree);
                self.mode = Mode::Mouse(per_degree);
                self.step(game, world, yaw, Some(pitch), target)
            }
            Mode::Mouse(per_degree) => {
                let (turn_yaw, turn_pitch) = eased((yaw, pitch), target, self.pace);
                if turn_yaw != 0.0 || turn_pitch != 0.0 {
                    self.turn(game, per_degree, turn_yaw, turn_pitch)?;
                    self.pitch = Some(pitch + turn_pitch);
                }
                Ok(left - turn_yaw)
            }
            Mode::Look => {
                if left.abs() > LOOK_TOLERANCE || (target.1 - pitch).abs() > LOOK_TOLERANCE {
                    exact(world, self.bridge, target.0, target.1)?;
                    self.pitch = Some(target.1);
                    return Ok(0.0);
                }
                Ok(left)
            }
        }
    }

    pub fn snapped(&mut self, pitch: f64) {
        self.pitch = Some(pitch);
        if let Mode::Probing { tries, .. } = self.mode {
            self.mode = Mode::Unknown { tries };
        }
    }

    pub fn exact_turn(
        &mut self,
        game: &mut dyn Game,
        now: (f64, f64),
        target: (f64, f64),
    ) -> Result<Exact> {
        let per_degree = match self.mode {
            Mode::Mouse(per_degree) => per_degree,
            Mode::Look => return Ok(Exact::NoMouse),
            Mode::Unknown { .. } | Mode::Probing { .. } => return Ok(Exact::NotYet),
        };
        let from = self.predicted(now.0, now.1);
        let (yaw, pitch) = (shortest_turn(from.0, target.0), target.1 - from.1);
        self.turn(game, per_degree, yaw, pitch)?;
        self.pitch = Some(target.1);
        Ok(Exact::Sent)
    }

    pub fn read_lag(&self) -> Duration {
        self.read_lag
    }

    pub fn lag_measured() -> bool {
        MEASURED_LAG
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .is_some()
    }

    pub fn set_read_lag(&mut self, lag: Duration) {
        self.read_lag = lag;
        *MEASURED_LAG
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = Some(lag);
    }

    pub fn predicted(&mut self, yaw: f64, pitch: f64) -> (f64, f64) {
        let now = Instant::now();
        let lag = self.read_lag;
        self.in_flight
            .retain(|(at, _, _)| now.duration_since(*at) < lag);
        self.in_flight
            .iter()
            .fold((yaw, pitch), |(yaw, pitch), (_, turn_yaw, turn_pitch)| {
                (yaw + turn_yaw, (pitch + turn_pitch).clamp(-90.0, 90.0))
            })
    }

    fn turn(&mut self, game: &mut dyn Game, per_degree: f64, yaw: f64, pitch: f64) -> Result<()> {
        self.mouse(game, yaw * per_degree, pitch * per_degree)?;
        self.in_flight.push_back((Instant::now(), yaw, pitch));
        Ok(())
    }

    fn mouse(&self, game: &mut dyn Game, x: f64, y: f64) -> Result<()> {
        game.input(InputRequest {
            mouse: Some(MouseMotion { x, y }),
            ..InputRequest::default()
        })
    }

    pub fn to_json(&self) -> Value {
        match self.mode {
            Mode::Mouse(per_degree) => {
                json!({ "turns": "mouse", "counts_per_degree": rounded(per_degree) })
            }
            Mode::Look => json!({ "turns": "look" }),
            Mode::Unknown { .. } | Mode::Probing { .. } => json!({ "turns": "none" }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_ease_in_capped_steps_the_short_way() {
        let mut view = (170.0, 0.0);
        let target = (-150.0, 20.0);
        let mut steps = Vec::new();
        for _ in 0..20 {
            let (yaw, pitch) = eased(view, target, Pace::WALK);
            if yaw == 0.0 && pitch == 0.0 {
                break;
            }
            assert!(yaw.abs() <= Pace::WALK.cap && pitch.abs() <= Pace::WALK.cap);
            assert!(yaw >= 0.0);
            steps.push(yaw);
            view = (view.0 + yaw, view.1 + pitch);
        }
        assert!(steps.len() >= 4, "{steps:?}");
        assert!(steps.windows(2).all(|pair| pair[1] <= pair[0]), "{steps:?}");
        assert!(shortest_turn(view.0, target.0).abs() < 1.0);
        assert!((view.1 - target.1).abs() < 1.0);

        let (first, _) = eased((0.0, 0.0), (120.0, 0.0), Pace::WALK);
        assert_eq!(first, Pace::WALK.cap);
        assert_eq!(eased((10.0, 5.0), (10.2, 5.1), Pace::WALK), (0.0, 0.0));
    }
}
