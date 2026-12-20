//! The window list: which blinds make up each window, its name, room, what it looks like and
//! its estimated travel time. Order in the file is the order on screen.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Built-in example list, used when `BLINDS_CONFIG=/path/to/windows.json` is not set.
pub const EXAMPLE: &str = include_str!("../windows.example.json");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Window {
    pub id: String,
    pub room: String,
    pub name: String,
    /// "full" (floor to ceiling) or "half" height. Default full.
    #[serde(default = "full")]
    pub height: String,
    /// Sliding door: the side its handle is on ("left" or "right"); that panel slides.
    #[serde(default)]
    pub door: Option<String>,
    /// Glass panes side by side. Default: one per blind (two for a door).
    #[serde(default)]
    pub panes: Option<u8>,
    /// Bars in each pane's glass: [columns, rows]. Default [1, 1], plain glass.
    #[serde(default)]
    pub grid: Option<[u8; 2]>,
    /// Seconds for a full open or close; only used to animate between position reports.
    pub secs: u32,
    /// Covers moved together by the window's main buttons, left to right.
    #[serde(default)]
    pub entities: Vec<String>,
    /// A top-down/bottom-up shade instead of `entities`: one fabric between two rails.
    #[serde(default)]
    pub tdbu: Option<Tdbu>,
    /// Optional third button: a `button.*` to press or `scene.*` to turn on.
    #[serde(default)]
    pub favorite: Option<String>,
    /// Optional names for each of `entities`, shown when its blinds are controlled one by one.
    #[serde(default)]
    pub sections: Vec<String>,
}

/// The three covers the motion_blinds integration makes for a top-down/bottom-up shade.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tdbu {
    pub top: String,
    pub bottom: String,
    /// The "Combined" cover: Open and Close set both rails through it in one command.
    pub both: String,
}

fn full() -> String {
    "full".into()
}

impl Window {
    /// The covers the per-section controls move, in order: the blinds left to right, or a
    /// top-down/bottom-up shade's top then bottom rail.
    pub fn section_covers(&self) -> Vec<&String> {
        match &self.tdbu {
            Some(t) => vec![&t.top, &t.bottom],
            None => self.entities.iter().collect(),
        }
    }

    pub fn pane_count(&self) -> usize {
        self.panes.map(usize::from).unwrap_or(if self.door.is_some() { 2 } else { self.entities.len().max(1) })
    }

    /// What the page needs to draw the window.
    pub fn shape(&self) -> serde_json::Value {
        serde_json::json!({
            "height": self.height, "door": self.door, "panes": self.pane_count(),
            "grid": self.grid.unwrap_or([1, 1]),
        })
    }

    /// Section names: as configured, else Left/Right for two blinds, else 1, 2, 3…
    pub fn section_labels(&self) -> Vec<String> {
        match self.entities.len() {
            _ if self.tdbu.is_some() => vec!["Top edge".into(), "Bottom edge".into()],
            _ if !self.sections.is_empty() => self.sections.clone(),
            2 => vec!["Left".into(), "Right".into()],
            n => (1..=n).map(|i| i.to_string()).collect(),
        }
    }
}

#[derive(Deserialize)]
struct File {
    windows: Vec<Window>,
}

fn slug_ok(s: &str, extra: &[char]) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || extra.contains(&c))
}

/// Parse and validate. Entity ids are checked strictly because they go into HA service calls.
pub fn parse(text: &str) -> Result<Vec<Window>, String> {
    let file: File = serde_json::from_str(text).map_err(|e| format!("invalid JSON: {e}"))?;
    if file.windows.is_empty() {
        return Err("no windows configured".into());
    }
    let mut ids = HashSet::new();
    for w in &file.windows {
        if !slug_ok(&w.id, &['-', '_']) {
            return Err(format!("window id {:?}: use a-z, 0-9, - or _", w.id));
        }
        if !ids.insert(w.id.as_str()) {
            return Err(format!("window id {:?} is used twice", w.id));
        }
        if !["full", "half"].contains(&w.height.as_str()) {
            return Err(format!("window {:?}: height must be \"full\" or \"half\"", w.id));
        }
        if w.door.as_deref().is_some_and(|d| d != "left" && d != "right") {
            return Err(format!("window {:?}: door must be \"left\" or \"right\" (handle side)", w.id));
        }
        let is_cover = |e: &str| e.strip_prefix("cover.").is_some_and(|rest| slug_ok(rest, &['_']));
        if let Some(t) = &w.tdbu {
            if !w.entities.is_empty() || !w.sections.is_empty() || w.door.is_some() || w.panes.is_some_and(|p| p != 1) {
                return Err(format!(
                    "window {:?}: a tdbu shade takes no entities, sections, door or panes",
                    w.id
                ));
            }
            for e in [&t.top, &t.bottom, &t.both] {
                if !is_cover(e) {
                    return Err(format!("window {:?}: {e:?} is not a cover entity id", w.id));
                }
            }
        }
        if let Some(f) = &w.favorite {
            let ok = ["button.", "scene."]
                .iter()
                .any(|d| f.strip_prefix(d).is_some_and(|rest| slug_ok(rest, &['_'])));
            if !ok {
                return Err(format!("window {:?}: favorite must be a button.* or scene.* id", w.id));
            }
        }
        if w.tdbu.is_some() {
            continue;
        }
        let panes = w.pane_count();
        if !(1..=8).contains(&panes) || (w.door.is_some() && panes != 2) {
            return Err(format!("window {:?}: panes must be 1-8 (a door has 2)", w.id));
        }
        if w.entities.len() != 1 && w.entities.len() != panes {
            return Err(format!(
                "window {:?}: {} blinds for {panes} panes; use one blind per pane, or one across all",
                w.id,
                w.entities.len()
            ));
        }
        if w.grid.is_some_and(|[c, r]| !(1..=6).contains(&c) || !(1..=8).contains(&r)) {
            return Err(format!("window {:?}: grid is [columns 1-6, rows 1-8]", w.id));
        }
        if !(1..=600).contains(&w.secs) {
            return Err(format!("window {:?}: secs must be 1-600", w.id));
        }
        if !w.sections.is_empty()
            && (w.sections.len() != w.entities.len()
                || w.sections.iter().any(|s| s.trim().is_empty() || s.chars().count() > 20))
        {
            return Err(format!("window {:?}: sections needs one short name per entity", w.id));
        }
        if w.entities.is_empty() {
            return Err(format!("window {:?}: no entities", w.id));
        }
        for e in &w.entities {
            if !is_cover(e) {
                return Err(format!("window {:?}: {e:?} is not a cover entity id", w.id));
            }
        }
    }
    Ok(file.windows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_list_is_valid_and_ordered() {
        let w = parse(EXAMPLE).unwrap();
        let ids: Vec<_> = w.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["master", "living", "media-patio", "media-window", "tv-window"]);
        assert_eq!(w[1].entities.len(), 4);
        assert_eq!(w[2].section_labels(), ["Left", "Right"]);
        assert!(w[0].section_labels() == ["1"]);
        assert_eq!(w[0].shape(), serde_json::json!({"height":"full","door":"left","panes":2,"grid":[2,4]}));
        assert_eq!(w[3].shape()["height"], "half");
    }

    #[test]
    fn rejects_bad_input() {
        let one = |extra: &str, ents: &str| {
            format!(r#"{{"windows":[{{"id":"a","room":"R","name":"N","secs":30{extra},"entities":[{ents}]}}]}}"#)
        };
        assert!(parse(&one("", r#""cover.ok_1""#)).is_ok());
        assert!(parse(&one(r#","height":"tall""#, r#""cover.ok""#)).is_err());
        assert!(parse(&one(r#","door":"up""#, r#""cover.ok""#)).is_err());
        assert!(parse(&one("", r#""light.kitchen""#)).is_err());
        assert!(parse(&one("", r#""cover.a/../b""#)).is_err());
        // blinds must be one per pane, or one across them all
        assert!(parse(&one(r#","panes":3"#, r#""cover.a""#)).is_ok());
        assert!(parse(&one(r#","panes":3"#, r#""cover.a","cover.b""#)).is_err());
        assert!(parse(&one(r#","door":"right","panes":3"#, r#""cover.a""#)).is_err());
        assert!(parse(&one(r#","grid":[0,2]"#, r#""cover.a""#)).is_err());
        assert!(parse(&one(r#","favorite":"button.fav_1""#, r#""cover.a""#)).is_ok());
        assert!(parse(&one(r#","favorite":"light.lamp""#, r#""cover.a""#)).is_err());
        let tdbu = |extra: &str| {
            format!(r#"{{"windows":[{{"id":"g","room":"R","name":"N","secs":30{extra},
                "tdbu":{{"top":"cover.s_top","bottom":"cover.s_bottom","both":"cover.s"}}}}]}}"#)
        };
        let w = parse(&tdbu("")).unwrap();
        assert_eq!(w[0].section_labels(), ["Top edge", "Bottom edge"]);
        assert_eq!(w[0].section_covers(), ["cover.s_top", "cover.s_bottom"]);
        assert!(parse(&tdbu(r#","entities":["cover.x"]"#)).is_err());
        assert!(parse(&tdbu(r#","door":"left""#)).is_err());
        assert!(parse(r#"{"windows":[]}"#).is_err());
        let dup = r#"{"windows":[
            {"id":"a","room":"R","name":"N","secs":5,"entities":["cover.x"]},
            {"id":"a","room":"R","name":"N","secs":5,"entities":["cover.y"]}]}"#;
        assert!(parse(dup).is_err());
    }
}
