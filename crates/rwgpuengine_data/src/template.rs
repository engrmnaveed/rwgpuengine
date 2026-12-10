//! A template's file, `templates/NAME/template.toml` (ADR 0033): the engine
//! set up for one kind of game. The file names the kind of game, the parts of
//! the engine the template uses, its table in budgets.toml and its reference
//! game; the starter project lies beside it. `rwgpu` holds each template's
//! file and starter (`rwgpuengine_cli::templates`); `cargo xtask budgets`
//! holds each template to its own budgets.

use rwgpuengine_core::diag::{Diagnostic, SourceFile, Span};

use crate::node::parse_toml;
use crate::schema::{self, Checker, Fields};

/// The file's name in a template's folder.
pub const TEMPLATE_FILE: &str = "template.toml";

/// Streaming detail bands [near, full, far] in metres for the open-world
/// template (ADR 0039; held equal to `templates/open-world/template.toml` by a
/// test in `rwgpuengine_cli::templates`).
pub const OPEN_WORLD_BANDS: [f64; 3] = [90.0, 260.0, 900.0];

/// A template's file, checked against [`schema::TEMPLATE_FILE`].
#[derive(Clone, Debug)]
pub struct TemplateDef {
    pub name: String,
    pub kind: String,
    pub about: Option<String>,
    pub parts: Vec<String>,
    /// Its table in budgets.toml: `[template.<budgets>]`.
    pub budgets: String,
    /// The example folder of the engine's repository that proves it.
    pub reference_game: String,
    /// Streaming detail bands [near, full, far] in metres (optional).
    pub bands: Option<[f64; 3]>,
}

/// Read a template's file. `path` locates its diagnostics.
pub fn load_template(path: &str, text: &str) -> Result<TemplateDef, Vec<Diagnostic>> {
    let src = SourceFile::new(path, text);
    let root = parse_toml(&src).map_err(|d| vec![d])?;
    let mut diags = Vec::new();
    if !(Checker { src: &src, diags: &mut diags }.table(&root, &schema::TEMPLATE_FILE, Span::new(0, 0))) {
        return Err(diags);
    }
    let t = root.table("template").expect("checked: [template] is required");
    let f = Fields::new(t, &schema::TEMPLATE);
    let bands = f.opt_size3_f64("bands");
    if let Some([a, b, c]) = bands
        && !(a < b && b < c)
    {
        return Err(vec![
            Diagnostic::new(
                &rwgpuengine_core::codes::INVALID_VALUE,
                format!("`bands` must increase strictly ([near, full, far]), found [{a}, {b}, {c}]"),
            )
            .at(&src, t.value_span("bands", Span::new(0, 0)))
            .hint("for example `bands = [90, 260, 900]`"),
        ]);
    }
    Ok(TemplateDef {
        name: f.str("name"),
        kind: f.str("kind"),
        about: f.opt_str("about"),
        parts: f.strs("parts"),
        budgets: f.str("budgets"),
        reference_game: f.str("reference_game"),
        bands,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "[template]\nname = \"t\"\nkind = \"A test\"\nparts = [\"grid\", \"shapes\"]\nbudgets = \"t\"\n\
                        reference_game = \"examples/t\"\n";

    #[test]
    fn reads_a_template() {
        let t = load_template("templates/t/template.toml", GOOD).unwrap();
        assert_eq!((t.name.as_str(), t.kind.as_str(), t.budgets.as_str()), ("t", "A test", "t"));
        assert_eq!(t.parts, ["grid", "shapes"]);
        assert_eq!(t.about, None);
        assert_eq!(t.reference_game, "examples/t");
    }

    #[test]
    fn a_part_the_engine_does_not_have_is_an_error_with_a_suggestion() {
        let text = GOOD.replace("\"shapes\"", "\"shape\"");
        let d = load_template("t.toml", &text).unwrap_err();
        assert_eq!(d.len(), 1, "{d:?}");
        assert_eq!(d[0].code, "E0105");
        assert_eq!(d[0].line, Some(4));
        assert_eq!(d[0].hint.as_deref(), Some("did you mean `shapes`?"));
    }

    #[test]
    fn a_part_named_twice_an_unknown_key_and_a_missing_key_are_errors() {
        let twice = load_template("t.toml", &GOOD.replace("\"shapes\"", "\"grid\"")).unwrap_err();
        assert_eq!((twice[0].code, twice[0].message.as_str()), ("E0105", "`parts` names \"grid\" twice"));
        let unknown = load_template("t.toml", &format!("{GOOD}budget = 3\n")).unwrap_err();
        assert_eq!(unknown[0].code, "E0103");
        assert_eq!(unknown[0].hint.as_deref(), Some("did you mean `budgets`?"));
        let missing = load_template("t.toml", &GOOD.replace("budgets = \"t\"\n", "")).unwrap_err();
        assert_eq!(missing[0].code, "E0104");
        let empty = load_template("t.toml", &GOOD.replace("[\"grid\", \"shapes\"]", "[]")).unwrap_err();
        assert_eq!(empty[0].code, "E0102");
    }
}
