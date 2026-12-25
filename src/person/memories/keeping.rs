//! What becomes of what the person says in a run, as they chose in Settings > Memory Vault (the app's
//! docs/agent-asks.md §6.1): Sid suggests it and keeps it after a yes, keeps it by itself, or keeps nothing new.
//!
//! The way stands in the Memory Vault's file beside the switch that an older Sid reads (`automatic`), and the switch is
//! on only when the person chose that Sid keeps by itself: an older Sid that reads the file keeps nothing without a yes.

use serde::{Deserialize, Deserializer, Serialize};

use super::Memories;

/// What becomes of what lasts of the person's words, after a run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Keeping {
    /// It is suggested, and kept after a yes (`suggested`).
    #[default]
    Ask,
    /// It is kept at once, with a line that says so and Undo.
    ByItself,
    /// Nothing is read. What is kept still counts, and the person can add to it.
    #[serde(rename = "none")]
    Off,
}

impl Keeping {
    pub const ALL: [Keeping; 3] = [Keeping::Ask, Keeping::ByItself, Keeping::Off];

    /// The way as the file and a form of Settings name it.
    pub fn name(self) -> &'static str {
        match self {
            Keeping::Ask => "ask",
            Keeping::ByItself => "by_itself",
            Keeping::Off => "none",
        }
    }

    pub fn parse(name: &str) -> Option<Keeping> {
        Keeping::ALL.into_iter().find(|way| way.name() == name.trim())
    }
}

impl Memories {
    /// What becomes of what the person says, on a platform that can suggest. A file that does not say is one from before
    /// there was a choice: its switch was on unless the person turned it off, and whether they ever chose it is not known, so
    /// they are asked first.
    pub fn keeping(&self) -> Keeping {
        self.keeping.unwrap_or(if self.automatic { Keeping::Ask } else { Keeping::Off })
    }

    /// The person's choice.
    pub fn set_keeping(&mut self, way: Keeping) {
        self.keeping = Some(way);
        self.automatic = way == Keeping::ByItself;
        // Whoever chooses again is asked again without being offered to stop.
        self.turned_down = 0;
    }

    /// Writes the way down in a file from before there was a choice. A platform that can suggest does so whenever it
    /// changes the file, so that an older Sid reading it later keeps nothing by itself.
    pub fn settle(&mut self) {
        if self.keeping.is_none() {
            self.set_keeping(self.keeping());
        }
    }
}

/// The way as the file has it; none for one that this Sid does not know, which then goes by the switch.
pub(super) fn known<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Keeping>, D::Error> {
    let found = serde_json::Value::deserialize(from)?;
    Ok(found.as_str().and_then(Keeping::parse))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(file: serde_json::Value) -> Memories {
        serde_json::from_value(file).unwrap()
    }

    #[test]
    fn a_file_from_before_the_choice_asks_first_unless_its_switch_was_off() {
        assert_eq!(Memories::default().keeping(), Keeping::Ask, "a new profile");
        assert_eq!(read(json!({"memories": []})).keeping(), Keeping::Ask);
        assert_eq!(read(json!({"automatic": true, "memories": []})).keeping(), Keeping::Ask);
        assert_eq!(read(json!({"automatic": false, "memories": []})).keeping(), Keeping::Off);
        assert_eq!(read(json!({"automatic": false, "keeping": "ask"})).keeping(), Keeping::Ask);
        let later = read(json!({"automatic": false, "keeping": "a way of a later Sid", "memories": [{"id": "m-1", "kind": "fact", "text": "Lives in Oslo."}]}));
        assert_eq!((later.keeping(), later.memories.len()), (Keeping::Off, 1), "a way it does not know goes by the switch, and loses no memory");
    }

    /// An older Sid reads the switch and the memories, and keeps by itself while the switch is on.
    #[test]
    fn an_older_sid_that_reads_the_file_keeps_nothing_by_itself_unless_the_person_chose_that() {
        for way in Keeping::ALL {
            let mut kept = Memories::default();
            kept.set_keeping(way);
            let file = serde_json::to_value(&kept).unwrap();
            assert_eq!(file["automatic"], json!(way == Keeping::ByItself), "{way:?}");
            assert_eq!(file["keeping"], json!(way.name()));
            assert_eq!(read(file).keeping(), way);
        }
        let mut old = read(json!({"automatic": true, "memories": []}));
        old.settle();
        assert_eq!((old.keeping(), old.automatic), (Keeping::Ask, false));
        let mut chosen = Memories::default();
        chosen.set_keeping(Keeping::ByItself);
        chosen.settle();
        assert_eq!((chosen.keeping(), chosen.automatic), (Keeping::ByItself, true), "what was chosen stays");
    }

    #[test]
    fn a_platform_that_never_chose_writes_the_file_it_wrote_before() {
        assert_eq!(serde_json::to_value(Memories::default()).unwrap(), json!({"automatic": true, "memories": []}));
        for way in Keeping::ALL {
            assert_eq!(Keeping::parse(way.name()), Some(way));
        }
        assert_eq!(Keeping::parse("on"), None);
    }
}
