// SPDX-License-Identifier: Apache-2.0
use super::{Config, Mode, Route, invalid};
use regen_core::{Error, Result, contracts::Limits, site_accounting};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct Paths {
    entries: BTreeMap<String, String>,
}
impl Paths {
    pub(super) fn insert(&mut self, path: &str) -> Result<()> {
        if !regen_core::portable_path(path) {
            return Err(invalid("unsafe output path"));
        }
        let mut prefix = String::new();
        let parts: Vec<_> = path.split('/').collect();
        for (index, part) in parts.iter().enumerate() {
            if part.ends_with('.') || part.contains('@') || part.contains('+') {
                return Err(invalid(
                    "output paths require normal unencoded URL segments",
                ));
            }
            let stem = part.split('.').next().unwrap_or("").to_ascii_lowercase();
            if matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
                || (stem.len() == 4
                    && (stem.starts_with("com") || stem.starts_with("lpt"))
                    && stem.as_bytes()[3].is_ascii_digit())
            {
                return Err(invalid("reserved portable output segment"));
            }
            if index != 0 {
                prefix.push('/');
            }
            prefix.push_str(part);
            let key = prefix.to_ascii_lowercase();
            let directory = index + 1 != parts.len();
            let spelling = if directory {
                format!("{prefix}/")
            } else {
                prefix.clone()
            };
            if let Some(previous) = self.entries.get(&key) {
                if previous != &spelling || !directory {
                    return Err(invalid(
                        "duplicate, case-folded or file/directory output collision",
                    ));
                }
            } else {
                self.entries.insert(key, spelling);
            }
        }
        Ok(())
    }
}
fn language(code: &str) -> Result<()> {
    let mut subtags = code.split('-').peekable();
    let primary = subtags.next().unwrap_or("");
    if !(2..=8).contains(&primary.len()) || !primary.bytes().all(|b| b.is_ascii_lowercase()) {
        return Err(invalid("invalid lowercase BCP47 primary language"));
    }
    if primary.len() <= 3 {
        for _ in 0..3 {
            if subtags
                .peek()
                .is_some_and(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_lowercase()))
            {
                subtags.next();
            } else {
                break;
            }
        }
    }
    if subtags
        .peek()
        .is_some_and(|s| s.len() == 4 && s.bytes().all(|b| b.is_ascii_lowercase()))
    {
        subtags.next();
    }
    if subtags.peek().is_some_and(|s| {
        (s.len() == 2 && s.bytes().all(|b| b.is_ascii_lowercase()))
            || (s.len() == 3 && s.bytes().all(|b| b.is_ascii_digit()))
    }) {
        subtags.next();
    }
    let mut variants = BTreeSet::new();
    for variant in subtags {
        if !variant
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            || !((5..=8).contains(&variant.len())
                || (variant.len() == 4 && variant.as_bytes()[0].is_ascii_digit()))
            || !variants.insert(variant)
        {
            return Err(invalid("unsupported or repeated BCP47 variant"));
        }
    }
    if matches!(code, "assets" | "regen-site-pages") {
        return Err(invalid("locale conflicts with a reserved output namespace"));
    }
    Ok(())
}
pub(super) fn base_url(input: &str) -> Result<url::Url> {
    if input
        .bytes()
        .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
    {
        return Err(invalid("base_url contains whitespace/control"));
    }
    let (scheme, tail) = input
        .split_once("://")
        .ok_or_else(|| invalid("absolute HTTP(S) base_url required"))?;
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        || tail.chars().any(|c| matches!(c, '@' | '?' | '#' | '\\'))
    {
        return Err(invalid(
            "unsafe base_url scheme, credentials, query, fragment or backslash",
        ));
    }
    if let Some((authority, path)) = tail.split_once('/') {
        if authority.is_empty() {
            return Err(invalid("base_url authority is empty"));
        }
        if !path.is_empty() {
            let prefix = path.strip_suffix('/').unwrap_or(path);
            if prefix.is_empty()
                || !prefix.split('/').all(|p| {
                    !p.is_empty()
                        && !matches!(p, "." | "..")
                        && p.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
                })
            {
                return Err(invalid(
                    "base_url prefix requires normal unencoded ASCII URL segments",
                ));
            }
        }
    }
    let url = url::Url::parse(input).map_err(|e| invalid(e.to_string()))?;
    if url.host_str().is_none() || !url.username().is_empty() || url.password().is_some() {
        return Err(invalid("base_url must identify an HTTP(S) host"));
    }
    Ok(url)
}
pub(super) fn routes(
    config: &Config,
    limits: &Limits,
) -> Result<(String, Option<String>, Vec<Route>)> {
    if config.format != "regen.site-config/1" || !regen_core::valid_id(&config.site_id) {
        return Err(invalid("wrong site format or identity"));
    }
    super::composition::validate_mount(config)?;
    super::images::check_recipes(config)?;
    super::admit_configuration_counts(config, limits)?;
    if config.languages.is_empty() {
        return Err(invalid("declare at least one site language"));
    }
    let url = base_url(&config.site.base_url)?;
    let base = url.as_str().trim_end_matches('/').to_owned();
    let selected_serving = config
        .serving_base_url
        .as_deref()
        .map(base_url)
        .transpose()?;
    let serving = selected_serving.as_ref().unwrap_or(&url);
    let mut codes = BTreeSet::new();
    for locale in &config.languages {
        language(&locale.code)?;
        if !codes.insert(locale.code.as_str())
            || !matches!(locale.direction.as_str(), "ltr" | "rtl")
        {
            return Err(invalid("duplicate language or invalid direction"));
        }
    }
    if !codes.contains(config.site.default_language.as_str()) {
        return Err(invalid("default language is not declared"));
    }
    let mut ids = BTreeMap::<&str, BTreeSet<&str>>::new();
    let mut homes = BTreeMap::<&str, usize>::new();
    let mut routes = Vec::with_capacity(config.pages.len());
    let mut route_storage = 0u64;
    let mut pages: Vec<_> = config.pages.iter().collect();
    // Stable sort leaves unnumbered pages in author order within each language.
    pages.sort_by_key(|page| {
        (
            config
                .languages
                .iter()
                .position(|l| l.code == page.language),
            page.order.is_none(),
            page.order.map(|order| (order, &page.translation_id)),
        )
    });
    for page in pages {
        if !regen_core::valid_id(&page.translation_id) || !codes.contains(page.language.as_str()) {
            return Err(invalid("invalid translation identity or undefined locale"));
        }
        if !ids
            .entry(&page.language)
            .or_default()
            .insert(&page.translation_id)
        {
            return Err(invalid("duplicate translation identity in locale"));
        }
        let file = super::page_file(page)?;
        let media_type = super::page_media_type(page)?;
        if super::page_is_home(page) {
            *homes.entry(&page.language).or_default() += 1;
        }
        if !page.slug.is_empty()
            && (!regen_core::portable_path(&page.slug)
                || page.slug.split('/').any(|p| {
                    p.starts_with('.')
                        || p.ends_with('.')
                        || !p
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
                }))
        {
            return Err(invalid("unsafe localized slug"));
        }
        if page.language == config.site.default_language && !page.slug.is_empty() {
            let first = page.slug.split('/').next().unwrap_or("");
            if [
                "assets",
                "sitemap.xml",
                "regen-site.json",
                "regen-site-pages",
                "offline-packet.json",
            ]
            .iter()
            .any(|s| first.eq_ignore_ascii_case(s))
                || codes.iter().any(|s| first.eq_ignore_ascii_case(s))
            {
                return Err(invalid(
                    "default-language slug conflicts with reserved root namespace",
                ));
            }
        }
        let prefix = if page.language == config.site.default_language {
            String::new()
        } else {
            format!("{}/", page.language)
        };
        let directory = if page.slug.is_empty() {
            format!("/{prefix}")
        } else {
            format!("/{prefix}{}/", page.slug)
        };
        // An `index.html` page is addressed by its directory, any other file by its name.
        let route = if file == "index.html" {
            directory.clone()
        } else {
            format!("{directory}{file}")
        };
        let destination = super::composition::mounted(
            config,
            &format!("{}{file}", directory.trim_start_matches('/')),
        );
        let route = Route {
            translation_id: page.translation_id.clone(),
            language: page.language.clone(),
            canonical: format!("{base}{route}"),
            url: format!(
                "{}/{}{tail}",
                serving.path().trim_end_matches('/'),
                super::composition::mount_root(config),
                tail = route.trim_start_matches('/')
            ),
            route,
            destination,
            media_type,
        };
        let strings = [
            &route.translation_id,
            &route.language,
            &route.canonical,
            &route.url,
            &route.route,
            &route.destination,
            &route.media_type,
        ]
        .into_iter()
        .map(|s| s.capacity() as u64)
        .sum();
        route_storage = route_storage.saturating_add(site_accounting::route_charge(
            size_of::<Route>() as u64,
            strings,
        ));
        let allowed = site_accounting::route_share(limits);
        if route_storage > allowed {
            return Err(Error::limit(format!(
                "site route metadata retains {route_storage} bytes; the budget allows {allowed} bytes; shorten route paths or split the site; {}",
                regen_core::capacity::admitting(limits, |l| route_storage
                    <= site_accounting::route_share(l)),
            )));
        }
        routes.push(route);
    }
    let expected = ids
        .get(config.site.default_language.as_str())
        .ok_or_else(|| invalid("default locale has no pages"))?;
    for code in codes {
        if homes.get(code) != Some(&1) || ids.get(code) != Some(expected) {
            return Err(invalid(
                "each locale requires exactly one homepage and the complete matching translation IDs",
            ));
        }
    }
    Ok((
        base,
        selected_serving.map(|url| url.as_str().trim_end_matches('/').to_owned()),
        routes,
    ))
}
fn relative(from: &str, to: &str) -> String {
    let mut from: Vec<_> = from.split('/').collect();
    from.pop();
    let to: Vec<_> = to.split('/').collect();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    format!(
        "{}{}",
        "../".repeat(from.len() - common),
        to[common..].join("/")
    )
}
pub(super) fn link(config: &Config, base: &str, from: &str, to: &str, route: &str) -> String {
    if config.mode == Mode::Offline {
        relative(from, to)
    } else {
        // `base` is the already normalized absolute URL from routes(). Keep
        // that validation boundary; do not reparse per link or swallow errors.
        let authority = base.split_once("://").map_or(base, |(_, tail)| tail);
        let prefix = authority.find('/').map_or("", |index| &authority[index..]);
        format!(
            "{prefix}/{}{tail}",
            super::composition::mount_root(config),
            tail = route.trim_start_matches('/')
        )
    }
}
pub(super) fn asset_link(config: &Config, base: &str, from: &str, to: &str) -> String {
    if config.mode == Mode::Offline {
        relative(from, to)
    } else {
        let authority = base.split_once("://").map_or(base, |(_, tail)| tail);
        let prefix = authority.find('/').map_or("", |index| &authority[index..]);
        format!("{prefix}/{to}")
    }
}
