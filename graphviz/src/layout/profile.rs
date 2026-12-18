//! Layout compatibility profiles ("graphviz" or "d2").
//!
//! Every engine has a default profile:
//! - Graphviz-native engines (dot, neato, fdp, sfdp, twopi, circo, osage,
//!   patchwork, nop1/nop2) default to `graphviz` (the exact existing,
//!   byte-compatible Graphviz behavior).
//! - d2 / ELK / TALA-derived engines and the graphviz-rs extras default to
//!   `d2` (their existing behavior).
//!
//! Setting the graph attribute `profile` to the opposite value redirects the
//! layout to the counterpart engine in one step.  The redirect happens at the
//! public dispatch boundary (gvc::layout / Job::layout / subgraph overrides)
//! and calls the target plugin directly, so profiles never recurse.
//!
//! Family mappings:
//! - layered: dot <-> tala (preferred) or layered; layered/elk-layered/dagre/
//!   tala + graphviz -> dot
//! - force: fdp <-> elk-force; forceatlas2/linlog + graphviz -> fdp
//! - stress: neato <-> elk-stress
//! - radial: twopi <-> elk-radial
//! - tree: elk-mrtree + graphviz -> tree; tree + graphviz -> dot
//! - packing: osage <-> elk-box; other elk pack engines + graphviz -> osage
//! - missing counterparts (sfdp/circo/patchwork/nop + d2; grid/sequence/
//!   sequence2/near/d2.ports + graphviz) fail closed with an Aborted message.
//!
//! Code-level profile matrix (G-PROF-01):
//!
//! | engine family / engine                         | default  | d2 target                         | graphviz target |
//! |------------------------------------------------|----------|-----------------------------------|-----------------|
//! | layered: dot                                   | graphviz | tala (else layered)               | dot             |
//! | layered: layered/elk-layered/dagre/tala        | d2       | same engine                       | dot             |
//! | force: fdp                                     | graphviz | elk.force                         | fdp             |
//! | force: elk.force/forceatlas2/linlog            | d2       | same engine                       | fdp             |
//! | stress: neato / elk.stress                     | gv / d2  | elk.stress                        | neato           |
//! | radial: twopi / elk.radial                     | gv / d2  | elk.radial                        | twopi           |
//! | tree: tree / elk.mrtree                        | d2       | same engine                       | dot             |
//! | packing: osage / elk.box..elk.rectangle-packing| gv / d2  | elk.box                           | osage           |
//! | sfdp/circo/patchwork/nop1/nop2                 | graphviz | unsupported (Aborted)             | same engine     |
//! | grid/sequence/sequence2/near/d2.ports          | d2       | same engine                       | unsupported     |
//!
//! Option interactions under a redirected profile: options are read from the
//! target engine's attribute vocabulary after dispatch.  Shared layered-family
//! engines map direction/rankdir and spacing_node_node/ranksep/nodesep onto dot
//! canonical attributes (set only when absent), so explicit canonical dot attrs
//! win and graphviz-profile output matches direct dot.  Port-constrained
//! layered layouts use tailport/headport/ports under the d2 profile; redirecting
//! to graphviz runs dot's own port handling.  Invalid profile values are
//! rejected before dispatch (gvc graph attr path) and typed as the closed
//! ProfileAttr enum in Drawing IR algorithm options/layout_options (attr path).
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

pub(crate) fn is_graphviz_native(engine: Engine) -> bool {
    matches!(
        engine,
        Engine::Dot
            | Engine::Neato
            | Engine::Fdp
            | Engine::Sfdp
            | Engine::Twopi
            | Engine::Circo
            | Engine::Osage
            | Engine::Patchwork
            | Engine::Nop1
            | Engine::Nop2
    )
}

pub(crate) fn default_profile(engine: Engine) -> Profile {
    if is_graphviz_native(engine) {
        Profile::Graphviz
    } else {
        Profile::D2
    }
}

pub(crate) fn requested_profile(g: &Graph, engine: Engine) -> Result<Profile, LayoutFailure> {
    match g.attr(&[], AttrCat::Graph, "profile") {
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
    let requested = requested_profile(g, engine)?;
    if requested == default_profile(engine) {
        return Ok(engine);
    }
    match requested {
        Profile::D2 => graphviz_to_d2(engine),
        Profile::Graphviz => d2_to_graphviz(engine),
    }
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

#[allow(
    dead_code,
    reason = "only reached when a counterpart engine feature is disabled"
)]
fn missing_feature(
    engine: Engine,
    profile: Profile,
    target: &str,
    features: &str,
) -> LayoutFailure {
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

fn graphviz_to_d2(engine: Engine) -> Result<Engine, LayoutFailure> {
    match engine {
        Engine::Dot => dot_profile_d2(engine),
        _ => graphviz_to_d2_rest(engine),
    }
}

fn dot_profile_d2(engine: Engine) -> Result<Engine, LayoutFailure> {
    let _ = engine;
    #[cfg(feature = "layout-tala")]
    {
        Ok(Engine::Tala)
    }
    #[cfg(all(feature = "layout-layered", not(feature = "layout-tala")))]
    {
        Ok(Engine::Layered)
    }
    #[cfg(all(not(feature = "layout-layered"), not(feature = "layout-tala")))]
    {
        Err(missing_feature(
            engine,
            Profile::D2,
            "tala/layered",
            "\"layout-tala\" or \"layout-layered\"",
        ))
    }
}

fn graphviz_to_d2_rest(engine: Engine) -> Result<Engine, LayoutFailure> {
    match engine {
        Engine::Neato => {
            #[cfg(feature = "layout-elk-graph")]
            {
                Ok(Engine::ElkStress)
            }
            #[cfg(not(feature = "layout-elk-graph"))]
            {
                Err(missing_feature(
                    engine,
                    Profile::D2,
                    "elk-stress",
                    "\"layout-elk-graph\"",
                ))
            }
        }
        Engine::Fdp => {
            #[cfg(feature = "layout-elk-graph")]
            {
                Ok(Engine::ElkForce)
            }
            #[cfg(not(feature = "layout-elk-graph"))]
            {
                Err(missing_feature(
                    engine,
                    Profile::D2,
                    "elk-force",
                    "\"layout-elk-graph\"",
                ))
            }
        }
        Engine::Twopi => {
            #[cfg(feature = "layout-elk-graph")]
            {
                Ok(Engine::ElkRadial)
            }
            #[cfg(not(feature = "layout-elk-graph"))]
            {
                Err(missing_feature(
                    engine,
                    Profile::D2,
                    "elk-radial",
                    "\"layout-elk-graph\"",
                ))
            }
        }
        Engine::Osage => {
            #[cfg(feature = "layout-elk-pack")]
            {
                Ok(Engine::ElkBox)
            }
            #[cfg(not(feature = "layout-elk-pack"))]
            {
                Err(missing_feature(
                    engine,
                    Profile::D2,
                    "elk-box",
                    "\"layout-elk-pack\"",
                ))
            }
        }
        _ => Err(unsupported(engine, Profile::D2)),
    }
}

fn d2_to_graphviz(engine: Engine) -> Result<Engine, LayoutFailure> {
    match engine {
        #[cfg(feature = "layout-layered")]
        Engine::Layered => dot_target(engine),
        #[cfg(feature = "layout-elk-layered")]
        Engine::ElkLayered => dot_target(engine),
        #[cfg(feature = "layout-dagre")]
        Engine::Dagre => dot_target(engine),
        #[cfg(feature = "layout-tala")]
        Engine::Tala => dot_target(engine),
        #[cfg(feature = "layout-elk-graph")]
        Engine::ElkForce => fdp_target(engine),
        #[cfg(feature = "layout-elk-graph")]
        Engine::ElkStress => neato_target(engine),
        #[cfg(feature = "layout-elk-graph")]
        Engine::ElkRadial => twopi_target(engine),
        #[cfg(feature = "layout-elk-graph")]
        Engine::ElkMrTree => tree_target(engine),
        #[cfg(feature = "layout-force")]
        Engine::ForceAtlas2 => fdp_target(engine),
        #[cfg(feature = "layout-force")]
        Engine::LinLog => fdp_target(engine),
        #[cfg(feature = "layout-tree")]
        Engine::Tree => dot_target(engine),
        #[cfg(feature = "layout-elk-pack")]
        Engine::ElkBox
        | Engine::ElkFixed
        | Engine::ElkRandom
        | Engine::ElkSporeOverlap
        | Engine::ElkSporeCompaction
        | Engine::ElkRectanglePacking => osage_target(engine),
        _ => Err(unsupported(engine, Profile::Graphviz)),
    }
}

#[cfg(any(
    feature = "layout-layered",
    feature = "layout-elk-layered",
    feature = "layout-dagre",
    feature = "layout-tala",
    feature = "layout-tree"
))]
fn dot_target(engine: Engine) -> Result<Engine, LayoutFailure> {
    let _ = engine;
    #[cfg(feature = "layout-dot")]
    {
        Ok(Engine::Dot)
    }
    #[cfg(not(feature = "layout-dot"))]
    {
        Err(missing_feature(
            engine,
            Profile::Graphviz,
            "dot",
            "\"layout-dot\"",
        ))
    }
}

#[cfg(any(feature = "layout-elk-graph", feature = "layout-force"))]
fn fdp_target(engine: Engine) -> Result<Engine, LayoutFailure> {
    let _ = engine;
    #[cfg(feature = "layout-fdp")]
    {
        Ok(Engine::Fdp)
    }
    #[cfg(not(feature = "layout-fdp"))]
    {
        Err(missing_feature(
            engine,
            Profile::Graphviz,
            "fdp",
            "\"layout-fdp\"",
        ))
    }
}

#[cfg(feature = "layout-elk-graph")]
fn neato_target(engine: Engine) -> Result<Engine, LayoutFailure> {
    let _ = engine;
    #[cfg(feature = "layout-neato")]
    {
        Ok(Engine::Neato)
    }
    #[cfg(not(feature = "layout-neato"))]
    {
        Err(missing_feature(
            engine,
            Profile::Graphviz,
            "neato",
            "\"layout-neato\"",
        ))
    }
}

#[cfg(feature = "layout-elk-graph")]
fn twopi_target(engine: Engine) -> Result<Engine, LayoutFailure> {
    let _ = engine;
    #[cfg(feature = "layout-twopi")]
    {
        Ok(Engine::Twopi)
    }
    #[cfg(not(feature = "layout-twopi"))]
    {
        Err(missing_feature(
            engine,
            Profile::Graphviz,
            "twopi",
            "\"layout-twopi\"",
        ))
    }
}

#[cfg(feature = "layout-elk-graph")]
fn tree_target(engine: Engine) -> Result<Engine, LayoutFailure> {
    let _ = engine;
    #[cfg(feature = "layout-tree")]
    {
        Ok(Engine::Tree)
    }
    #[cfg(not(feature = "layout-tree"))]
    {
        Err(missing_feature(
            engine,
            Profile::Graphviz,
            "tree",
            "\"layout-tree\"",
        ))
    }
}

#[cfg(feature = "layout-elk-pack")]
fn osage_target(engine: Engine) -> Result<Engine, LayoutFailure> {
    let _ = engine;
    #[cfg(feature = "layout-osage")]
    {
        Ok(Engine::Osage)
    }
    #[cfg(not(feature = "layout-osage"))]
    {
        Err(missing_feature(
            engine,
            Profile::Graphviz,
            "osage",
            "\"layout-osage\"",
        ))
    }
}
