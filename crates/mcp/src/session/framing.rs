mod facing;
mod silhouette;
mod tracking;
use super::{Session, observe::unix_millis};
use crate::{
    error::{Error, Result, bail},
    platform::Window,
    rpc::Content,
    world::{World, number},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    array::from_fn,
    path::Path,
    thread,
    time::{Duration, Instant},
};
pub(super) use tracking::TrackArgs;

type Point = [f64; 3];
fn offset(a: Point, b: Point, t: f64) -> Point {
    from_fn(|i| a[i] + t * b[i])
}
fn yaw_delta(actual: f64, expected: f64) -> f64 {
    (actual - expected + 180.).rem_euclid(360.) - 180.
}

fn dot(a: Point, b: Point) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}

#[derive(Deserialize, Serialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Angle {
    Front,
    Back,
    Left,
    Right,
    Side,
    ThreeQuarter,
    Top,
    Low,
    FirstPerson,
}
impl Angle {
    fn rotation(self) -> (f64, f64) {
        match self {
            Self::Back => (180., 0.),
            Self::Left => (-90., 0.),
            Self::Right | Self::Side => (90., 0.),
            Self::ThreeQuarter => (45., 12.),
            Self::Top => (0., 90.),
            Self::Low => (0., -12.),
            _ => (0., 0.),
        }
    }
}
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct FrameArgs {
    entity: Option<String>,
    name: Option<String>,
    tag: Option<String>,
    ridden: Option<bool>,
    hold: Option<bool>,
    hide_hud: Option<bool>,
    player: Option<bool>,
    block: Option<[i32; 3]>,
    to: Option<[i32; 3]>,
    center: Option<Point>,
    radius: Option<f64>,
    size: Option<Point>,
    yaw: Option<f64>,
    angles: Option<Vec<Angle>>,
    fill: Option<f64>,
    follow_seconds: Option<f64>,
    inline: Option<bool>,
}
#[derive(Clone, Copy)]
struct Bounds {
    center: Point,
    size: Point,
    yaw: f64,
    axis_aligned: bool,
}
#[derive(Clone, Copy)]
struct View {
    pos: Point,
    yaw: f64,
    pitch: f64,
    fov: f64,
    aspect: f64,
}
struct Projection {
    fill: f64,
    cut: bool,
}
impl View {
    fn axes(self) -> [Point; 3] {
        let (s, c) = self.yaw.to_radians().sin_cos();
        let (p, q) = self.pitch.to_radians().sin_cos();
        [[c, 0., s], [-s * p, q, c * p], [-s * q, -p, c * q]]
    }
    fn project(self, b: Bounds) -> Projection {
        let axes = self.axes();
        let (s, c) = if b.axis_aligned {
            (0., 1.)
        } else {
            b.yaw.to_radians().sin_cos()
        };
        let tan = (self.fov.to_radians() / 2.).tan();
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        let mut cut = false;
        for mask in 0..8 {
            let [x, y, z] = from_fn(|i| b.size[i] * if mask & (1 << i) == 0 { -0.5 } else { 0.5 });
            let v = offset(
                offset(b.center, [x * c - z * s, y, x * s + z * c], 1.),
                self.pos,
                -1.,
            );
            let depth = dot(v, axes[2]);
            cut |= depth < 0.05;
            for i in 0..2 {
                let u =
                    dot(v, axes[i]) / depth.max(0.05) / tan / if i == 0 { self.aspect } else { 1. };
                cut |= u.abs() > 1.;
                lo[i] = lo[i].min(u);
                hi[i] = hi[i].max(u);
            }
        }
        Projection {
            fill: (hi[0] - lo[0]).max(hi[1] - lo[1]) / 2.,
            cut,
        }
    }
    // Move along the optical axis until the closest corners fit on both axes.
    fn fit(mut self, b: Bounds, fill: f64) -> Self {
        let dir = self.axes()[2];
        let (mut near, mut far) = (0., 256.);
        for _ in 0..24 {
            let d = (near + far) / 2.;
            self.pos = offset(b.center, dir, -d);
            let p = self.project(b);
            if p.cut || p.fill > fill {
                near = d
            } else {
                far = d
            }
        }
        self.pos = offset(b.center, dir, -far);
        self
    }
}

struct Subject {
    selector: Option<String>,
    facing: &'static str,
    visual: bool,
    fixed_yaw: Option<f64>,
    id: String,
    bounds: Bounds,
    lift: f64,
    blocks: Option<[[i32; 3]; 2]>,
    source: &'static str,
}
impl Subject {
    fn read(&self, w: &World) -> Result<Bounds> {
        let Some(sel) = &self.selector else {
            return Ok(self.bounds);
        };
        let t = w
            .targets(sel)?
            .into_iter()
            .find(|t| t.unique_id == self.id)
            .ok_or_else(|| Error::msg("Subject moved out of selection."))?;
        Ok(Bounds {
            center: offset(t.position, [0., 1., 0.], self.lift),
            yaw: self.fixed_yaw.unwrap_or(t.yaw),
            ..self.bounds
        })
    }
}

// Test the positive faces of the live collision box in entity-relative coordinates.
fn extent(w: &World, sel: &str, vertical: bool) -> Result<Option<f64>> {
    let (mut lo, mut hi) = (0., 8.);
    for _ in 0..9 {
        let mid = (lo + hi) / 2.;
        let pos = if vertical {
            format!("~ ~{mid} ~")
        } else {
            format!("~{mid} ~ ~")
        };
        if w.test(&format!(
            "execute as {sel} at @s positioned {pos} run testfor @s[dx=0,dy=0,dz=0]"
        ))? {
            lo = mid
        } else {
            hi = mid
        }
    }
    if lo == 0. || hi == 8. {
        return Ok(None);
    }
    Ok(Some(hi))
}
impl FrameArgs {
    fn subject(&self, w: &World) -> Result<Subject> {
        let player = self.player.unwrap_or(false);
        if [
            player,
            self.entity.is_some(),
            self.block.is_some(),
            self.center.is_some(),
        ]
        .into_iter()
        .filter(|v| *v)
        .count()
            != 1
            || self.to.is_some() && self.block.is_none()
            || self.radius.is_some() && self.size.is_some()
        {
            bail!(
                "Choose one of player, entity, block or center. Use to with block and only one size override."
            )
        }
        if self.entity.is_none()
            && (self.name.is_some() || self.tag.is_some() || self.ridden.unwrap_or(false))
        {
            bail!("name, tag and ridden need an entity type.");
        }
        if player && self.yaw.is_some() {
            bail!("Player views use the player’s own rotation. Omit yaw.")
        }
        let mut b = Bounds {
            center: self.center.unwrap_or_default(),
            size: [1.; 3],
            yaw: self.yaw.unwrap_or_default(),
            axis_aligned: self.block.is_some(),
        };
        let mut subject = Subject {
            selector: None,
            facing: if player { "player" } else { "unverified" },
            visual: false,
            fixed_yaw: self.yaw,
            id: String::new(),
            bounds: b,
            lift: 0.,
            blocks: None,
            source: "manual",
        };
        let manual = self.size.or(self.radius.map(|r| [2. * r; 3]));
        if let Some(a) = self.block {
            let end = match self.to {
                Some(to) => to,
                None => facing::partner(w, a)?.unwrap_or(a),
            };
            subject.visual = manual.is_none();
            let lo = from_fn(|i| a[i].min(end[i]));
            let hi = from_fn(|i| a[i].max(end[i]));
            subject.blocks = Some([lo, hi]);
            b.size = from_fn(|i| hi[i] as f64 - lo[i] as f64 + 1.);
            b.center = from_fn(|i| lo[i] as f64 + b.size[i] / 2.);
            subject.source = if self.to.is_none() && end != a {
                "matching block parts"
            } else {
                "block bounds"
            };
            let [x, y, z] = a;
            if self.yaw.is_none() {
                (b.yaw, subject.facing) = facing::block(w, lo, b.center)?;
            } else {
                subject.facing = "unverified";
            }
            if a == end
                && manual.is_none()
                && w.test(&format!("testforblock {x} {y} {z} flower_pot"))?
            {
                b.size = [0.375; 3];
                b.center[1] = y as f64 + 0.1875;
                subject.source = "flower pot model";
            }
        } else if player || self.entity.is_some() {
            let kind = self
                .entity
                .as_deref()
                .unwrap_or("player")
                .trim_start_matches("minecraft:");
            if kind == "player" && !player {
                bail!("Use player: true to photograph the player.")
            }
            if kind.split(':').any(str::is_empty)
                || kind.matches(':').count() > 1
                || !kind.bytes().all(|c| {
                    c.is_ascii_lowercase()
                        || c.is_ascii_digit()
                        || matches!(c, b'_' | b':' | b'.' | b'-')
                })
            {
                bail!("entity must be a type name or namespace:type.")
            }
            let sel = if player {
                "@s".to_owned()
            } else {
                let mut filters = format!("type={kind}");
                for (key, value) in [("name", &self.name), ("tag", &self.tag)] {
                    if let Some(text) = value {
                        filters.push_str(&format!(",{key}={}", crate::bridge::quoted(text)?));
                    }
                }
                if self.ridden.unwrap_or(false) {
                    let me = w
                        .targets("@s")?
                        .into_iter()
                        .next()
                        .ok_or_else(|| Error::msg("No local rider."))?;
                    let candidates = w.targets(&format!("@e[{filters},r=5]"))?;
                    let near: Vec<_> = candidates
                        .iter()
                        .filter(|t| {
                            let [x, y, z] = offset(me.position, t.position, -1.);
                            x.hypot(z) < 1.3 && (0.0..=4.5).contains(&y)
                        })
                        .collect();
                    if near.len() != 1 {
                        bail!(
                            "Expected one matching mount below the player. Narrow the selection with tag or name."
                        )
                    }
                    filters.push_str(",r=5");
                    let selector = format!("@e[{filters},c=1]");
                    if !w
                        .targets(&selector)?
                        .first()
                        .is_some_and(|t| t.unique_id == near[0].unique_id)
                    {
                        bail!("Nearest entity differs from the inferred mount. Use a tag or name.")
                    }
                    selector
                } else {
                    format!("@e[{filters},c=1]")
                }
            };
            subject.id = w
                .targets(&sel)?
                .first()
                .ok_or_else(|| Error::msg("No matching subject."))?
                .unique_id
                .clone();
            if manual.is_none() {
                if player {
                    b.size = [0.75, 1.9, 0.8];
                    subject.source = "standing player model";
                } else {
                    subject.visual = kind.contains(':');
                    let (width, height) = if kind == "ender_dragon" {
                        (16., 8.)
                    } else {
                        match (extent(w, &sel, false)?, extent(w, &sel, true)?) {
                            (Some(half), Some(tall)) => (2. * half, tall),
                            _ => {
                                subject.visual = true;
                                (1., 2.)
                            }
                        }
                    };
                    subject.source = match kind {
                        "horse" | "donkey" | "mule" | "chicken" => {
                            "selector collision box with estimated model proportions"
                        }
                        "ender_dragon" => "estimated dragon bounds",
                        _ if subject.visual => "background comparison",
                        _ => "selector collision box",
                    };
                    // Visible heads, tails and wings extend beyond the collision box.
                    b.size = match kind {
                        "horse" | "donkey" | "mule" => [width * 0.85, height * 1.3, width * 1.85],
                        "chicken" => [width, height * 1.03, width * 1.5],
                        "wolf" => [width, height * 1.15, width * 2.],
                        _ => [width, height, width],
                    };
                }
            }
            subject.selector = Some(sel);
        } else if manual.is_none() {
            bail!("center needs radius or size.")
        }
        if let Some(size) = manual {
            b.size = size;
            subject.source = "manual";
        }
        if b.size.iter().any(|v| !(0.05..=64.).contains(v)) {
            bail!("Each dimension must be 0.05 to 64 blocks.")
        }
        subject.lift = b.size[1] / 2. - if player { 1.62 } else { 0. };
        subject.bounds = b;
        Ok(subject)
    }
}

fn clear(w: &World, subject: &Subject, v: View, b: Bounds) -> Result<bool> {
    let delta = offset(b.center, v.pos, -1.);
    // Traverse voxel boundaries so even a corner of an intervening wall counts.
    let mut cell = v.pos.map(|x| x.floor() as i32);
    let target = b.center.map(|x| x.floor() as i32);
    let step = delta.map(|d| d.signum() as i32);
    let stride = delta.map(|d| 1. / d.abs());
    let mut next: Point = from_fn(|i| {
        if cell[i] == target[i] {
            return f64::INFINITY;
        }
        let edge = cell[i] as f64 + if step[i] > 0 { 1. } else { 0. };
        (edge - v.pos[i]) / delta[i]
    });
    let mut cells = vec![];
    // A fitted view is at most 256 blocks from the centre.
    for i in 0..512 {
        if subject
            .blocks
            .is_some_and(|[lo, hi]| (0..3).all(|k| (lo[k]..=hi[k]).contains(&cell[k])))
        {
            if i == 0 && b.size.iter().any(|&side| side >= 1.) {
                return Ok(false);
            }
            break;
        }
        cells.push(cell);
        if cell == target {
            break;
        }
        let crossing = next.into_iter().fold(f64::INFINITY, f64::min);
        for axis in 0..3 {
            if next[axis] == crossing {
                cell[axis] = cell[axis].saturating_add(step[axis]);
                next[axis] = if cell[axis] == target[axis] {
                    f64::INFINITY
                } else {
                    next[axis] + stride[axis]
                };
            }
        }
        if i == 511 {
            return Ok(false);
        }
    }
    for group in cells.chunks(12) {
        let mut cmd = String::from("execute");
        for [x, y, z] in group {
            cmd.push_str(&format!(" if block {x} {y} {z} air"))
        }
        cmd.push_str(" run testfor @s");
        if !w.test(&cmd)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn compose(
    w: &World,
    s: &Subject,
    b: Bounds,
    angle: Angle,
    aspect: f64,
    fill: f64,
    notes: &mut Vec<String>,
) -> Result<View> {
    let (turn, pitch) = angle.rotation();
    for (shift, rise, fov) in [
        (0., 0., 35.),
        (0., 0., 55.),
        (0., 0., 80.),
        (20., 10., 65.),
        (-20., 10., 65.),
        (0., 30., 75.),
        (45., 15., 85.),
        (-45., 15., 85.),
        (0., 0., 105.),
    ] {
        let view = View {
            pos: b.center,
            yaw: b.yaw + turn + shift + 180.,
            pitch: (pitch + rise).min(90.),
            aspect,
            fov,
        }
        .fit(b, fill);
        if clear(w, s, view, b)? {
            if fov != 35. {
                notes.push(format!("Blocked view. Shifted yaw by {shift} degrees and pitch by {rise}, using {fov} degree FOV."))
            }
            return Ok(view);
        }
    }
    bail!("No clear camera position after nine attempts.")
}
impl View {
    fn apply(self, w: &World, ease: bool) -> Result<()> {
        let [x, y, z] = self.pos.map(number);
        let transition = if ease { " ease 0.16 linear" } else { "" };
        w.command(&format!(
            "camera @s set minecraft:free{transition} pos {x} {y} {z} rot {} {}",
            number(self.pitch),
            number(self.yaw)
        ))?;
        Ok(())
    }
}
impl Session {
    pub(crate) fn camera_frame(&mut self, args: FrameArgs) -> Result<Vec<Content>> {
        let angles =
            args.angles
                .as_deref()
                .unwrap_or(&[Angle::Front, Angle::ThreeQuarter, Angle::Side]);
        let fill = args.fill.unwrap_or(0.6);
        let follow = args.follow_seconds.unwrap_or_default();
        if angles.is_empty()
            || angles.len() > 8
            || !(0.3..=0.85).contains(&fill)
            || !(0.0..=30.).contains(&follow)
        {
            bail!("Use 1 to 8 angles, fill 0.3 to 0.85 and follow_seconds up to 30.")
        }
        if follow > 0.
            && (args.block.is_some()
                || args.center.is_some()
                || angles.len() != 1
                || angles.contains(&Angle::FirstPerson))
        {
            bail!("Follow needs a player or entity and one external angle.")
        }
        if self.camera.is_some() {
            bail!("Release camera_play before framing.")
        }
        let w = self.ensure_world()?;
        let s = args.subject(&w)?;
        self.with_clean_capture(|session| {
            session.capture_angles(&args, angles, fill, follow, &w, s)
        })
    }

    fn capture_angles(
        &mut self,
        args: &FrameArgs,
        angles: &[Angle],
        fill: f64,
        follow: f64,
        w: &World,
        mut s: Subject,
    ) -> Result<Vec<Content>> {
        let pid = self.running_pid()?;
        let window = self.game_window(pid)?;
        let [width, height] = window.physical();
        let aspect = width as f64 / height as f64;
        let mut shots = vec![];
        let mut images = vec![];
        let mut report = vec![
            "Block checks cover the centre ray. Projection uses the commanded camera and post-capture bounds.".to_owned(),
        ];
        if args.ridden.unwrap_or(false) {
            report.push("Mount inferred from the single matching entity below the player.".into());
        }
        let hold = facing::Hold::start(w, &mut s, args, &mut report)?;
        let flying = args
            .entity
            .as_deref()
            .is_some_and(|kind| kind.trim_start_matches("minecraft:") == "ender_dragon");
        if s.facing == "unverified" && follow == 0. && s.selector.is_some() {
            s.fixed_yaw = Some(args.yaw.unwrap_or(0.));
        }
        let setup = Setup {
            world: w,
            subject: &s,
            window: &window,
            hold: hold.as_ref(),
            aspect,
            fill,
            follow,
            flying,
        };
        let mut hidden = false;
        let outcome = (|| -> Result<()> {
            if let Some(pose) = &hold {
                report.push("The server held the selected mob by teleporting it in place. Commands expose yaw but no separate rendered body rotation.".into());
                w.command(&pose.command)?;
                thread::sleep(Duration::from_millis(2100));
            }
            for &angle in angles {
                let hide = args.hide_hud.unwrap_or(angle != Angle::FirstPerson);
                if hide != hidden {
                    w.command(if hide { "hud @s hide" } else { "hud @s reset" })?;
                    hidden = hide;
                }
                let path = self.install.agent_dir().join("screenshots").join(format!(
                    "frame-{}-{}.png",
                    unix_millis(self.clock.wall()),
                    shots.len()
                ));
                let inline = args.inline.unwrap_or(true).then_some(960);
                let (shot, png) = setup.capture(self, angle, &path, inline)?;
                shots.push(shot);
                images.extend(png);
            }
            Ok(())
        })();
        let released = hold.map(|pose| pose.release(w)).transpose();
        let clear = w.command("camera @s clear");
        let reset = w.command("camera @s fov_clear");
        if hidden {
            w.command("hud @s reset")?;
        }
        released?;
        clear?;
        reset?;
        outcome?;
        facing::reconcile(&mut shots);
        let mut result = vec![Content::json(
            &json!({"shots":shots,"source":s.source,"notes":report}),
        )];
        result.extend(images.into_iter().map(Content::Png));
        Ok(result)
    }
}

struct Setup<'a> {
    world: &'a World,
    subject: &'a Subject,
    window: &'a Window,
    hold: Option<&'a facing::Hold>,
    aspect: f64,
    fill: f64,
    follow: f64,
    flying: bool,
}

impl Setup<'_> {
    // querytarget reports logical yaw. The renderer can still be turning the body.
    // Check its silhouette from straight ahead after a held off-axis exposure.
    fn front_check(
        &self,
        session: &mut Session,
        path: &Path,
        b: Bounds,
        v: View,
    ) -> Result<Option<f64>> {
        let view = View {
            yaw: b.yaw + 180.,
            pitch: 0.,
            ..v
        }
        .fit(b, if self.subject.visual { 0.23 } else { self.fill });
        if !clear(self.world, self.subject, view, b)? {
            return Ok(None);
        }
        view.apply(self.world, false)?;
        thread::sleep(Duration::from_millis(180));
        let check = path.with_extension("pose.png");
        let result = session
            .capture(self.window, &check, None)
            .and_then(|_| silhouette::measure(&check, false));
        let _ = std::fs::remove_file(&check);
        Ok(result?.map(|shape| shape.symmetry))
    }

    fn capture(
        &self,
        session: &mut Session,
        angle: Angle,
        path: &Path,
        inline: Option<u32>,
    ) -> Result<(serde_json::Value, Option<Vec<u8>>)> {
        let Self {
            world: w,
            subject: s,
            window,
            hold,
            aspect,
            fill,
            follow,
            flying,
        } = *self;
        let mut notes = Vec::new();
        if angle == Angle::FirstPerson {
            w.command("camera @s fov_clear")?;
            w.command("camera @s set minecraft:first_person")?;
            thread::sleep(Duration::from_millis(300));
            let png = session.capture(window, path, inline)?;
            return Ok((
                json!({
                    "angle": angle, "facing":"player", "path": path, "fill": null, "cut_off": null,
                    "blocked": null, "notes": ["Player view has no external framing target."]
                }),
                png,
            ));
        }
        let mut b = s.read(w)?;
        let mut estimate: Option<Bounds> = None;
        let visual = s.visual && follow == 0.;
        let mut v = compose(
            w,
            s,
            b,
            angle,
            aspect,
            if visual {
                if s.blocks.is_some() { 0.36 } else { 0.23 }
            } else {
                fill
            },
            &mut notes,
        )?;
        w.command(&format!("camera @s fov_set {}", v.fov))?;
        v.apply(w, false)?;
        if follow > 0. {
            let held = v.follow(w, s, angle, fill, follow)?;
            if held > 0 {
                notes.push(format!("Held the last view for {held} blocked updates."));
            }
        }
        for attempt in 0..2 {
            if flying && follow == 0. {
                // The boss moves while the ray is being tested. Apply the same offset
                // at its current location in the game's own command tick.
                let latest = s.read(w)?;
                v = v.fit(latest, fill);
                if !clear(w, s, v, latest)? {
                    bail!("Flying subject moved behind a block.")
                }
                let [x, y, z] = offset(v.pos, latest.center, -1.);
                let sel = s
                    .selector
                    .as_deref()
                    .ok_or_else(|| Error::msg("Missing flying subject."))?;
                w.command(&format!(
                    "execute at {sel} run camera @s set minecraft:free pos ~{} ~{} ~{} rot {} {}",
                    number(x),
                    number(y + s.lift),
                    number(z),
                    number(v.pitch),
                    number(v.yaw)
                ))?;
                if attempt == 0 {
                    notes.push("Camera offset applied at the flying subject on the command tick. Position is estimated.".into());
                }
            }
            thread::sleep(Duration::from_millis(if flying { 60 } else { 300 }));
            if let Some(pose) = hold {
                w.command(&pose.command)?;
            }
            let png = session.capture(window, path, inline)?;
            b = s.read(w)?;
            if let Some(estimated) = estimate {
                b.size = estimated.size;
                if s.blocks.is_some() {
                    b.center = estimated.center;
                }
            }
            let mut p = v.project(b);
            let mut measured = false;
            let check_front = hold.is_some() && angle == Angle::Front;
            let shape = if visual || check_front || flying {
                silhouette::measure(path, s.blocks.is_some())?
            } else {
                None
            };

            let turned = if hold.is_some() {
                let current = w.targets(
                    s.selector
                        .as_deref()
                        .ok_or_else(|| Error::msg("Missing held subject."))?,
                )?;
                !current
                    .iter()
                    .any(|t| t.unique_id == s.id && yaw_delta(t.yaw, b.yaw).abs() < 3.)
            } else {
                false
            };
            let front_symmetry = if check_front {
                shape.as_ref().map(|v| v.symmetry)
            } else if hold.is_some() {
                self.front_check(session, path, b, v)?
            } else {
                None
            };
            let asymmetric = hold.is_some() && front_symmetry.is_none_or(|score| score < 0.80);
            if flying
                && follow == 0.
                && let Some(observed) = &shape
            {
                p.fill = observed.fill;
                p.cut = observed.cut;
                measured = true;
            }
            if visual {
                if let Some(shape) = shape {
                    let (observed, shift) = (shape.fill, shape.shift);
                    measured = true;
                    if attempt == 0 {
                        let distance = crate::world::distance(v.pos, b.center);
                        let height = 2. * distance * (v.fov.to_radians() / 2.).tan();
                        let factor = (observed / p.fill).clamp(0.5, 6.);
                        b.size = b.size.map(|v| v * factor);

                        b.center = offset(b.center, v.axes()[1], shift * height);
                        if s.blocks.is_some() {
                            b.center =
                                offset(b.center, v.axes()[0], -shape.horizontal * height * aspect);
                        }
                        estimate = Some(b);
                        notes.push(format!("Wide view measured {:.0}% against the background. Adjusted size and centre once.",observed*100.));
                    }
                    p.fill = observed;
                    p.cut = shape.cut;
                } else {
                    notes.push("Background did not separate from the subject. Fill is a projection estimate.".into());
                }
            }
            let blocked = !clear(w, s, v, b)?;
            if attempt == 0
                && (asymmetric
                    || turned
                    || visual
                    || blocked
                    || p.cut
                    || (p.fill - fill).abs() > 0.08)
            {
                if turned || asymmetric {
                    notes.push("Pose readback or front silhouette disagreed. Let the body settle for one retry.".into());
                    thread::sleep(Duration::from_millis(800));
                } else if !visual {
                    notes.push("Reframed once after checking the new subject position.".into());
                }
                v = compose(w, s, b, angle, aspect, fill, &mut notes)?;
                w.command(&format!("camera @s fov_set {}", v.fov))?;
                v.apply(w, false)?;
                continue;
            }

            let mut facing = s.facing;
            let off_axis = yaw_delta(v.yaw, b.yaw + angle.rotation().0 + 180.).abs() > 3.;
            if turned || asymmetric || blocked || p.cut || off_axis {
                facing = "unverified";
                notes.push(
                    "Could not confirm the pose and full view. Labelled by camera bearing.".into(),
                );
            }
            let label = if facing == "unverified" {
                json!(format!("{:.1}°", (v.yaw - 180.).rem_euclid(360.)))
            } else {
                json!(angle)
            };
            return Ok((
                json!({
                    "angle": label, "facing": facing, "measurement": if measured {"pixels"} else {"projection"},
                    "path": path, "fill": p.fill, "cut_off": p.cut,
                    "blocked": blocked, "position": v.pos, "yaw": v.yaw, "pitch": v.pitch,
                    "fov": v.fov, "size": b.size, "notes": notes,
                    "front_symmetry":front_symmetry
                }),
                png,
            ));
        }

        bail!("Camera did not return a still.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::bridge::fake::game;

    #[test]
    fn room_wall_changes_lens_and_solid_room_fails() {
        let (world, _) = game(|cmd| {
            assert!(cmd.starts_with("execute if block"));
            json!({"statusCode": i32::from(cmd.contains(" 0 1 3 air"))})
        });
        let args: FrameArgs =
            serde_json::from_value(json!({"block":[0,0,0],"to":[0,1,0],"yaw":0})).unwrap();
        let subject = args.subject(&world).unwrap();
        let mut notes = Vec::new();
        let view = compose(
            &world,
            &subject,
            subject.bounds,
            Angle::Front,
            1.7,
            0.6,
            &mut notes,
        )
        .unwrap();
        assert!(view.pos[2] < 3.);
        assert!(!notes.is_empty());
        let (solid, seen) = game(|_| json!({"statusCode":1}));
        assert!(
            compose(
                &solid,
                &subject,
                subject.bounds,
                Angle::Front,
                1.7,
                0.6,
                &mut notes
            )
            .is_err()
        );
        assert_eq!(seen.lock().unwrap().len(), 9);
    }

    #[test]
    fn reversed_corners_and_effect_radius_give_world_bounds() {
        let (world, _) = game(|_| panic!("no entity lookup"));
        let args: FrameArgs =
            serde_json::from_value(json!({"block":[11,1,3],"to":[0,0,3],"yaw":0})).unwrap();
        let subject = args.subject(&world).unwrap();
        assert_eq!(subject.bounds.size, [12., 2., 1.]);
        assert_eq!(subject.bounds.center, [6., 1., 3.5]);
        let args: FrameArgs = serde_json::from_value(json!({"center":[0,1,2],"radius":3})).unwrap();
        assert_eq!(args.subject(&world).unwrap().bounds.size, [6.; 3]);
    }

    #[test]
    fn tight_dimension_fits_rotated_and_tall_bounds() {
        for size in [[12., 3., 2.], [0.375; 3], [1., 2., 1.]] {
            let bounds = Bounds {
                center: [-1., -59., 8.],
                size,
                yaw: 37.,
                axis_aligned: false,
            };
            for aspect in [0.6, 1., 16. / 9.] {
                for angle in [
                    Angle::Front,
                    Angle::ThreeQuarter,
                    Angle::Side,
                    Angle::Top,
                    Angle::Low,
                ] {
                    let (turn, pitch) = angle.rotation();
                    let view = View {
                        pos: [0.; 3],
                        yaw: bounds.yaw + 180. + turn,
                        pitch,
                        aspect,
                        fov: 35.,
                    }
                    .fit(bounds, 0.6);
                    let p = view.project(bounds);
                    assert!(!p.cut);
                    assert!((p.fill - 0.6).abs() < 0.001);
                    let moved = Bounds {
                        center: offset(bounds.center, view.axes()[0], 40.),
                        ..bounds
                    };
                    assert!(view.project(moved).cut);
                }
            }
        }
    }
}
