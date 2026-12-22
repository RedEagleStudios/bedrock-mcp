use super::*;
use crate::{
    world::{distance, vanilla::parse_testforblock},
    ws::uuid,
};
use std::sync::mpsc;

// Restrict the search to one complementary part. Never flood-fill a wall
// of identical blocks. Display names are hints, each id/state is tested.
pub(super) fn partner(w: &World, at: [i32; 3]) -> Result<Option<[i32; 3]>> {
    let [x, y, z] = at;
    let reply = w.raw(&format!("testforblock {x} {y} {z} air"))?;
    let name = reply["statusMessage"]
        .as_str()
        .and_then(parse_testforblock)
        .unwrap_or_default()
        .to_ascii_lowercase()
        .replace(' ', "_");
    let kind = match name.as_str() {
        "oak_door" => "wooden_door",
        n if n.ends_with("_bed") => "bed",
        n => n
            .strip_prefix("tile.")
            .and_then(|n| n.strip_suffix(".name"))
            .unwrap_or(n),
    };
    if kind.is_empty()
        || !kind.bytes().all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b':' | b'.' | b'-')
        })
    {
        return Ok(None);
    }
    let matches = |[a, b, c]: [i32; 3], state: &str| {
        w.test(&format!("testforblock {a} {b} {c} {kind} [{state}]"))
    };
    let adjacent = |dx: i32, dy: i32, dz: i32| {
        [
            x.saturating_add(dx),
            y.saturating_add(dy),
            z.saturating_add(dz),
        ]
    };
    if kind == "bed" {
        let head = matches(at, "\"head_piece_bit\"=true")?;
        let sign = if head { -1 } else { 1 };
        for (i, (dx, dz)) in [(0, 1), (-1, 0), (0, -1), (1, 0)].into_iter().enumerate() {
            let direction = format!("\"direction\"={i}");
            if matches(at, &direction)? {
                let other = adjacent(sign * dx, 0, sign * dz);
                return Ok(
                    matches(other, &format!("{direction},\"head_piece_bit\"={}", !head))?
                        .then_some(other),
                );
            }
        }
    } else if matches!(kind, "chest" | "trapped_chest") {
        for (dir, dx, dz) in [
            ("north", 1, 0),
            ("south", 1, 0),
            ("east", 0, 1),
            ("west", 0, 1),
        ] {
            let state = format!("\"minecraft:cardinal_direction\"=\"{dir}\"");
            if matches(at, &state)? {
                let mut found = None;
                for side in [-1, 1] {
                    let other = adjacent(dx * side, 0, dz * side);
                    if matches(other, &state)? {
                        if found.is_some() {
                            return Ok(None);
                        }
                        found = Some(other);
                    }
                }
                return Ok(found);
            }
        }
    } else if kind.ends_with("_door")
        || matches!(
            kind,
            "large_fern"
                | "tall_grass"
                | "sunflower"
                | "peony"
                | "rose_bush"
                | "lilac"
                | "double_plant"
        )
        || kind.contains(':')
    {
        for upper in [false, true] {
            if matches(at, &format!("\"upper_block_bit\"={upper}"))? {
                let other = adjacent(0, if upper { -1 } else { 1 }, 0);
                return Ok(
                    matches(other, &format!("\"upper_block_bit\"={}", !upper))?.then_some(other)
                );
            }
        }
    }
    Ok(None)
}

pub(super) fn block(world: &World, at: [i32; 3], center: Point) -> Result<(f64, &'static str)> {
    let [x, y, z] = at;
    let prefix = format!("testforblock {x} {y} {z}");
    let reply = world.raw(&format!("{prefix} air"))?;
    if reply["statusCode"] == 0 && center == at.map(|v| v as f64 + 0.5) {
        bail!("The selected block is air. Use center and radius for an effect.");
    }
    let name = reply["statusMessage"]
        .as_str()
        .and_then(parse_testforblock)
        .unwrap_or_default()
        .to_ascii_lowercase()
        .replace(' ', "_");
    if name.is_empty() && reply["statusCode"] != 0 {
        // A localized name cannot safely establish a directional state.
        return Ok((0., "unverified"));
    }
    let kind = match name.as_str() {
        "oak_door" => "wooden_door",
        "item_frame" => "frame",
        "glow_item_frame" => "glow_frame",
        other => other,
    };
    let test = |key: &str, v: &str| world.test(&format!("{prefix} {kind} [\"{key}\"={v}]"));
    let valid = !kind.is_empty() && kind.bytes().all(|c| c.is_ascii_lowercase() || c == b'_');
    if valid
        && (kind.ends_with("_door")
            || matches!(
                kind,
                "furnace" | "blast_furnace" | "smoker" | "chest" | "trapped_chest" | "ender_chest"
            ))
    {
        for (direction, yaw) in [
            ("south", 0.),
            ("west", 90.),
            ("north", 180.),
            ("east", -90.),
        ] {
            if test("minecraft:cardinal_direction", &format!("\"{direction}\""))? {
                // The closed door plane runs along its cardinal direction.
                // An open door pivots about its hinge, so do not claim a closed front.
                if kind.ends_with("_door") && test("open_bit", "true")? {
                    return Ok((yaw, "unverified"));
                }
                return Ok((
                    if kind.ends_with("_door") {
                        yaw + 90.
                    } else {
                        yaw
                    },
                    "block_state",
                ));
            }
        }
    } else if valid && kind.ends_with("_stairs") {
        for (index, yaw) in [90., -90., 180., 0.].into_iter().enumerate() {
            if test("weirdo_direction", &index.to_string())? {
                return Ok((yaw, "block_state"));
            }
        }
    } else if matches!(kind, "frame" | "glow_frame") {
        for (index, yaw) in [(2, 180.), (3, 0.), (4, 90.), (5, -90.)] {
            if test("facing_direction", &index.to_string())? {
                return Ok((yaw, "block_state"));
            }
        }
    } else {
        let p = world
            .targets("@s")?
            .first()
            .ok_or_else(|| Error::msg("Cannot locate player."))?
            .position;
        let yaw = (center[0] - p[0]).atan2(p[2] - center[2]).to_degrees();
        return Ok(((yaw / 90.).round() * 90., "player"));
    }
    Ok((0., "unverified"))
}

pub(super) struct Hold {
    tag: String,
    restore: String,
    stop: mpsc::Sender<()>,
    worker: thread::JoinHandle<Result<()>>,
    pub(super) command: String,
}

impl Hold {
    pub(super) fn start(
        w: &World,
        s: &mut Subject,
        args: &FrameArgs,
        notes: &mut Vec<String>,
    ) -> Result<Option<Self>> {
        let Some(kind) = args.entity.as_deref() else {
            return Ok(None);
        };
        let kind = kind.trim_start_matches("minecraft:");
        if args.ridden.unwrap_or(false)
            || args.hold == Some(false)
            || args.follow_seconds.unwrap_or_default() > 0.
            || args
                .angles
                .as_ref()
                .is_some_and(|a| a.iter().all(|v| *v == Angle::FirstPerson))
        {
            notes.push("Pose control disabled for this view.".into());
            return Ok(None);
        }
        // Vanilla selectors don't expose an attack target or passenger list. Never
        // move a ranged attacker, a flying boss or a mob near another actor.
        if !matches!(
            kind,
            "horse"
                | "donkey"
                | "mule"
                | "chicken"
                | "wolf"
                | "iron_golem"
                | "cow"
                | "pig"
                | "sheep"
                | "cat"
                | "rabbit"
                | "villager"
                | "villager_v2"
        ) && !kind.contains(':')
        {
            notes
                .push("Cannot rule out an active attack or special movement for this type.".into());
            return Ok(None);
        }
        let sel = s
            .selector
            .as_ref()
            .ok_or_else(|| Error::msg("Missing mob selector."))?;
        let before = s.read(w)?;
        thread::sleep(Duration::from_millis(150));
        let targets = w.targets(sel)?;
        let Some(target) = targets.first().filter(|t| t.unique_id == s.id) else {
            bail!("Subject changed before posing.")
        };
        if distance(before.center, offset(target.position, [0., 1., 0.], s.lift)) > 1.0 {
            notes.push("Fast-moving subject left alone.".into());
            return Ok(None);
        }
        let [x, y, z] = target.position.map(number);
        let nearby = w.targets(&format!("@e[x={x},y={y},z={z},r=5,type=!item]"))?;
        if nearby.len() != 1 || nearby[0].unique_id != s.id {
            notes
                .push("Nearby actor could be a rider or combat target. Left the mob alone.".into());
            return Ok(None);
        }
        let tag = format!("frame_{}", uuid().replace('-', ""));
        let tagged = format!("@e[tag={tag}]");
        w.command(&format!("tag {sel} add {tag}"))?;
        let result = (|| -> Result<Self> {
            let check = w.targets(&tagged)?;
            if check.len() != 1 || check[0].unique_id != s.id {
                bail!("Subject changed during selection.")
            }
            let yaw = args.yaw.unwrap_or(0.);
            let base = format!("execute as {tagged} at @s");
            let command = format!(
                "{base} unless entity @e[tag=!{tag},r=5,type=!item] run tp @s {x} {y} {z} {} ~",
                number(yaw)
            );
            let restore = format!("{base} run tp @s {x} {y} {z} {} ~", number(target.yaw));
            let (stop, rx) = mpsc::channel();
            let game = w.clone();
            let tick = command.clone();
            let worker = thread::Builder::new()
                .name("camera-pose".into())
                .spawn(move || {
                    for _ in 0..1200 {
                        if !matches!(
                            rx.recv_timeout(Duration::from_millis(1)),
                            Err(mpsc::RecvTimeoutError::Timeout)
                        ) {
                            return Ok(());
                        }
                        game.command(&tick)?;
                    }
                    bail!("Camera pose timed out.")
                })?;
            s.selector = Some(tagged.clone());
            s.fixed_yaw = Some(yaw);
            s.facing = "held";
            Ok(Self {
                tag: tag.clone(),
                command,
                restore,
                worker,
                stop,
            })
        })();
        if result.is_err() {
            w.command(&format!("tag {tagged} remove {tag}"))?;
        }
        result.map(Some)
    }

    pub(super) fn release(self, w: &World) -> Result<()> {
        let _ = self.stop.send(());
        let joined = self.worker.join();
        let restored = w.command(&self.restore);
        let removed = w.command(&format!("tag @e[tag={}] remove {}", self.tag, self.tag));
        restored?;
        removed?;
        joined.map_err(|_| Error::msg("Camera pose thread stopped unexpectedly."))?
    }
}

// A later side view cannot inherit a pose that failed elsewhere in the set.
// Preserve a directly checked front. Other views only have an indirect check.
pub(super) fn reconcile(shots: &mut [serde_json::Value]) {
    if !shots.iter().any(|shot| shot["facing"] == "unverified") {
        return;
    }
    for shot in shots {
        if shot["facing"] != "held" || shot["angle"] == "front" {
            continue;
        }
        if let Some(yaw) = shot["yaw"].as_f64() {
            shot["angle"] = json!(format!("{:.1}°", (yaw - 180.).rem_euclid(360.)));
            shot["facing"] = json!("unverified");
            if let Some(notes) = shot["notes"].as_array_mut() {
                notes.push(json!("The pose was unstable during this set. Using a camera bearing for off-axis views."));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::fake::game;

    #[test]
    fn unstable_sets_only_keep_directly_checked_front_names() {
        let mut shots = [
            json!({"facing":"held","angle":"front","yaw":180}),
            json!({"facing":"unverified","angle":"45.0°","yaw":225}),
            json!({"facing":"held","angle":"side","yaw":270,"notes":[]}),
        ];
        reconcile(&mut shots);
        assert_eq!(shots[0]["angle"], "front");
        assert_eq!(shots[2]["angle"], "90.0°");
        assert_eq!(shots[2]["facing"], "unverified");
    }

    #[test]
    fn pairs_only_complementary_halves_and_rejects_ambiguous_chests() {
        for (name, states, end) in [
            (
                "Oak Door",
                vec![
                    "0 1 2 wooden_door [\"upper_block_bit\"=false]",
                    "0 2 2 wooden_door [\"upper_block_bit\"=true]",
                ],
                Some([0, 2, 2]),
            ),
            (
                "Large Fern",
                vec![
                    "0 1 2 large_fern [\"upper_block_bit\"=true]",
                    "0 0 2 large_fern [\"upper_block_bit\"=false]",
                ],
                Some([0, 0, 2]),
            ),
            (
                "Red Bed",
                vec![
                    "0 1 2 bed [\"direction\"=0]",
                    "0 1 3 bed [\"direction\"=0,\"head_piece_bit\"=true]",
                ],
                Some([0, 1, 3]),
            ),
            (
                "Chest",
                vec!["chest [\"minecraft:cardinal_direction\"=\"north\"]"],
                None,
            ),
            (
                "Oak Door",
                vec!["0 1 2 wooden_door [\"upper_block_bit\"=false]"],
                None,
            ),
        ] {
            let (world, _) = game(
                move |line| json!({"statusCode":i32::from(!states.iter().any(|state|line.ends_with(state))),"statusMessage":format!("The block at 0,1,2 is {name} (expected: Air).")}),
            );
            assert_eq!(partner(&world, [0, 1, 2]).unwrap(), end);
        }
    }

    #[test]
    fn reads_block_state_before_assuming_a_front() {
        for (kind, state, expected) in [
            ("Furnace", "minecraft:cardinal_direction\"=\"west\"", 90.),
            ("Chest", "minecraft:cardinal_direction\"=\"east\"", -90.),
            (
                "Wooden Door",
                "minecraft:cardinal_direction\"=\"south\"",
                90.,
            ),
            ("Oak Stairs", "weirdo_direction\"=2", 180.),
            ("Item Frame", "facing_direction\"=4", 90.),
        ] {
            let (world, _) = game(move |line| {
                assert!(line.starts_with("testforblock 0 1 2 "));
                json!({"statusCode":i32::from(!line.contains(state)),"statusMessage":format!("The block at 0,1,2 is {kind} (expected: Air).")})
            });
            assert_eq!(
                block(&world, [0, 1, 2], [0.5, 1.5, 2.5]).unwrap(),
                (expected, "block_state")
            );
        }
    }

    #[test]
    fn only_the_selected_idle_subject_is_posed_and_restored() {
        for (hold, crowded) in [(true, false), (false, false), (true, true)] {
            let (world, seen) = game(move |line| {
                if line.starts_with("querytarget ") {
                    let mut targets =
                        vec![json!({"uniqueId":"3","position":{"x":1.5,"y":64,"z":2.5},"yRot":72})];
                    if crowded && line.contains("r=5,") {
                        targets.push(json!({"uniqueId":"4","position":{"x":1.5,"y":65,"z":2.5}}));
                    }
                    return json!({"statusCode":0,"details":json!(targets).to_string()});
                }
                json!({"statusCode":0})
            });
            let args: FrameArgs =
                serde_json::from_value(json!({"entity":"horse","hold":hold,"size":[1.,2.,2.]}))
                    .unwrap();
            let mut subject = args.subject(&world).unwrap();
            let pose = Hold::start(&world, &mut subject, &args, &mut Vec::new()).unwrap();
            assert_eq!(pose.is_some(), hold && !crowded);
            if let Some(pose) = pose {
                world.command(&pose.command).unwrap();
                pose.release(&world).unwrap();
                let commands = seen.lock().unwrap();
                assert!(
                    commands
                        .iter()
                        .any(|cmd| cmd.ends_with("run tp @s 1.5 64 2.5 72 ~"))
                );
                assert!(commands.last().unwrap().contains(" remove frame_"));
            } else {
                assert_eq!(subject.facing, "unverified");
                assert!(
                    seen.lock()
                        .unwrap()
                        .iter()
                        .all(|cmd| cmd.starts_with("querytarget "))
                );
            }
        }
    }
}
