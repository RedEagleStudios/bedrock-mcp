use super::{Session, observe::unix_millis};
use crate::{
    error::{Error, Result, bail},
    rpc::Content,
    world::{World, number},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    array::from_fn,
    thread,
    time::{Duration, Instant},
};

type Point = [f64; 3];
fn offset(a: Point, b: Point, t: f64) -> Point {
    from_fn(|i| a[i] + t * b[i])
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
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameArgs {
    entity: Option<String>,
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
fn extent(w: &World, sel: &str, vertical: bool) -> Result<f64> {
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
        bail!("Could not measure this entity. Supply size or radius.")
    }
    Ok(hi)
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
        let mut b = Bounds {
            center: self.center.unwrap_or_default(),
            size: [1.; 3],
            yaw: self.yaw.unwrap_or_default(),
            axis_aligned: self.block.is_some(),
        };
        let mut subject = Subject {
            selector: None,
            fixed_yaw: self.yaw,
            id: String::new(),
            bounds: b,
            lift: 0.,
            blocks: None,
            source: "manual",
        };
        let manual = self.size.or(self.radius.map(|r| [2. * r; 3]));
        if let Some(a) = self.block {
            let end = self.to.unwrap_or(a);
            let lo = from_fn(|i| a[i].min(end[i]));
            let hi = from_fn(|i| a[i].max(end[i]));
            subject.blocks = Some([lo, hi]);
            b.size = from_fn(|i| hi[i] as f64 - lo[i] as f64 + 1.);
            b.center = from_fn(|i| lo[i] as f64 + b.size[i] / 2.);
            subject.source = "block bounds";
            let [x, y, z] = a;
            if a == end && w.test(&format!("testforblock {x} {y} {z} air"))? {
                bail!("The selected block is air. Use center and radius for an effect.");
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
            if kind.is_empty()
                || !kind
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
            {
                bail!("entity must be a vanilla type name.")
            }
            let sel = if player {
                "@s".to_owned()
            } else {
                format!("@e[type={kind},c=1]")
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
                    let width = 2. * extent(w, &sel, false)?;
                    let height = extent(w, &sel, true)?;
                    subject.source = match kind {
                        "horse" | "donkey" | "mule" | "chicken" => {
                            "selector collision box with estimated model proportions"
                        }
                        _ => "selector collision box",
                    };
                    // Visible heads, tails and wings extend beyond the collision box.
                    b.size = match kind {
                        "horse" | "donkey" | "mule" => [width * 0.85, height * 1.3, width * 1.85],
                        "chicken" => [width, height * 1.03, width * 1.5],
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
    fn follow(
        &mut self,
        world: &World,
        subject: &Subject,
        angle: Angle,
        fill: f64,
        seconds: f64,
    ) -> Result<usize> {
        let start = Instant::now();
        let mut held = 0;
        for _ in 0..600 {
            if start.elapsed().as_secs_f64() >= seconds {
                break;
            }
            thread::sleep(Duration::from_millis(55));
            let bounds = subject.read(world)?;
            // Take the shortest turn across the yaw wrap and ease between samples.
            let desired = bounds.yaw + angle.rotation().0 + 180.;
            let turn = (desired - self.yaw + 180.).rem_euclid(360.) - 180.;
            let next = View {
                yaw: self.yaw + turn.clamp(-4., 4.),
                ..*self
            }
            .fit(bounds, fill);
            if clear(world, subject, next, bounds)? {
                next.apply(world, true)?;
                *self = next;
            } else {
                held += 1;
            }
        }
        Ok(held)
    }

    fn apply(self, w: &World, ease: bool) -> Result<()> {
        let [x, y, z] = self.pos.map(number);
        let transition = if ease { " ease 0.25 linear" } else { "" };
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
        let pid = self.running_pid()?;
        let window = self.game_window(pid)?;
        let [width, height] = window.physical();
        let aspect = width as f64 / height as f64;
        let mut shots = vec![];
        let mut images = vec![];
        let outcome = (|| -> Result<()> {
            for &angle in angles {
                let mut notes = vec![];
                let path = self.install.agent_dir().join("screenshots").join(format!(
                    "frame-{}-{}.png",
                    unix_millis(self.clock.wall()),
                    shots.len()
                ));
                let inline = args.inline.unwrap_or(true).then_some(960);
                if angle == Angle::FirstPerson {
                    w.command("camera @s fov_clear")?;
                    w.command("camera @s set minecraft:first_person")?;
                    thread::sleep(Duration::from_millis(300));
                    images.extend(self.capture(&window, &path, inline)?);
                    shots.push(json!({
                        "angle": angle, "path": path, "fill": null, "cut_off": null,
                        "blocked": null, "notes": ["Player view has no external framing target."]
                    }));
                    continue;
                }
                let mut b = s.read(&w)?;
                let mut v = compose(&w, &s, b, angle, aspect, fill, &mut notes)?;
                w.command(&format!("camera @s fov_set {}", v.fov))?;
                v.apply(&w, false)?;
                if follow > 0. {
                    let held = v.follow(&w, &s, angle, fill, follow)?;
                    if held > 0 {
                        notes.push(format!("Held the last view for {held} blocked updates."));
                    }
                }
                for attempt in 0..2 {
                    thread::sleep(Duration::from_millis(300));
                    let png = self.capture(&window, &path, inline)?;
                    b = s.read(&w)?;
                    let p = v.project(b);
                    let blocked = !clear(&w, &s, v, b)?;
                    if attempt == 0 && (blocked || p.cut || (p.fill - fill).abs() > 0.08) {
                        notes.push("Reframed once after checking the new subject position.".into());
                        v = compose(&w, &s, b, angle, aspect, fill, &mut notes)?;
                        w.command(&format!("camera @s fov_set {}", v.fov))?;
                        v.apply(&w, false)?;
                        continue;
                    }
                    images.extend(png);
                    shots.push(json!({
                        "angle": angle, "path": path, "fill": p.fill, "cut_off": p.cut,
                        "blocked": blocked, "position": v.pos, "yaw": v.yaw, "pitch": v.pitch,
                        "fov": v.fov, "size": b.size, "notes": notes
                    }));
                    break;
                }
            }
            Ok(())
        })();
        let clear = w.command("camera @s clear");
        let reset = w.command("camera @s fov_clear");
        clear?;
        reset?;
        outcome?;
        let mut result = vec![Content::json(
            &json!({"shots":shots,"source":s.source,"notes":["Projection uses the commanded camera and post-capture subject bounds. Block checks cover the centre ray only."]}),
        )];
        result.extend(images.into_iter().map(Content::Png));
        Ok(result)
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
            serde_json::from_value(json!({"block":[0,0,0],"to":[0,1,0]})).unwrap();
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
            serde_json::from_value(json!({"block":[11,1,3],"to":[0,0,3]})).unwrap();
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
