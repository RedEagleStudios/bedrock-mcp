use super::*;
use crate::camera::CameraPath;
use serde_json::Value;
use std::sync::{Arc, Mutex, mpsc};

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Chase,
    #[serde(alias = "side", alias = "right")]
    Alongside,
    ThreeQuarter,
    Trackside,
    Front,
}

impl Mode {
    fn rotation(self) -> (f64, f64) {
        match self {
            Self::Chase => (0., 17.),
            Self::Front => (180., 8.),
            Self::Alongside | Self::Trackside => (-90., 8.),
            Self::ThreeQuarter => (-135., 12.),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TrackArgs {
    entity: String,
    name: Option<String>,
    tag: Option<String>,
    ridden: Option<bool>,
    #[serde(alias = "angle")]
    mode: Mode,
    fill: Option<f64>,
    size: Option<Point>,
    seconds: Option<f64>,
}

#[derive(Clone, Copy)]
struct Sample {
    bounds: Bounds,
    at: Instant,
}

struct Motion {
    last: Sample,
    velocity: Point,
    turn: f64,
    interval: f64,
}
impl Motion {
    fn new(bounds: Bounds) -> Self {
        Self {
            last: Sample {
                bounds,
                at: Instant::now(),
            },
            velocity: [0.; 3],
            turn: 0.,
            interval: 0.1,
        }
    }
    fn update(&mut self, sample: Sample) {
        let elapsed = sample
            .at
            .duration_since(self.last.at)
            .as_secs_f64()
            .max(0.001);
        let d = offset(sample.bounds.center, self.last.bounds.center, -1.);
        let v = d.map(|axis| axis / elapsed);
        // Discard discontinuities such as a teleport. Do not extrapolate a stale
        // heading after braking or a driver reversing the steering input.
        if elapsed > 0.65 || dot(v, v) > 60. * 60. {
            self.velocity = [0.; 3];
            self.turn = 0.;
        } else {
            let rate = yaw_delta(sample.bounds.yaw, self.last.bounds.yaw) / elapsed;
            self.velocity = if dot(v, v) < 0.04 {
                [0.; 3]
            } else {
                from_fn(|i| 0.8 * v[i] + 0.2 * self.velocity[i])
            };
            self.turn = if rate.abs() < 1. {
                0.
            } else {
                rate.clamp(-270., 270.)
            };
        }
        self.interval = (0.7 * self.interval + 0.3 * elapsed).clamp(0.04, 0.3);
        self.last = sample;
    }
    fn predict(&self, delay: f64) -> Bounds {
        let lead = (delay + self.interval).clamp(0.04, 0.38);
        let mut b = self.last.bounds;
        b.center = offset(b.center, self.velocity, lead);
        b.yaw += self.turn * lead;
        b
    }
}

fn look_from(pos: Point, b: Bounds, aspect: f64, fov: f64) -> View {
    let [x, y, z] = offset(b.center, pos, -1.);
    View {
        pos,
        yaw: (-x).atan2(z).to_degrees(),
        pitch: (-y).atan2(x.hypot(z)).to_degrees(),
        aspect,
        fov,
    }
}

fn view_for(mode: Mode, b: Bounds, aspect: f64, fill: f64) -> View {
    let (turn, pitch) = mode.rotation();
    let mut view = View {
        pos: b.center,
        yaw: b.yaw + turn,
        pitch,
        fov: 35.,
        aspect,
    };
    if mode == Mode::Trackside {
        let (s, c) = b.yaw.to_radians().sin_cos();
        let pos = offset(b.center, [-10. * c - 14. * s, 3., -10. * s + 14. * c], 1.);
        view = look_from(pos, b, aspect, 35.);
    } else {
        // The built-in boom keeps a fixed radius and moves with its pivot.
        view.pos = offset(b.center, view.axes()[2], -10.);
    }
    view.fov = zoom(view, b, fill);
    view
}
fn zoom(view: View, b: Bounds, fill: f64) -> f64 {
    let scale = (view.fov.to_radians() / 2.).tan() * view.project(b).fill / fill;
    (2. * scale.atan().to_degrees()).clamp(30., 110.)
}
fn boom(v: View, ridden: bool, lift: f64, ease: bool) -> String {
    let transition = if ease { " ease 0.18 linear" } else { "" };
    let offset = if ridden {
        " entity_offset 0 -1 0".to_owned()
    } else {
        format!(" entity_offset 0 {} 0", number(lift))
    };
    format!(
        "camera @s set minecraft:fixed_boom{transition} rot {} {}{offset}",
        number(v.pitch),
        number(v.yaw - 90.)
    )
}

struct Tracker {
    subject: Subject,
    mode: Mode,
    ridden: bool,
    fill: f64,
    view: View,
    native: bool,
    hud: bool,
    controls: bool,
    attached: bool,
    targeted: bool,
}
impl Tracker {
    fn start(&mut self, w: &World, hide: bool, notes: &mut Vec<String>) -> Result<()> {
        if hide {
            w.command("hud @s hide")?;
            self.hud = true;
        }
        if self.ridden {
            w.command("controlscheme @s set locked_player_relative_strafe")?;
            self.controls = true;
            notes.push(
                "Mount inferred from proximity. Player-relative controls reset on release.".into(),
            );
        }
        let sel = self.subject.selector.as_deref().unwrap();
        if self.mode == Mode::Trackside {
            self.view.apply(w, false)?;
            self.targeted = w.test(&format!(
                "camera @s target_entity {sel} target_center_offset 0 {} 0",
                number(self.subject.lift)
            ))?;
            self.native = self.targeted;
        } else if w.test(&boom(self.view, self.ridden, self.subject.lift, false))? {
            if !self.ridden {
                self.attached = w.test(&format!("camera @s attach_to_entity {sel}"))?;
            }
            self.native = self.ridden || self.attached;
        }
        if !self.native {
            notes.push("Native tracking unavailable. Using predicted free-camera moves.".into());
            self.view.apply(w, false)?;
        }
        w.command(&format!("camera @s fov_set {}", number(self.view.fov)))?;
        Ok(())
    }
    fn reset(&self, w: &World) -> Result<()> {
        let mut failure = None;
        for (needed, cmd) in [
            (self.targeted, "camera @s remove_target"),
            (self.attached, "camera @s detach_from_entity"),
            (true, "camera @s clear"),
            (true, "camera @s fov_clear"),
            (self.controls, "controlscheme @s clear"),
            (self.hud, "hud @s reset"),
        ] {
            if needed && let Err(e) = w.command(cmd) {
                failure.get_or_insert(e);
            }
        }
        failure.map_or(Ok(()), Err)
    }
    fn run(
        &mut self,
        w: &World,
        seconds: f64,
        stop: mpsc::Receiver<()>,
        info: &Mutex<Value>,
    ) -> Result<()> {
        let start = Instant::now();
        let mut check = start;
        let mut motion = Motion::new(self.subject.read(w)?);
        for i in 1..=18000 {
            if start.elapsed().as_secs_f64() >= seconds
                || !matches!(
                    stop.recv_timeout(Duration::from_millis(20)),
                    Err(mpsc::RecvTimeoutError::Timeout)
                )
            {
                break;
            }
            let sent = Instant::now();
            let b = self.subject.read(w)?;
            let delay = sent.elapsed();
            motion.update(Sample {
                bounds: b,
                at: sent + delay / 2,
            });
            let aim = motion.predict(delay.as_secs_f64());
            let speed = dot(motion.velocity, motion.velocity).sqrt();
            let mut next = if self.mode == Mode::Trackside {
                look_from(self.view.pos, aim, self.view.aspect, self.view.fov)
            } else {
                view_for(self.mode, aim, self.view.aspect, self.fill)
            };
            next.yaw = self.view.yaw + yaw_delta(next.yaw, self.view.yaw);
            if check.elapsed() >= Duration::from_millis(800) {
                if !clear(w, &self.subject, next, aim)? {
                    bail!("Tracking stopped because the view became obstructed.")
                }
                check = Instant::now();
            }
            if !self.native {
                next.fov = self.view.fov;
                if self.mode != Mode::Trackside {
                    next = next.fit(
                        aim,
                        self.fill / (1. + (speed * motion.interval / 4.).min(0.8)),
                    );
                }
                next.apply(w, true)?;
            } else if self.mode != Mode::Trackside {
                // The boom already tracks translation on the client. Large eased
                // rotations cut across the orbit and can push a rider off centre.
                // Lead the heading briefly and limit the chord of each move.
                let heading =
                    b.yaw + self.mode.rotation().0 + motion.turn * delay.as_secs_f64().min(0.08);
                next.yaw = self.view.yaw + yaw_delta(heading, self.view.yaw).clamp(-18., 18.);
                if (next.yaw - self.view.yaw).abs() > 0.5 {
                    w.command(&boom(next, self.ridden, self.subject.lift, true))?;
                } else {
                    next.yaw = self.view.yaw;
                }
            }
            if self.mode == Mode::Trackside {
                let fov = zoom(next, aim, self.fill).max(zoom(next, b, self.fill));
                if (fov - self.view.fov).abs() > 0.8 {
                    w.command(&format!("camera @s fov_set {} 0.2 linear", number(fov)))?;
                    next.fov = fov;
                }
            }
            self.view = next;
            let mut state = info.lock().unwrap_or_else(|p| p.into_inner());
            state["samples"] = json!(i);
            state["speed"] = json!(speed);
            state["yaw"] = json!(b.yaw);
            state["center"] = json!(b.center);
        }
        Ok(())
    }
}

impl Session {
    pub(crate) fn track_camera(&mut self, args: TrackArgs, hide: bool) -> Result<Value> {
        let seconds = args.seconds.unwrap_or(30.);
        let fill = args.fill.unwrap_or(0.43);
        if !(0.5..=300.).contains(&seconds) || !(0.3..=0.85).contains(&fill) {
            bail!("Use seconds 0.5 to 300 and fill 0.3 to 0.85.")
        }
        let w = self.ensure_world()?;
        if let Some(old) = self.camera.take() {
            old.release(&w)?;
        }
        let pid = self.running_pid()?;
        let [width, height] = self.game_window(pid)?.physical();
        let ridden = args.ridden.unwrap_or(false);
        let mut subject = FrameArgs {
            entity: Some(args.entity),
            name: args.name,
            tag: args.tag,
            ridden: args.ridden,
            size: args.size,
            ..Default::default()
        }
        .subject(&w)?;
        let mut notes = vec![];
        if ridden && args.size.is_none() {
            subject.bounds.size[1] += 1.3;
            subject.lift += 0.65;
            notes.push(
                "Added 1.3 blocks for a seated rider. Set size for the combined model.".into(),
            );
        }
        let b = subject.read(&w)?;
        let view = view_for(args.mode, b, width as f64 / height as f64, fill);
        if !clear(&w, &subject, view, b)? {
            bail!("Tracking position obstructed. Try another mode.")
        }
        let mut tracker = Tracker {
            subject,
            mode: args.mode,
            ridden,
            fill,
            view,
            native: false,
            hud: false,
            controls: false,
            attached: false,
            targeted: false,
        };
        if let Err(e) = tracker.start(&w, hide, &mut notes) {
            let _ = tracker.reset(&w);
            return Err(e);
        }
        let source = if tracker.targeted {
            "target_entity"
        } else if tracker.native {
            "fixed_boom"
        } else {
            "predicted free camera"
        };
        let info = Arc::new(Mutex::new(
            json!({"mode":args.mode,"source":source,"notes":notes,"samples":0}),
        ));
        let state = Arc::clone(&info);
        let worker = w.clone();
        let shared = Arc::new(Mutex::new(tracker));
        let task = Arc::clone(&shared);
        let camera = CameraPath::track(seconds, info, move |stop| {
            let mut t = task.lock().unwrap_or_else(|p| p.into_inner());
            let result = t.run(&worker, seconds, stop, &state);
            result.and(t.reset(&worker))
        })
        .inspect_err(|_| {
            let _ = shared.lock().unwrap_or_else(|p| p.into_inner()).reset(&w);
        })?;
        let status = camera.status();
        self.camera = Some(camera);
        Ok(status)
    }
}

impl View {
    pub(super) fn follow(
        &mut self,
        world: &World,
        subject: &Subject,
        angle: Angle,
        fill: f64,
        seconds: f64,
    ) -> Result<usize> {
        let start = Instant::now();
        let mut motion = Motion::new(subject.read(world)?);
        let mut check = start;
        let mut held = 0;
        let mut blocked = false;
        for _ in 0..1500 {
            if start.elapsed().as_secs_f64() >= seconds {
                break;
            }
            thread::sleep(Duration::from_millis(20));
            let sent = Instant::now();
            let bounds = subject.read(world)?;
            let delay = sent.elapsed();
            motion.update(Sample {
                bounds,
                at: sent + delay / 2,
            });
            let aim = motion.predict(delay.as_secs_f64());
            let yaw = self.yaw + yaw_delta(aim.yaw + angle.rotation().0 + 180., self.yaw);
            let speed = dot(motion.velocity, motion.velocity).sqrt();
            let margin = (speed / 15.).clamp(0., 1.);
            let next = View { yaw, ..*self }.fit(aim, fill * (1. - 0.28 * margin));
            if check.elapsed() >= Duration::from_millis(600) {
                blocked = !clear(world, subject, next, aim)?;
                check = Instant::now();
            }
            if blocked {
                held += 1;
            } else {
                next.apply(world, true)?;
                *self = next;
            }
        }
        Ok(held)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cart() -> Bounds {
        Bounds {
            center: [0., 1.2, 0.],
            size: [1.7, 2.4, 2.9],
            yaw: 179.,
            axis_aligned: false,
        }
    }

    #[test]
    fn leads_across_yaw_wrap_and_stops_predicting_on_brake() {
        let mut m = Motion::new(cart());
        let mut b = cart();
        b.yaw = -179.;
        b.center[2] = -1.5;
        let at = m.last.at + Duration::from_millis(100);
        m.update(Sample { bounds: b, at });
        let aim = m.predict(0.05);
        assert!(aim.center[2] < -2.5 && aim.center[2] > -4.);
        assert!((1.0..4.).contains(&yaw_delta(aim.yaw, b.yaw)));
        m.update(Sample {
            bounds: b,
            at: at + Duration::from_millis(100),
        });
        assert_eq!(m.predict(0.1).center, b.center);
        assert_eq!(m.predict(0.1).yaw, b.yaw);
    }

    #[test]
    fn trackside_pans_from_one_spot_and_boom_orbits_at_fixed_distance() {
        let b = cart();
        for mode in [
            Mode::Chase,
            Mode::Front,
            Mode::Alongside,
            Mode::ThreeQuarter,
        ] {
            let v = view_for(mode, b, 16. / 9., 0.43);
            let d = offset(v.pos, b.center, -1.);
            assert!((dot(d, d) - 100.).abs() < 1e-6);
            assert!((v.project(b).fill - 0.43).abs() < 0.01);
        }
        let v = view_for(Mode::Trackside, b, 16. / 9., 0.43);
        let moved = Bounds {
            center: [15., 1.2, 0.],
            ..b
        };
        let turned = look_from(v.pos, moved, v.aspect, v.fov);
        assert_eq!(turned.pos, v.pos);
        assert_ne!(turned.yaw, v.yaw);
        assert!(!turned.project(moved).cut);
    }
}
