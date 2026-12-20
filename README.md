# Blinds

A phone remote for Home Assistant roller blinds. Each window shows as a card with a
drawing of the window, its state, and large Open / Close buttons that turn into Stop while
it moves. Installs to the home screen as **Blinds** (iPhone and Android).

Same pattern as the shopping-list app: a small Rust (axum) server, frontend baked into a
static binary, `scratch` Docker image (~8 MB).

## How it talks to Home Assistant

- `GET /api/state`: reads `/api/states` from HA and returns each configured window's
  position (mean of its blinds, 0 = closed, 100 = open).
- `POST /api/windows/{id}/{open|close|stop}`: calls `cover.open_cover` / `close_cover` /
  `stop_cover` on that window's blinds. Nothing else in HA is reachable through it.
- The HA token stays on the server. Use a dedicated **non-admin, local-only** HA user.

The motion_blinds integration only reports a moving blind's position about every 10 s and
never reports `opening`/`closing`, so the page animates at each window's estimated speed
(`secs`) and corrects on every report. A move ends when HA reports the target, or when the
position hasn't changed for 16 s; "Open"/"Closed" are only shown from a reported position.

## Windows

Each house lists its windows in a `windows.json`, in screen order, and points
`BLINDS_CONFIG` at it. Without one the app shows the built-in `windows.example.json`.

```json
{ "windows": [
  { "id": "living", "room": "Living Room", "name": "Big Window", "secs": 30,
    "entities": ["cover.living_a", "cover.living_b", "cover.living_c"],
    "grid": [2, 1] },
  { "id": "patio", "room": "Bedroom", "name": "Patio Door", "door": "left", "secs": 30,
    "entities": ["cover.patio"] },
  { "id": "bath", "room": "Bathroom", "name": "Window", "height": "half", "secs": 15,
    "entities": ["cover.bath"] }
]}
```

| field | |
|---|---|
| `entities` | the covers moved together, left to right. Any HA cover that reports `current_position` |
| `secs` | rough seconds for a full open/close; only used to animate between reports |
| `height` | `"full"` (default) or `"half"`, drawn with a sill |
| `panes` | glass panes side by side. Default: one per blind. With one blind and several panes, one roller covers them all |
| `door` | a sliding door: `"left"` or `"right"`, the handle's side (that panel slides). Always 2 panes |
| `grid` | bars in each pane's glass, `[columns, rows]`. Default `[1, 1]`, plain |
| `sections` | optional names for each blind (default Left/Right, or 1, 2, 3…). A window with several blinds can be controlled blind by blind by tapping its picture |

## Run

```yaml
# docker-compose.yml
  blinds:
    build: ./blinds
    network_mode: host          # HA on 127.0.0.1:8123; app on port 42790
    env_file: ./blinds/.env     # HA_URL=http://127.0.0.1:8123  HA_TOKEN=...
    environment:
      BLINDS_CONFIG: /windows.json
    volumes:
      - ./blinds/windows.json:/windows.json:ro
    restart: unless-stopped
```

`docker compose up -d --build blinds`, then open `http://<this machine>:42790` on a phone
and add it to the home screen (Safari: Share › Add to Home Screen; Chrome: ⋮ › Add to
home screen).

## Develop

```bash
docker run --rm -v "$PWD":/app -w /app rust:1-alpine sh -c 'apk add -q musl-dev && cargo test'
```
