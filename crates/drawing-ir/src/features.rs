//! Canonical constructors for shared cross-dialect feature attrs (T-084).
//!
//! Frontends parse dialect syntax into different intermediate shapes.  When a
//! concept is semantically shared (sequence participant, class member, ER
//! entity/field, multiplicity, combined fragment), the final IR shape must be
//! built here instead of open-coding the same key set in every frontend.  This
//! keeps the canonical vocabulary in one place and makes drift a compile-time
//! call-site change rather than a silent schema mismatch.

use crate::model::Attr;

/// Canonical class/object member list (`diagram.node.member`).
pub fn members<I>(members: I) -> Attr
where
    I: IntoIterator<Item = Attr>,
{
    Attr::Array(members.into_iter().collect())
}

/// Canonical ER/table entity (`diagram.node.entity`).
pub fn entity(name: impl Into<String>, fields: Attr) -> Attr {
    Attr::dict([("name", Attr::str(name)), ("fields", fields)])
}

/// Canonical sequence participant marker (`diagram.node.sequence`).
pub fn sequence_participant(kind: impl Into<String>) -> Attr {
    sequence_participant_named("participant", kind)
}

/// Canonical sequence participant marker with an explicit kind and name.
pub fn sequence_participant_named(kind: impl Into<String>, participant: impl Into<String>) -> Attr {
    Attr::dict([
        ("kind", Attr::str(kind)),
        ("participant", Attr::str(participant)),
    ])
}

/// Canonical combined-fragment description (`diagram.cluster.fragment`).
pub fn fragment(kind: impl Into<String>, guards: Vec<String>, operands: i64) -> Attr {
    Attr::dict([
        ("kind", Attr::str(kind)),
        (
            "guards",
            Attr::Array(guards.into_iter().map(Attr::str).collect()),
        ),
        ("operands", Attr::int(operands)),
    ])
}

/// Canonical sequence message attrs (`diagram.edge.sequence`).
pub fn sequence_message(
    kind: impl Into<String>,
    arrow: Option<&str>,
    reply: bool,
    number: Option<i64>,
    activation: Option<&str>,
    destroy: Option<&str>,
) -> Attr {
    let mut map = std::collections::BTreeMap::new();
    map.insert("kind".to_string(), Attr::str(kind));
    if let Some(arrow) = arrow {
        map.insert("arrow".to_string(), Attr::str(arrow));
    }
    map.insert("reply".to_string(), Attr::bool(reply));
    if let Some(number) = number {
        map.insert("number".to_string(), Attr::int(number));
    }
    if let Some(activation) = activation {
        map.insert("activation".to_string(), Attr::str(activation));
    }
    if let Some(destroy) = destroy {
        map.insert("destroy".to_string(), Attr::str(destroy));
    }
    Attr::Dict(map)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_feature_shapes_keep_one_vocabulary() {
        let entity = entity("users", Attr::Array(vec![]));
        let Attr::Dict(map) = entity else {
            panic!("entity is a dict")
        };
        assert!(map.contains_key("name"));
        assert!(map.contains_key("fields"));

        let member = members([Attr::str("x")]);
        assert!(matches!(member, Attr::Array(items) if items.len() == 1));

        let participant = sequence_participant("lifeline");
        let Attr::Dict(map) = participant else {
            panic!("participant is a dict")
        };
        assert_eq!(map.get("kind"), Some(&Attr::str("participant")));
        assert_eq!(map.get("participant"), Some(&Attr::str("lifeline")));

        let frag = fragment("alt", vec!["a".to_string()], 1);
        let Attr::Dict(map) = frag else {
            panic!("fragment is a dict")
        };
        assert_eq!(map.get("kind"), Some(&Attr::str("alt")));
        assert!(map.contains_key("guards"));
        assert_eq!(map.get("operands"), Some(&Attr::int(1)));

        let message = sequence_message(
            "reply",
            Some("-->>"),
            true,
            Some(2),
            Some("deactivate"),
            None,
        );
        let Attr::Dict(map) = message else {
            panic!("message is a dict")
        };
        assert_eq!(map.get("kind"), Some(&Attr::str("reply")));
        assert_eq!(map.get("arrow"), Some(&Attr::str("-->>")));
        assert_eq!(map.get("reply"), Some(&Attr::bool(true)));
        assert_eq!(map.get("number"), Some(&Attr::int(2)));
        assert_eq!(map.get("activation"), Some(&Attr::str("deactivate")));
        assert!(!map.contains_key("destroy"));
    }
}
