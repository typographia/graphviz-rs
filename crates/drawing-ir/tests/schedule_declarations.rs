//! T-064: algorithms.td schedule declarations become layout sub-schedules.
use drawing_ir::pass::{
    Anchor, AnchorKind, Entry, Pass, algorithm_layout_schedule, expand_layout_entry,
    schedule_from_algorithm_entries,
};
use drawing_ir::schema_gen::{AlgorithmScheduleEntry, algorithm};

fn pass_names(schedule: &drawing_ir::pass::Schedule) -> Vec<&str> {
    schedule
        .entries
        .iter()
        .map(|entry| match entry {
            Entry::Pass(pass) => pass.name.as_str(),
            Entry::Nested { .. } => "<nested>",
        })
        .collect()
}

#[test]
fn dot_declares_the_layout_phase_schedule() {
    let info = algorithm("dot").expect("dot registered");
    assert_eq!(info.schedule.len(), 7);
    let schedule = algorithm_layout_schedule("dot").expect("dot has a declared schedule");
    assert_eq!(
        pass_names(&schedule),
        [
            "dot.prepare",
            "dot.rank",
            "dot.order",
            "dot.position",
            "dot.route",
            "dot.postproc",
            "dot.publish",
        ]
    );
    let Entry::Pass(rank) = &schedule.entries[1] else {
        panic!("rank is atomic");
    };
    assert_eq!(rank.options.get("includes"), Some("acyclic"));
    let Entry::Pass(order) = &schedule.entries[2] else {
        panic!("order is atomic");
    };
    assert_eq!(order.options.get("algorithm"), Some("mincross"));
    let Entry::Pass(route) = &schedule.entries[4] else {
        panic!("route is atomic");
    };
    assert_eq!(route.options.get("router"), Some("splines"));
}

#[test]
fn undeclared_algorithms_stay_atomic_and_layout_entry_expands() {
    assert_eq!(
        pass_names(&algorithm_layout_schedule("neato").expect("neato declared")),
        [
            "neato.prepare",
            "neato.layout",
            "neato.postproc",
            "neato.publish"
        ]
    );
    assert_eq!(
        pass_names(&algorithm_layout_schedule("sfdp").expect("sfdp declared")),
        [
            "sfdp.prepare",
            "sfdp.layout",
            "sfdp.postproc",
            "sfdp.publish"
        ]
    );
    for (engine, prefix) in [
        ("dagre", "dagre"),
        ("elk.layered", "elk_layered"),
        ("tala", "tala"),
        ("grid", "grid"),
        ("near", "near"),
        ("sequence", "sequence"),
        ("sequence2", "sequence2"),
        ("forceatlas2", "forceatlas2"),
        ("linlog", "linlog"),
        ("pivot-mds", "pivot_mds"),
        ("maxent-stress", "maxent_stress"),
        ("radial-tree", "radial_tree"),
        ("strip-treemap", "strip_treemap"),
        ("fm3", "fm3"),
        ("tree", "tree"),
        ("d2.ports", "d2_ports"),
        ("elk.force", "elk_force"),
        ("elk.stress", "elk_stress"),
        ("elk.radial", "elk_radial"),
        ("elk.mrtree", "elk_mrtree"),
        ("elk.box", "elk_box"),
        ("elk.fixed", "elk_fixed"),
        ("elk.random", "elk_random"),
        ("elk.spore-overlap", "elk_spore_overlap"),
        ("elk.spore-compaction", "elk_spore_compaction"),
        ("elk.rectangle-packing", "elk_rectangle_packing"),
    ] {
        assert_eq!(
            pass_names(
                &algorithm_layout_schedule(engine)
                    .unwrap_or_else(|| panic!("{engine} has a declared schedule"))
            ),
            [
                format!("{prefix}.prepare"),
                format!("{prefix}.layout"),
                format!("{prefix}.postproc"),
                format!("{prefix}.publish"),
            ],
            "{engine} schedule phase names"
        );
    }
    for (engine, prefix) in [
        ("fdp", "fdp"),
        ("twopi", "twopi"),
        ("circo", "circo"),
        ("osage", "osage"),
        ("patchwork", "patchwork"),
    ] {
        assert_eq!(
            pass_names(
                &algorithm_layout_schedule(engine)
                    .unwrap_or_else(|| panic!("{engine} has a declared schedule"))
            ),
            [
                format!("{prefix}.prepare"),
                format!("{prefix}.layout"),
                format!("{prefix}.postproc"),
                format!("{prefix}.publish"),
            ],
            "{engine} schedule phase names"
        );
    }
    assert_eq!(
        pass_names(&algorithm_layout_schedule("layered").expect("layered declared")),
        ["layered.prepare", "layered.layout", "layered.apply"]
    );
    for engine in ["nop1", "nop2"] {
        assert_eq!(
            pass_names(
                &algorithm_layout_schedule(engine)
                    .unwrap_or_else(|| panic!("{engine} has a declared schedule"))
            ),
            ["nop.prepare", "nop.layout", "nop.publish"]
        );
    }
    let atomic = Pass::new("layout")
        .with_option("engine", "custom-atomic")
        .with_option("rankdir", "LR");
    let schedule = expand_layout_entry(&atomic);
    assert_eq!(schedule.entries.len(), 1);
    let Entry::Pass(expanded) = &schedule.entries[0] else {
        panic!("undeclared algorithm stays atomic");
    };
    assert_eq!(expanded.name, "layout");
    assert_eq!(expanded.options.get("engine"), Some("custom-atomic"));
    assert_eq!(expanded.options.get("rankdir"), Some("LR"));

    let dot = expand_layout_entry(&Pass::new("layout").with_option("engine", "dot"));
    assert_eq!(dot.entries.len(), 7);
    let neato = expand_layout_entry(&Pass::new("layout").with_option("engine", "neato"));
    assert_eq!(neato.entries.len(), 4);
    let patchwork = expand_layout_entry(&Pass::new("layout").with_option("engine", "patchwork"));
    assert_eq!(patchwork.entries.len(), 4);
}

#[test]
fn nested_schedule_declarations_convert_recursively() {
    static INNER: &[AlgorithmScheduleEntry] = &[
        AlgorithmScheduleEntry::Pass {
            name: "layout.component",
            options: &[("mode", "node")],
        },
        AlgorithmScheduleEntry::Pass {
            name: "pack",
            options: &[],
        },
    ];
    static OUTER: &[AlgorithmScheduleEntry] = &[
        AlgorithmScheduleEntry::Pass {
            name: "prepare",
            options: &[],
        },
        AlgorithmScheduleEntry::Nested {
            anchor: "component",
            entries: INNER,
        },
    ];
    let schedule = schedule_from_algorithm_entries(OUTER);
    assert_eq!(pass_names(&schedule), ["prepare", "<nested>"]);
    let Entry::Nested { anchor, schedule } = &schedule.entries[1] else {
        panic!("nested entry");
    };
    assert_eq!(anchor.kind(), AnchorKind::Component);
    assert_eq!(*anchor, Anchor::component("components"));
    assert_eq!(pass_names(schedule), ["layout.component", "pack"]);
    let Entry::Pass(inner) = &schedule.entries[0] else {
        panic!("inner atomic pass");
    };
    assert_eq!(inner.options.get("mode"), Some("node"));

    static CLUSTERS: &[AlgorithmScheduleEntry] = &[AlgorithmScheduleEntry::Nested {
        anchor: "cluster",
        entries: &[AlgorithmScheduleEntry::Pass {
            name: "cluster.layout",
            options: &[],
        }],
    }];
    let cluster_schedule = schedule_from_algorithm_entries(CLUSTERS);
    assert_eq!(cluster_schedule.entries.len(), 1);
    match &cluster_schedule.entries[0] {
        Entry::Nested { anchor, .. } => assert_eq!(anchor.kind(), AnchorKind::Cluster),
        other => panic!("unexpected entry {other:?}"),
    }
}
