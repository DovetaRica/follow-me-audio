# Follow Me Audio

Move a playing track between AirPlay 2 speakers using room presence. A standalone Rust CLI takes JSON Lines from your automation system and computes a crossfade. It runs offline by default. An optional adapter can apply changes to an existing local OwnTone session.

音乐随人移动。程序按房间占用信号选择音箱，先把目标音箱音量设为零，再选中并逐步提高音量，最后淡出原音箱。没有明确占用证据时保持现状。默认只做本地回放。

## Replay the example

Use a current stable Rust toolchain with edition 2024 support. In a POSIX shell run

```sh
cargo test --locked
cargo run --locked --quiet < demo.jsonl
```

The example starts on output 1. At second 1 the listener moves to output 2. At second 4 the destination joins muted. At second 7 the first fade step brings the volumes to 20 and 5. At second 11 only output 2 remains selected, at 25. Replay produces JSON decisions and needs no audio hardware.

## Input and behavior

Send one settings line followed by one observation per second. Output IDs are numeric. Use local IDs from your own player, never device names or credentials.

```json
{"initial":1,"level":25,"outputs":[1,2]}
{"time":0,"presence":{"1":true,"2":false}}
{"time":1,"presence":{"1":false,"2":true}}
```

- Set level to the current starting volume, between 5 and 100. Start with a low level. All destinations approach the same numeric level, which may sound different on different speakers.
- Map each room to true for present, false for confidently vacant and null for unknown. Omit stale readings or use null. An unknown selected room stays in the destination set. Without any positive evidence the fade freezes.
- The target must stay stable for three seconds. New speakers join muted and settle for another three seconds. Each tick changes volume by one fifth of the level, rounded up. Gaps over two seconds restart the stability check.
- Each result gives the requested changes and expected selected volumes. A change such as `{"volume":[2,5]}` sets output 2 to volume 5.

## Optional local playback

Only use `--live` when you intend to change speaker selection and volume. This mode requires curl, an OwnTone server on loopback port 3689 and a preselected playing track. The adapter expects numeric item IDs and string output IDs, with AirPlay 2 outputs already paired. It does not configure speakers or manage your queue.

Supply a trusted live stream on standard input to `cargo run --locked --quiet -- --live`. Use Unix seconds, with observations at most two seconds old. Do not pipe the replay file into live mode. Your automation system supplies current observations. This repository includes no home-specific sensor bridge.

Each tick checks for changed selection, volume or track before sending changes. A mismatch, pause, stale input or failed request exits the process. Commands are sequential. A partial failure can leave a fade unfinished. Inspect the player before restarting. EOF leaves playback as it is. Live playback requires validation with your device and server version.
