//! What one entry of `views` asks for: a view of the whole part by name, or a
//! picture of its own, with its own spot, side and cut. What is left out is
//! measured on the built part (`parcad_core::close_up`).

use crate::mcp::SectionRequest;
use parcad_core::close_up::{Aim, Alone, Place, Wish};
use parcad_core::graph::V3;
use parcad_core::measure::Aabb;
use parcad_core::render::Surface;
use parcad_core::view::{Section, View};
use parcad_evaluation::{CloseUp, Evaluated};
use serde::Deserialize;
use serde_json::Value;

/// The most places of one tag looked at for the best seen.
const PLACES_LOOKED_AT: usize = 8;
/// A later place must show this much more to be drawn instead of the first.
const CLEARLY_MORE: f64 = 1.1;

/// One entry of `views` as a caller writes it.
#[derive(Debug, Clone, PartialEq)]
pub enum Picture {
    Named(String),
    Own(PictureRequest),
}

/// A picture with a spot, a side or a cut of its own. [`pictures_schema`] is what a caller reads of it.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PictureRequest {
    /// Close-up of this tag's faces: of the place nearest `at`, when both are given.
    #[serde(default)]
    pub tag: Option<String>,
    /// Close-up of a point [x, y, z] in mm: a mark's, or a tag's `center`.
    #[serde(default)]
    pub at: Option<[f64; 3]>,
    /// Width of the picture in mm. Omit to fit the tag.
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub across_mm: Option<f64>,
    /// The side it is seen from: a view's name, or [x, y, z] pointing at the
    /// viewer. Omit for the side that shows the spot best, square onto a cut.
    #[serde(default)]
    pub from: Option<From>,
    /// Cut this picture open, through the spot unless `at_mm` says where.
    #[serde(default)]
    pub section: Option<SectionRequest>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum From {
    Named(String),
    Direction([f64; 3]),
}

impl<'de> Deserialize<'de> for Picture {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let own = |value: Value| serde_json::from_value(value).map(Picture::Own).map_err(D::Error::custom);
        match Value::deserialize(deserializer)? {
            // Some clients write a nested object as its own JSON text.
            Value::String(text) if text.trim_start().starts_with('{') => own(serde_json::from_str(&text).map_err(D::Error::custom)?),
            Value::String(name) => Ok(Picture::Named(name)),
            object => own(object),
        }
    }
}

/// `views` as evaluate_part publishes it. Written out because the derived one is a third longer and says no more.
/// `from` in numbers is read and not offered: a model wrote [1, 0, 0] for the back.
pub fn pictures_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({
        "description": "Also draw the part, a picture per entry. A name is the whole part: `iso`, `front`, `back`, `left`, `right`, `top`, `bottom`, absolute, `front` looking along +Y. An object is a picture of its own: { tag: \"port\" } close up, { from: \"front\", section: { axis: \"y\" } } the whole part cut open.",
        "type": ["array", "null"],
        "items": {
            "type": ["string", "object"],
            "properties": {
                "tag": { "description": "Close up of this tag's faces; with `at`, the place of it nearest that point.", "type": "string" },
                "at": { "description": "Close up of a point [x, y, z] in mm: a mark's, or a tag's `center`.", "type": "array", "items": { "type": "number" } },
                "across_mm": { "description": "Width of the picture in mm; omit to fit the tag.", "type": "number" },
                "from": {
                    "description": "The side it is seen from: a view's name, or sides such as `right, above`. Omit for the best one.",
                    "type": "string",
                },
                "section": {
                    "description": "Cut this picture open.",
                    "type": "object",
                    "properties": {
                        "axis": { "description": "`x`, `y` or `z`, square to the plane.", "type": "string" },
                        "at_mm": { "description": "Where the plane sits on that axis, in mm; omit for the middle.", "type": "number" },
                        "keep": { "description": "`below` or `above`, the half that stays; omit to lose the near one.", "type": "string" },
                    },
                    "required": ["axis"],
                },
            },
        },
    })
}

/// The same for a tool that takes them as evaluate_part does, its words left where they are first read.
pub fn pictures_in_brief(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    fn wordless(schema: &mut Value) {
        match schema {
            Value::Object(fields) => {
                if fields.get("description").is_some_and(Value::is_string) {
                    fields.remove("description");
                }
                fields.values_mut().for_each(wordless);
            }
            Value::Array(items) => items.iter_mut().for_each(wordless),
            _ => {}
        }
    }
    let mut schema = serde_json::to_value(pictures_schema(generator)).unwrap_or_default();
    wordless(&mut schema);
    schema["description"] = "Also draw the edited part, as evaluate_part's `views`.".into();
    schemars::Schema::try_from(schema).unwrap_or_default()
}

/// One picture to draw, its words checked.
#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    spot: Option<Spot>,
    across_mm: Option<f64>,
    from: Option<View>,
    pub section: Option<Section>,
}

#[derive(Debug, Clone, PartialEq)]
enum Spot {
    /// With a point, the one of the tag's places nearest it.
    Tag(String, Option<[f64; 3]>),
    Point([f64; 3]),
}

impl From {
    fn view(&self) -> Result<View, String> {
        match self {
            From::Named(name) => View::from_sides(name).map_or_else(|| view_named(name), Ok),
            From::Direction(toward) => {
                View::toward(*toward).ok_or_else(|| "`from` is [0, 0, 0], which is no direction: point it from the spot to the viewer".to_string())
            }
        }
    }
}

/// A view by name, naming the alternatives when it is not one.
fn view_named(name: &str) -> Result<View, String> {
    View::parse(name).ok_or_else(|| {
        format!(
            "unknown view {name:?}; expected one of {}, or a close-up such as {{ \"tag\": \"port\" }} or {{ \"at\": [x, y, z], \"across_mm\": 20 }}",
            View::ALL.map(|v| v.name()).join(", ")
        )
    })
}

impl Shot {
    /// The whole part from one side.
    pub fn whole(view: View) -> Self {
        Self { spot: None, across_mm: None, from: Some(view), section: None }
    }

    /// What `picture` asks for; `every` is the cut of a picture that names none of its own.
    pub fn parse(picture: &Picture, every: Option<Section>) -> Result<Self, String> {
        let asked = match picture {
            Picture::Named(name) => return Ok(Self { section: every, ..Self::whole(view_named(name)?) }),
            Picture::Own(asked) => asked,
        };
        let spot = match (&asked.tag, asked.at) {
            (Some(tag), at) => Some(Spot::Tag(tag.clone(), at)),
            (None, at) => at.map(Spot::Point),
        };
        let from = asked.from.as_ref().map(From::view).transpose()?;
        if spot.is_none() && asked.across_mm.is_some() {
            return Err("`across_mm` is the width of a close-up, so it needs the spot: `tag`, or `at` as [x, y, z] in mm".into());
        }
        if asked.across_mm.is_some_and(|across| !(across.is_finite() && across > 0.0)) {
            return Err("`across_mm` is how much of the part the picture shows, so it is more than 0".into());
        }
        let own = asked.section.as_ref().map(|s| crate::service::parse_section(&s.axis, s.at_mm, s.keep.as_deref())).transpose()?;
        Ok(Self { spot, across_mm: asked.across_mm, from, section: own.or(every) })
    }

    /// This picture, cut open.
    pub fn cut(self, section: Section) -> Self {
        Self { section: Some(section), ..self }
    }

    pub fn is_close_up(&self) -> bool {
        self.spot.is_some()
    }

    /// The picture's name in its file: a view's own, or one no other picture of the part shares.
    pub fn file_name(&self) -> String {
        use std::hash::{Hash, Hasher};
        match (&self.spot, self.from, self.section) {
            (None, Some(view), None) if !matches!(view, View::Toward(_)) => view.name().to_string(),
            _ => {
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                format!("{self:?}").hash(&mut hasher);
                let what = if self.is_close_up() { "close-up" } else { self.from.map_or("cut", |view| if matches!(view, View::Toward(_)) { "seen" } else { view.name() }) };
                format!("{what}-{:08x}", hasher.finish() as u32)
            }
        }
    }

    /// The side a whole view is taken from: the one asked for, square onto its cut, or the isometric.
    pub fn side(&self) -> View {
        self.from.unwrap_or_else(|| self.section.map_or(View::Iso, parcad_core::close_up::onto_the_cut))
    }

    /// The close-up measured out on the built part, `None` for a view of all of it.
    pub fn aim(&self, surface: &Surface, bounds: Aabb, evaluated: &Evaluated) -> Result<Option<Aimed>, String> {
        let wish = Wish { centre: None, across_mm: self.across_mm, from: self.from, section: self.section };
        let look_so = |place: Place, wish: Wish| parcad_core::close_up::aim_uncovered(surface, bounds, place, wish).map_err(|e| format!("looking for the close-up's side: {e:#}"));
        let side_given = self.from.is_some();
        let named = |alone: &Option<Alone>| {
            let name = |body: &u32| evaluated.body_names.get(*body as usize).cloned();
            alone.as_ref().map(|alone| alone.bodies.iter().filter_map(name).collect::<Vec<_>>())
        };
        match &self.spot {
            None => Ok(None),
            Some(Spot::Point(at)) => {
                let point = point(*at);
                let across = self.across_mm.unwrap_or_else(|| parcad_core::close_up::around_a_point(bounds));
                let aim = match feature_at(surface, evaluated, point, across) {
                    Some(faces) => look_so(Place::Faces(&faces), Wish { centre: Some(point), across_mm: Some(across), ..wish })?,
                    None => look_so(Place::Point(point), wish)?,
                };
                let (aim, alone) = aim.ok_or_else(|| {
                    format!(
                        "nothing of the part is near {at:?}: it spans {} to {} mm. `at` is a point on the part, such as a tag's `center` in `tag_extents`",
                        corner(bounds.min),
                        corner(bounds.max)
                    )
                })?;
                let caption = at.map(parcad_core::close_up::plain_mm).join(", ");
                Ok(Some(Aimed { aim, only: named(&alone), alone, caption, of: None, places: 1, side_given }))
            }
            Some(Spot::Tag(tag, near)) => {
                let places = places_of(surface, evaluated, tag);
                let candidates: Vec<&Vec<u32>> = match near {
                    None => places.iter().take(PLACES_LOOKED_AT).collect(),
                    Some(at) => {
                        let off = |faces: &Vec<u32>| parcad_core::close_up::off_faces(surface, point(*at), faces);
                        places.iter().min_by(|a, b| off(a).total_cmp(&off(b))).into_iter().collect()
                    }
                };
                let open_to_view = |(aim, alone): &(Aim, Option<Alone>)| alone.is_none() && aim.seen_mm2 > 0.0;
                let mut best: Option<(Aim, Option<Alone>)> = None;
                for faces in candidates {
                    let Some(looked) = look_so(Place::Faces(faces), wish)? else { continue };
                    let better = best.as_ref().is_none_or(|so_far| match (open_to_view(&looked), open_to_view(so_far)) {
                        (true, false) => true,
                        (false, true) => false,
                        _ => looked.0.seen_mm2 > so_far.0.seen_mm2 * CLEARLY_MORE,
                    });
                    if better {
                        best = Some(looked);
                    }
                }
                let (aim, alone) = best.ok_or_else(|| no_such_tag(evaluated, tag))?;
                Ok(Some(Aimed { aim, only: named(&alone), alone, caption: tag.clone(), of: Some(tag.clone()), places: places.len(), side_given }))
            }
        }
    }
}

fn point(at: [f64; 3]) -> V3 {
    V3 { x: at[0], y: at[1], z: at[2] }
}

fn corner(p: V3) -> String {
    let [x, y, z] = [p.x, p.y, p.z].map(parcad_core::close_up::plain_mm);
    format!("[{x}, {y}, {z}]")
}

fn no_such_tag(evaluated: &Evaluated, tag: &str) -> String {
    let snapshot = &evaluated.snapshot;
    if snapshot.unlocated_tags.iter().any(|t| t == tag) {
        return format!("no close-up of tag {tag:?}: it owns no face of the finished part; look at a point instead, {{ \"at\": [x, y, z] }}");
    }
    if snapshot.tags.is_empty() {
        return format!("no close-up of tag {tag:?}: the part has no tags. Name the feature with .tag({tag:?}), or look at a point, {{ \"at\": [x, y, z] }}");
    }
    format!("no close-up of tag {tag:?}: the part's tags are {}", snapshot.tags.join(", "))
}

/// The tagged feature a point is on, when all of it fits in a picture `across` wide: a point on an engraved mark means the mark.
fn feature_at(surface: &Surface, evaluated: &Evaluated, point: V3, across: f64) -> Option<Vec<u32>> {
    let (face, _) = parcad_core::close_up::nearest_face(surface, point).filter(|(_, off)| *off <= across / 2.0)?;
    let tag = evaluated.faces.get(face as usize)?.tags.first()?;
    let place = places_of(surface, evaluated, tag).into_iter().find(|place| place.contains(&face))?;
    (parcad_core::close_up::span(surface, &place)? <= across).then_some(place)
}

/// The faces a tag is nearest to, in groups that touch or stand close together:
/// four holes in a plate's corners are four places, a word is one. A tag no face is nearest to is every face carrying it.
fn places_of(surface: &Surface, evaluated: &Evaluated, tag: &str) -> Vec<Vec<u32>> {
    let faces_where = |carries: &dyn Fn(&[String]) -> bool| -> std::collections::BTreeSet<u32> {
        evaluated.faces.iter().enumerate().filter(|(_, face)| carries(&face.tags)).map(|(i, _)| i as u32).collect()
    };
    let mut left = faces_where(&|tags| tags.first().is_some_and(|nearest| nearest == tag));
    if left.is_empty() {
        left = faces_where(&|tags| tags.iter().any(|t| t == tag));
    }
    let mut places = Vec::new();
    while let Some(first) = left.pop_first() {
        let mut place = vec![first];
        let mut next = 0;
        while next < place.len() {
            for neighbour in &evaluated.faces[place[next] as usize].adjacent {
                if left.remove(neighbour) {
                    place.push(*neighbour);
                }
            }
            next += 1;
        }
        places.push(place);
    }
    parcad_core::close_up::features(surface, places)
}

/// A close-up ready to draw, and what the reply says about it.
pub struct Aimed {
    pub aim: Aim,
    /// The bodies drawn, when not all are.
    pub alone: Option<Alone>,
    only: Option<Vec<String>>,
    caption: String,
    of: Option<String>,
    places: usize,
    side_given: bool,
}

impl Aimed {
    /// What the picture says it is of, each line in the wordings it may take.
    pub fn captions(&self) -> Vec<Vec<String>> {
        let mut lines = vec![vec![format!("CLOSE-UP: {}", self.caption), "CLOSE-UP".to_string()]];
        if let Some(only) = &self.only {
            let hidden = "OTHER BODIES HIDDEN".to_string();
            lines.push(match only.as_slice() {
                [one] => vec![format!("ONLY {one} DRAWN, {hidden}"), hidden],
                _ => vec![hidden],
            });
        }
        lines
    }

    pub fn report(&self) -> CloseUp {
        let round = |v: f64| (v * 100.0).round() / 100.0 + 0.0;
        let centre = self.aim.frame.centre;
        CloseUp {
            of: self.of.clone(),
            center: [centre.x, centre.y, centre.z].map(round),
            across_mm: round(self.aim.frame.across_mm()),
            from: self.aim.view.sides_seen(),
            one_of: (self.places > 1).then_some(self.places),
            only: self.only.clone(),
            hidden: (self.aim.seen_mm2 == 0.0 && self.aim.section.is_none()).then(|| {
                let fix = if self.side_given {
                    "the spot does not show from this side; leave `from` out for one that sees it"
                } else {
                    "the spot is closed in and shows from no side; give this picture a `section`"
                };
                fix.to_string()
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shot(value: Value) -> Result<Shot, String> {
        Shot::parse(&serde_json::from_value(value).expect("the shape is right"), None)
    }

    #[test]
    fn a_name_is_the_whole_part_and_an_object_a_picture_of_its_own() {
        assert_eq!(shot(serde_json::json!("front")), Ok(Shot::whole(View::Front)));
        assert!(shot(serde_json::json!({ "tag": "port" })).unwrap().is_close_up());
        assert_eq!(shot(serde_json::json!({ "at": [1, 2, 3], "across_mm": "20" })).unwrap().across_mm, Some(20.0));
        let written = serde_json::json!("{\"tag\": \"port\"}");
        assert_eq!(shot(written), shot(serde_json::json!({ "tag": "port" })), "an object sent as its JSON text is the object");
        let cut = shot(serde_json::json!({ "section": { "axis": "y" } })).unwrap();
        assert!(!cut.is_close_up());
        assert_eq!(cut.side(), View::Front, "a cut with no side named is looked at square on");
        let from_below = shot(serde_json::json!({ "from": [1, -1, -1] })).unwrap();
        assert_eq!(from_below.side().sides_seen(), "right, front, below");
        assert_eq!(shot(serde_json::json!({ "from": "above" })), Ok(Shot::whole(View::Top)));
    }

    #[test]
    fn a_picture_that_cannot_be_drawn_says_what_to_write() {
        let refused = |value| shot(value).expect_err("refused");
        let unknown = refused(serde_json::json!("isometric"));
        assert!(unknown.contains("isometric") && unknown.contains("iso, front") && unknown.contains("\"tag\""), "{unknown}");
        assert!(refused(serde_json::json!({ "tag": "port", "from": "sideways" })).contains("unknown view"));
        assert!(refused(serde_json::json!({ "across_mm": 20 })).contains("needs the spot"));
        assert!(refused(serde_json::json!({ "tag": "port", "across_mm": 0 })).contains("more than 0"));
        assert!(refused(serde_json::json!({ "tag": "port", "from": [0, 0, 0] })).contains("no direction"));
    }

    /// The schema is written by hand, so what it offers is held to what is read.
    #[test]
    fn the_schema_offers_what_is_read() {
        let mut generator = schemars::generate::SchemaSettings::draft2020_12().into_generator();
        for schema in [pictures_schema(&mut generator), pictures_in_brief(&mut generator)] {
            let schema = serde_json::to_value(schema).unwrap();
            let refused_with = |value: Value| serde_json::from_value::<PictureRequest>(value).unwrap_err().to_string();
            let fields = |schema: &Value| -> Vec<String> {
                let mut names: Vec<String> = schema["properties"].as_object().unwrap().keys().map(|name| format!("`{name}`")).collect();
                names.sort();
                names
            };
            let named = |refusal: String| -> Vec<String> {
                let mut names: Vec<String> = refusal.split("expected one of ").nth(1).unwrap().split(", ").map(str::to_string).collect();
                names.sort();
                names
            };
            assert_eq!(fields(&schema["items"]), named(refused_with(serde_json::json!({ "bogus": 1 }))));
            assert_eq!(fields(&schema["items"]["properties"]["section"]), named(refused_with(serde_json::json!({ "section": { "bogus": 1 } }))));
        }
    }

    /// Two pictures of one part in one call must not land in one file.
    #[test]
    fn every_picture_has_a_file_of_its_own() {
        let names: Vec<String> = [
            serde_json::json!("front"),
            serde_json::json!({ "from": [0, -1, 0] }),
            serde_json::json!({ "from": "front", "section": { "axis": "y" } }),
            serde_json::json!({ "tag": "port" }),
            serde_json::json!({ "tag": "lid" }),
            serde_json::json!({ "tag": "port", "section": { "axis": "y" } }),
        ]
        .into_iter()
        .map(|asked| shot(asked).unwrap().file_name())
        .collect();
        assert_eq!(names[0], "front", "a named view keeps the name its file always had");
        let distinct: std::collections::HashSet<_> = names.iter().collect();
        assert_eq!(distinct.len(), names.len(), "{names:?}");
        assert!(names.iter().all(|name| name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')), "{names:?}");
    }
}
