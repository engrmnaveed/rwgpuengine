//! Playtests: parsed (stage 1), then each table decoded with its own rules;
//! and the checks that need the playtest's scene, which `rwgpu check` runs.

use std::collections::BTreeMap;

use rwgpuengine_core::codes;
use rwgpuengine_core::diag::{Diagnostic, Span};
use rwgpuengine_core::limits;
use rwgpuengine_core::text::did_you_mean_in;

use super::check::unknown_prop;
use super::parse::{Parsed, parse_checked};
use super::scene::{prefab_exists, prefab_names};
use super::vfs::Vfs;
use crate::defs::{self, PlaytestDef, SceneDef};
use crate::node::Table;
use crate::schema::{self, Fields};

/// Load a playtest. Returns `None` if it has errors. Scene references are
/// checked by [`check_project`].
pub fn load_playtest(vfs: &Vfs, path: &str) -> (Option<PlaytestDef>, Vec<Diagnostic>) {
    let (def, diags) = load_playtest_lenient(vfs, path);
    let failed = diags.iter().any(Diagnostic::is_error);
    (if failed { None } else { def }, diags)
}

/// Like [`load_playtest`], but returns whatever could be decoded even when
/// there are errors, so `check` can report cross-file problems in one pass.
/// Parsed (stage 1), then each table decoded with its own rules.
#[cold]
#[inline(never)]
pub(crate) fn load_playtest_lenient(vfs: &Vfs, path: &str) -> (Option<PlaytestDef>, Vec<Diagnostic>) {
    let mut diags = Vec::new();
    let Some(Parsed { src, root, .. }) = parse_checked(vfs, path, &schema::PLAYTEST_FILE, &mut diags) else {
        if !vfs.contains(path) {
            diags.push(Diagnostic::new(&codes::FILE_NOT_FOUND, format!("playtest `{path}` not found")));
        }
        return (None, diags);
    };
    // A command runs through every table of a playtest at every frame.
    let tables = ["input", "expect", "shot"].into_iter().flat_map(|k| root.array(k).unwrap_or(&[]));
    let max = limits::PLAYTEST_TABLES.value;
    if let Some(past) = tables.clone().nth(max as usize) {
        let n = tables.count();
        diags.push(
            Diagnostic::new(
                &codes::TOO_LARGE,
                format!("the playtest has {n} [[input]], [[expect]] and [[shot]] tables, more than a playtest can have ({max})"),
            )
            .at(&src, past.span)
            .hint("split it into several playtests"),
        );
        return (None, diags);
    }
    let empty = Table::default();
    let test_t = root.table("test").unwrap_or(&empty);
    let test = Fields::new(test_t, &schema::TEST);
    let frames = test.int("frames") as u64;

    let mut inputs = Vec::new();
    for node in root.array("input").unwrap_or(&[]) {
        let Some(t) = node.as_table() else { continue };
        let kinds: Vec<&str> =
            ["press", "hold", "tap", "tap_cell", "camera"].into_iter().filter(|k| t.has(k)).collect();
        if kinds.len() != 1 {
            let found = if kinds.is_empty() { "none".to_string() } else { kinds.join(" and ") };
            diags.push(
                Diagnostic::new(
                    &codes::INVALID_VALUE,
                    if t.has("tap_cell") {
                        format!("tap_cell cannot be combined with another input (found {found})")
                    } else {
                        format!("[[input]] needs exactly one of `press`, `hold`, `tap` or `camera` (found {found})")
                    },
                )
                .at(&src, node.span)
                .hint("split it into separate [[input]] tables"),
            );
            continue;
        }
        if t.has("for") && !t.has("hold") && !t.has("tap") {
            diags.push(
                Diagnostic::new(&codes::INVALID_VALUE, "`for` only applies to `hold` or `tap`")
                    .at(&src, t.key_span("for", node.span))
                    .hint("use `hold = \"...\"` or `tap = [x, y]` with `for`, or remove `for`"),
            );
        }
        if let Some(input) = defs::decode_input(t) {
            if input.frame >= frames {
                diags.push(
                    Diagnostic::new(
                        &codes::INPUT_AFTER_END,
                        format!("input at frame {} never happens: the playtest runs frames 0..{frames}", input.frame),
                    )
                    .at(&src, t.value_span("frame", node.span)),
                );
            }
            inputs.push(input);
        }
    }

    let mut expects = Vec::new();
    for node in root.array("expect").unwrap_or(&[]) {
        let Some(t) = node.as_table() else { continue };
        let line = src.locate(node.span.start).0;
        if t.has("camera_center") || t.has("camera_turn") {
            let mixed: Vec<&str> = [
                "entity",
                "prefab",
                "event",
                "sound",
                "music",
                "pos",
                "at",
                "heading",
                "enabled",
                "solid",
                "props",
                "props_at_least",
                "props_at_most",
                "speed_min",
                "speed_max",
                "text",
                "count",
                "other",
                "at_least",
                "at_most",
                "signal",
                "reason",
                "against",
                "changed",
                "volume_min",
                "volume_max",
                "pitch_min",
                "pitch_max",
            ]
            .into_iter()
            .filter(|k| t.has(k))
            .collect();
            if !mixed.is_empty() {
                diags.push(
                    Diagnostic::new(
                        &codes::INVALID_VALUE,
                        format!("[[expect]] with camera keys cannot use `{}`", mixed.join("`, `")),
                    )
                    .at(&src, node.span)
                    .hint("split it into separate [[expect]] tables"),
                );
                continue;
            }
            if let Some(f) = t.int("frame")
                && f as u64 > frames
            {
                diags.push(
                    Diagnostic::new(
                        &codes::INVALID_VALUE,
                        format!("expect at frame {f} is after the last frame ({frames})"),
                    )
                    .at(&src, t.value_span("frame", node.span)),
                );
            }
            expects.push(defs::decode_expect(t, node.span, line));
            continue;
        }
        if t.has("camera_tol") {
            diags.push(
                Diagnostic::new(
                    &codes::INVALID_VALUE,
                    "`camera_tol` only applies with `camera_center` or `camera_turn`",
                )
                .at(&src, t.key_span("camera_tol", node.span)),
            );
        }
        if t.has("sound") || t.has("music") {
            let sound_bounds = ["volume_min", "volume_max", "pitch_min", "pitch_max"];
            if !t.has("sound") {
                for key in sound_bounds {
                    if t.has(key) {
                        diags.push(
                            Diagnostic::new(&codes::INVALID_VALUE, format!("`{key}` only applies with `sound`"))
                                .at(&src, t.key_span(key, node.span)),
                        );
                    }
                }
            }
            if let (Some(lo), Some(hi)) = (t.num("volume_min"), t.num("volume_max"))
                && lo > hi
            {
                diags.push(
                    Diagnostic::new(
                        &codes::INVALID_VALUE,
                        format!("`volume_min = {lo}` is more than `volume_max = {hi}`"),
                    )
                    .at(&src, t.value_span("volume_min", node.span)),
                );
            }
            if let (Some(lo), Some(hi)) = (t.num("pitch_min"), t.num("pitch_max"))
                && lo > hi
            {
                diags.push(
                    Diagnostic::new(
                        &codes::INVALID_VALUE,
                        format!("`pitch_min = {lo}` is more than `pitch_max = {hi}`"),
                    )
                    .at(&src, t.value_span("pitch_min", node.span)),
                );
            }
            if let Some(f) = t.int("frame")
                && f as u64 > frames
            {
                diags.push(
                    Diagnostic::new(
                        &codes::INVALID_VALUE,
                        format!("expect at frame {f} is after the last frame ({frames})"),
                    )
                    .at(&src, t.value_span("frame", node.span)),
                );
            }
            expects.push(defs::decode_expect(t, node.span, line));
            continue;
        }
        for key in ["volume_min", "volume_max", "pitch_min", "pitch_max"] {
            if t.has(key) {
                diags.push(
                    Diagnostic::new(&codes::INVALID_VALUE, format!("`{key}` only applies with `sound`"))
                        .at(&src, t.key_span(key, node.span)),
                );
            }
        }
        if t.has("count") && !t.has("prefab") {
            diags.push(
                Diagnostic::new(&codes::INVALID_VALUE, "`count` only applies with `prefab`")
                    .at(&src, t.key_span("count", node.span))
                    .hint("add `prefab = \"...\"` to count its copies; count events with `event` and `at_least`/`at_most`"),
            );
            continue;
        }
        if t.has("prefab") && t.has("event") {
            // Events about a prefab: `count`/`pos` belong to copy counts.
            let wrong: Vec<&str> = [
                "count",
                "pos",
                "enabled",
                "solid",
                "props",
                "props_at_least",
                "props_at_most",
                "speed_min",
                "speed_max",
                "text",
            ]
            .into_iter()
            .filter(|k| t.has(k))
            .collect();
            if !wrong.is_empty() {
                diags.push(
                    Diagnostic::new(
                        &codes::INVALID_VALUE,
                        format!(
                            "[[expect]] with `event` and `prefab` counts events about the prefab; it cannot use `{}`",
                            wrong.join("`, `")
                        ),
                    )
                    .at(&src, node.span)
                    .hint(
                        "count events with `at_least`/`at_most`; count copies in a separate [[expect]] without `event`",
                    ),
                );
                continue;
            }
        } else if t.has("prefab") {
            let extra: Vec<&str> = [
                "entity",
                "enabled",
                "solid",
                "props",
                "props_at_least",
                "props_at_most",
                "speed_min",
                "speed_max",
                "text",
                "at",
                "heading",
            ]
            .into_iter()
            .filter(|k| t.has(k))
            .collect();
            if !extra.is_empty() {
                diags.push(
                    Diagnostic::new(
                        &codes::INVALID_VALUE,
                        format!("[[expect]] with `prefab` counts copies; it cannot use `{}`", extra.join("`, `")),
                    )
                    .at(&src, node.span)
                    .hint("a copy count takes `count` and optionally `pos` (add `event` to count events about the prefab instead)"),
                );
                continue;
            }
            for key in ["other", "at_most", "at_least", "signal", "reason", "against"] {
                if t.has(key) {
                    diags.push(
                        Diagnostic::new(&codes::INVALID_VALUE, format!("`{key}` only applies to event expectations"))
                            .at(&src, t.key_span(key, node.span))
                            .hint("use `count` to check how many copies exist"),
                    );
                }
            }
            expects.push(defs::decode_expect(t, node.span, line));
            continue;
        }
        let state_keys: Vec<&str> = [
            "pos",
            "enabled",
            "solid",
            "props",
            "props_at_least",
            "props_at_most",
            "speed_min",
            "speed_max",
            "text",
            "at",
            "heading",
        ]
        .into_iter()
        .filter(|k| t.has(k))
        .collect();
        if !t.has("event") && (!t.has("entity") || state_keys.is_empty()) {
            diags.push(Diagnostic::new(&codes::INVALID_VALUE, "[[expect]] checks nothing").at(&src, node.span).hint(
                "use `entity` with `pos`/`at`/`heading`/`enabled`/`solid`/`props`/`text`, `prefab` with `count`, or \
                 `event` (optionally with `entity`/`signal`)",
            ));
            continue;
        }
        if t.has("event") && !state_keys.is_empty() {
            diags.push(
                Diagnostic::new(
                    &codes::INVALID_VALUE,
                    format!("[[expect]] mixes `event` with `{}`", state_keys.join("`, `")),
                )
                .at(&src, node.span)
                .hint("split it into two [[expect]] tables"),
            );
            continue;
        }
        for key in ["other", "at_most", "at_least", "signal"] {
            if t.has(key) && !t.has("event") {
                diags.push(
                    Diagnostic::new(&codes::INVALID_VALUE, format!("`{key}` only applies to event expectations"))
                        .at(&src, t.key_span(key, node.span))
                        .hint("add `event = \"...\"`, or remove it"),
                );
            }
        }
        if let (Some(lo), Some(hi)) = (t.int("at_least"), t.int("at_most"))
            && lo > hi
        {
            diags.push(
                Diagnostic::new(&codes::INVALID_VALUE, format!("`at_least = {lo}` is more than `at_most = {hi}`"))
                    .at(&src, t.value_span("at_least", node.span)),
            );
        }
        if t.has("changed") && t.str("event") != Some("action") {
            diags.push(
                Diagnostic::new(&codes::INVALID_VALUE, "`changed` only applies to `event = \"action\"`")
                    .at(&src, t.key_span("changed", node.span))
                    .hint("add `event = \"action\"`, or remove `changed`"),
            );
        }
        if t.has("reason") && t.str("event") != Some("blocked") {
            diags.push(
                Diagnostic::new(&codes::INVALID_VALUE, "`reason` only applies to `event = \"blocked\"`")
                    .at(&src, t.key_span("reason", node.span))
                    .hint("add `event = \"blocked\"`, or remove `reason`"),
            );
        }
        if t.has("against") && t.str("event") != Some("hit") {
            diags.push(
                Diagnostic::new(&codes::INVALID_VALUE, "`against` only applies to `event = \"hit\"`")
                    .at(&src, t.key_span("against", node.span))
                    .hint("add `event = \"hit\"`, or remove `against`"),
            );
        }
        if let (Some(lo), Some(hi)) = (t.num("speed_min"), t.num("speed_max"))
            && lo > hi
        {
            diags.push(
                Diagnostic::new(&codes::INVALID_VALUE, format!("`speed_min = {lo}` is more than `speed_max = {hi}`"))
                    .at(&src, t.value_span("speed_min", node.span)),
            );
        }
        let exp = defs::decode_expect(t, node.span, line);
        for (field_name, map) in [("props_at_least", &exp.props_at_least), ("props_at_most", &exp.props_at_most)] {
            for (k, v) in map {
                if v.as_num().is_none() {
                    diags.push(
                        Diagnostic::new(
                            &codes::INVALID_VALUE,
                            format!("[[expect]] `{field_name}.{k}` must be a number, found {}", v.type_name()),
                        )
                        .at(&src, t.value_span(field_name, node.span)),
                    );
                }
            }
        }
        for (k, lo_v) in &exp.props_at_least {
            let hi = exp.props_at_most.iter().find(|(mk, _)| mk == k).and_then(|(_, v)| v.as_num());
            if let (Some(lo), Some(hi)) = (lo_v.as_num(), hi)
                && lo > hi
            {
                diags.push(
                    Diagnostic::new(
                        &codes::INVALID_VALUE,
                        format!("`props_at_least.{k} = {lo}` is more than `props_at_most.{k} = {hi}`"),
                    )
                    .at(&src, t.value_span("props_at_least", node.span)),
                );
            }
        }
        if let Some(f) = t.int("frame")
            && f as u64 > frames
        {
            diags.push(
                Diagnostic::new(
                    &codes::INVALID_VALUE,
                    format!("expect at frame {f} is after the last frame ({frames})"),
                )
                .at(&src, t.value_span("frame", node.span)),
            );
        }
        expects.push(exp);
    }

    let mut shots = Vec::new();
    for node in root.array("shot").unwrap_or(&[]) {
        let Some(t) = node.as_table() else { continue };
        let shot = defs::decode_shot(t, src.locate(node.span.start).0);
        if shot.downsample > 1 && shot.max_diff_pixels != 0 {
            diags.push(
                Diagnostic::new(&codes::INVALID_VALUE, "a compact reference requires exact pixels")
                    .at(&src, node.span)
                    .hint("remove max_diff_pixels or set downsample = 1"),
            );
        }
        shots.push(shot);
    }

    let name = path.rsplit('/').next().unwrap_or(path).trim_end_matches(".toml").to_string();
    let def = PlaytestDef {
        path: path.to_string(),
        name,
        doc: test.opt_str("doc"),
        scene: test.opt_str("scene"),
        scene_span: test_t.value_span("scene", Span::default()),
        frames,
        seed: test.opt_int("seed").map(|s| s as u64),
        inputs,
        expects,
        shots,
        src,
    };
    (Some(def), diags)
}

/// A scene's names, for the playtests that run it: in file order (for
/// hints), and each with the first entity that gives it.
pub(crate) struct Names {
    order: Vec<String>,
    first: BTreeMap<String, usize>,
}

impl Names {
    pub fn of(scene: &SceneDef) -> Names {
        let mut first = BTreeMap::new();
        for (i, e) in scene.entities.iter().enumerate() {
            if let Some(n) = &e.name {
                first.entry(n.clone()).or_insert(i);
            }
        }
        Names { order: scene.entities.iter().filter_map(|e| e.name.clone()).collect(), first }
    }

    fn contains(&self, name: &str) -> bool {
        self.first.contains_key(name)
    }

    fn iter(&self) -> impl Iterator<Item = &str> {
        self.order.iter().map(String::as_str)
    }
}

/// The checks of a playtest's `[[expect]]`s that need its scene: the prefabs
/// and entities they name, and the props and labels they read.
pub(crate) fn expectations(
    vfs: &Vfs,
    def: &PlaytestDef,
    scene: &SceneDef,
    names: &Names,
    scene_path: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for exp in &def.expects {
        if let Some(p) = &exp.prefab
            && !prefab_exists(vfs, p)
        {
            let all = prefab_names(vfs);
            let hint = did_you_mean_in(&def.src, p, all.iter().map(String::as_str))
                .unwrap_or_else(|| format!("there is no prefabs/{p}.toml"));
            diagnostics.push(
                Diagnostic::new(&codes::UNKNOWN_PREFAB, format!("[[expect]] counts unknown prefab `{p}`"))
                    .at(&def.src, exp.span)
                    .hint(hint),
            );
        }
        let has_name =
            |name: &str| names.contains(name) || scene.traffic.as_ref().is_some_and(|t| t.owns_entity_name(name));
        let traffic_hint = |name: &str| -> Option<String> {
            let t = scene.traffic.as_ref()?;
            if name.starts_with("traffic_car_") {
                if t.cars == 0 {
                    Some("`[traffic]` has `cars = 0`, so no `traffic_car_N` entities exist".into())
                } else {
                    Some(format!("`[traffic]` creates `traffic_car_0`..`traffic_car_{}` ({} cars)", t.cars - 1, t.cars))
                }
            } else if name.starts_with("traffic_person_") {
                if t.people == 0 {
                    Some("`[traffic]` has `people = 0`, so no `traffic_person_N` entities exist".into())
                } else {
                    Some(format!(
                        "`[traffic]` creates `traffic_person_0`..`traffic_person_{}` ({} people)",
                        t.people - 1,
                        t.people
                    ))
                }
            } else {
                None
            }
        };
        if let Some(name) = &exp.other
            && !has_name(name)
        {
            let hint = traffic_hint(name)
                .or_else(|| did_you_mean_in(&def.src, name, names.iter()))
                .unwrap_or_else(|| format!("{scene_path} has no entity named `{name}`"));
            diagnostics.push(
                Diagnostic::new(&codes::UNKNOWN_ENTITY, format!("[[expect]] `other` names unknown entity `{name}`"))
                    .at(&def.src, exp.other_span)
                    .hint(hint),
            );
        }
        if let Some(name) = &exp.entity
            && !has_name(name)
        {
            let hint = traffic_hint(name)
                .or_else(|| did_you_mean_in(&def.src, name, names.iter()))
                .unwrap_or_else(|| format!("{scene_path} has no entity named `{name}`"));
            diagnostics.push(
                Diagnostic::new(&codes::UNKNOWN_ENTITY, format!("[[expect]] names unknown entity `{name}`"))
                    .at(&def.src, exp.span)
                    .hint(hint),
            );
        }
        let Some(target) = exp.entity.as_deref().and_then(|n| names.first.get(n)).map(|&i| &scene.entities[i]) else {
            continue;
        };
        let at = Span::new(exp.span.start, exp.span.start);
        for (k, v) in &exp.props {
            match target.prop(k) {
                None => diagnostics.push(unknown_prop(target, k, "[[expect]] props", &def.src, exp.span)),
                Some(cur) if !cur.accepts(v) && !v.accepts(cur) => diagnostics.push(
                    Diagnostic::new(
                        &codes::PROP_TYPE,
                        format!(
                            "[[expect]] props.{k} = {} is {}, but `{}`.{k} is {}",
                            v.literal(),
                            v.type_name(),
                            target.name.as_deref().unwrap_or("?"),
                            cur.type_name()
                        ),
                    )
                    .at(&def.src, exp.span),
                ),
                Some(_) => {}
            }
        }
        for (field_name, map) in [("props_at_least", &exp.props_at_least), ("props_at_most", &exp.props_at_most)] {
            for (k, v) in map {
                if v.as_num().is_none() {
                    continue;
                }
                match target.prop(k) {
                    None => diagnostics.push(unknown_prop(
                        target,
                        k,
                        &format!("[[expect]] {field_name}"),
                        &def.src,
                        exp.span,
                    )),
                    Some(cur) if cur.as_num().is_none() => diagnostics.push(
                        Diagnostic::new(
                            &codes::PROP_TYPE,
                            format!(
                                "[[expect]] {field_name}.{k} expects a number, but `{}`.{k} is {}",
                                target.name.as_deref().unwrap_or("?"),
                                cur.type_name()
                            ),
                        )
                        .at(&def.src, exp.span),
                    ),
                    Some(_) => {}
                }
            }
        }
        if (exp.speed_min.is_some() || exp.speed_max.is_some()) && target.body.is_none() {
            diagnostics.push(
                Diagnostic::new(
                    &codes::INVALID_VALUE,
                    format!(
                        "[[expect]] `speed_min`/`speed_max` checks a body's speed, but `{}` has no `body`",
                        target.name.as_deref().unwrap_or("?")
                    ),
                )
                .at(&def.src, at)
                .hint("add a `body` component to the entity, or remove `speed_min`/`speed_max`"),
            );
        }
        if exp.text.is_some() && target.label.is_none() {
            diagnostics.push(
                Diagnostic::new(
                    &codes::INVALID_VALUE,
                    format!(
                        "[[expect]] `text` checks a label, but `{}` has no label",
                        target.name.as_deref().unwrap_or("?")
                    ),
                )
                .at(&def.src, at)
                .hint("check `props` instead, or add `label = { text = \"...\" }` to the entity"),
            );
        }
    }
}
