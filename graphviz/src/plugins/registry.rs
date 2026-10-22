// Generated from the pinned build's plugin tables (graphviz-16.1.0,
// e41c710): plugin/<dir>/gvplugin_*.c apis[] order and each referenced
// gvplugin_installed_t array's typestrs, in registration order.

use super::Api;

pub(crate) const PACKAGES: &[(&str, &[(Api, &[&str])])] = &[
    ("vt", &[
        (Api::Device, &[
            "vt:cairo",
            "vt-24bit:cairo",
            "vt-4up:cairo",
            "vt-6up:cairo",
            "vt-8up:cairo",
            "vt-8up2:cairo",
        ]),
    ]),
    ("core", &[
        (Api::Device, &[
            "dot:dot",
            "gv:dot",
            "canon:dot",
            "plain:dot",
            "plain-ext:dot",
            "xdot:xdot",
            "xdot1.2:xdot",
            "xdot1.4:xdot",
        ]),
        (Api::Device, &[
            "fig:fig",
        ]),
        (Api::Device, &[
            "ismap:map",
            "cmap:map",
            "imap:map",
            "cmapx:map",
            "imap_np:map",
            "cmapx_np:map",
        ]),
        (Api::Device, &[
            "ps:ps",
            "ps2:ps",
            "eps:ps",
        ]),
        (Api::Device, &[
            "svg:svg",
            "svgz:svg",
            "svg_inline:svg",
        ]),
        (Api::Device, &[
            "json:json",
            "json0:json",
            "dot_json:json",
            "xdot_json:json",
        ]),
        (Api::Device, &[
            "tk:tk",
        ]),
        (Api::Device, &[
            "pic:pic",
        ]),
        (Api::Device, &[
            "pov:pov",
        ]),
        (Api::Render, &[
            "dot",
            "xdot",
        ]),
        (Api::Render, &[
            "fig",
        ]),
        (Api::Render, &[
            "map",
        ]),
        (Api::Render, &[
            "ps",
        ]),
        (Api::Render, &[
            "svg",
            "svg_inline",
        ]),
        (Api::Render, &[
            "json",
            "json0",
            "dot_json",
            "xdot_json",
        ]),
        (Api::Render, &[
            "tk",
        ]),
        (Api::Render, &[
            "pic",
        ]),
        (Api::Render, &[
            "pov",
        ]),
        (Api::LoadImage, &[
            "png:svg",
            "gif:svg",
            "jpeg:svg",
            "jpe:svg",
            "jpg:svg",
            "png:fig",
            "gif:fig",
            "jpeg:fig",
            "jpe:fig",
            "jpg:fig",
            "png:vrml",
            "gif:vrml",
            "jpeg:vrml",
            "jpe:vrml",
            "jpg:vrml",
            "eps:ps",
            "ps:ps",
            "(lib):ps",
            "png:map",
            "gif:map",
            "jpeg:map",
            "jpe:map",
            "jpg:map",
            "ps:map",
            "eps:map",
            "svg:map",
            "png:dot",
            "gif:dot",
            "jpeg:dot",
            "jpe:dot",
            "jpg:dot",
            "ps:dot",
            "eps:dot",
            "svg:dot",
            "png:xdot",
            "gif:xdot",
            "jpeg:xdot",
            "jpe:xdot",
            "jpg:xdot",
            "ps:xdot",
            "eps:xdot",
            "svg:xdot",
            "svg:svg",
            "gif:tk",
        ]),
    ]),
    ("neato_layout", &[
        (Api::Layout, &[
            "neato",
            "fdp",
            "sfdp",
            "twopi",
            "circo",
            "patchwork",
            "osage",
            "nop",
            "nop1",
            "nop2",
        ]),
    ]),
    ("dot_layout", &[
        (Api::Layout, &[
            "dot",
        ]),
    ]),
];
