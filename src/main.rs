//! Follow a listener without seeking, rebuilding a queue or starting a player.
mod owntone;

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, BufRead};

type Volumes = BTreeMap<u64, u8>;
type Rooms = BTreeMap<u64, Option<bool>>;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    initial: u64,
    level: u8,
    outputs: BTreeSet<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    time: u64,
    presence: Rooms,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Change {
    Volume(u64, u8),
    Select(u64, bool),
}

struct Session {
    start: Start,
    volumes: Volumes,
    target: BTreeSet<u64>,
    candidate: BTreeSet<u64>,
    since: u64,
    last: Option<u64>,
}

impl Session {
    fn new(start: Start) -> Result<Self> {
        if !start.outputs.contains(&start.initial) || !(5..=100).contains(&start.level) {
            return Err("select an allowed initial output and a volume between 5 and 100".into());
        }
        let target = BTreeSet::from([start.initial]);
        Ok(Self {
            volumes: BTreeMap::from([(start.initial, start.level)]),
            start,
            candidate: target.clone(),
            target,
            since: 0,
            last: None,
        })
    }

    fn destinations(&self, rooms: &Rooms) -> BTreeSet<u64> {
        let mut occupied = BTreeSet::new();
        let mut uncertain = BTreeSet::new();
        for &id in &self.start.outputs {
            match rooms.get(&id).copied().flatten() {
                Some(true) => {
                    occupied.insert(id);
                }
                None if self.volumes.contains_key(&id) => {
                    uncertain.insert(id);
                }
                _ => {}
            }
        }
        if occupied.is_empty() {
            return occupied;
        }
        occupied.append(&mut uncertain);
        occupied
    }

    fn advance(&mut self, frame: Frame) -> Result<Vec<Change>> {
        let now = frame.time;
        if self.last.is_some_and(|t| now <= t)
            || frame
                .presence
                .keys()
                .any(|id| !self.start.outputs.contains(id))
        {
            return Err("time must increase and all outputs must be configured".into());
        }
        let gap = self.last.is_some_and(|t| now - t > 2);
        self.last = Some(now);
        let mut changes = vec![];
        let candidate = self.destinations(&frame.presence);
        if candidate.is_empty() {
            self.candidate.clear();
            return Ok(changes);
        }
        if gap || candidate != self.candidate {
            self.candidate = candidate;
            self.since = now;
        }
        if now - self.since < 3 {
            return Ok(changes);
        }
        if self.target != self.candidate {
            for &id in &self.candidate {
                self.volumes.entry(id).or_insert_with(|| {
                    changes.push(Change::Volume(id, 0));
                    changes.push(Change::Select(id, true));
                    0
                });
            }
            self.target.clone_from(&self.candidate);
            self.since = now;
            return Ok(changes);
        }
        let level = self.start.level;
        let step = level.div_ceil(5);
        // Raise the destination before decreasing any existing output.
        for (&id, volume) in &mut self.volumes {
            if self.target.contains(&id) && *volume < level {
                *volume = volume.saturating_add(step).min(level);
                changes.push(Change::Volume(id, *volume));
            }
        }
        if !self.target.iter().any(|id| self.volumes[id] > 0) {
            return Ok(changes);
        }
        self.volumes.retain(|&id, volume| {
            if self.target.contains(&id) {
                return true;
            }
            *volume = volume.saturating_sub(step);
            changes.push(Change::Volume(id, *volume));
            if *volume == 0 {
                changes.push(Change::Select(id, false));
            }
            *volume > 0
        });
        Ok(changes)
    }
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let live = args == ["--live"];
    if !args.is_empty() && !live {
        return Err("usage: follow-me-audio [--live]".into());
    }
    let mut lines = io::stdin().lock().lines();
    let start = lines.next().ok_or("missing session settings")??;
    let mut session = Session::new(serde_json::from_str(&start)?)?;
    let player = live.then(owntone::Player::connect).transpose()?;
    for line in lines {
        let frame: Frame = serde_json::from_str(&line?)?;
        if let Some(player) = &player {
            player.check(&session, frame.time)?;
        }
        let time = frame.time;
        let changes = session.advance(frame)?;
        if let Some(player) = &player {
            player.apply(&changes)?;
        }
        println!(
            "{}",
            serde_json::json!({"time":time,"changes":changes,"volumes":session.volumes})
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn session() -> Session {
        Session::new(Start {
            initial: 1,
            level: 25,
            outputs: BTreeSet::from([1, 2]),
        })
        .unwrap()
    }
    fn movement(time: u64) -> Frame {
        Frame {
            time,
            presence: Rooms::from([(1, Some(false)), (2, Some(true))]),
        }
    }

    #[test]
    fn stable_then_mute_before_select() {
        let mut s = session();
        for t in 0..3 {
            assert!(s.advance(movement(t)).unwrap().is_empty());
        }
        assert_eq!(
            s.advance(movement(3)).unwrap(),
            vec![Change::Volume(2, 0), Change::Select(2, true)]
        );
    }
    #[test]
    fn fade_keeps_sound_and_releases_old_output() {
        let mut s = session();
        for t in 0..=10 {
            let changes = s.advance(movement(t)).unwrap();
            assert_eq!(s.volumes.values().sum::<u8>(), 25);
            if t == 6 {
                assert_eq!(changes, vec![Change::Volume(2, 5), Change::Volume(1, 20)]);
            }
            if t == 10 {
                assert_eq!(changes.last(), Some(&Change::Select(1, false)));
            }
        }
        assert_eq!(s.volumes, Volumes::from([(2, 25)]));
    }
    #[test]
    fn unknown_preserves_a_selected_speaker() {
        let s = session();
        assert_eq!(
            s.destinations(&Rooms::from([(2, Some(true))])),
            BTreeSet::from([1, 2])
        );
    }
    #[test]
    fn silence_of_sensors_freezes_an_in_progress_fade() {
        let mut s = session();
        for t in 0..7 {
            s.advance(movement(t)).unwrap();
        }
        let before = s.volumes.clone();
        for time in 7..15 {
            s.advance(Frame {
                time,
                presence: Rooms::new(),
            })
            .unwrap();
        }
        assert_eq!(before, s.volumes);
    }
    #[test]
    fn gap_restarts_debounce() {
        let mut s = session();
        s.advance(movement(0)).unwrap();
        assert!(s.advance(movement(4)).unwrap().is_empty());
        assert!(s.advance(movement(5)).unwrap().is_empty());
    }
    #[test]
    fn refuse_bad_input() {
        let mut s = session();
        s.advance(movement(2)).unwrap();
        assert!(s.advance(movement(2)).is_err());
        assert!(
            s.advance(Frame {
                time: 3,
                presence: Rooms::from([(4, Some(true))])
            })
            .is_err()
        );
        assert!(
            Session::new(Start {
                initial: 1,
                level: 101,
                outputs: BTreeSet::from([1])
            })
            .is_err()
        );
    }
}
