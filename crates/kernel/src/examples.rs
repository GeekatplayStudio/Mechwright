//! Real designs that have been printed and work, to look at before making
//! something of the same kind.
//!
//! Only facts and links are kept, never the files of other people. A design
//! is in the list only when something shows that it was printed: somebody
//! else printed it, or its maker shows a printed one working.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Proof {
    /// Printed by somebody else than its maker.
    Others,
    /// The maker shows a printed one that works.
    Maker,
}

impl Proof {
    pub fn id(self) -> &'static str {
        match self {
            Proof::Others => "others",
            Proof::Maker => "maker",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Example {
    pub name: String,
    pub maker: String,
    pub category: String,
    pub url: String,
    /// The preview picture its page gives to other programs, and the page
    /// that shows it where that is not its own. The picture belongs to its
    /// maker: it is only ever shown from there. Empty when there is none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub picture: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub picture_page: String,
    /// Empty when it is not known. That does not mean free to use.
    pub licence: String,
    pub mechanisms: Vec<String>,
    pub about: String,
    #[serde(skip_serializing)]
    pub about_ru: String,
    pub proof: Proof,
    /// What shows that it was printed, and what went wrong.
    pub evidence: String,
    #[serde(skip_serializing)]
    pub evidence_ru: String,
    pub evidence_url: String,
}

pub fn library() -> &'static [Example] {
    static ALL: LazyLock<Vec<Example>> = LazyLock::new(|| serde_json::from_str(include_str!("../data/examples.json")).unwrap_or_default());
    &ALL
}

/// Those in which every word is found, in English or Russian.
pub fn search(text: &str) -> Vec<&'static Example> {
    let fold = |t: &str| t.to_lowercase().replace('ё', "е");
    let words = fold(text);
    library().iter().filter(|e| {
        let all = fold(&[e.name.as_str(), &e.maker, &e.category, &e.mechanisms.join(" "), &e.about, &e.about_ru].join(" "));
        words.split_whitespace().all(|w| all.contains(w))
    }).collect()
}
