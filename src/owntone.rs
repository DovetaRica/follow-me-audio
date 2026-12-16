use crate::{Change, Result, Session, Volumes};
use serde::Deserialize;
use serde_json::{Value, json};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn request(path: &str, body: Option<Value>) -> Result<Value> {
    let mut cmd = Command::new("curl");
    cmd.args([
        "-q",
        "--silent",
        "--fail",
        "--noproxy",
        "*",
        "--max-time",
        "2",
        "--max-filesize",
        "65536",
    ]);
    if let Some(data) = body {
        cmd.args([
            "-X",
            "PUT",
            "-H",
            "Content-Type: application/json",
            "--data-binary",
        ])
        .arg(data.to_string());
    }
    let response = cmd
        .arg(format!("http://127.0.0.1:3689/api{path}"))
        .output()?;
    if !response.status.success() {
        return Err("OwnTone request failed".into());
    }
    if response.stdout.is_empty() {
        return Ok(Value::Null);
    }
    Ok(serde_json::from_slice(&response.stdout)?)
}

#[derive(Deserialize)]
struct Output {
    id: String,
    selected: bool,
    volume: u8,
    needs_auth_key: bool,
    #[serde(rename = "type")]
    kind: String,
}

fn track() -> Result<u64> {
    let player = request("/player", None)?;
    if player["state"] != "play" {
        return Err("player is not playing".into());
    }
    player["item_id"]
        .as_u64()
        .ok_or_else(|| "missing item ID".into())
}

pub struct Player {
    item: u64,
}

impl Player {
    pub fn connect() -> Result<Self> {
        Ok(Self { item: track()? })
    }

    pub fn check(&self, session: &Session, time: u64) -> Result<()> {
        let data = request("/outputs", None)?;
        let outputs: Vec<Output> = serde_json::from_value(data["outputs"].clone())?;
        let mut active = Volumes::new();
        let mut ready = std::collections::BTreeSet::new();
        for out in outputs {
            let id = out.id.parse()?;
            if out.selected {
                active.insert(id, out.volume);
            }
            if out.kind == "AirPlay 2" && !out.needs_auth_key {
                ready.insert(id);
            }
        }
        if !session.start.outputs.is_subset(&ready)
            || active != session.volumes
            || self.item != track()?
        {
            return Err("track or output state changed, releasing control".into());
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        if time > now || now - time > 2 {
            return Err("stale live input".into());
        }
        Ok(())
    }

    pub fn apply(&self, changes: &[Change]) -> Result<()> {
        for change in changes {
            let (id, body) = match *change {
                Change::Volume(id, level) => (id, json!({"volume":level})),
                Change::Select(id, on) => (id, json!({"selected":on})),
            };
            request(&format!("/outputs/{id}"), Some(body))?;
        }
        Ok(())
    }
}
