// SPDX-License-Identifier: Apache-2.0
//! Check actual native HTML structure, not string replacement or equal text.
use super::*;
use crate::html::{self, DomNode, NodeValue};
use std::borrow::Cow;
/// The byte custody of markup whose local fragments need checking.
pub(super) enum Markup<'a> {
    Captured(&'a Resource<'a>),
    Staged(&'a CopiedFile),
}
pub(super) type Destinations<'a> = BTreeMap<&'a str, (&'a str, Option<Markup<'a>>)>;
#[derive(Default)]
pub(super) struct Fragments {
    ids: BTreeMap<String, BTreeSet<String>>,
    references: Vec<(String, String)>,
    bytes: u64,
}
impl Fragments {
    fn retain(&mut self, bytes: usize, limits: &Limits) -> Result<()> {
        self.bytes = self
            .bytes
            .checked_add(bytes as u64)
            .ok_or_else(|| Error::limit("site fragment storage"))?;
        if self.bytes > limits.memory_bytes / 16 {
            return Err(Error::limit("site fragment storage"));
        }
        Ok(())
    }
    /// Validate native and declared fragments. Group copy references so each
    /// target is read and parsed once; unreferenced IDs never leave that parse.
    pub(super) fn finish(
        &self,
        inventory: Option<&StaticDeclaration>,
        destinations: &Destinations<'_>,
        reader: Option<&MarkupReader<'_>>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<()> {
        let declared: BTreeMap<&str, &StaticEntry> = inventory
            .into_iter()
            .flat_map(|i| i.inventory.entries.iter())
            .map(|e| (e.destination.as_str(), e))
            .collect();
        let mut copied = BTreeMap::<&str, (&Markup<'_>, &str, BTreeSet<&str>)>::new();
        for (destination, fragment) in &self.references {
            check(cancel)?;
            if let Some((media, markup)) = destinations.get(destination.as_str()) {
                if !matches!(*media, "text/html" | "image/svg+xml") {
                    continue;
                }
                if *media == "text/html" && fragment.eq_ignore_ascii_case("top") {
                    continue;
                }
                if let Some(markup) = markup {
                    copied
                        .entry(destination)
                        .or_insert_with(|| (markup, fragment, BTreeSet::new()))
                        .2
                        .insert(fragment);
                    continue;
                }
            }
            let entry = declared.get(destination.as_str());
            if entry.is_some_and(|entry| {
                !matches!(entry.artifact.media_type(), "text/html" | "image/svg+xml")
            }) {
                continue;
            }
            let matches = |key: &str| {
                self.ids
                    .get(destination)
                    .is_some_and(|ids| ids.contains(key))
                    || entry.is_some_and(|e| e.fragments.iter().any(|id| id == key))
            };
            let html = entry.map_or_else(
                || self.ids.contains_key(destination),
                |e| e.artifact.media_type() == "text/html",
            );
            if !(matches(fragment)
                || decode_fragment(fragment).is_some_and(|decoded| matches(&decoded))
                || (html && fragment.eq_ignore_ascii_case("top")))
            {
                return Err(missing_fragment(destination, fragment));
            }
        }
        for (destination, (markup, reference, references)) in copied {
            // Track only requested names, including both spellings of a percent escape.
            let mut fragments = BTreeSet::new();
            for raw in &references {
                fragments.insert(Cow::Borrowed(*raw));
                if let Some(decoded) = decode_fragment(raw) {
                    fragments.insert(Cow::Owned(decoded));
                }
            }
            check(cancel)?;
            let mut parser_limits = *limits;
            parser_limits.memory_bytes = site_accounting::fragment_parse_bytes(limits);
            let validate = |bytes: &[u8], fragments: &mut BTreeSet<Cow<'_, str>>| {
                let document =
                    html::page_parse(bytes, &artifact_id(destination), &parser_limits, cancel)?;
                find_ids(document.tree(), fragments, cancel)
            };
            let result = match markup {
                Markup::Captured(source) => validate(source.bytes, &mut fragments),
                Markup::Staged(file) => {
                    let maximum = parser_limits
                        .memory_bytes
                        .min(limits.stream_bytes)
                        .min(limits.input_resource_bytes);
                    read_markup(file, maximum, reader)
                        .and_then(|bytes| validate(&bytes, &mut fragments))
                }
            };
            result.map_err(|mut error| {
                if error.disposition == regen_core::contracts::Disposition::LimitExceeded {
                    error.message = format!(
                        "rendered link {destination}#{reference}: {}; link to the file without a fragment, or split the file",
                        error.message
                    );
                }
                error
            })?;
            for fragment in references {
                if fragments.contains(fragment)
                    && decode_fragment(fragment)
                        .is_none_or(|decoded| fragments.contains(decoded.as_str()))
                {
                    return Err(missing_fragment(destination, fragment));
                }
            }
        }
        Ok(())
    }
}

fn read_markup(
    file: &CopiedFile,
    maximum: u64,
    reader: Option<&MarkupReader<'_>>,
) -> Result<Vec<u8>> {
    if file.length > maximum {
        return Err(Error::limit(format!(
            "file is {} bytes; a fragment check parses at most {maximum} bytes of copied markup",
            file.length
        )));
    }
    let bytes = reader.ok_or_else(|| Error::missing("staged markup reader"))?(file, maximum)?;
    if bytes.len() as u64 != file.length || regen_core::sha256(&bytes) != file.sha256 {
        return Err(Error::invalid(
            "changed_source",
            format!(
                "{}: changed after it was staged; build again",
                file.resource
            ),
        ));
    }
    Ok(bytes)
}

fn missing_fragment(destination: &str, fragment: &str) -> Error {
    Error::missing(format!(
        "rendered fragment is outside declared site inventory: {destination}#{fragment}"
    ))
}
pub(super) struct Context<'a> {
    pub(super) config: &'a Config,
    destinations: BTreeSet<String>,
    deployed: url::Url,
    inspection: bool,
    pub(super) limits: &'a Limits,
    pub(super) cancel: &'a dyn Cancellation,
}
impl<'a> Context<'a> {
    pub(super) fn new(
        config: &'a Config,
        routes: &[Route],
        copied: &[String],
        inventory: Option<&StaticDeclaration>,
        inspection: bool,
        limits: &'a Limits,
        cancel: &'a dyn Cancellation,
    ) -> Result<Self> {
        let selected_base = if config.mode == Mode::Offline {
            &config.site.base_url
        } else {
            config
                .serving_base_url
                .as_ref()
                .unwrap_or(&config.site.base_url)
        };
        let mut destinations: BTreeSet<_> = routes
            .iter()
            .map(|r| r.destination.clone())
            .chain(copied.iter().cloned())
            .chain(
                inventory
                    .into_iter()
                    .flat_map(|i| i.inventory.entries.iter().map(|e| e.destination.clone())),
            )
            .collect();
        destinations.insert(composition::mounted(config, "sitemap.xml"));
        if inspection {
            destinations.insert(composition::mounted(config, "regen-site.json"));
            if config.mode == Mode::Offline {
                destinations.insert(composition::mounted(config, "offline-packet.json"));
            }
        }
        Ok(Self {
            config,
            destinations,
            deployed: routes::base_url(selected_base)?,
            inspection,
            limits,
            cancel,
        })
    }
}
pub(super) fn validate<'a>(
    bytes: &'a [u8],
    artifact: &str,
    destination: &str,
    context: &Context<'_>,
    fragments: &mut Fragments,
) -> Result<html::HtmlDocument<'a>> {
    let limits = context.limits;
    let cancel = context.cancel;
    let mut policy = html::ParsePolicy::document_recovery();
    if !context.inspection {
        policy.recovery = html::Recovery::Strict;
    }
    let document =
        html::parse_lexical(bytes, artifact, &policy, limits, cancel).map_err(|mut error| {
            error.message = format!("page {destination}: {}", error.message);
            error
        })?;
    validate_tree(document.tree(), destination, context, fragments)?;
    Ok(document)
}

pub(super) fn validate_tree(
    tree: &DomNode,
    destination: &str,
    context: &Context<'_>,
    fragments: &mut Fragments,
) -> Result<()> {
    let config = context.config;
    let deployed = &context.deployed;
    let base = if config.mode == Mode::Offline {
        url::Url::parse(&format!("https://offline.invalid/{destination}"))
    } else {
        deployed.join(&format!(
            "{}{destination}",
            deployed.path().trim_end_matches('/').to_owned() + "/"
        ))
    }
    .map_err(|e| invalid(e.to_string()))?;
    let prefix = deployed.path().trim_end_matches('/');
    let mut ids = BTreeSet::new();
    visit(tree, &base, deployed, prefix, context, fragments, &mut ids)?;
    fragments.retain(destination.len() + 128, context.limits)?;
    fragments.ids.insert(destination.into(), ids);
    Ok(())
}
#[derive(Clone, Copy)]
enum Purpose {
    Resource,
    Navigation,
    ExternalNavigation,
}
const URL_ATTRIBUTES: [&str; 8] = [
    "src",
    "href",
    "poster",
    "data",
    "action",
    "srcset",
    "formaction",
    "imagesrcset",
];

fn visit(
    node: &DomNode,
    base: &url::Url,
    deployed: &url::Url,
    prefix: &str,
    context: &Context<'_>,
    fragments: &mut Fragments,
    ids: &mut BTreeSet<String>,
) -> Result<()> {
    check(context.cancel)?;
    if let NodeValue::Element {
        local, attributes, ..
    } = &node.value
    {
        let value = |name: &str| {
            attributes
                .iter()
                .find(|(_, key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, _, value)| value.as_str())
        };
        insert_id(node, ids, fragments, context.limits)?;
        if local == "base" || value("srcdoc").is_some() {
            return Err(invalid(
                "ambient base/srcdoc is outside the explicit site closure",
            ));
        }
        let relation = |token: &str| {
            value("rel").is_some_and(|rel| {
                rel.split_ascii_whitespace()
                    .any(|r| r.eq_ignore_ascii_case(token))
            })
        };
        let metadata = local == "link"
            && (relation("canonical") || (relation("alternate") && !relation("stylesheet")));
        for name in URL_ATTRIBUTES {
            let Some(raw) = value(name) else { continue };
            let data = raw
                .trim_start()
                .get(..5)
                .is_some_and(|s| s.eq_ignore_ascii_case("data:"));
            if metadata && name == "href" && !data {
                continue;
            }
            if (name == "data" && local != "object")
                || (name == "formaction" && !matches!(local.as_str(), "input" | "button"))
                || (name == "imagesrcset" && local != "link")
            {
                continue;
            }
            if data
                && ((local == "img" && name == "src")
                    || (local == "link"
                        && name == "href"
                        && relation("icon")
                        && !relation("stylesheet")))
            {
                crate::exploration::image_uri(raw, context.limits, context.cancel)?;
                continue;
            }
            let navigation = matches!(local.as_str(), "a" | "area")
                && name == "href"
                && value("download").is_none();
            let purpose = if !navigation {
                Purpose::Resource
            } else if matches!(local.as_str(), "a" | "area") && relation("external") {
                Purpose::ExternalNavigation
            } else {
                Purpose::Navigation
            };
            if matches!(name, "srcset" | "imagesrcset") {
                for candidate in html::responsive_image_urls(raw) {
                    let candidate = candidate.map_err(invalid)?;
                    if (matches!(local.as_str(), "img" | "source") || name == "imagesrcset")
                        && candidate.starts_with("data:")
                    {
                        crate::exploration::image_uri(candidate, context.limits, context.cancel)?;
                        continue;
                    }
                    target(
                        candidate,
                        Purpose::Resource,
                        base,
                        deployed,
                        prefix,
                        context,
                        fragments,
                    )?;
                }
            } else {
                target(raw, purpose, base, deployed, prefix, context, fragments)?;
            }
        }
    }
    for child in &node.children {
        visit(child, base, deployed, prefix, context, fragments, ids)?;
    }
    if let Some(template) = &node.template {
        visit(
            template,
            base,
            deployed,
            prefix,
            context,
            fragments,
            &mut BTreeSet::new(),
        )?;
    }
    Ok(())
}
fn target(
    raw: &str,
    purpose: Purpose,
    base: &url::Url,
    deployed: &url::Url,
    prefix: &str,
    context: &Context<'_>,
    fragments: &mut Fragments,
) -> Result<()> {
    let config = context.config;
    let limits = context.limits;
    let navigation = !matches!(purpose, Purpose::Resource);
    if raw.is_empty() {
        return Ok(());
    }
    if navigation && (raw.starts_with("mailto:") || raw.starts_with("tel:")) {
        return Ok(());
    }
    if raw.chars().any(|c| c.is_control() || c == '\\') {
        return Err(invalid("unsafe rendered resource URL"));
    }
    let target = base.join(raw).map_err(|e| invalid(e.to_string()))?;
    if !matches!(target.scheme(), "http" | "https")
        || !target.username().is_empty()
        || target.password().is_some()
    {
        return Err(invalid(
            "rendered URL is outside the explicit static site domain",
        ));
    }
    if matches!(purpose, Purpose::ExternalNavigation)
        && raw.split_once(':').is_some_and(|(scheme, _)| {
            scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http")
        })
    {
        // An explicit online counterpart is navigation, not a packet dependency
        // or a claim that its remote page/fragment has been inspected.
        return Ok(());
    }
    if target.origin() != base.origin() {
        if config.mode == Mode::Offline
            && target.origin() == deployed.origin()
            && target.path().starts_with(&format!("{prefix}/"))
        {
            return Err(invalid(
                "offline site-internal links must target relative packet files",
            ));
        }
        if navigation {
            return Ok(());
        }
        return Err(Error::missing(
            "remote rendering dependency is outside the declared resource closure",
        ));
    }
    if config.mode == Mode::Offline && raw.starts_with('/') {
        return Err(invalid(
            "offline local links must be relative to actual packet files",
        ));
    }
    let path = if config.mode == Mode::Offline {
        target.path().trim_start_matches('/')
    } else if let Some(path) = target
        .path()
        .strip_prefix(prefix)
        .and_then(|suffix| suffix.strip_prefix('/'))
    {
        path
    } else if navigation {
        return Ok(());
    } else {
        return Err(Error::missing(
            "rendering dependency is outside the declared serving root",
        ));
    };
    let path = if path.is_empty() || path.ends_with('/') {
        format!("{path}index.html")
    } else {
        path.to_owned()
    };
    if navigation
        && config.mode == Mode::Deployed
        && config
            .external_navigation
            .iter()
            .any(|declared| declared == &path)
    {
        // Navigation only: no resource bytes, source range, availability or
        // fragment claim is made for the independently owned deployment target.
        return Ok(());
    }
    if !context.destinations.contains(&path) {
        if config.mode == Mode::Deployed
            && navigation
            && !config.mount.is_empty()
            && !path
                .strip_prefix(&config.mount)
                .is_some_and(|suffix| suffix.starts_with('/'))
        {
            // Navigation beyond this component is not a verified resource,
            // source-location or fragment claim about the surrounding site.
            return Ok(());
        }
        return Err(Error::missing(format!(
            "rendered link is outside declared site inventory: {raw}"
        )));
    }
    if let Some(fragment) = target.fragment().filter(|f| !f.is_empty()) {
        site_accounting::admit_count(
            "site fragment references",
            fragments.references.len() as u64 + 1,
            limits,
            |l| l.units,
        )?;
        fragments.retain(path.len() + 2 * fragment.len() + 256, limits)?;
        fragments.references.push((path, fragment.to_owned()));
    }
    Ok(())
}
/// A malformed percent triplet stays literal. Invalid UTF-8 has no decoded candidate.
fn decode_fragment(raw: &str) -> Option<String> {
    if !raw.contains('%') {
        return None;
    }
    let mut out = Vec::with_capacity(raw.len());
    let mut bytes = raw.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let mut next = bytes.clone();
            let hex = |b: u8| (b as char).to_digit(16).map(|n| n as u8);
            if let (Some(high), Some(low)) = (next.next().and_then(hex), next.next().and_then(hex))
            {
                out.push(high * 16 + low);
                bytes = next;
                continue;
            }
        }
        out.push(byte);
    }
    String::from_utf8(out).ok()
}
fn insert_id(
    node: &DomNode,
    ids: &mut BTreeSet<String>,
    fragments: &mut Fragments,
    limits: &Limits,
) -> Result<()> {
    if let NodeValue::Element {
        local, attributes, ..
    } = &node.value
    {
        for (_, _, id) in attributes.iter().filter(|(_, key, _)| {
            key.eq_ignore_ascii_case("id") || (local == "a" && key.eq_ignore_ascii_case("name"))
        }) {
            if !ids.contains(id) {
                site_accounting::admit_count(
                    "site fragment IDs",
                    ids.len() as u64 + 1,
                    limits,
                    |l| l.units,
                )?;
                fragments.retain(id.len() + 128, limits)?;
                ids.insert(id.clone());
            }
        }
    }
    Ok(())
}
fn find_ids(
    node: &DomNode,
    fragments: &mut BTreeSet<Cow<'_, str>>,
    cancel: &dyn Cancellation,
) -> Result<()> {
    if fragments.is_empty() {
        return Ok(());
    }
    check(cancel)?;
    if let NodeValue::Element {
        local, attributes, ..
    } = &node.value
    {
        for (_, key, id) in attributes {
            if key.eq_ignore_ascii_case("id") || (local == "a" && key.eq_ignore_ascii_case("name"))
            {
                fragments.remove(id.as_str());
            }
        }
    }
    if !fragments.is_empty() {
        for child in &node.children {
            find_ids(child, fragments, cancel)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use regen_core::NeverCancel;

    fn page(body: &str) -> Result<()> {
        let limits = Limits::bounded();
        let config: Config = serde_json::from_str(r#"{"format":"regen.site-config/1","site_id":"links","site":{"title":"Links","base_url":"https://example.org","default_language":"en"},"languages":[],"pages":[],"shared":"shared.json","assets":[],"mode":"offline","adapted_origins":[]}"#)
            .map_err(|error| invalid(error.to_string()))?;
        let context = Context::new(
            &config,
            &[],
            &["index.html".into()],
            None,
            false,
            &limits,
            &NeverCancel,
        )?;
        let mut fragments = Fragments::default();
        let bytes = format!(
            "<!doctype html><html><head><title>Links</title></head><body>{body}</body></html>"
        );
        validate(
            bytes.as_bytes(),
            "page",
            "index.html",
            &context,
            &mut fragments,
        )?;
        fragments.finish(None, &Destinations::new(), None, &limits, &NeverCancel)
    }

    #[test]
    fn offline_navigation_checks_inert_contents_actions_and_responsive_preloads() {
        for body in [
            "<template><p id=x></p></template><a href='#x'>link</a>",
            "<template><a href='missing'>link</a></template>",
            "<button formaction='missing'>send</button>",
            "<input type=submit formaction='missing'>",
            "<link rel=preload as=image imagesrcset='index.html 1x, missing 2x'>",
            "<a href='#%FF'>missing</a>",
        ] {
            assert_eq!(
                page(body).err().map(|error| error.code),
                Some("dependency_incomplete"),
                "{body}"
            );
        }
    }

    #[test]
    fn fragment_targets_include_raw_ids_decoded_names_and_top() -> Result<()> {
        page(
            "<a href='#ToP'>up</a><p id='%FF'></p><a href='#%FF'>raw</a><p id='%41'></p><a href='#%41'>literal</a><a name='é'></a><a href='#%C3%A9'>decoded</a>",
        )
    }
}
