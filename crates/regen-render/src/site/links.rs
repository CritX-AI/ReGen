// SPDX-License-Identifier: Apache-2.0
//! Check actual native HTML structure, not string replacement or equal text.
use super::*;
use crate::html::{self, DomNode, NodeValue};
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
    pub(super) fn finish(
        &mut self,
        inventory: Option<&StaticDeclaration>,
        products: &[Product],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<()> {
        // Copied markup is parsed only if an actual rendered fragment uses it.
        for product in products {
            if self.ids.contains_key(&product.destination)
                || !self
                    .references
                    .iter()
                    .any(|(p, _)| p == &product.destination)
            {
                continue;
            }
            if !matches!(product.artifact.media_type(), "text/html" | "image/svg+xml") {
                continue;
            }
            let document = html::parse(
                &product.bytes,
                product.artifact.id(),
                &html::ParsePolicy::document_recovery(),
                limits,
                cancel,
            )?;
            let mut ids = BTreeSet::new();
            collect_ids(document.tree(), &mut ids, self, limits, cancel)?;
            self.ids.insert(product.destination.clone(), ids);
        }
        for (destination, fragment) in &self.references {
            check(cancel)?;
            if let Some(product) = products.iter().find(|p| p.destination == *destination)
                && !matches!(product.artifact.media_type(), "text/html" | "image/svg+xml")
            {
                continue;
            }
            if let Some(entry) = inventory.and_then(|i| {
                i.inventory
                    .entries
                    .iter()
                    .find(|e| e.destination == *destination)
            }) && !matches!(entry.artifact.media_type(), "text/html" | "image/svg+xml")
            {
                continue;
            }
            let native = self
                .ids
                .get(destination)
                .is_some_and(|ids| ids.contains(fragment));
            let declared = inventory.is_some_and(|i| {
                i.inventory
                    .entries
                    .iter()
                    .any(|e| e.destination == *destination && e.fragments.contains(fragment))
            });
            if !native && !declared {
                return Err(Error::missing(format!(
                    "rendered fragment is outside declared site inventory: {destination}#{fragment}"
                )));
            }
        }
        Ok(())
    }
}
pub(super) struct Context<'a> {
    pub(super) config: &'a Config,
    pub(super) routes: &'a [Route],
    pub(super) inventory: Option<&'a StaticDeclaration>,
    pub(super) limits: &'a Limits,
    pub(super) cancel: &'a dyn Cancellation,
}
pub(super) fn validate<'a>(
    bytes: &'a [u8],
    artifact: &str,
    destination: &str,
    context: &Context<'_>,
    fragments: &mut Fragments,
) -> Result<html::HtmlDocument<'a>> {
    let config = context.config;
    let limits = context.limits;
    let cancel = context.cancel;
    let document = html::parse(
        bytes,
        artifact,
        &html::ParsePolicy::document_recovery(),
        limits,
        cancel,
    )?;
    let selected_base = if config.mode == Mode::Offline {
        config.site.base_url.as_str()
    } else {
        config
            .serving_base_url
            .as_deref()
            .unwrap_or(&config.site.base_url)
    };
    let deployed = routes::base_url(selected_base)?;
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
    visit(
        document.tree(),
        &base,
        &deployed,
        prefix,
        context,
        fragments,
        &mut ids,
    )?;
    fragments.retain(destination.len() + 128, limits)?;
    fragments.ids.insert(destination.into(), ids);
    Ok(document)
}
#[derive(Clone, Copy)]
enum Purpose {
    Resource,
    Navigation,
    ExternalNavigation,
}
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
        for name in ["src", "href", "poster", "data", "action", "srcset"] {
            let Some(raw) = value(name) else { continue };
            if metadata && name == "href" {
                continue;
            }
            if name == "data" && local != "object" {
                continue;
            }
            #[cfg(feature = "exploration")]
            if local == "img" && name == "src" && raw.starts_with("data:image/svg+xml,") {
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
            if name == "srcset" {
                for candidate in html::responsive_image_urls(raw) {
                    target(
                        candidate.map_err(invalid)?,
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
        visit(template, base, deployed, prefix, context, fragments, ids)?;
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
    let routes = context.routes;
    let inventory = context.inventory;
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
    if !routes.iter().any(|r| r.destination == path)
        && !config
            .assets
            .iter()
            .any(|a| super::composition::mounted(config, &a.destination) == path)
        && !inventory.is_some_and(|i| i.inventory.entries.iter().any(|e| e.destination == path))
        && !["sitemap.xml", "regen-site.json"]
            .iter()
            .any(|p| super::composition::mounted(config, p) == path)
        && !(config.mode == Mode::Offline
            && path == super::composition::mounted(config, "offline-packet.json"))
    {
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
        if fragments.references.len() as u64 >= limits.units {
            return Err(Error::limit("site fragment references"));
        }
        fragments.retain(path.len() + fragment.len() + 128, limits)?;
        fragments
            .references
            .push((path, decode_fragment(fragment)?));
    }
    Ok(())
}
fn decode_fragment(raw: &str) -> Result<String> {
    let mut out = Vec::with_capacity(raw.len());
    let mut bytes = raw.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let hex = |b: u8| (b as char).to_digit(16).map(|n| n as u8);
            let high = bytes
                .next()
                .and_then(hex)
                .ok_or_else(|| invalid("malformed fragment encoding"))?;
            let low = bytes
                .next()
                .and_then(hex)
                .ok_or_else(|| invalid("malformed fragment encoding"))?;
            out.push(high * 16 + low);
        } else {
            out.push(byte);
        }
    }
    String::from_utf8(out).map_err(|_| invalid("fragment is not UTF-8"))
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
                if ids.len() as u64 >= limits.units {
                    return Err(Error::limit("site fragment IDs"));
                }
                fragments.retain(id.len() + 128, limits)?;
                ids.insert(id.clone());
            }
        }
    }
    Ok(())
}
fn collect_ids(
    node: &DomNode,
    ids: &mut BTreeSet<String>,
    fragments: &mut Fragments,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<()> {
    check(cancel)?;
    insert_id(node, ids, fragments, limits)?;
    for child in &node.children {
        collect_ids(child, ids, fragments, limits, cancel)?;
    }
    if let Some(template) = &node.template {
        collect_ids(template, ids, fragments, limits, cancel)?;
    }
    Ok(())
}
