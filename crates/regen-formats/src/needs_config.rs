// SPDX-License-Identifier: Apache-2.0
//! The Sphinx-Needs configuration resource: the `[needs]` table of the TOML file Sphinx-Needs loads itself
//! (`needs_from_toml`, Sphinx-Needs 9.2.0 `docs/configuration.rst`). The file is supplied bytes: never searched
//! for, never taken from `conf.py`, and nothing in it is executed. It is read with ReGen's TOML reader into
//! closed data: need types, fields, link types, the identifier pattern and the switches that decide how a
//! need directive is read.
//!
//! Every option name of 9.2.0 is classified in `contracts/requirements/sphinx-needs-config-keys.json`:
//! *read* decides how a directive is read; *computed* makes a build produce values or needs the document does
//! not state, and is recorded in [`Configuration::computed`] so that a conversion out of RST can refuse;
//! *unused* is presentation, validation or build output. A key in none of the three lists is
//! `sphinx_needs_config_key`, also inside a type, field or link entry, where Sphinx-Needs itself warns and
//! goes on: ReGen has no warning channel, and a later release may give the key meaning. A value of the wrong
//! shape is `sphinx_needs_config`.
//!
//! One table is ReGen's own: `[regen.rst.directives]` maps a directive name to `"body"`, `"literal"` or
//! `"none"` and so settles `rst_directive_ambiguous` for a directive the built-in table does not know
//! (design 4.2). Sphinx-Needs reads only its own root table, so the same file serves both.
use crate::id_pattern::{self, Admission, Pattern};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use toml_edit::{Item, Table, Value};

pub const READ: &[&str] = &[
    "from_toml_table",
    "types",
    "fields",
    "links",
    "id_regex",
    "id_required",
    "id_length",
    "title_optional",
    "title_from_content",
    "max_title_length",
    "parse_dynamic_functions",
    "extra_options",
    "extra_links",
    "statuses",
    "tags",
    "part_prefix",
];
pub const COMPUTED: &[&str] = &[
    "global_options",
    "variants",
    "variant_options",
    "variant_data",
    "variant_data_file",
    "id_from_title",
    "services",
    "service_all_data",
    "external_needs",
    "import_keys",
    "import_parse_by_doctype",
    "needextend_strict",
    "template_folder",
    "render_context",
    "functions",
    "derive_max_links_per_need",
    "constraints",
    "constraint_failed_options",
    "duration_option",
    "completion_option",
];
pub const UNUSED: &[&str] = &[
    "include_needs",
    "allow_unsafe_filters",
    "filter_max_time",
    "views_max_items",
    "uml_process_max_time",
    "flow_engine",
    "flow_direction",
    "flow_legends",
    "flow_show_legend",
    "flow_show_links",
    "flow_link_types",
    "flow_configs",
    "graphviz_styles",
    "report_template",
    "diagram_template",
    "show_link_type",
    "show_link_title",
    "show_link_id",
    "file",
    "css",
    "role_need_template",
    "role_need_max_title_length",
    "table_style",
    "table_page_size",
    "table_page_sizes",
    "table_columns",
    "warnings",
    "warnings_always_warn",
    "layouts",
    "card_layouts",
    "default_layout",
    "default_style",
    "table_classes",
    "builder_filter",
    "string_links",
    "build_json",
    "reproducible_json",
    "json_exclude_fields",
    "json_remove_defaults",
    "json_include_link_conditions",
    "build_json_per_id",
    "build_json_per_id_path",
    "build_needumls",
    "permalink_file",
    "permalink_data",
    "debug_measurement",
    "debug_filters",
    "schema_validation_enabled",
    "schema_definitions",
    "schema_definitions_from_json",
    "schema_debug_active",
    "schema_debug_path",
    "schema_debug_ignore",
    "filter_data",
    "report_dead_links",
];
/// The keys of an entry, as 9.2.0 names them where it reports an unknown one (`docs/configuration.rst`, "needs_types", "needs_fields", "needs_links").
const TYPE_KEYS: &[&str] = &[
    "directive",
    "title",
    "prefix",
    "color",
    "style",
    "inherits",
    "fields",
    "links",
    "back_links",
    "id_regex",
];
const FIELD_KEYS: &[&str] = &[
    "default",
    "derive",
    "derive_by_type",
    "description",
    "nullable",
    "parse_dynamic_functions",
    "parse_variants",
    "predicates",
    "schema",
    "name",
    "severity",
];
const LINK_KEYS: &[&str] = &[
    "allow_dead_links",
    "color",
    "copy",
    "default",
    "derive",
    "derive_by_type",
    "description",
    "incoming",
    "outgoing",
    "parse_conditions",
    "parse_dynamic_functions",
    "parse_variants",
    "predicates",
    "schema",
    "style",
    "style_end",
    "style_part",
    "style_start",
    "target_types",
    "option",
    "summary",
    "severity",
];
const SCHEMA_KEYS: &[&str] = &[
    "type",
    "enum",
    "const",
    "format",
    "pattern",
    "minLength",
    "maxLength",
    "minimum",
    "maximum",
    "exclusiveMinimum",
    "exclusiveMaximum",
    "multipleOf",
    "items",
    "contains",
    "minItems",
    "maxItems",
    "minContains",
    "maxContains",
    "uniqueItems",
    "description",
];
/// The default need types of 9.2.0 (`docs/configuration.rst`, "needs_types"): directive, title, prefix.
const DEFAULT_TYPES: [(&str, &str, &str); 5] = [
    ("req", "Requirement", "R_"),
    ("spec", "Specification", "S_"),
    ("impl", "Implementation", "I_"),
    ("test", "Test Case", "T_"),
    ("need", "Need", "N_"),
];
/// The options every need directive takes beside `id` (9.2.0 `directives/need.py`, `NEED_DIRECTIVE_OPTIONS`), with the type of each (`data.py`, `NeedsCoreFields`);
/// and the two integer fields every build adds for `needgantt` unless the project declares them (`needs.py`, `duration_option`, `completion_option`).
const CORE_FIELDS: [(&str, Kind); 15] = [
    ("duration", Kind::Integer),
    ("completion", Kind::Integer),
    ("status", Kind::String),
    ("tags", Kind::List),
    ("collapse", Kind::Boolean),
    ("hide", Kind::Boolean),
    ("style", Kind::String),
    ("layout", Kind::String),
    ("template", Kind::String),
    ("pre_template", Kind::String),
    ("post_template", Kind::String),
    ("constraints", Kind::List),
    ("jinja_content", Kind::Boolean),
    ("delete", Kind::Boolean),
    ("title_from_content", Kind::Boolean),
];
/// Core fields a build computes: a project cannot declare them (`docs/configuration.rst`, "needs_fields").
pub const COMPUTED_FIELDS: &[&str] = &[
    "docname",
    "lineno",
    "lineno_content",
    "arch",
    "is_import",
    "is_external",
    "external_url",
    "external_css",
    "type_name",
    "type_prefix",
    "type_color",
    "type_style",
    "is_modified",
    "modifications",
    "is_need",
    "is_part",
    "parts",
    "id_parent",
    "id_complete",
    "pre_content",
    "post_content",
    "has_dead_links",
    "has_forbidden_dead_links",
    "constraints_results",
    "constraints_passed",
    "constraints_error",
    "doctype",
    "sections",
    "section_name",
    "signature",
    "parent_need",
    "full_title",
];

/// How an option value is typed (design 4.2, "A need directive").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    String,
    /// A string field whose schema gives `format` `date` or `date-time`.
    Date,
    Integer,
    Number,
    Boolean,
    /// An array of strings.
    List,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    /// The name as declared; an option matches it ignoring case.
    pub name: String,
    pub kind: Kind,
    /// `date` or `date-time` for [`Kind::Date`].
    pub format: Option<String>,
    /// The field's own `parse_dynamic_functions`; the global switch where absent.
    pub dynamic: Option<bool>,
    pub variants: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkType {
    pub name: String,
    /// `TARGET[condition]` is read (`parse_conditions`, default true).
    pub conditions: bool,
    pub dynamic: Option<bool>,
    pub variants: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NeedType {
    pub directive: String,
    pub title: String,
    pub prefix: String,
    pub inherits: Option<String>,
    pub id_regex: Option<Pattern>,
    /// Fields and link types the type declares for its own needs.
    pub fields: Vec<Field>,
    pub links: Vec<LinkType>,
}
/// How a directive outside the built-in table holds its content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentModel {
    Body,
    Literal,
    None,
}
/// What an option of a need directive is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Declared<'a> {
    Id,
    Field(&'a Field),
    Link(&'a LinkType),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Configuration {
    pub types: Vec<NeedType>,
    /// The core fields, then the project's fields in definition order.
    pub fields: Vec<Field>,
    /// `links`, then the project's link types in definition order.
    pub links: Vec<LinkType>,
    pub id_regex: Pattern,
    pub id_required: bool,
    pub title_optional: bool,
    pub title_from_content: bool,
    pub parse_dynamic_functions: bool,
    /// Every key that makes a build compute what the document does not state, as a dotted path.
    pub computed: Vec<String>,
    /// `[regen.rst.directives]`.
    pub directives: Vec<(String, ContentModel)>,
}
fn bad(message: impl Into<String>) -> Error {
    Error::invalid("sphinx_needs_config", message)
}
fn unknown(place: &str, key: &str) -> Error {
    Error::invalid(
        "sphinx_needs_config_key",
        format!("{place} holds the key {key:?}, which Sphinx-Needs 9.2.0 does not define there"),
    )
}
/// Equal ignoring ASCII case. Sphinx-Needs compares with `str.lower`; names that differ only in the case of a
/// non-ASCII letter are not matched here, so such an option is refused as unknown and never misread.
pub fn same_name(left: &str, right: &str) -> bool {
    left.eq_ignore_ascii_case(right)
}

/// One node of the TOML tree, whichever of its two spellings a table or a list has.
#[derive(Clone, Copy)]
enum Node<'a> {
    Item(&'a Item),
    Value(&'a Value),
    Table(&'a Table),
}
impl<'a> Node<'a> {
    fn value(self) -> Option<&'a Value> {
        match self {
            Self::Item(item) => item.as_value(),
            Self::Value(value) => Some(value),
            Self::Table(_) => None,
        }
    }
    fn table(self) -> Option<Vec<(&'a str, Node<'a>)>> {
        match self {
            Self::Table(table) => Some(
                table
                    .iter()
                    .map(|(key, item)| (key, Node::Item(item)))
                    .collect(),
            ),
            Self::Item(Item::Table(table)) => Some(
                table
                    .iter()
                    .map(|(key, item)| (key, Node::Item(item)))
                    .collect(),
            ),
            _ => self.value()?.as_inline_table().map(|table| {
                table
                    .iter()
                    .map(|(key, value)| (key, Node::Value(value)))
                    .collect()
            }),
        }
    }
    fn list(self) -> Option<Vec<Node<'a>>> {
        match self {
            Self::Item(Item::ArrayOfTables(tables)) => {
                Some(tables.iter().map(Node::Table).collect())
            }
            _ => self
                .value()?
                .as_array()
                .map(|array| array.iter().map(Node::Value).collect()),
        }
    }
    fn string(self) -> Option<&'a str> {
        self.value()?.as_str()
    }
    fn boolean(self) -> Option<bool> {
        self.value()?.as_bool()
    }
}
fn text(node: Node<'_>, place: &str) -> Result<String> {
    node.string()
        .map(str::to_owned)
        .ok_or_else(|| bad(format!("{place} is a string")))
}
fn flag(node: Node<'_>, place: &str) -> Result<bool> {
    node.boolean()
        .ok_or_else(|| bad(format!("{place} is a boolean")))
}
fn members<'a>(node: Node<'a>, place: &str) -> Result<Vec<(&'a str, Node<'a>)>> {
    node.table()
        .ok_or_else(|| bad(format!("{place} is a table")))
}
fn name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= 64
        && !name
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, ':' | '\\' | '`'))
}

struct Reader {
    computed: Vec<String>,
}
impl Reader {
    /// The value type a schema gives; `base` where the entry narrows a field that has one.
    fn schema(
        &mut self,
        node: Node<'_>,
        place: &str,
        base: Option<Kind>,
    ) -> Result<(Kind, Option<String>)> {
        let (mut kind, mut format, mut items) = (None, None, None);
        for (key, value) in members(node, place)? {
            if !SCHEMA_KEYS.contains(&key) {
                return Err(unknown(place, key));
            }
            match key {
                "type" => kind = Some(text(value, &format!("{place}.type"))?),
                "format" => format = Some(text(value, &format!("{place}.format"))?),
                "items" => {
                    for (key, value) in members(value, &format!("{place}.items"))? {
                        if !SCHEMA_KEYS.contains(&key) {
                            return Err(unknown(&format!("{place}.items"), key));
                        }
                        if key == "type" {
                            items = Some(text(value, &format!("{place}.items.type"))?);
                        }
                    }
                }
                _ => {}
            }
        }
        let stated = match kind.as_deref() {
            None => None,
            Some("string") => Some(Kind::String),
            Some("integer") => Some(Kind::Integer),
            Some("number") => Some(Kind::Number),
            Some("boolean") => Some(Kind::Boolean),
            Some("array") => Some(Kind::List),
            Some(other) => {
                return Err(bad(format!(
                    "{place}.type is {other:?}; a field is a string, an integer, a number, a boolean or an array"
                )));
            }
        };
        let kind = match (stated, base) {
            (Some(stated), Some(base))
                if stated != base && !(stated == Kind::String && base == Kind::Date) =>
            {
                return Err(bad(format!(
                    "{place}.type gives the field another type than its declaration"
                )));
            }
            (Some(stated), _) => stated,
            (None, Some(base)) => base,
            // 9.2.0: "By default the field schema will be {"type": "string"}".
            (None, None) => Kind::String,
        };
        if kind == Kind::List && items.as_deref().is_some_and(|items| items != "string") {
            // The view holds a list as strings; a list of numbers or booleans would change class without a rule.
            return Err(bad(format!(
                "{place}.items.type is not string: an array of another item type is outside the profile"
            )));
        }
        if matches!(kind, Kind::String | Kind::Date)
            && matches!(format.as_deref(), Some("date" | "date-time"))
        {
            return Ok((Kind::Date, format));
        }
        Ok((kind, None))
    }
    fn field(
        &mut self,
        name: &str,
        node: Node<'_>,
        place: &str,
        base: Option<&Field>,
    ) -> Result<Field> {
        if !name_ok(name) {
            return Err(bad(format!(
                "{place}: a field name is 1 to 64 characters without white space, colon, backslash or backquote"
            )));
        }
        let mut field = base.cloned().unwrap_or(Field {
            name: name.to_owned(),
            kind: Kind::String,
            format: None,
            dynamic: None,
            variants: false,
        });
        for (key, value) in members(node, place)? {
            if !FIELD_KEYS.contains(&key) {
                return Err(unknown(place, key));
            }
            match key {
                "schema" => {
                    (field.kind, field.format) = self.schema(
                        value,
                        &format!("{place}.schema"),
                        base.map(|base| base.kind),
                    )?
                }
                "parse_dynamic_functions" => {
                    field.dynamic = Some(flag(value, &format!("{place}.parse_dynamic_functions"))?)
                }
                "parse_variants" => {
                    field.variants = flag(value, &format!("{place}.parse_variants"))?;
                    if field.variants {
                        self.computed.push(format!("{place}.parse_variants"));
                    }
                }
                "name" => {
                    if text(value, &format!("{place}.name"))? != name {
                        return Err(bad(format!("{place}.name differs from the entry's name")));
                    }
                }
                "nullable" => {
                    flag(value, &format!("{place}.nullable"))?;
                }
                "default" | "predicates" | "derive" | "derive_by_type" => {
                    self.computed.push(format!("{place}.{key}"))
                }
                _ => {}
            }
        }
        Ok(field)
    }
    fn link(
        &mut self,
        name: &str,
        node: Node<'_>,
        place: &str,
        base: Option<&LinkType>,
    ) -> Result<LinkType> {
        if !name_ok(name) {
            return Err(bad(format!(
                "{place}: a link type name is 1 to 64 characters without white space, colon, backslash or backquote"
            )));
        }
        let mut link = base.cloned().unwrap_or(LinkType {
            name: name.to_owned(),
            conditions: true,
            dynamic: None,
            variants: false,
        });
        for (key, value) in members(node, place)? {
            if !LINK_KEYS.contains(&key) {
                return Err(unknown(place, key));
            }
            match key {
                "parse_conditions" => {
                    link.conditions = flag(value, &format!("{place}.parse_conditions"))?
                }
                "parse_dynamic_functions" => {
                    link.dynamic = Some(flag(value, &format!("{place}.parse_dynamic_functions"))?)
                }
                "parse_variants" => {
                    link.variants = flag(value, &format!("{place}.parse_variants"))?;
                    if link.variants {
                        self.computed.push(format!("{place}.parse_variants"));
                    }
                }
                // `copy` stores the links a second time under `links`: a value the document does not state.
                "copy" => {
                    if flag(value, &format!("{place}.copy"))? {
                        self.computed.push(format!("{place}.copy"));
                    }
                }
                "option" => {
                    if text(value, &format!("{place}.option"))? != name {
                        return Err(bad(format!("{place}.option differs from the entry's name")));
                    }
                }
                "incoming" | "outgoing" => {
                    text(value, &format!("{place}.{key}"))?;
                }
                "default" | "predicates" | "derive" | "derive_by_type" => {
                    self.computed.push(format!("{place}.{key}"))
                }
                _ => {}
            }
        }
        Ok(link)
    }
}
fn core_fields() -> Vec<Field> {
    CORE_FIELDS
        .iter()
        .map(|(name, kind)| Field {
            name: (*name).to_owned(),
            kind: *kind,
            format: None,
            dynamic: None,
            variants: false,
        })
        .collect()
}
impl Configuration {
    /// The configuration of profile `rst`: no need type, so every directive outside the built-in table is carried uninterpreted.
    pub fn none() -> Self {
        Self {
            types: Vec::new(),
            fields: Vec::new(),
            links: Vec::new(),
            id_regex: Pattern::parse(id_pattern::DEFAULT)
                .expect("the default pattern is in the subset"),
            id_required: false,
            title_optional: false,
            title_from_content: false,
            parse_dynamic_functions: true,
            computed: Vec::new(),
            directives: Vec::new(),
        }
    }
    /// Read the `[needs]` table of a supplied TOML file.
    pub fn parse(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<Self> {
        let document =
            crate::toml::Document::parse_with_cancel(bytes, limits, cancel).map_err(|error| {
                if error.disposition == regen_core::contracts::Disposition::InvalidInput {
                    bad(format!("the configuration is not TOML: {}", error.message))
                        .at(error.offset.unwrap_or(0) as usize)
                } else {
                    error
                }
            })?;
        let root = document.root();
        let needs = root
            .get("needs")
            .map(Node::Item)
            .ok_or_else(|| bad("the configuration has no [needs] table"))?;
        let mut reader = Reader {
            computed: Vec::new(),
        };
        let mut configuration = Self {
            fields: core_fields(),
            links: vec![LinkType {
                name: "links".to_owned(),
                conditions: true,
                dynamic: None,
                variants: false,
            }],
            id_required: false,
            ..Self::none()
        };
        // The `[variants]` table is variant data (9.2.0, "Variant data: the [variants] table").
        if root.get("variants").is_some() {
            reader.computed.push("variants".to_owned());
        }
        let (mut types, mut extra_options, mut extra_links, mut fields, mut links) =
            (None, None, None, None, None);
        for (key, value) in members(needs, "needs")? {
            crate::source::check_cancel(cancel)?;
            let place = format!("needs.{key}");
            if COMPUTED.contains(&key) {
                reader.computed.push(place);
                continue;
            }
            if UNUSED.contains(&key) {
                continue;
            }
            if !READ.contains(&key) {
                return Err(unknown("needs", key));
            }
            match key {
                "types" => types = Some(value),
                "fields" => fields = Some(value),
                "links" => links = Some(value),
                "extra_options" => extra_options = Some(value),
                "extra_links" => extra_links = Some(value),
                "id_regex" => {
                    configuration.id_regex = Pattern::parse(
                        value
                            .string()
                            .ok_or_else(|| bad("needs.id_regex is a string"))?,
                    )?
                }
                "id_required" => configuration.id_required = flag(value, &place)?,
                "title_optional" => configuration.title_optional = flag(value, &place)?,
                "title_from_content" => configuration.title_from_content = flag(value, &place)?,
                "parse_dynamic_functions" => {
                    configuration.parse_dynamic_functions = flag(value, &place)?
                }
                "statuses" | "tags" => {
                    for entry in value
                        .list()
                        .ok_or_else(|| bad(format!("{place} is a list")))?
                    {
                        if entry.string().is_none() {
                            members(entry, &place)?;
                        }
                    }
                }
                _ => {}
            }
        }
        // Fields: the deprecated list, then the table; an entry of a core field's name narrows it.
        let declare = |configuration: &mut Self,
                       reader: &mut Reader,
                       name: &str,
                       node: Option<Node<'_>>,
                       place: &str|
         -> Result<()> {
            if COMPUTED_FIELDS.contains(&name)
                || matches!(name, "id" | "title" | "type" | "content")
            {
                return Err(bad(format!(
                    "{place} names a core field a project cannot declare"
                )));
            }
            if configuration.links.iter().any(|link| {
                same_name(&link.name, name) || same_name(&format!("{}_back", link.name), name)
            }) {
                return Err(bad(format!(
                    "{place}: a field and a link type share a name"
                )));
            }
            let existing = configuration
                .fields
                .iter()
                .position(|field| same_name(&field.name, name));
            if let Some(at) = existing
                && configuration.fields[at].name != name
            {
                return Err(bad(format!("{place}: two fields differ only in case")));
            }
            let base = existing.map(|at| configuration.fields[at].clone());
            let field = match node {
                Some(node) => reader.field(name, node, place, base.as_ref())?,
                None => base.unwrap_or(Field {
                    name: name.to_owned(),
                    kind: Kind::String,
                    format: None,
                    dynamic: None,
                    variants: false,
                }),
            };
            if !name_ok(name) {
                return Err(bad(format!(
                    "{place}: a field name is 1 to 64 characters without white space, colon, backslash or backquote"
                )));
            }
            match existing {
                Some(at) => configuration.fields[at] = field,
                None => configuration.fields.push(field),
            }
            Ok(())
        };
        if let Some(node) = extra_options {
            for entry in node
                .list()
                .ok_or_else(|| bad("needs.extra_options is a list"))?
            {
                match entry.string() {
                    Some(name) => declare(
                        &mut configuration,
                        &mut reader,
                        name,
                        None,
                        &format!("needs.extra_options.{name}"),
                    )?,
                    None => {
                        let name = members(entry, "needs.extra_options")?
                            .into_iter()
                            .find(|(key, _)| *key == "name")
                            .and_then(|(_, value)| value.string())
                            .ok_or_else(|| {
                                bad("an entry of needs.extra_options names its field")
                            })?;
                        declare(
                            &mut configuration,
                            &mut reader,
                            name,
                            Some(entry),
                            &format!("needs.extra_options.{name}"),
                        )?;
                    }
                }
            }
        }
        if let Some(node) = fields {
            for (name, entry) in members(node, "needs.fields")? {
                declare(
                    &mut configuration,
                    &mut reader,
                    name,
                    Some(entry),
                    &format!("needs.fields.{name}"),
                )?;
            }
        }
        let declare = |configuration: &mut Self,
                       reader: &mut Reader,
                       name: &str,
                       node: Node<'_>,
                       place: &str|
         -> Result<()> {
            if configuration
                .fields
                .iter()
                .any(|field| same_name(&field.name, name))
                || matches!(
                    name.to_ascii_lowercase().as_str(),
                    "id" | "title" | "type" | "content"
                )
            {
                return Err(bad(format!(
                    "{place}: a link type and a field share a name"
                )));
            }
            let existing = configuration
                .links
                .iter()
                .position(|link| same_name(&link.name, name));
            if let Some(at) = existing
                && configuration.links[at].name != name
            {
                return Err(bad(format!("{place}: two link types differ only in case")));
            }
            let base = existing.map(|at| configuration.links[at].clone());
            let link = reader.link(name, node, place, base.as_ref())?;
            match existing {
                Some(at) => configuration.links[at] = link,
                None => configuration.links.push(link),
            }
            Ok(())
        };
        if let Some(node) = extra_links {
            for entry in node
                .list()
                .ok_or_else(|| bad("needs.extra_links is a list"))?
            {
                let name = members(entry, "needs.extra_links")?
                    .into_iter()
                    .find(|(key, _)| *key == "option")
                    .and_then(|(_, value)| value.string())
                    .ok_or_else(|| bad("an entry of needs.extra_links names its option"))?;
                declare(
                    &mut configuration,
                    &mut reader,
                    name,
                    entry,
                    &format!("needs.extra_links.{name}"),
                )?;
            }
        }
        if let Some(node) = links {
            for (name, entry) in members(node, "needs.links")? {
                declare(
                    &mut configuration,
                    &mut reader,
                    name,
                    entry,
                    &format!("needs.links.{name}"),
                )?;
            }
        }
        configuration.types = configuration.need_types(types, &mut reader)?;
        // `[regen.rst.directives]`: ReGen's own closed table.
        if let Some(regen) = root.get("regen") {
            for (key, value) in members(Node::Item(regen), "regen")? {
                if key != "rst" {
                    return Err(unknown("regen", key));
                }
                for (key, value) in members(value, "regen.rst")? {
                    if key != "directives" {
                        return Err(unknown("regen.rst", key));
                    }
                    for (name, model) in members(value, "regen.rst.directives")? {
                        let model = match model.string() {
                            Some("body") => ContentModel::Body,
                            Some("literal") => ContentModel::Literal,
                            Some("none") => ContentModel::None,
                            _ => {
                                return Err(bad(format!(
                                    "regen.rst.directives.{name} is \"body\", \"literal\" or \"none\""
                                )));
                            }
                        };
                        if !name_ok(name)
                            || configuration
                                .types
                                .iter()
                                .any(|kind| same_name(&kind.directive, name))
                        {
                            return Err(bad(format!(
                                "regen.rst.directives.{name} names a need type or is not a directive name"
                            )));
                        }
                        configuration
                            .directives
                            .push((name.to_ascii_lowercase(), model));
                    }
                }
            }
        }
        configuration.computed = reader.computed;
        Ok(configuration)
    }
    /// The need types (9.2.0, "needs_types"): the given list once an entry gives a title and a prefix, else the
    /// five default types, each narrowed by an entry of its name.
    fn need_types(&self, node: Option<Node<'_>>, reader: &mut Reader) -> Result<Vec<NeedType>> {
        let mut entries: Vec<(String, Vec<(&str, Node<'_>)>)> = Vec::new();
        if let Some(node) = node {
            if let Some(list) = node.list() {
                for entry in list {
                    let entry = members(entry, "an entry of needs.types")?;
                    let directive = entry
                        .iter()
                        .find(|(key, _)| *key == "directive")
                        .and_then(|(_, value)| value.string())
                        .ok_or_else(|| bad("an entry of needs.types names its directive"))?;
                    entries.push((directive.to_owned(), entry));
                }
            } else {
                for (directive, entry) in members(node, "needs.types")? {
                    let entry = members(entry, &format!("needs.types.{directive}"))?;
                    if entry.iter().any(|(key, value)| {
                        *key == "directive" && value.string() != Some(directive)
                    }) {
                        return Err(bad(format!(
                            "needs.types.{directive}.directive differs from its key"
                        )));
                    }
                    entries.push((directive.to_owned(), entry));
                }
            }
        }
        let default =
            |directive: &str| DEFAULT_TYPES.iter().find(|(name, _, _)| *name == directive);
        let mut found: Vec<NeedType> = Vec::new();
        let mut complete = false;
        for (directive, entry) in &entries {
            let place = format!("needs.types.{directive}");
            // Docutils reads a directive name as `(?:(?!_)\w)+(?:[-._+:](?:(?!_)\w)+)*`; the profile reads the ASCII names.
            let simple = !directive.is_empty()
                && directive.len() <= 64
                && directive.split(['-', '.', '_', '+', ':']).all(|part| {
                    !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
                });
            if !simple {
                return Err(bad(format!(
                    "{place}: a directive name is ASCII letters and digits joined by single - . _ + or :"
                )));
            }
            if found
                .iter()
                .any(|kind| same_name(&kind.directive, directive))
            {
                return Err(bad(format!("{place}: the directive is declared twice")));
            }
            let mut kind = NeedType {
                directive: directive.clone(),
                title: String::new(),
                prefix: String::new(),
                inherits: None,
                id_regex: None,
                fields: Vec::new(),
                links: Vec::new(),
            };
            let (mut title, mut prefix) = (None, None);
            for (key, value) in entry {
                if !TYPE_KEYS.contains(key) {
                    return Err(unknown(&place, key));
                }
                match *key {
                    "title" => title = Some(text(*value, &format!("{place}.title"))?),
                    "prefix" => prefix = Some(text(*value, &format!("{place}.prefix"))?),
                    "color" | "style" => {
                        text(*value, &format!("{place}.{key}"))?;
                    }
                    "inherits" => kind.inherits = Some(text(*value, &format!("{place}.inherits"))?),
                    "id_regex" => {
                        kind.id_regex =
                            Some(Pattern::parse(value.string().ok_or_else(|| {
                                bad(format!("{place}.id_regex is a string"))
                            })?)?)
                    }
                    "fields" => {
                        for (name, node) in members(*value, &format!("{place}.fields"))? {
                            let base = self
                                .fields
                                .iter()
                                .find(|field| same_name(&field.name, name));
                            if base.is_some_and(|base| base.name != name)
                                || self.links.iter().any(|link| same_name(&link.name, name))
                            {
                                return Err(bad(format!(
                                    "{place}.fields.{name} differs from a declared name only in case, or names a link type"
                                )));
                            }
                            kind.fields.push(reader.field(
                                name,
                                node,
                                &format!("{place}.fields.{name}"),
                                base,
                            )?);
                        }
                    }
                    "links" => {
                        for (name, node) in members(*value, &format!("{place}.links"))? {
                            let base = self.links.iter().find(|link| same_name(&link.name, name));
                            if base.is_some_and(|base| base.name != name)
                                || self.fields.iter().any(|field| same_name(&field.name, name))
                            {
                                return Err(bad(format!(
                                    "{place}.links.{name} differs from a declared name only in case, or names a field"
                                )));
                            }
                            kind.links.push(reader.link(
                                name,
                                node,
                                &format!("{place}.links.{name}"),
                                base,
                            )?);
                        }
                    }
                    "back_links" => {
                        members(*value, &format!("{place}.back_links"))?;
                    }
                    _ => {}
                }
            }
            match (title, prefix, default(directive)) {
                (Some(title), Some(prefix), _) => {
                    (kind.title, kind.prefix) = (title, prefix);
                    complete = true;
                }
                (None, None, Some((_, title, prefix))) => {
                    (kind.title, kind.prefix) = ((*title).to_owned(), (*prefix).to_owned())
                }
                // Sphinx-Needs ignores such an entry with a warning; without a warning channel it is refused.
                _ => {
                    return Err(bad(format!(
                        "{place} gives a title and a prefix, or names a default type and gives neither"
                    )));
                }
            }
            found.push(kind);
        }
        if !complete {
            found = DEFAULT_TYPES
                .iter()
                .map(|(directive, title, prefix)| {
                    found
                        .iter()
                        .find(|kind| kind.directive == *directive)
                        .cloned()
                        .unwrap_or(NeedType {
                            directive: (*directive).to_owned(),
                            title: (*title).to_owned(),
                            prefix: (*prefix).to_owned(),
                            inherits: None,
                            id_regex: None,
                            fields: Vec::new(),
                            links: Vec::new(),
                        })
                })
                .collect();
        }
        for kind in &found {
            // `inherits` names one other type; a chain that returns to its start is no declaration.
            let (mut at, mut steps) = (kind, 0);
            while let Some(parent) = &at.inherits {
                at = found
                    .iter()
                    .find(|other| other.directive == *parent)
                    .ok_or_else(|| {
                        bad(format!(
                            "needs.types.{}.inherits names no need type",
                            at.directive
                        ))
                    })?;
                steps += 1;
                if steps > found.len() {
                    return Err(bad(format!(
                        "needs.types.{}.inherits forms a cycle",
                        kind.directive
                    )));
                }
            }
        }
        Ok(found)
    }
    /// The need type of a directive name. Docutils looks a directive up by its lower-cased name.
    pub fn need_type(&self, directive: &str) -> Option<&NeedType> {
        self.types
            .iter()
            .find(|kind| same_name(&kind.directive, directive))
    }
    /// A type and the types it inherits from, nearest first.
    pub fn lineage<'a>(&'a self, kind: &'a NeedType) -> Vec<&'a NeedType> {
        let mut chain = vec![kind];
        while let Some(parent) = chain
            .last()
            .and_then(|last| last.inherits.as_ref())
            .and_then(|parent| self.types.iter().find(|other| other.directive == *parent))
        {
            if chain.len() > self.types.len() {
                break;
            }
            chain.push(parent);
        }
        chain
    }
    /// What an option of a need of `kind` is: `id`, a field or a link type, matched ignoring case (9.2.0, "needs_fields": "A directive option matches a field or link type ignoring case").
    pub fn option<'a>(&'a self, kind: &'a NeedType, name: &str) -> Option<Declared<'a>> {
        if same_name(name, "id") {
            return Some(Declared::Id);
        }
        for kind in self.lineage(kind) {
            if let Some(field) = kind
                .fields
                .iter()
                .find(|field| same_name(&field.name, name))
            {
                return Some(Declared::Field(field));
            }
            if let Some(link) = kind.links.iter().find(|link| same_name(&link.name, name)) {
                return Some(Declared::Link(link));
            }
        }
        if let Some(field) = self
            .fields
            .iter()
            .find(|field| same_name(&field.name, name))
        {
            return Some(Declared::Field(field));
        }
        self.links
            .iter()
            .find(|link| same_name(&link.name, name))
            .map(Declared::Link)
    }
    /// Whether an identifier is admitted for a need of `kind`: by `id_regex`, the type's own and that of every type it inherits from.
    pub fn admits<'a>(&'a self, kind: &'a NeedType, identifier: &str) -> (Admission, &'a str) {
        let mut patterns = vec![&self.id_regex];
        patterns.extend(
            self.lineage(kind)
                .into_iter()
                .filter_map(|kind| kind.id_regex.as_ref()),
        );
        for pattern in patterns {
            let admission = pattern.admits(identifier);
            if admission != Admission::Admitted {
                return (admission, pattern.source());
            }
        }
        (Admission::Admitted, self.id_regex.source())
    }
    /// Whether `[[...]]` in a value of this field is a dynamic function.
    pub fn dynamic(&self, own: Option<bool>) -> bool {
        own.unwrap_or(self.parse_dynamic_functions)
    }
}
