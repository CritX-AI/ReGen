// SPDX-License-Identifier: Apache-2.0
use super::{Graph, Link, Member, Residue, Spanned, member, meta};
use regen_core::{Cancellation, Result};
use std::collections::{BTreeMap, BTreeSet};

fn tag<'a>(graph: &Graph<'a>, i: usize) -> Result<Option<&'a str>> {
    let n = graph.node(i)?;
    let Some(t) = graph.one(n, "metadataDefinition")? else {
        return Ok(None);
    };
    if graph.class(t)? != "MetadataDefinition" {
        return Ok(None);
    }
    super::string(graph.node(t)?, "qualifiedName")?
        .map(crate::json::Node::string)
        .transpose()
}
fn end(graph: &Graph<'_>, i: usize) -> Result<Option<usize>> {
    let n = graph.node(i)?;
    if let Some(s) = graph.one(n, "ownedReferenceSubsetting")? {
        let r = graph.node(s)?;
        if graph.class(s)? != "ReferenceSubsetting" {
            return Err(member(
                r,
                "a connector end must reference a ReferenceSubsetting",
            ));
        }
        graph.one(r, "referencedFeature")
    } else {
        Ok(None)
    }
}

fn tags(graph: &Graph<'_>) -> Result<BTreeMap<usize, BTreeSet<usize>>> {
    let mut tags = BTreeMap::new();
    for (i, n) in graph.nodes.iter().enumerate() {
        if graph.class(i)? != "MetadataUsage" {
            continue;
        }
        for index in n
            .get("annotatedElement")
            .and_then(|a| a.array().ok())
            .into_iter()
            .flatten()
            .filter_map(|r| graph.local(r))
        {
            tags.entry(index).or_insert_with(BTreeSet::new).insert(i);
        }
        if let Some(r) = graph.owner(i)
            && graph.class(r)? == "Annotation"
            && let Some(index) = graph
                .node(r)?
                .get("annotatedElement")
                .and_then(|r| graph.local(r))
        {
            tags.entry(index).or_insert_with(BTreeSet::new).insert(i);
        }
    }
    Ok(tags)
}
fn derivation(
    graph: &Graph<'_>,
    n: &crate::json::Node<'_>,
    has: &impl Fn(usize, &str) -> Result<bool>,
) -> Result<(usize, Vec<usize>)> {
    let mut original = None;
    let mut derived = Vec::new();
    for (e, at) in graph.many(n, "connectorEnd")? {
        let Some(id) = end(graph, e)? else {
            return Err(member(
                at,
                "supply a local referenced feature for each tagged derivation end",
            ));
        };
        if has(e, "RequirementDerivation::OriginalRequirementMetadata")? {
            if original.replace(id).is_some() {
                return Err(member(at, "a derivation has one original end"));
            }
        } else if has(e, "RequirementDerivation::DerivedRequirementMetadata")? {
            derived.push(id);
        } else {
            return Err(member(at, "tag the connector end as original or derived"));
        }
    }
    let b = original.ok_or_else(|| member(n, "supply an original end for a derivation"))?;
    Ok((b, derived))
}
fn verification_source(graph: &Graph<'_>, mut i: usize) -> Result<Option<usize>> {
    while let Some(requirement) = graph.owner(i)
        && graph.class(requirement)? == "RequirementUsage"
        && let Some(membership) = graph.owner(requirement)
    {
        match graph.class(membership)? {
            "ObjectiveMembership" => {
                if let Some(owner) = graph.owner(membership) {
                    return Ok(super::kind(graph.class(owner)?).map(|_| owner));
                }
                break;
            }
            "RequirementVerificationMembership" => i = membership,
            _ => break,
        }
    }
    Ok(None)
}
fn satisfying_feature(graph: &Graph<'_>, n: &crate::json::Node<'_>) -> Result<Option<usize>> {
    let stated = graph.one(n, "satisfyingFeature")?;
    if let Some(subject) = n.get("subjectParameter").and_then(|r| graph.local(r)) {
        for (r, _) in graph.many(graph.node(subject)?, "ownedRelationship")? {
            if graph.class(r)? != "FeatureValue" {
                continue;
            }
            let value = graph
                .one(graph.node(r)?, "value")?
                .ok_or_else(|| unsupported_link(n))?;
            if graph.class(value)? == "FeatureReferenceExpression" {
                let target = graph
                    .one(graph.node(value)?, "referent")?
                    .ok_or_else(|| unsupported_link(n))?;
                if stated.is_some_and(|s| s != target) {
                    return Err(member(
                        n,
                        "satisfyingFeature must agree with the by expression",
                    ));
                }
                return Ok(Some(target));
            }
            return stated.map(Some).ok_or_else(|| unsupported_link(n));
        }
    }
    match stated {
        Some(_) => Ok(stated),
        None => graph.one(n, "owningType"),
    }
}

fn project_link(
    graph: &Graph<'_>,
    i: usize,
    ids: &BTreeMap<usize, Spanned<String>>,
    has: &impl Fn(usize, &str) -> Result<bool>,
    push: &mut impl FnMut(&str, usize, usize, bool) -> Result<()>,
) -> Result<()> {
    let n = graph.node(i)?;
    let mentions = |key| {
        n.get(key).is_some_and(|v| {
            let projected =
                |r: &crate::json::Node<'_>| graph.local(r).is_some_and(|j| ids.contains_key(&j));
            v.array()
                .map_or_else(|_| projected(v), |a| a.iter().any(projected))
        })
    };
    let unsupported = || unsupported_link(n);
    match graph.class(i)? {
        "Dependency" if mentions("client") || mentions("supplier") => {
            let clients = graph.many(n, "client")?;
            let suppliers = graph.many(n, "supplier")?;
            if let ([(a, _)], [(b, _)]) = (clients.as_slice(), suppliers.as_slice()) {
                push(
                    if has(i, "ModelingMetadata::Refinement")? {
                        "refines"
                    } else {
                        "dependency"
                    },
                    *a,
                    *b,
                    false,
                )?;
            } else {
                return Err(unsupported());
            }
        }
        "ConnectionUsage"
            if (mentions("relatedFeature") || mentions("source") || mentions("target"))
                && has(i, "RequirementDerivation::DerivationMetadata")? =>
        {
            let (b, derived) = derivation(graph, n, has)?;
            for (j, a) in derived.into_iter().enumerate() {
                push("derives", a, b, j != 0)?;
            }
        }
        "SatisfyRequirementUsage"
            if mentions("satisfyingFeature")
                || mentions("satisfiedRequirement")
                || mentions("owningType") =>
        {
            if super::flag(n, "isNegated")? {
                return Err(super::opaque(
                    n.field("isNegated")?,
                    "a negated satisfaction cannot become a satisfies link",
                ));
            }
            let source = satisfying_feature(graph, n)?;
            if let Some((a, b)) = source.zip(graph.one(n, "satisfiedRequirement")?) {
                push("satisfies", a, b, false)?;
            } else {
                return Err(unsupported());
            }
        }
        "RequirementVerificationMembership" => {
            if let Some(a) = verification_source(graph, i)? {
                let b = graph
                    .one(n, "verifiedRequirement")?
                    .ok_or_else(unsupported)?;
                push("verifies", a, b, false)?;
            } else if mentions("verifiedRequirement") {
                return Err(unsupported());
            }
        }
        _ => {}
    }
    Ok(())
}
fn unsupported_link(n: &crate::json::Node<'_>) -> regen_core::Error {
    super::opaque(
        n,
        "this relation does not name one projected source and one projected target; keep the element export",
    )
}
pub(super) fn read(
    graph: &Graph<'_>,
    ids: &BTreeMap<usize, Spanned<String>>,
    charge: &mut impl FnMut(u64) -> Result<()>,
    cancel: &dyn Cancellation,
) -> Result<Vec<Link>> {
    let tags = tags(graph)?;
    let has = |i, t: &str| -> Result<bool> {
        for &m in tags.get(&i).into_iter().flatten() {
            if tag(graph, m)? == Some(t) {
                return Ok(true);
            }
        }
        Ok(false)
    };
    let mut links = Vec::new();
    let mut seen = BTreeSet::new();
    for &i in &graph.order {
        let n = graph.node(i)?;
        crate::source::check_cancel(cancel)?;
        if graph.library_reference(i)? {
            continue;
        }
        let mut push = |k: &str, a: usize, b: usize, same: bool| -> Result<()> {
            let (Some(a), Some(b)) = (ids.get(&a), ids.get(&b)) else {
                return Err(unsupported_link(n));
            };
            // Link slots, including vector growth and the stable sort's scratch,
            // the duplicate index, both identifiers and any connection residue.
            charge(
                (4 * size_of::<Link>()
                    + a.value.len()
                    + b.value.len()
                    + 2 * k.len()
                    + 192
                    + usize::from(same) * (size_of::<Member>() + "same_connection".len()))
                    as u64,
            )?;
            if !seen.insert((k.to_owned(), &a.value, &b.value)) {
                return Err(member(n, "supply distinct links of each type"));
            }
            links.push(Link {
                kind: Spanned::new(k.into(), n.field("@type")?.span.clone()),
                source: a.clone(),
                target: b.clone(),
                condition: None,
                residue: if same {
                    vec![meta(
                        "same_connection",
                        Residue::Boolean(Spanned::derived(true)),
                    )]
                } else {
                    Vec::new()
                },
            });
            Ok(())
        };
        project_link(graph, i, ids, &has, &mut push)?;
    }
    // The shared textual view groups links by role, not by their lexical owner.
    links.sort_by_key(|l| match l.kind.value.as_str() {
        "satisfies" => 0,
        "verifies" => 1,
        "derives" => 2,
        "refines" => 3,
        _ => 4,
    });
    Ok(links)
}
