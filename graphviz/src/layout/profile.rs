//! Layout compatibility profiles ("graphviz" or "d2") as a table-driven
//! algorithm composition selector (T-052).
//!
//! Every engine has a default profile and a table row describing the
//! counterpart algorithm for each profile in the other family:
//! - Graphviz-native engines (dot, neato, fdp, sfdp, twopi, circo, osage,
//!   patchwork, nop1/nop2) default to `graphviz` (the exact existing,
//!   byte-compatible Graphviz behavior).
//! - d2 / ELK / TALA-derived engines and the graphviz-rs extras default to
//!   `d2`.
//!
//! Setting the graph attribute `profile` to the opposite value redirects the
//! layout to the table's target algorithm in one step.  The redirect happens
//! at the public dispatch boundary (gvc::layout / Job::layout / subgraph
//! overrides) and calls the target plugin directly, so profiles never recurse.
//! Missing counterparts fail closed with an Aborted message; a counterpart
//! whose feature is compiled out reports the missing feature instead of
//! silently degrading.
use crate::cgraph::model::{AttrCat, Graph};
use crate::gvc::Engine;
use crate::layout::{LayoutCtx, LayoutFailure};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Profile {
    Graphviz,
    D2,
}

impl Profile {
    pub(crate) fn parse(raw: &str) -> Option<Profile> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "graphviz" => Some(Profile::Graphviz),
            "d2" => Some(Profile::D2),
            _ => None,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Profile::Graphviz => "graphviz",
            Profile::D2 => "d2",
        }
    }
}

/// One candidate target algorithm in the composition table.  `feature` is
/// the graphviz-rs feature that compiles the target engine in.
#[derive(Clone, Copy, Debug)]
struct ProfileCandidate {
    engine: &'static str,
    feature: &'static str,
}

impl ProfileCandidate {
    const fn new(engine: &'static str, feature: &'static str) -> Self {
        ProfileCandidate { engine, feature }
    }
}

/// One row of the table-driven algorithm composition selector.
#[derive(Clone, Copy, Debug)]
struct ProfileRoute {
    engine: &'static str,
    default: Profile,
    /// Target algorithm(s) to compose when `profile=d2` is requested on a
    /// graphviz-default engine (ordered preference).
    d2: &'static [ProfileCandidate],
    /// Target algorithm(s) to compose when `profile=graphviz` is requested on
    /// a d2-default engine (ordered preference).
    graphviz: &'static [ProfileCandidate],
}

const DOT_D2: &[ProfileCandidate] = &[
    ProfileCandidate::new("tala", "layout-tala"),
    ProfileCandidate::new("layered", "layout-layered"),
];
const NEATO_D2: &[ProfileCandidate] = &[ProfileCandidate::new("elk-stress", "layout-elk-graph")];
const FDP_D2: &[ProfileCandidate] = &[ProfileCandidate::new("elk-force", "layout-elk-graph")];
const TWOPI_D2: &[ProfileCandidate] = &[ProfileCandidate::new("elk-radial", "layout-elk-graph")];
const OSAGE_D2: &[ProfileCandidate] = &[ProfileCandidate::new("elk-box", "layout-elk-pack")];
const DOT_TARGET: &[ProfileCandidate] = &[ProfileCandidate::new("dot", "layout-dot")];
const FDP_TARGET: &[ProfileCandidate] = &[ProfileCandidate::new("fdp", "layout-fdp")];
const NEATO_TARGET: &[ProfileCandidate] = &[ProfileCandidate::new("neato", "layout-neato")];
const TWOPI_TARGET: &[ProfileCandidate] = &[ProfileCandidate::new("twopi", "layout-twopi")];
const OSAGE_TARGET: &[ProfileCandidate] = &[ProfileCandidate::new("osage", "layout-osage")];
const TREE_TARGET: &[ProfileCandidate] = &[ProfileCandidate::new("tree", "layout-tree")];

/// Table-driven algorithm composition selector (T-052).
///
/// Rows are keyed by the canonical engine name (`Engine::name()`), so the
/// table stays independent of which opt-in features are compiled: a target
/// candidate is resolved through `Engine::parse`, which returns `None` when
/// its feature is absent and the resolver reports the missing feature.
const PROFILE_COMPOSITIONS: &[ProfileRoute] = &[
    ProfileRoute {
        engine: "dot",
        default: Profile::Graphviz,
        d2: DOT_D2,
        graphviz: &[],
    },
    ProfileRoute {
        engine: "neato",
        default: Profile::Graphviz,
        d2: NEATO_D2,
        graphviz: &[],
    },
    ProfileRoute {
        engine: "fdp",
        default: Profile::Graphviz,
        d2: FDP_D2,
        graphviz: &[],
    },
    ProfileRoute {
        engine: "sfdp",
        default: Profile::Graphviz,
        d2: &[],
        graphviz: &[],
    },
    ProfileRoute {
        engine: "twopi",
        default: Profile::Graphviz,
        d2: TWOPI_D2,
        graphviz: &[],
    },
    ProfileRoute {
        engine: "circo",
        default: Profile::Graphviz,
        d2: &[],
        graphviz: &[],
    },
    ProfileRoute {
        engine: "osage",
        default: Profile::Graphviz,
        d2: OSAGE_D2,
        graphviz: &[],
    },
    ProfileRoute {
        engine: "patchwork",
        default: Profile::Graphviz,
        d2: &[],
        graphviz: &[],
    },
    ProfileRoute {
        engine: "nop1",
        default: Profile::Graphviz,
        d2: &[],
        graphviz: &[],
    },
    ProfileRoute {
        engine: "nop2",
        default: Profile::Graphviz,
        d2: &[],
        graphviz: &[],
    },
    ProfileRoute {
        engine: "layered",
        default: Profile::D2,
        d2: &[],
        graphviz: DOT_TARGET,
    },
    ProfileRoute {
        engine: "elk-layered",
        default: Profile::D2,
        d2: &[],
        graphviz: DOT_TARGET,
    },
    ProfileRoute {
        engine: "dagre",
        default: Profile::D2,
        d2: &[],
        graphviz: DOT_TARGET,
    },
    ProfileRoute {
        engine: "tala",
        default: Profile::D2,
        d2: &[],
        graphviz: DOT_TARGET,
    },
    ProfileRoute {
        engine: "elk-force",
        default: Profile::D2,
        d2: &[],
        graphviz: FDP_TARGET,
    },
    ProfileRoute {
        engine: "elk-stress",
        default: Profile::D2,
        d2: &[],
        graphviz: NEATO_TARGET,
    },
    ProfileRoute {
        engine: "elk-radial",
        default: Profile::D2,
        d2: &[],
        graphviz: TWOPI_TARGET,
    },
    ProfileRoute {
        engine: "elk-mrtree",
        default: Profile::D2,
        d2: &[],
        graphviz: TREE_TARGET,
    },
    ProfileRoute {
        engine: "forceatlas2",
        default: Profile::D2,
        d2: &[],
        graphviz: FDP_TARGET,
    },
    ProfileRoute {
        engine: "linlog",
        default: Profile::D2,
        d2: &[],
        graphviz: FDP_TARGET,
    },
    ProfileRoute {
        engine: "tree",
        default: Profile::D2,
        d2: &[],
        graphviz: DOT_TARGET,
    },
    ProfileRoute {
        engine: "elk-box",
        default: Profile::D2,
        d2: &[],
        graphviz: OSAGE_TARGET,
    },
    ProfileRoute {
        engine: "elk-fixed",
        default: Profile::D2,
        d2: &[],
        graphviz: OSAGE_TARGET,
    },
    ProfileRoute {
        engine: "elk-random",
        default: Profile::D2,
        d2: &[],
        graphviz: OSAGE_TARGET,
    },
    ProfileRoute {
        engine: "elk-spore-overlap",
        default: Profile::D2,
        d2: &[],
        graphviz: OSAGE_TARGET,
    },
    ProfileRoute {
        engine: "elk-spore-compaction",
        default: Profile::D2,
        d2: &[],
        graphviz: OSAGE_TARGET,
    },
    ProfileRoute {
        engine: "elk-rectangle-packing",
        default: Profile::D2,
        d2: &[],
        graphviz: OSAGE_TARGET,
    },
    ProfileRoute {
        engine: "grid",
        default: Profile::D2,
        d2: &[],
        graphviz: &[],
    },
    ProfileRoute {
        engine: "sequence",
        default: Profile::D2,
        d2: &[],
        graphviz: &[],
    },
    ProfileRoute {
        engine: "sequence2",
        default: Profile::D2,
        d2: &[],
        graphviz: &[],
    },
    ProfileRoute {
        engine: "near",
        default: Profile::D2,
        d2: &[],
        graphviz: &[],
    },
    ProfileRoute {
        engine: "d2-ports",
        default: Profile::D2,
        d2: &[],
        graphviz: &[],
    },
    ProfileRoute {
        engine: "pivot-mds",
        default: Profile::D2,
        d2: &[],
        graphviz: &[],
    },
    ProfileRoute {
        engine: "maxent-stress",
        default: Profile::D2,
        d2: &[],
        graphviz: &[],
    },
    ProfileRoute {
        engine: "radial-tree",
        default: Profile::D2,
        d2: &[],
        graphviz: &[],
    },
    ProfileRoute {
        engine: "strip-treemap",
        default: Profile::D2,
        d2: &[],
        graphviz: &[],
    },
    ProfileRoute {
        engine: "fm3",
        default: Profile::D2,
        d2: &[],
        graphviz: &[],
    },
];

fn route_for(engine: Engine) -> Option<&'static ProfileRoute> {
    PROFILE_COMPOSITIONS
        .iter()
        .find(|route| route.engine == engine.name())
}

pub(crate) fn default_profile(engine: Engine) -> Profile {
    route_for(engine).map_or(Profile::D2, |route| route.default)
}

pub(crate) fn requested_profile(g: &Graph, engine: Engine) -> Result<Profile, LayoutFailure> {
    resolve_requested(engine, g.attr(&[], AttrCat::Graph, "profile"))
}

/// Resolve the requested profile from the engine-specific options directly.
/// `prepare_cgraph` copies every `engine_specific` entry onto the graph as a
/// local attribute, so this agrees with [`requested_profile`] on a prepared
/// graph while letting a schedule decide whether to delegate before it builds
/// the cgraph working set.
pub(crate) fn requested_profile_for_options(
    engine: Engine,
    options: &drawing_ir::layout_bridge::LayoutEngineOptions,
) -> Result<Profile, LayoutFailure> {
    let raw = options
        .engine_specific
        .get("profile")
        .map(|value| match value {
            drawing_ir::layout_bridge::EngineValue::Bool(b) => b.to_string(),
            drawing_ir::layout_bridge::EngineValue::Int(i) => i.to_string(),
            drawing_ir::layout_bridge::EngineValue::Float(f) => f.to_string(),
            drawing_ir::layout_bridge::EngineValue::Str(s) => s.clone(),
        });
    resolve_requested(engine, raw.as_deref())
}

fn resolve_requested(engine: Engine, raw: Option<&str>) -> Result<Profile, LayoutFailure> {
    match raw {
        None => Ok(default_profile(engine)),
        Some(raw) => Profile::parse(raw).ok_or_else(|| LayoutFailure::Aborted {
            message: format!(
                "invalid layout profile \"{raw}\" for engine \"{}\": expected \"graphviz\" or \"d2\"",
                engine.name()
            )
            .into(),
            anchor: "layout/profile",
        }),
    }
}

pub(crate) fn effective_engine(g: &Graph, engine: Engine) -> Result<Engine, LayoutFailure> {
    resolve_effective(engine, requested_profile(g, engine)?)
}

/// Option-based counterpart of [`effective_engine`] for prepared-schedule
/// boundaries.
pub(crate) fn effective_engine_for_options(
    engine: Engine,
    options: &drawing_ir::layout_bridge::LayoutEngineOptions,
) -> Result<Engine, LayoutFailure> {
    resolve_effective(engine, requested_profile_for_options(engine, options)?)
}

fn resolve_effective(engine: Engine, requested: Profile) -> Result<Engine, LayoutFailure> {
    let Some(route) = route_for(engine) else {
        return Err(unsupported(engine, requested));
    };
    if requested == route.default {
        return Ok(engine);
    }
    let candidates = match requested {
        Profile::D2 => route.d2,
        Profile::Graphviz => route.graphviz,
    };
    resolve_candidate(engine, requested, candidates)
}

fn resolve_candidate(
    engine: Engine,
    profile: Profile,
    candidates: &'static [ProfileCandidate],
) -> Result<Engine, LayoutFailure> {
    if candidates.is_empty() {
        return Err(unsupported(engine, profile));
    }
    for candidate in candidates {
        if let Some(target) = Engine::parse(candidate.engine) {
            return Ok(target);
        }
    }
    Err(missing_feature(engine, profile, candidates))
}

pub(crate) fn layout_with_profile(
    g: &mut Graph,
    engine: Engine,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let effective = effective_engine(g, engine)?;
    match crate::gvc::plugin_for(effective) {
        Some(plugin) => plugin.layout(g, ctx),
        None => Err(LayoutFailure::Unimplemented(effective.name())),
    }
}

fn unsupported(engine: Engine, profile: Profile) -> LayoutFailure {
    LayoutFailure::Aborted {
        message: format!(
            "layout profile \"{}\" is not supported by engine \"{}\": no {} counterpart is defined",
            profile.name(),
            engine.name(),
            profile.name()
        )
        .into(),
        anchor: "layout/profile",
    }
}

fn missing_feature(
    engine: Engine,
    profile: Profile,
    candidates: &'static [ProfileCandidate],
) -> LayoutFailure {
    let target = candidates
        .iter()
        .map(|candidate| candidate.engine)
        .collect::<Vec<_>>()
        .join("/");
    let features = candidates
        .iter()
        .map(|candidate| format!("\"{}\"", candidate.feature))
        .collect::<Vec<_>>()
        .join(" or ");
    LayoutFailure::Aborted {
        message: format!(
            "layout profile \"{}\" on engine \"{}\" requires the {target} engine (feature {features}), which is not compiled in this build",
            profile.name(),
            engine.name()
        )
        .into(),
        anchor: "layout/profile",
    }
}
