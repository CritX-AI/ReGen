// SPDX-License-Identifier: Apache-2.0
//! The glossary page: the entries grouped by their first domain in the order
//! the domains are declared, then the entries without a domain; inside a group
//! the order of the file; instances under their concept. Each entry is a
//! `<div id="ID" data-regen-term-entry="ID">` holding a `<dt>` and a `<dd>`,
//! so `glossary.html#ID` is a stable target for links and explicit references.
use super::{
    Entry, Glossary, Inline, Links, OTHER_TERMS, Page, Record, Result, Source, escape_attribute,
    escape_text, inlines, invalid, matcher::code_text,
};
use std::collections::BTreeSet;

/// A heading the glossary page adds to the page outline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    pub id: String,
    pub title: String,
}
/// The generated part of a glossary page.
#[derive(Clone, Debug)]
pub struct RenderedPage {
    /// One `<section class="regen-glossary">`.
    pub html: String,
    /// The domain headings (`h2`), in order, for the page outline.
    pub headings: Vec<Heading>,
    /// Every anchor the section defines: the entries, the domain headings and
    /// [`OTHER_TERMS`] where used. Another anchor of the same page must differ.
    pub anchors: BTreeSet<String>,
    /// What annotation did in the definitions.
    pub record: Record,
}
/// What the host renders for the glossary page.
pub struct PageParts<'a> {
    /// The HTML of an entry's Markdown body, written by the host's own
    /// Markdown renderer (headings are not expected in a body).
    pub body: &'a mut dyn FnMut(&Entry, &str) -> Result<String>,
    /// The `href` of an entry's normative source, resolved by the host.
    pub source: &'a mut dyn FnMut(&Entry, &Source) -> Result<String>,
}
impl std::fmt::Debug for PageParts<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageParts").finish_non_exhaustive()
    }
}

impl Glossary {
    /// The glossary section of the page `page` describes (its definitions are
    /// annotated for that page; an entry's own forms stay unmarked in its text).
    pub fn render_page(&self, page: &Page<'_>, parts: PageParts<'_>) -> Result<RenderedPage> {
        let mut out = Rendering {
            glossary: self,
            page,
            body: parts.body,
            source: parts.source,
            html: String::new(),
            record: Record::default(),
            anchors: BTreeSet::new(),
        };
        let concepts: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|entry| entry.instance_of.is_none())
            .collect();
        let mut headings = Vec::new();
        out.html
            .push_str("<section class=\"regen-glossary\" data-regen-glossary=\"");
        escape_attribute(&mut out.html, &self.id);
        out.html.push_str("\">\n");
        for domain in &self.domains {
            let members: Vec<&Entry> = concepts
                .iter()
                .copied()
                .filter(|entry| entry.domains.first() == Some(&domain.id))
                .collect();
            if members.is_empty() {
                continue;
            }
            out.heading(&domain.id, &domain.label, domain.description.as_deref());
            headings.push(Heading {
                id: domain.id.clone(),
                title: domain.label.clone(),
            });
            out.list(&members, Some(&domain.id))?;
        }
        let rest: Vec<&Entry> = concepts
            .iter()
            .copied()
            .filter(|entry| entry.domains.is_empty())
            .collect();
        if !rest.is_empty() {
            if !headings.is_empty() {
                if self.entry(OTHER_TERMS).is_some()
                    || self.domains.iter().any(|domain| domain.id == OTHER_TERMS)
                {
                    return Err(invalid(format!(
                        "the anchor {OTHER_TERMS} names the group of entries without a domain; rename the entry or domain that uses it"
                    )));
                }
                out.heading(OTHER_TERMS, "Other terms", None);
                headings.push(Heading {
                    id: OTHER_TERMS.into(),
                    title: "Other terms".into(),
                });
            }
            out.list(&rest, None)?;
        }
        out.html.push_str("</section>\n");
        Ok(RenderedPage {
            html: out.html,
            headings,
            anchors: out.anchors,
            record: out.record,
        })
    }
}

struct Rendering<'a, 'g> {
    glossary: &'g Glossary,
    page: &'a Page<'g>,
    body: &'a mut dyn FnMut(&Entry, &str) -> Result<String>,
    source: &'a mut dyn FnMut(&Entry, &Source) -> Result<String>,
    html: String,
    record: Record,
    anchors: BTreeSet<String>,
}
impl Rendering<'_, '_> {
    fn heading(&mut self, id: &str, title: &str, description: Option<&str>) {
        self.anchors.insert(id.to_owned());
        self.html.push_str("<h2 id=\"");
        escape_attribute(&mut self.html, id);
        self.html.push_str("\">");
        escape_text(&mut self.html, title);
        self.html.push_str("</h2>\n");
        if let Some(description) = description {
            self.html.push_str("<p class=\"regen-glossary-domain\">");
            escape_text(&mut self.html, description);
            self.html.push_str("</p>\n");
        }
    }
    fn list(&mut self, entries: &[&Entry], group: Option<&str>) -> Result<()> {
        self.html
            .push_str("<dl class=\"regen-glossary-entries\">\n");
        for entry in entries {
            self.entry(entry, group)?;
        }
        self.html.push_str("</dl>\n");
        Ok(())
    }
    /// One entry; `group` is the domain its group heading already names.
    fn entry(&mut self, entry: &Entry, group: Option<&str>) -> Result<()> {
        let id = entry.id.as_str();
        self.anchors.insert(id.to_owned());
        self.html
            .push_str("<div class=\"regen-glossary-entry\" id=\"");
        self.html.push_str(id);
        self.html.push_str("\" data-regen-term-entry=\"");
        self.html.push_str(id);
        self.html.push_str("\" data-level=\"");
        self.html.push_str(entry.level.name());
        self.html.push_str("\"><dt><dfn>");
        escape_text(&mut self.html, &entry.term);
        self.html.push_str("</dfn>");
        if let Some(qualifier) = &entry.qualifier {
            self.html
                .push_str(" <span class=\"regen-glossary-qualifier\">(");
            escape_text(&mut self.html, qualifier);
            self.html.push_str(")</span>");
        }
        self.html
            .push_str("</dt>\n<dd>\n<p class=\"regen-glossary-definition\">");
        let links = Links { glossary: "" };
        for inline in inlines(&entry.definition)? {
            match inline {
                Inline::Code(code) => {
                    if let Some(ids) = self.page.identifiers
                        && let Some(link) = ids.annotate(code, true)?
                    {
                        self.html.push_str(&link);
                        continue;
                    }
                    self.html.push_str("<code>");
                    escape_text(&mut self.html, code);
                    self.html.push_str("</code>");
                }
                Inline::Text(text) => {
                    match self.page.annotate_own(text, &links, &mut self.record, id)? {
                        Some(annotated) => self.html.push_str(&annotated),
                        None => escape_text(&mut self.html, text),
                    }
                }
                Inline::Reference {
                    id: target,
                    display,
                } => {
                    self.record.references += 1;
                    self.record.entries.insert(target.to_owned());
                    self.html
                        .push_str("<a class=\"regen-term-ref\" data-term=\"");
                    self.html.push_str(target);
                    self.html.push_str("\" href=\"");
                    escape_attribute(&mut self.html, &links.entry(target));
                    self.html.push_str("\">");
                    code_text(&mut self.html, display);
                    self.html.push_str("</a>");
                }
            }
        }
        self.html.push_str("</p>\n");
        if let Some(markdown) = &entry.body {
            let rendered = (self.body)(entry, markdown)?;
            self.html.push_str(&rendered);
        }
        let mut forms = Vec::new();
        for (label, values) in [
            ("Plural", &entry.forms.plural),
            ("Abbreviation", &entry.forms.abbreviations),
            ("Abbreviation plural", &entry.forms.abbreviation_plurals),
            ("Also written", &entry.forms.aliases),
        ] {
            if values.is_empty() {
                continue;
            }
            let mut part = String::from(label);
            part.push_str(": ");
            for (index, value) in values.iter().enumerate() {
                if index > 0 {
                    part.push_str(", ");
                }
                escape_text(&mut part, value);
            }
            forms.push(part);
        }
        if !forms.is_empty() {
            self.html.push_str("<p class=\"regen-glossary-forms\">");
            self.html.push_str(&forms.join("; "));
            self.html.push_str("</p>\n");
        }
        // The group heading already names one domain; the others are stated.
        let mut meta = vec![format!(
            "<span class=\"regen-glossary-level\">{} term</span>",
            entry.level.label()
        )];
        let others: Vec<&str> = entry
            .domains
            .iter()
            .filter(|id| Some(id.as_str()) != group)
            .filter_map(|id| self.glossary.domains.iter().find(|domain| &domain.id == id))
            .map(|domain| domain.label.as_str())
            .collect();
        if !others.is_empty() {
            let mut part = String::from("<span>Also in: ");
            escape_text(&mut part, &others.join(", "));
            part.push_str("</span>");
            meta.push(part);
        }
        if let Some(source) = &entry.source {
            let href = (self.source)(entry, source)?;
            let mut part = String::from("<span>Defined in <a href=\"");
            escape_attribute(&mut part, &href);
            part.push_str("\">");
            escape_text(&mut part, &source.label);
            part.push_str("</a></span>");
            meta.push(part);
        }
        self.html.push_str("<p class=\"regen-glossary-meta\">");
        self.html.push_str(&meta.join(", "));
        self.html.push_str("</p>\n");
        if !entry.related.is_empty() {
            self.html
                .push_str("<p class=\"regen-glossary-related\">Related: ");
            for (index, related) in entry.related.iter().enumerate() {
                if index > 0 {
                    self.html.push_str(", ");
                }
                let target = self
                    .glossary
                    .entry(related)
                    .map_or_else(|| related.clone(), Entry::display);
                self.html
                    .push_str("<a class=\"regen-term-ref\" data-term=\"");
                self.html.push_str(related);
                self.html.push_str("\" href=\"#");
                self.html.push_str(related);
                self.html.push_str("\">");
                escape_text(&mut self.html, &target);
                self.html.push_str("</a>");
            }
            self.html.push_str("</p>\n");
        }
        let instances: Vec<&Entry> = self.glossary.instances(id).collect();
        if !instances.is_empty() {
            self.html
                .push_str("<dl class=\"regen-glossary-instances\">\n");
            for instance in instances {
                self.entry(instance, group)?;
            }
            self.html.push_str("</dl>\n");
        }
        self.html.push_str("</dd>\n</div>\n");
        Ok(())
    }
}
