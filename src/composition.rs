//! Composition tags of a household recipe (ADR 0053, FL-RECIPE-TAGS B): `vegan`, `vegetarian`,
//! `fish` and `beef`, derived from the identity of every ingredient line with the same identity
//! file and the same published rules as the recipe server (ADR 0049). They only compare a recipe
//! with declared starter dishes for the order of suggestions. They are never a dietary rule, an
//! allergy clearance or stored recipe content; an ingredient without an identity is unknown.
use serde::Deserialize;
use std::{collections::BTreeMap, sync::LazyLock};

/// The tags derived here, in vocabulary order. "Free from" tags are deliberately not derived on
/// the household side: next to a person's hard rules they would read like a clearance.
pub(crate) const TAGS: [&str; 4] = ["vegan", "vegetarian", "fish", "beef"];

#[derive(Deserialize)]
struct Identity {
    ingredient_id: String,
    origin: String,
    slaughter_products: String,
}
#[derive(Deserialize)]
struct IdentityFile {
    version: String,
    entries: Vec<Identity>,
}
#[derive(Deserialize)]
#[serde(tag = "check", rename_all = "snake_case")]
enum Check {
    /// Every line has one of these origins.
    OriginsOnly {
        origins: Vec<String>,
        #[serde(default)]
        without_slaughter_products: bool,
    },
    /// At least one line has one of these origins.
    OriginPresent { origins: Vec<String> },
    #[serde(other)]
    Other,
}
#[derive(Deserialize)]
struct Rule {
    #[serde(default)]
    composition: Option<Check>,
}
#[derive(Deserialize)]
struct Tag {
    id: String,
    #[serde(default)]
    rule: Option<Rule>,
}
#[derive(Deserialize)]
struct TagFile {
    version: String,
    tags: Vec<Tag>,
}
struct Rules {
    version: String,
    identities: BTreeMap<String, Identity>,
    checks: Vec<(&'static str, Check)>,
}
impl Rules {
    fn read(identity: &str, vocabulary: &str) -> Result<Self, String> {
        let identity: IdentityFile =
            serde_json::from_str(identity).map_err(|e| format!("composition: {e}"))?;
        let vocabulary: TagFile =
            serde_json::from_str(vocabulary).map_err(|e| format!("tags: {e}"))?;
        let mut found: BTreeMap<String, Check> = vocabulary
            .tags
            .into_iter()
            .filter_map(|tag| Some((tag.id, tag.rule?.composition?)))
            .collect();
        let mut checks = Vec::new();
        for tag in TAGS {
            match found.remove(tag) {
                Some(Check::Other) | None => return Err(format!("tags: no usable rule for {tag}")),
                Some(check) => checks.push((tag, check)),
            }
        }
        Ok(Self {
            version: format!("{}/{}", vocabulary.version, identity.version),
            identities: identity
                .entries
                .into_iter()
                .map(|entry| (entry.ingredient_id.clone(), entry))
                .collect(),
            checks,
        })
    }
    /// What one line says about a rule; `None` when that is not known.
    fn judge(&self, check: &Check, ingredient: &str) -> Option<bool> {
        let identity = self.identities.get(ingredient)?;
        match check {
            Check::OriginsOnly {
                origins,
                without_slaughter_products,
            } => {
                if !origins.contains(&identity.origin) {
                    Some(false)
                } else if *without_slaughter_products && identity.slaughter_products != "none" {
                    None
                } else {
                    Some(true)
                }
            }
            Check::OriginPresent { origins } => Some(origins.contains(&identity.origin)),
            Check::Other => None,
        }
    }
    fn tags(&self, ingredients: &[&str]) -> Vec<&'static str> {
        self.checks
            .iter()
            .filter(|(_, check)| {
                let mut judged = ingredients.iter().map(|id| self.judge(check, id));
                match check {
                    Check::OriginPresent { .. } => judged.any(|line| line == Some(true)),
                    // Needs every line known and agreeing; a recipe without lines says nothing.
                    _ => !ingredients.is_empty() && judged.all(|line| line == Some(true)),
                }
            })
            .map(|(tag, _)| *tag)
            .collect()
    }
}
// Both files are compiled in and checked by the tests below and by CI; if they could not be
// read, no tag is derived, which only leaves the order of suggestions without this plus.
static RULES: LazyLock<Option<Rules>> = LazyLock::new(|| {
    Rules::read(
        include_str!("../data/composition.json"),
        include_str!("../interdata/tags.json"),
    )
    .ok()
});

/// The tags the ingredient lines of one recipe establish; none when a needed line is unknown.
pub(crate) fn tags(ingredients: &[&str]) -> Vec<&'static str> {
    RULES
        .as_ref()
        .map(|rules| rules.tags(ingredients))
        .unwrap_or_default()
}
/// Vocabulary and identity version the tags were derived under.
pub(crate) fn version() -> &'static str {
    RULES.as_ref().map_or("unavailable", |rules| &rules.version)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    const NONE: [&str; 0] = [];

    #[test]
    fn tags_follow_the_identity_of_every_line_and_unknown_stays_unknown() {
        assert_eq!(version(), "interdata-tags-3/composition-identity-1");
        assert_eq!(tags(&["oats", "chia"]), ["vegan", "vegetarian"]);
        assert_eq!(tags(&["oats", "milk-3-5-pasteurised"]), ["vegetarian"]);
        // A household ingredient or an unclassified product decides nothing.
        assert_eq!(tags(&["oats", "household-1"]), NONE);
        assert_eq!(tags(&["oats", "oat-drink-unsweetened-fortified"]), NONE);
        assert_eq!(tags(&[]), NONE);
        let rules = RULES.as_ref().unwrap();
        // Possible rennet keeps "vegetarian" open; poultry rules both out.
        let rennet = rules
            .identities
            .values()
            .find(|i| i.origin == "milk" && i.slaughter_products == "unknown")
            .unwrap();
        assert_eq!(tags(&["oats", &rennet.ingredient_id]), NONE);
        let poultry = rules
            .identities
            .values()
            .find(|i| i.origin == "poultry")
            .unwrap();
        assert_eq!(tags(&[&poultry.ingredient_id]), NONE);
    }

    #[test]
    fn a_contains_tag_needs_one_line_and_a_missing_rule_is_refused() {
        let identity = r#"{"version":"v","entries":[
            {"ingredient_id":"cod","origin":"fish","slaughter_products":"contains"},
            {"ingredient_id":"rice","origin":"plant","slaughter_products":"none"}]}"#;
        let rule = |tag: &str, check: &str| {
            format!(r#"{{"id":"{tag}","rule":{{"composition":{check}}}}}"#)
        };
        let plants = r#"{"check":"origins_only","origins":["plant"]}"#;
        let vocabulary = format!(
            r#"{{"version":"t","tags":[{},{},{},{}]}}"#,
            rule("vegan", plants),
            rule("vegetarian", plants),
            rule("fish", r#"{"check":"origin_present","origins":["fish"]}"#),
            rule("beef", r#"{"check":"origin_present","origins":["beef"]}"#),
        );
        let rules = Rules::read(identity, &vocabulary).unwrap();
        assert_eq!(rules.tags(&["rice", "cod", "unknown"]), ["fish"]);
        assert!(Rules::read(identity, r#"{"version":"t","tags":[]}"#).is_err());
    }
}
