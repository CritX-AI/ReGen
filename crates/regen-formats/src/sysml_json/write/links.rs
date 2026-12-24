// SPDX-License-Identifier: Apache-2.0
use super::{Writer, addr, reference, shape_at};
use regen_core::Result;
use serde_json::json;

impl Writer<'_> {
    fn relation(&mut self, class: &str, owner: &str, path: &str) -> Result<String> {
        let id = self.element(class, path)?;
        self.set(&id, "owningRelatedElement", reference(owner))?;
        self.push(owner, "ownedRelationship", &id)?;
        Ok(id)
    }
    pub(super) fn annotation(&mut self, owner: &str, child: &str, path: &str) -> Result<()> {
        let ann = self.relation(
            "Annotation",
            owner,
            &addr(path, "relationship", "annotation"),
        )?;
        self.set(&ann, "annotatingElement", reference(child))?;
        self.set(&ann, "annotatedElement", reference(owner))?;
        self.push(&ann, "ownedRelatedElement", child)?;
        self.push(owner, "ownedElement", child)?;
        self.set(child, "owner", reference(owner))?;
        self.set(child, "owningRelationship", reference(&ann))?;
        self.push(owner, "ownedAnnotation", &ann)?;
        self.push(child, "annotation", &ann)
    }
    fn subsets(&mut self, feature: &str, target: &str, path: &str) -> Result<()> {
        let id = self.relation(
            "ReferenceSubsetting",
            feature,
            &addr(path, "relationship", "references"),
        )?;
        for (k, v) in [
            ("referencingFeature", feature),
            ("specific", feature),
            ("subsettingFeature", feature),
            ("referencedFeature", target),
            ("general", target),
            ("subsettedFeature", target),
        ] {
            self.set(&id, k, reference(v))?;
        }
        self.push(&id, "source", feature)?;
        self.push(&id, "target", target)?;
        self.push(&id, "relatedElement", feature)?;
        self.push(&id, "relatedElement", target)?;
        self.set(feature, "ownedReferenceSubsetting", reference(&id))
    }
    // Local declaration identities for the four named library tags used by the textual notation.
    // This is a projection of the named classifiers, not an export of their library definitions.
    fn metadata_type(&mut self, library: &str, name: &str, short: &str) -> Result<String> {
        let p = addr("", "library", library);
        let id = super::uuid(&p);
        if !self.by_id.contains_key(&id) {
            self.element("LibraryPackage", &p)?;
            self.names(&id, None, Some(library))?;
            self.set(&id, "isStandard", json!(false))?;
            self.set(&id, "qualifiedName", json!(library))?;
        }
        let p = addr(&p, "metadata", name);
        let def = super::uuid(&p);
        if !self.by_id.contains_key(&def) {
            self.element("MetadataDefinition", &p)?;
            self.names(&def, Some(short), Some(name))?;
            self.set(&def, "qualifiedName", json!(format!("{library}::{name}")))?;
            self.own("OwningMembership", &id, &def, &p)?;
        }
        Ok(def)
    }
    fn tag(
        &mut self,
        owner: &str,
        path: &str,
        library: &str,
        name: &str,
        short: &str,
    ) -> Result<()> {
        let def = self.metadata_type(library, name, short)?;
        let p = addr(path, "metadata", name);
        let m = self.element("MetadataUsage", &p)?;
        self.annotation(owner, &m, &p)?;
        for k in ["metaclass", "metadataDefinition"] {
            self.set(&m, k, reference(&def))?;
        }
        self.push(&m, "type", &def)?;
        self.push(&m, "annotatedElement", owner)?;
        let t = self.relation("FeatureTyping", &m, &addr(&p, "relationship", "typing"))?;
        for (k, v) in [
            ("general", &def),
            ("type", &def),
            ("specific", &m),
            ("typedFeature", &m),
        ] {
            self.set(&t, k, reference(v))?;
        }
        self.push(&m, "ownedTyping", &t)?;
        Ok(())
    }
    pub(super) fn derivation_end(
        &mut self,
        d: &str,
        p: &str,
        v: &str,
        name: &str,
        short: &str,
    ) -> Result<()> {
        let p = addr(p, short, v);
        let e = self.element("ReferenceUsage", &p)?;
        self.set(&e, "isEnd", json!(true))?;
        self.own("EndFeatureMembership", d, &e, &p)?;
        self.subsets(&e, v, &p)?;
        self.tag(&e, &p, "RequirementDerivation", name, short)?;
        self.push(d, "connectorEnd", &e)?;
        self.push(d, "relatedFeature", v)?;
        Ok(())
    }
    pub(super) fn link(
        &mut self,
        kind: &str,
        source: &str,
        target: &str,
        path: &str,
        offset: usize,
    ) -> Result<()> {
        match kind {
            "dependency" | "refines" => {
                let relation = self.element("Dependency", path)?;
                for (kind, endpoint) in [
                    ("source", source),
                    ("client", source),
                    ("relatedElement", source),
                    ("target", target),
                    ("supplier", target),
                    ("relatedElement", target),
                ] {
                    self.push(&relation, kind, endpoint)?;
                }
                if kind == "refines" {
                    self.tag(
                        &relation,
                        path,
                        "ModelingMetadata",
                        "Refinement",
                        "refinement",
                    )?;
                }
            }
            "derives" => {
                let relation = self.element("ConnectionUsage", path)?;
                self.tag(
                    &relation,
                    path,
                    "RequirementDerivation",
                    "DerivationMetadata",
                    "derivation",
                )?;
                for (endpoint, name, short) in [
                    (target, "OriginalRequirementMetadata", "original"),
                    (source, "DerivedRequirementMetadata", "derive"),
                ] {
                    self.derivation_end(&relation, path, endpoint, name, short)?;
                }
            }
            "satisfies" => {
                let relation = self.element("SatisfyRequirementUsage", path)?;
                self.own("FeatureMembership", source, &relation, path)?;
                self.set(&relation, "owningType", reference(source))?;
                self.implied(&relation, path)?;
                self.subsets(&relation, target, path)?;
                for (kind, endpoint) in [
                    ("satisfyingFeature", source),
                    ("satisfiedRequirement", target),
                    ("assertedConstraint", target),
                ] {
                    self.set(&relation, kind, reference(endpoint))?;
                }
            }
            "verifies" => {
                let obj_path = addr(source, "implicit", "objective");
                let obj = super::uuid(&obj_path);
                if !self.by_id.contains_key(&obj) {
                    self.element("RequirementUsage", &obj_path)?;
                    self.implied(&obj, &obj_path)?;
                    self.own("ObjectiveMembership", source, &obj, &obj_path)?;
                    self.set(source, "objectiveRequirement", reference(&obj))?;
                }
                let usage = self.element("RequirementUsage", path)?;
                self.implied(&usage, path)?;
                self.subsets(&usage, target, path)?;
                let membership =
                    self.own("RequirementVerificationMembership", &obj, &usage, path)?;
                for kind in ["referencedConstraint", "verifiedRequirement"] {
                    self.set(&membership, kind, reference(target))?;
                }
                self.push(source, "verifiedRequirement", target)?;
            }
            _ => {
                return Err(shape_at(
                    "link kind has no declared API representation",
                    offset,
                ));
            }
        }
        Ok(())
    }
}
