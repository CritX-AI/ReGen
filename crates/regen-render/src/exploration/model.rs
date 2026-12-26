// SPDX-License-Identifier: Apache-2.0
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Book {
    pub format: String,
    pub id: String,
    pub title: String,
    pub summary: String,
    pub boundary: String,
    pub scene: Option<Scene>,
    pub moments: Vec<Moment>,
    pub investigation: Option<Investigation>,
    pub exercises: Vec<Exercise>,
    pub comparisons: Vec<Comparison>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub label: String,
    pub href: String,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Moment {
    pub id: String,
    pub title: String,
    pub brief: String,
    pub detail: String,
    pub clue: String,
    pub phase: Option<String>,
    pub anchor: Option<String>,
    pub exercise: Option<String>,
    pub technical: Option<Link>,
    pub layer: Option<String>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub label: String,
    pub width: f64,
    pub height: f64,
    pub svg: String,
    pub source: Source,
    pub phases: Vec<Phase>,
    pub anchors: Vec<Anchor>,
    #[serde(default)]
    pub layers: Vec<Phase>,
}
impl std::fmt::Debug for Scene {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scene")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("phases", &self.phases.len())
            .field("anchors", &self.anchors.len())
            .finish_non_exhaustive()
    }
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Phase {
    pub id: String,
    pub label: String,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    pub id: String,
    pub label: String,
    pub point: [f64; 2],
    pub crop: [f64; 4],
    pub states: Vec<State>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub phase: String,
    pub title: String,
    pub body: String,
    pub observation: String,
    pub uncertainty: String,
    pub next_anchor: Option<String>,
    pub next_label: Option<String>,
    pub technical: Option<Link>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Investigation {
    pub title: String,
    pub intro: String,
    pub start: String,
    pub nodes: Vec<Node>,
}
#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Decision,
    Consequence,
    Gap,
    Checkpoint,
    Debrief,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub id: String,
    pub title: String,
    pub kind: Kind,
    pub phase: Option<String>,
    pub anchor: Option<String>,
    pub layer: Option<String>,
    pub narrative: String,
    pub consequence: String,
    pub gap: String,
    pub mitigation: String,
    pub risk: Risk,
    pub options: Vec<Choice>,
    pub technical: Option<Link>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Risk {
    pub hazard: String,
    pub exposure: String,
    pub barrier: String,
    pub evidence: String,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub id: String,
    pub label: String,
    pub next: String,
    pub kind: String,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exercise {
    pub id: String,
    pub title: String,
    pub prompt: String,
    pub choices: Vec<Answer>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Indication {
    Appropriate,
    Adequate,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    pub id: String,
    pub label: String,
    pub feedback: String,
    pub indication: Indication,
    pub selected: bool,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Comparison {
    pub id: String,
    pub title: String,
    pub fields: Vec<Field>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub label: String,
    pub value: String,
}
