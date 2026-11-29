// SPDX-License-Identifier: Apache-2.0
//! The ReqIF schema as data, and the checks that hold a document to it.
//!
//! [`TYPES`] transcribes the named complex types of `reqif.xsd` (OMG dtc/11-04-05, namespace
//! `http://www.omg.org/spec/ReqIF/20110401/reqif.xsd`): for each its attributes with their simple type and
//! use, whether its children are an `xsd:all` group (any order) or an `xsd:sequence`, and for each child
//! what it holds. [`validate`] refuses an element, an attribute or character data the schema does not
//! allow where it stands and a required one that is missing (`reqif_schema`), a value that is not of its
//! simple type (`reqif_value`), an `IDENTIFIER` that is no NCName (`reqif_identifier`) and a `LOCAL-REF`
//! that is none (`reqif_reference`). What needs the whole document (unique identifiers, the target of a
//! reference, the keys of the view) is the reader's.
use crate::source::check_cancel;
use crate::xml::{Child as Node, Document, Namespace, is_ncname};
use regen_core::{Cancellation, Error, Result};
use std::cmp::Ordering;

pub const REQIF_NAMESPACE: &str = "http://www.omg.org/spec/ReqIF/20110401/reqif.xsd";
pub const XHTML_NAMESPACE: &str = "http://www.w3.org/1999/xhtml";
pub const XSI_NAMESPACE: &str = "http://www.w3.org/2001/XMLSchema-instance";

pub(crate) fn refuse(code: &'static str, message: impl Into<String>, at: usize) -> Error {
    Error::invalid(code, message).at(at)
}

/// The seven kinds of datatype, attribute definition and attribute value, in the order of the schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Boolean,
    Date,
    Enumeration,
    Integer,
    Real,
    String,
    Xhtml,
}
impl Kind {
    pub const ALL: [Self; 7] = [
        Self::Boolean,
        Self::Date,
        Self::Enumeration,
        Self::Integer,
        Self::Real,
        Self::String,
        Self::Xhtml,
    ];
    /// The suffix of the element names: `ATTRIBUTE-VALUE-BOOLEAN`.
    pub fn tag(self) -> &'static str {
        match self {
            Self::Boolean => "BOOLEAN",
            Self::Date => "DATE",
            Self::Enumeration => "ENUMERATION",
            Self::Integer => "INTEGER",
            Self::Real => "REAL",
            Self::String => "STRING",
            Self::Xhtml => "XHTML",
        }
    }
    /// The name the view's residue uses.
    pub fn word(self) -> &'static str {
        match self {
            Self::Boolean => "boolean",
            Self::Date => "date",
            Self::Enumeration => "enumeration",
            Self::Integer => "integer",
            Self::Real => "real",
            Self::String => "string",
            Self::Xhtml => "xhtml",
        }
    }
    pub fn of_tag(tag: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.tag() == tag)
    }
    pub fn of_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.word() == word)
    }
}
/// The four classes of spec type, in the order the view lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Class {
    Object,
    Relation,
    Specification,
    Group,
}
impl Class {
    pub const ALL: [Self; 4] = [
        Self::Object,
        Self::Relation,
        Self::Specification,
        Self::Group,
    ];
    pub fn element(self) -> &'static str {
        match self {
            Self::Object => "SPEC-OBJECT-TYPE",
            Self::Relation => "SPEC-RELATION-TYPE",
            Self::Specification => "SPECIFICATION-TYPE",
            Self::Group => "RELATION-GROUP-TYPE",
        }
    }
    pub fn word(self) -> &'static str {
        match self {
            Self::Object => "spec-object",
            Self::Relation => "spec-relation",
            Self::Specification => "specification",
            Self::Group => "relation-group",
        }
    }
    pub fn of_element(element: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|class| class.element() == element)
    }
}

/// The simple types the schema uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Simple {
    String,
    Boolean,
    Integer,
    Double,
    DateTime,
    /// `xsd:ID`.
    Id,
    /// `LOCAL-REF`, a restriction of `xsd:IDREF`.
    LocalRef,
    /// `GLOBAL-REF`, a restriction of `xsd:string`.
    GlobalRef,
}
pub(crate) struct Attribute {
    pub name: &'static str,
    pub simple: Simple,
    pub required: bool,
}
/// What a choice admits: an element of a named complex type, or a reference.
pub(crate) enum Member {
    Type(&'static str),
    Ref(Simple),
}
pub(crate) enum Content {
    /// An anonymous complex type: a choice with its `minOccurs`, whether it repeats, and its elements.
    Choice(usize, bool, &'static [(&'static str, Member)]),
    Text(Simple),
    /// `XHTML-CONTENT`: the group `xhtml.BlkStruct.class` of the XHTML driver.
    Xhtml,
}
pub(crate) struct Child {
    pub name: &'static str,
    pub required: bool,
    pub content: Content,
}
pub(crate) struct Complex {
    pub name: &'static str,
    /// An `xsd:sequence`; otherwise an `xsd:all` group, whose children stand in any order.
    pub ordered: bool,
    /// `xsd:any` of another namespace, `processContents` lax: the tool extension.
    pub any: bool,
    pub attributes: &'static [Attribute],
    pub children: &'static [Child],
}
use Content as C;
use Member as M;
use Simple as S;
const fn a(name: &'static str, simple: Simple, required: bool) -> Attribute {
    Attribute {
        name,
        simple,
        required,
    }
}
const fn c(name: &'static str, required: bool, content: Content) -> Child {
    Child {
        name,
        required,
        content,
    }
}
/// Written from the schema by a script, one entry a type, attributes and children in the order of the schema.
pub(crate) const TYPES: &[Complex] = &[
    // 37 named complex types of reqif.xsd (sha256 9243f345540f25db3b53403da9ad9cd4744277ef01492ac3589937f533ba94c0); XHTML-CONTENT is `Content::Xhtml`.
    Complex {
        name: "ALTERNATIVE-ID",
        ordered: false,
        any: false,
        attributes: &[a("IDENTIFIER", S::String, true)],
        children: &[],
    },
    Complex {
        name: "ATTRIBUTE-DEFINITION-BOOLEAN",
        ordered: false,
        any: false,
        attributes: &[
            a("DESC", S::String, false),
            a("IDENTIFIER", S::Id, true),
            a("IS-EDITABLE", S::Boolean, false),
            a("LAST-CHANGE", S::DateTime, true),
            a("LONG-NAME", S::String, false),
        ],
        children: &[
            c(
                "ALTERNATIVE-ID",
                false,
                C::Choice(0, false, &[("ALTERNATIVE-ID", M::Type("ALTERNATIVE-ID"))]),
            ),
            c(
                "DEFAULT-VALUE",
                false,
                C::Choice(
                    0,
                    false,
                    &[(
                        "ATTRIBUTE-VALUE-BOOLEAN",
                        M::Type("ATTRIBUTE-VALUE-BOOLEAN"),
                    )],
                ),
            ),
            c(
                "TYPE",
                true,
                C::Choice(
                    1,
                    false,
                    &[("DATATYPE-DEFINITION-BOOLEAN-REF", M::Ref(S::LocalRef))],
                ),
            ),
        ],
    },
    Complex {
        name: "ATTRIBUTE-DEFINITION-DATE",
        ordered: false,
        any: false,
        attributes: &[
            a("DESC", S::String, false),
            a("IDENTIFIER", S::Id, true),
            a("IS-EDITABLE", S::Boolean, false),
            a("LAST-CHANGE", S::DateTime, true),
            a("LONG-NAME", S::String, false),
        ],
        children: &[
            c(
                "ALTERNATIVE-ID",
                false,
                C::Choice(0, false, &[("ALTERNATIVE-ID", M::Type("ALTERNATIVE-ID"))]),
            ),
            c(
                "DEFAULT-VALUE",
                false,
                C::Choice(
                    0,
                    false,
                    &[("ATTRIBUTE-VALUE-DATE", M::Type("ATTRIBUTE-VALUE-DATE"))],
                ),
            ),
            c(
                "TYPE",
                true,
                C::Choice(
                    1,
                    false,
                    &[("DATATYPE-DEFINITION-DATE-REF", M::Ref(S::LocalRef))],
                ),
            ),
        ],
    },
    Complex {
        name: "ATTRIBUTE-DEFINITION-ENUMERATION",
        ordered: false,
        any: false,
        attributes: &[
            a("DESC", S::String, false),
            a("IDENTIFIER", S::Id, true),
            a("IS-EDITABLE", S::Boolean, false),
            a("LAST-CHANGE", S::DateTime, true),
            a("LONG-NAME", S::String, false),
            a("MULTI-VALUED", S::Boolean, true),
        ],
        children: &[
            c(
                "DEFAULT-VALUE",
                false,
                C::Choice(
                    0,
                    false,
                    &[(
                        "ATTRIBUTE-VALUE-ENUMERATION",
                        M::Type("ATTRIBUTE-VALUE-ENUMERATION"),
                    )],
                ),
            ),
            c(
                "ALTERNATIVE-ID",
                false,
                C::Choice(0, false, &[("ALTERNATIVE-ID", M::Type("ALTERNATIVE-ID"))]),
            ),
            c(
                "TYPE",
                true,
                C::Choice(
                    1,
                    false,
                    &[("DATATYPE-DEFINITION-ENUMERATION-REF", M::Ref(S::LocalRef))],
                ),
            ),
        ],
    },
    Complex {
        name: "ATTRIBUTE-DEFINITION-INTEGER",
        ordered: false,
        any: false,
        attributes: &[
            a("DESC", S::String, false),
            a("IDENTIFIER", S::Id, true),
            a("IS-EDITABLE", S::Boolean, false),
            a("LAST-CHANGE", S::DateTime, true),
            a("LONG-NAME", S::String, false),
        ],
        children: &[
            c(
                "ALTERNATIVE-ID",
                false,
                C::Choice(0, false, &[("ALTERNATIVE-ID", M::Type("ALTERNATIVE-ID"))]),
            ),
            c(
                "DEFAULT-VALUE",
                false,
                C::Choice(
                    0,
                    false,
                    &[(
                        "ATTRIBUTE-VALUE-INTEGER",
                        M::Type("ATTRIBUTE-VALUE-INTEGER"),
                    )],
                ),
            ),
            c(
                "TYPE",
                true,
                C::Choice(
                    1,
                    false,
                    &[("DATATYPE-DEFINITION-INTEGER-REF", M::Ref(S::LocalRef))],
                ),
            ),
        ],
    },
    Complex {
        name: "ATTRIBUTE-DEFINITION-REAL",
        ordered: false,
        any: false,
        attributes: &[
            a("DESC", S::String, false),
            a("IDENTIFIER", S::Id, true),
            a("IS-EDITABLE", S::Boolean, false),
            a("LAST-CHANGE", S::DateTime, true),
            a("LONG-NAME", S::String, false),
        ],
        children: &[
            c(
                "ALTERNATIVE-ID",
                false,
                C::Choice(0, false, &[("ALTERNATIVE-ID", M::Type("ALTERNATIVE-ID"))]),
            ),
            c(
                "DEFAULT-VALUE",
                false,
                C::Choice(
                    0,
                    false,
                    &[("ATTRIBUTE-VALUE-REAL", M::Type("ATTRIBUTE-VALUE-REAL"))],
                ),
            ),
            c(
                "TYPE",
                true,
                C::Choice(
                    1,
                    false,
                    &[("DATATYPE-DEFINITION-REAL-REF", M::Ref(S::LocalRef))],
                ),
            ),
        ],
    },
    Complex {
        name: "ATTRIBUTE-DEFINITION-STRING",
        ordered: false,
        any: false,
        attributes: &[
            a("DESC", S::String, false),
            a("IDENTIFIER", S::Id, true),
            a("IS-EDITABLE", S::Boolean, false),
            a("LAST-CHANGE", S::DateTime, true),
            a("LONG-NAME", S::String, false),
        ],
        children: &[
            c(
                "ALTERNATIVE-ID",
                false,
                C::Choice(0, false, &[("ALTERNATIVE-ID", M::Type("ALTERNATIVE-ID"))]),
            ),
            c(
                "DEFAULT-VALUE",
                false,
                C::Choice(
                    0,
                    false,
                    &[("ATTRIBUTE-VALUE-STRING", M::Type("ATTRIBUTE-VALUE-STRING"))],
                ),
            ),
            c(
                "TYPE",
                true,
                C::Choice(
                    1,
                    false,
                    &[("DATATYPE-DEFINITION-STRING-REF", M::Ref(S::LocalRef))],
                ),
            ),
        ],
    },
    Complex {
        name: "ATTRIBUTE-DEFINITION-XHTML",
        ordered: false,
        any: false,
        attributes: &[
            a("DESC", S::String, false),
            a("IDENTIFIER", S::Id, true),
            a("IS-EDITABLE", S::Boolean, false),
            a("LAST-CHANGE", S::DateTime, true),
            a("LONG-NAME", S::String, false),
        ],
        children: &[
            c(
                "ALTERNATIVE-ID",
                false,
                C::Choice(0, false, &[("ALTERNATIVE-ID", M::Type("ALTERNATIVE-ID"))]),
            ),
            c(
                "DEFAULT-VALUE",
                false,
                C::Choice(
                    0,
                    false,
                    &[("ATTRIBUTE-VALUE-XHTML", M::Type("ATTRIBUTE-VALUE-XHTML"))],
                ),
            ),
            c(
                "TYPE",
                true,
                C::Choice(
                    1,
                    false,
                    &[("DATATYPE-DEFINITION-XHTML-REF", M::Ref(S::LocalRef))],
                ),
            ),
        ],
    },
    Complex {
        name: "ATTRIBUTE-VALUE-BOOLEAN",
        ordered: false,
        any: false,
        attributes: &[a("THE-VALUE", S::Boolean, true)],
        children: &[c(
            "DEFINITION",
            true,
            C::Choice(
                1,
                false,
                &[("ATTRIBUTE-DEFINITION-BOOLEAN-REF", M::Ref(S::LocalRef))],
            ),
        )],
    },
    Complex {
        name: "ATTRIBUTE-VALUE-DATE",
        ordered: false,
        any: false,
        attributes: &[a("THE-VALUE", S::DateTime, true)],
        children: &[c(
            "DEFINITION",
            true,
            C::Choice(
                1,
                false,
                &[("ATTRIBUTE-DEFINITION-DATE-REF", M::Ref(S::LocalRef))],
            ),
        )],
    },
    Complex {
        name: "ATTRIBUTE-VALUE-ENUMERATION",
        ordered: false,
        any: false,
        attributes: &[],
        children: &[
            c(
                "DEFINITION",
                true,
                C::Choice(
                    1,
                    false,
                    &[("ATTRIBUTE-DEFINITION-ENUMERATION-REF", M::Ref(S::LocalRef))],
                ),
            ),
            c(
                "VALUES",
                false,
                C::Choice(0, true, &[("ENUM-VALUE-REF", M::Ref(S::LocalRef))]),
            ),
        ],
    },
    Complex {
        name: "ATTRIBUTE-VALUE-INTEGER",
        ordered: false,
        any: false,
        attributes: &[a("THE-VALUE", S::Integer, true)],
        children: &[c(
            "DEFINITION",
            true,
            C::Choice(
                1,
                false,
                &[("ATTRIBUTE-DEFINITION-INTEGER-REF", M::Ref(S::LocalRef))],
            ),
        )],
    },
    Complex {
        name: "ATTRIBUTE-VALUE-REAL",
        ordered: false,
        any: false,
        attributes: &[a("THE-VALUE", S::Double, true)],
        children: &[c(
            "DEFINITION",
            true,
            C::Choice(
                1,
                false,
                &[("ATTRIBUTE-DEFINITION-REAL-REF", M::Ref(S::LocalRef))],
            ),
        )],
    },
    Complex {
        name: "ATTRIBUTE-VALUE-STRING",
        ordered: false,
        any: false,
        attributes: &[a("THE-VALUE", S::String, true)],
        children: &[c(
            "DEFINITION",
            true,
            C::Choice(
                1,
                false,
                &[("ATTRIBUTE-DEFINITION-STRING-REF", M::Ref(S::LocalRef))],
            ),
        )],
    },
    Complex {
        name: "ATTRIBUTE-VALUE-XHTML",
        ordered: false,
        any: false,
        attributes: &[a("IS-SIMPLIFIED", S::Boolean, false)],
        children: &[
            c("THE-VALUE", true, C::Xhtml),
            c("THE-ORIGINAL-VALUE", false, C::Xhtml),
            c(
                "DEFINITION",
                true,
                C::Choice(
                    1,
                    false,
                    &[("ATTRIBUTE-DEFINITION-XHTML-REF", M::Ref(S::LocalRef))],
                ),
            ),
        ],
    },
    Complex {
        name: "DATATYPE-DEFINITION-BOOLEAN",
        ordered: false,
        any: false,
        attributes: &[
            a("DESC", S::String, false),
            a("IDENTIFIER", S::Id, true),
            a("LAST-CHANGE", S::DateTime, true),
            a("LONG-NAME", S::String, false),
        ],
        children: &[c(
            "ALTERNATIVE-ID",
            false,
            C::Choice(0, false, &[("ALTERNATIVE-ID", M::Type("ALTERNATIVE-ID"))]),
        )],
    },
    Complex {
        name: "DATATYPE-DEFINITION-DATE",
        ordered: false,
        any: false,
        attributes: &[
            a("DESC", S::String, false),
            a("IDENTIFIER", S::Id, true),
            a("LAST-CHANGE", S::DateTime, true),
            a("LONG-NAME", S::String, false),
        ],
        children: &[c(
            "ALTERNATIVE-ID",
            false,
            C::Choice(0, false, &[("ALTERNATIVE-ID", M::Type("ALTERNATIVE-ID"))]),
        )],
    },
    Complex {
        name: "DATATYPE-DEFINITION-ENUMERATION",
        ordered: false,
        any: false,
        attributes: &[
            a("DESC", S::String, false),
            a("IDENTIFIER", S::Id, true),
            a("LAST-CHANGE", S::DateTime, true),
            a("LONG-NAME", S::String, false),
        ],
        children: &[
            c(
                "ALTERNATIVE-ID",
                false,
                C::Choice(0, false, &[("ALTERNATIVE-ID", M::Type("ALTERNATIVE-ID"))]),
            ),
            c(
                "SPECIFIED-VALUES",
                false,
                C::Choice(0, true, &[("ENUM-VALUE", M::Type("ENUM-VALUE"))]),
            ),
        ],
    },
    Complex {
        name: "DATATYPE-DEFINITION-INTEGER",
        ordered: false,
        any: false,
        attributes: &[
            a("DESC", S::String, false),
            a("IDENTIFIER", S::Id, true),
            a("LAST-CHANGE", S::DateTime, true),
            a("LONG-NAME", S::String, false),
            a("MAX", S::Integer, true),
            a("MIN", S::Integer, true),
        ],
        children: &[c(
            "ALTERNATIVE-ID",
            false,
            C::Choice(0, false, &[("ALTERNATIVE-ID", M::Type("ALTERNATIVE-ID"))]),
        )],
    },
    Complex {
        name: "DATATYPE-DEFINITION-REAL",
        ordered: false,
        any: false,
        attributes: &[
            a("ACCURACY", S::Integer, true),
            a("DESC", S::String, false),
            a("IDENTIFIER", S::Id, true),
            a("LAST-CHANGE", S::DateTime, true),
            a("LONG-NAME", S::String, false),
            a("MAX", S::Double, true),
            a("MIN", S::Double, true),
        ],
        children: &[c(
            "ALTERNATIVE-ID",
            false,
            C::Choice(0, false, &[("ALTERNATIVE-ID", M::Type("ALTERNATIVE-ID"))]),
        )],
    },
    Complex {
        name: "DATATYPE-DEFINITION-STRING",
        ordered: false,
        any: false,
        attributes: &[
            a("DESC", S::String, false),
            a("IDENTIFIER", S::Id, true),
            a("LAST-CHANGE", S::DateTime, true),
            a("LONG-NAME", S::String, false),
            a("MAX-LENGTH", S::Integer, true),
        ],
        children: &[c(
            "ALTERNATIVE-ID",
            false,
            C::Choice(0, false, &[("ALTERNATIVE-ID", M::Type("ALTERNATIVE-ID"))]),
        )],
    },
    Complex {
        name: "DATATYPE-DEFINITION-XHTML",
        ordered: false,
        any: false,
        attributes: &[
            a("DESC", S::String, false),
            a("IDENTIFIER", S::Id, true),
            a("LAST-CHANGE", S::DateTime, true),
            a("LONG-NAME", S::String, false),
        ],
        children: &[c(
            "ALTERNATIVE-ID",
            false,
            C::Choice(0, false, &[("ALTERNATIVE-ID", M::Type("ALTERNATIVE-ID"))]),
        )],
    },
    Complex {
        name: "EMBEDDED-VALUE",
        ordered: false,
        any: false,
        attributes: &[
            a("KEY", S::Integer, true),
            a("OTHER-CONTENT", S::String, true),
        ],
        children: &[],
    },
    Complex {
        name: "ENUM-VALUE",
        ordered: false,
        any: false,
        attributes: &[
            a("DESC", S::String, false),
            a("IDENTIFIER", S::Id, true),
            a("LAST-CHANGE", S::DateTime, true),
            a("LONG-NAME", S::String, false),
        ],
        children: &[
            c(
                "ALTERNATIVE-ID",
                false,
                C::Choice(0, false, &[("ALTERNATIVE-ID", M::Type("ALTERNATIVE-ID"))]),
            ),
            c(
                "PROPERTIES",
                true,
                C::Choice(1, false, &[("EMBEDDED-VALUE", M::Type("EMBEDDED-VALUE"))]),
            ),
        ],
    },
    Complex {
        name: "RELATION-GROUP",
        ordered: false,
        any: false,
        attributes: &[
            a("DESC", S::String, false),
            a("IDENTIFIER", S::Id, true),
            a("LAST-CHANGE", S::DateTime, true),
            a("LONG-NAME", S::String, false),
        ],
        children: &[
            c(
                "ALTERNATIVE-ID",
                false,
                C::Choice(0, false, &[("ALTERNATIVE-ID", M::Type("ALTERNATIVE-ID"))]),
            ),
            c(
                "SOURCE-SPECIFICATION",
                true,
                C::Choice(1, false, &[("SPECIFICATION-REF", M::Ref(S::GlobalRef))]),
            ),
            c(
                "SPEC-RELATIONS",
                false,
                C::Choice(0, true, &[("SPEC-RELATION-REF", M::Ref(S::LocalRef))]),
            ),
            c(
                "TARGET-SPECIFICATION",
                true,
                C::Choice(1, false, &[("SPECIFICATION-REF", M::Ref(S::GlobalRef))]),
            ),
            c(
                "TYPE",
                true,
                C::Choice(
                    1,
                    false,
                    &[("RELATION-GROUP-TYPE-REF", M::Ref(S::LocalRef))],
                ),
            ),
        ],
    },
    Complex {
        name: "RELATION-GROUP-TYPE",
        ordered: false,
        any: false,
        attributes: &[
            a("DESC", S::String, false),
            a("IDENTIFIER", S::Id, true),
            a("LAST-CHANGE", S::DateTime, true),
            a("LONG-NAME", S::String, false),
        ],
        children: &[
            c(
                "ALTERNATIVE-ID",
                false,
                C::Choice(0, false, &[("ALTERNATIVE-ID", M::Type("ALTERNATIVE-ID"))]),
            ),
            c(
                "SPEC-ATTRIBUTES",
                false,
                C::Choice(
                    0,
                    true,
                    &[
                        (
                            "ATTRIBUTE-DEFINITION-BOOLEAN",
                            M::Type("ATTRIBUTE-DEFINITION-BOOLEAN"),
                        ),
                        (
                            "ATTRIBUTE-DEFINITION-DATE",
                            M::Type("ATTRIBUTE-DEFINITION-DATE"),
                        ),
                        (
                            "ATTRIBUTE-DEFINITION-ENUMERATION",
                            M::Type("ATTRIBUTE-DEFINITION-ENUMERATION"),
                        ),
                        (
                            "ATTRIBUTE-DEFINITION-INTEGER",
                            M::Type("ATTRIBUTE-DEFINITION-INTEGER"),
                        ),
                        (
                            "ATTRIBUTE-DEFINITION-REAL",
                            M::Type("ATTRIBUTE-DEFINITION-REAL"),
                        ),
                        (
                            "ATTRIBUTE-DEFINITION-STRING",
                            M::Type("ATTRIBUTE-DEFINITION-STRING"),
                        ),
                        (
                            "ATTRIBUTE-DEFINITION-XHTML",
                            M::Type("ATTRIBUTE-DEFINITION-XHTML"),
                        ),
                    ],
                ),
            ),
        ],
    },
    Complex {
        name: "REQ-IF",
        ordered: true,
        any: false,
        attributes: &[],
        children: &[
            c(
                "THE-HEADER",
                true,
                C::Choice(1, false, &[("REQ-IF-HEADER", M::Type("REQ-IF-HEADER"))]),
            ),
            c(
                "CORE-CONTENT",
                true,
                C::Choice(1, false, &[("REQ-IF-CONTENT", M::Type("REQ-IF-CONTENT"))]),
            ),
            c(
                "TOOL-EXTENSIONS",
                false,
                C::Choice(
                    0,
                    true,
                    &[("REQ-IF-TOOL-EXTENSION", M::Type("REQ-IF-TOOL-EXTENSION"))],
                ),
            ),
        ],
    },
    Complex {
        name: "REQ-IF-CONTENT",
        ordered: true,
        any: false,
        attributes: &[],
        children: &[
            c(
                "DATATYPES",
                false,
                C::Choice(
                    0,
                    true,
                    &[
                        (
                            "DATATYPE-DEFINITION-BOOLEAN",
                            M::Type("DATATYPE-DEFINITION-BOOLEAN"),
                        ),
                        (
                            "DATATYPE-DEFINITION-DATE",
                            M::Type("DATATYPE-DEFINITION-DATE"),
                        ),
                        (
                            "DATATYPE-DEFINITION-ENUMERATION",
                            M::Type("DATATYPE-DEFINITION-ENUMERATION"),
                        ),
                        (
                            "DATATYPE-DEFINITION-INTEGER",
                            M::Type("DATATYPE-DEFINITION-INTEGER"),
                        ),
                        (
                            "DATATYPE-DEFINITION-REAL",
                            M::Type("DATATYPE-DEFINITION-REAL"),
                        ),
                        (
                            "DATATYPE-DEFINITION-STRING",
                            M::Type("DATATYPE-DEFINITION-STRING"),
                        ),
                        (
                            "DATATYPE-DEFINITION-XHTML",
                            M::Type("DATATYPE-DEFINITION-XHTML"),
                        ),
                    ],
                ),
            ),
            c(
                "SPEC-TYPES",
                false,
                C::Choice(
                    0,
                    true,
                    &[
                        ("RELATION-GROUP-TYPE", M::Type("RELATION-GROUP-TYPE")),
                        ("SPEC-OBJECT-TYPE", M::Type("SPEC-OBJECT-TYPE")),
                        ("SPEC-RELATION-TYPE", M::Type("SPEC-RELATION-TYPE")),
                        ("SPECIFICATION-TYPE", M::Type("SPECIFICATION-TYPE")),
                    ],
                ),
            ),
            c(
                "SPEC-OBJECTS",
                false,
                C::Choice(0, true, &[("SPEC-OBJECT", M::Type("SPEC-OBJECT"))]),
            ),
            c(
                "SPEC-RELATIONS",
                false,
                C::Choice(0, true, &[("SPEC-RELATION", M::Type("SPEC-RELATION"))]),
            ),
            c(
                "SPECIFICATIONS",
                false,
                C::Choice(0, true, &[("SPECIFICATION", M::Type("SPECIFICATION"))]),
            ),
            c(
                "SPEC-RELATION-GROUPS",
                false,
                C::Choice(0, true, &[("RELATION-GROUP", M::Type("RELATION-GROUP"))]),
            ),
        ],
    },
    Complex {
        name: "REQ-IF-HEADER",
        ordered: true,
        any: false,
        attributes: &[a("IDENTIFIER", S::Id, true)],
        children: &[
            c("COMMENT", false, C::Text(S::String)),
            c("CREATION-TIME", true, C::Text(S::DateTime)),
            c("REPOSITORY-ID", false, C::Text(S::String)),
            c("REQ-IF-TOOL-ID", true, C::Text(S::String)),
            c("REQ-IF-VERSION", true, C::Text(S::String)),
            c("SOURCE-TOOL-ID", true, C::Text(S::String)),
            c("TITLE", true, C::Text(S::String)),
        ],
    },
    Complex {
        name: "SPEC-HIERARCHY",
        ordered: false,
        any: false,
        attributes: &[
            a("DESC", S::String, false),
            a("IDENTIFIER", S::Id, true),
            a("IS-EDITABLE", S::Boolean, false),
            a("IS-TABLE-INTERNAL", S::Boolean, false),
            a("LAST-CHANGE", S::DateTime, true),
            a("LONG-NAME", S::String, false),
        ],
        children: &[
            c(
                "ALTERNATIVE-ID",
                false,
                C::Choice(0, false, &[("ALTERNATIVE-ID", M::Type("ALTERNATIVE-ID"))]),
            ),
            c(
                "CHILDREN",
                false,
                C::Choice(0, true, &[("SPEC-HIERARCHY", M::Type("SPEC-HIERARCHY"))]),
            ),
            c(
                "EDITABLE-ATTS",
                false,
                C::Choice(
                    0,
                    true,
                    &[
                        ("ATTRIBUTE-DEFINITION-BOOLEAN-REF", M::Ref(S::LocalRef)),
                        ("ATTRIBUTE-DEFINITION-DATE-REF", M::Ref(S::LocalRef)),
                        ("ATTRIBUTE-DEFINITION-ENUMERATION-REF", M::Ref(S::LocalRef)),
                        ("ATTRIBUTE-DEFINITION-INTEGER-REF", M::Ref(S::LocalRef)),
                        ("ATTRIBUTE-DEFINITION-REAL-REF", M::Ref(S::LocalRef)),
                        ("ATTRIBUTE-DEFINITION-STRING-REF", M::Ref(S::LocalRef)),
                        ("ATTRIBUTE-DEFINITION-XHTML-REF", M::Ref(S::LocalRef)),
                    ],
                ),
            ),
            c(
                "OBJECT",
                true,
                C::Choice(1, false, &[("SPEC-OBJECT-REF", M::Ref(S::LocalRef))]),
            ),
        ],
    },
    Complex {
        name: "SPEC-OBJECT",
        ordered: false,
        any: false,
        attributes: &[
            a("DESC", S::String, false),
            a("IDENTIFIER", S::Id, true),
            a("LAST-CHANGE", S::DateTime, true),
            a("LONG-NAME", S::String, false),
        ],
        children: &[
            c(
                "ALTERNATIVE-ID",
                false,
                C::Choice(0, false, &[("ALTERNATIVE-ID", M::Type("ALTERNATIVE-ID"))]),
            ),
            c(
                "VALUES",
                false,
                C::Choice(
                    0,
                    true,
                    &[
                        (
                            "ATTRIBUTE-VALUE-BOOLEAN",
                            M::Type("ATTRIBUTE-VALUE-BOOLEAN"),
                        ),
                        ("ATTRIBUTE-VALUE-DATE", M::Type("ATTRIBUTE-VALUE-DATE")),
                        (
                            "ATTRIBUTE-VALUE-ENUMERATION",
                            M::Type("ATTRIBUTE-VALUE-ENUMERATION"),
                        ),
                        (
                            "ATTRIBUTE-VALUE-INTEGER",
                            M::Type("ATTRIBUTE-VALUE-INTEGER"),
                        ),
                        ("ATTRIBUTE-VALUE-REAL", M::Type("ATTRIBUTE-VALUE-REAL")),
                        ("ATTRIBUTE-VALUE-STRING", M::Type("ATTRIBUTE-VALUE-STRING")),
                        ("ATTRIBUTE-VALUE-XHTML", M::Type("ATTRIBUTE-VALUE-XHTML")),
                    ],
                ),
            ),
            c(
                "TYPE",
                true,
                C::Choice(1, false, &[("SPEC-OBJECT-TYPE-REF", M::Ref(S::LocalRef))]),
            ),
        ],
    },
    Complex {
        name: "SPEC-OBJECT-TYPE",
        ordered: false,
        any: false,
        attributes: &[
            a("DESC", S::String, false),
            a("IDENTIFIER", S::Id, true),
            a("LAST-CHANGE", S::DateTime, true),
            a("LONG-NAME", S::String, false),
        ],
        children: &[
            c(
                "ALTERNATIVE-ID",
                false,
                C::Choice(0, false, &[("ALTERNATIVE-ID", M::Type("ALTERNATIVE-ID"))]),
            ),
            c(
                "SPEC-ATTRIBUTES",
                false,
                C::Choice(
                    0,
                    true,
                    &[
                        (
                            "ATTRIBUTE-DEFINITION-BOOLEAN",
                            M::Type("ATTRIBUTE-DEFINITION-BOOLEAN"),
                        ),
                        (
                            "ATTRIBUTE-DEFINITION-DATE",
                            M::Type("ATTRIBUTE-DEFINITION-DATE"),
                        ),
                        (
                            "ATTRIBUTE-DEFINITION-ENUMERATION",
                            M::Type("ATTRIBUTE-DEFINITION-ENUMERATION"),
                        ),
                        (
                            "ATTRIBUTE-DEFINITION-INTEGER",
                            M::Type("ATTRIBUTE-DEFINITION-INTEGER"),
                        ),
                        (
                            "ATTRIBUTE-DEFINITION-REAL",
                            M::Type("ATTRIBUTE-DEFINITION-REAL"),
                        ),
                        (
                            "ATTRIBUTE-DEFINITION-STRING",
                            M::Type("ATTRIBUTE-DEFINITION-STRING"),
                        ),
                        (
                            "ATTRIBUTE-DEFINITION-XHTML",
                            M::Type("ATTRIBUTE-DEFINITION-XHTML"),
                        ),
                    ],
                ),
            ),
        ],
    },
    Complex {
        name: "SPEC-RELATION",
        ordered: false,
        any: false,
        attributes: &[
            a("DESC", S::String, false),
            a("IDENTIFIER", S::Id, true),
            a("LAST-CHANGE", S::DateTime, true),
            a("LONG-NAME", S::String, false),
        ],
        children: &[
            c(
                "ALTERNATIVE-ID",
                false,
                C::Choice(0, false, &[("ALTERNATIVE-ID", M::Type("ALTERNATIVE-ID"))]),
            ),
            c(
                "VALUES",
                false,
                C::Choice(
                    0,
                    true,
                    &[
                        (
                            "ATTRIBUTE-VALUE-BOOLEAN",
                            M::Type("ATTRIBUTE-VALUE-BOOLEAN"),
                        ),
                        ("ATTRIBUTE-VALUE-DATE", M::Type("ATTRIBUTE-VALUE-DATE")),
                        (
                            "ATTRIBUTE-VALUE-ENUMERATION",
                            M::Type("ATTRIBUTE-VALUE-ENUMERATION"),
                        ),
                        (
                            "ATTRIBUTE-VALUE-INTEGER",
                            M::Type("ATTRIBUTE-VALUE-INTEGER"),
                        ),
                        ("ATTRIBUTE-VALUE-REAL", M::Type("ATTRIBUTE-VALUE-REAL")),
                        ("ATTRIBUTE-VALUE-STRING", M::Type("ATTRIBUTE-VALUE-STRING")),
                        ("ATTRIBUTE-VALUE-XHTML", M::Type("ATTRIBUTE-VALUE-XHTML")),
                    ],
                ),
            ),
            c(
                "SOURCE",
                true,
                C::Choice(1, false, &[("SPEC-OBJECT-REF", M::Ref(S::GlobalRef))]),
            ),
            c(
                "TARGET",
                true,
                C::Choice(1, false, &[("SPEC-OBJECT-REF", M::Ref(S::GlobalRef))]),
            ),
            c(
                "TYPE",
                true,
                C::Choice(1, false, &[("SPEC-RELATION-TYPE-REF", M::Ref(S::LocalRef))]),
            ),
        ],
    },
    Complex {
        name: "SPEC-RELATION-TYPE",
        ordered: false,
        any: false,
        attributes: &[
            a("DESC", S::String, false),
            a("IDENTIFIER", S::Id, true),
            a("LAST-CHANGE", S::DateTime, true),
            a("LONG-NAME", S::String, false),
        ],
        children: &[
            c(
                "ALTERNATIVE-ID",
                false,
                C::Choice(0, false, &[("ALTERNATIVE-ID", M::Type("ALTERNATIVE-ID"))]),
            ),
            c(
                "SPEC-ATTRIBUTES",
                false,
                C::Choice(
                    0,
                    true,
                    &[
                        (
                            "ATTRIBUTE-DEFINITION-BOOLEAN",
                            M::Type("ATTRIBUTE-DEFINITION-BOOLEAN"),
                        ),
                        (
                            "ATTRIBUTE-DEFINITION-DATE",
                            M::Type("ATTRIBUTE-DEFINITION-DATE"),
                        ),
                        (
                            "ATTRIBUTE-DEFINITION-ENUMERATION",
                            M::Type("ATTRIBUTE-DEFINITION-ENUMERATION"),
                        ),
                        (
                            "ATTRIBUTE-DEFINITION-INTEGER",
                            M::Type("ATTRIBUTE-DEFINITION-INTEGER"),
                        ),
                        (
                            "ATTRIBUTE-DEFINITION-REAL",
                            M::Type("ATTRIBUTE-DEFINITION-REAL"),
                        ),
                        (
                            "ATTRIBUTE-DEFINITION-STRING",
                            M::Type("ATTRIBUTE-DEFINITION-STRING"),
                        ),
                        (
                            "ATTRIBUTE-DEFINITION-XHTML",
                            M::Type("ATTRIBUTE-DEFINITION-XHTML"),
                        ),
                    ],
                ),
            ),
        ],
    },
    Complex {
        name: "SPECIFICATION",
        ordered: false,
        any: false,
        attributes: &[
            a("DESC", S::String, false),
            a("IDENTIFIER", S::Id, true),
            a("LAST-CHANGE", S::DateTime, true),
            a("LONG-NAME", S::String, false),
        ],
        children: &[
            c(
                "ALTERNATIVE-ID",
                false,
                C::Choice(0, false, &[("ALTERNATIVE-ID", M::Type("ALTERNATIVE-ID"))]),
            ),
            c(
                "VALUES",
                false,
                C::Choice(
                    0,
                    true,
                    &[
                        (
                            "ATTRIBUTE-VALUE-BOOLEAN",
                            M::Type("ATTRIBUTE-VALUE-BOOLEAN"),
                        ),
                        ("ATTRIBUTE-VALUE-DATE", M::Type("ATTRIBUTE-VALUE-DATE")),
                        (
                            "ATTRIBUTE-VALUE-ENUMERATION",
                            M::Type("ATTRIBUTE-VALUE-ENUMERATION"),
                        ),
                        (
                            "ATTRIBUTE-VALUE-INTEGER",
                            M::Type("ATTRIBUTE-VALUE-INTEGER"),
                        ),
                        ("ATTRIBUTE-VALUE-REAL", M::Type("ATTRIBUTE-VALUE-REAL")),
                        ("ATTRIBUTE-VALUE-STRING", M::Type("ATTRIBUTE-VALUE-STRING")),
                        ("ATTRIBUTE-VALUE-XHTML", M::Type("ATTRIBUTE-VALUE-XHTML")),
                    ],
                ),
            ),
            c(
                "CHILDREN",
                false,
                C::Choice(0, true, &[("SPEC-HIERARCHY", M::Type("SPEC-HIERARCHY"))]),
            ),
            c(
                "TYPE",
                true,
                C::Choice(1, false, &[("SPECIFICATION-TYPE-REF", M::Ref(S::LocalRef))]),
            ),
        ],
    },
    Complex {
        name: "SPECIFICATION-TYPE",
        ordered: false,
        any: false,
        attributes: &[
            a("DESC", S::String, false),
            a("IDENTIFIER", S::Id, true),
            a("LAST-CHANGE", S::DateTime, true),
            a("LONG-NAME", S::String, false),
        ],
        children: &[
            c(
                "ALTERNATIVE-ID",
                false,
                C::Choice(0, false, &[("ALTERNATIVE-ID", M::Type("ALTERNATIVE-ID"))]),
            ),
            c(
                "SPEC-ATTRIBUTES",
                false,
                C::Choice(
                    0,
                    true,
                    &[
                        (
                            "ATTRIBUTE-DEFINITION-BOOLEAN",
                            M::Type("ATTRIBUTE-DEFINITION-BOOLEAN"),
                        ),
                        (
                            "ATTRIBUTE-DEFINITION-DATE",
                            M::Type("ATTRIBUTE-DEFINITION-DATE"),
                        ),
                        (
                            "ATTRIBUTE-DEFINITION-ENUMERATION",
                            M::Type("ATTRIBUTE-DEFINITION-ENUMERATION"),
                        ),
                        (
                            "ATTRIBUTE-DEFINITION-INTEGER",
                            M::Type("ATTRIBUTE-DEFINITION-INTEGER"),
                        ),
                        (
                            "ATTRIBUTE-DEFINITION-REAL",
                            M::Type("ATTRIBUTE-DEFINITION-REAL"),
                        ),
                        (
                            "ATTRIBUTE-DEFINITION-STRING",
                            M::Type("ATTRIBUTE-DEFINITION-STRING"),
                        ),
                        (
                            "ATTRIBUTE-DEFINITION-XHTML",
                            M::Type("ATTRIBUTE-DEFINITION-XHTML"),
                        ),
                    ],
                ),
            ),
        ],
    },
    Complex {
        name: "REQ-IF-TOOL-EXTENSION",
        ordered: true,
        any: true,
        attributes: &[],
        children: &[],
    },
];
pub(crate) fn complex(name: &str) -> Option<&'static Complex> {
    TYPES.iter().find(|complex| complex.name == name)
}

/// Lexical forms of the built-in simple types, *XML Schema Part 2: Datatypes*. Each of them collapses
/// white space (the `whiteSpace` facet), so the lexeme is what stands between leading and trailing space.
pub(crate) mod lexical {
    use super::Ordering;
    pub fn trim(text: &str) -> &str {
        text.trim_matches([' ', '\t', '\r', '\n'])
    }
    /// `xsd:boolean` (3.2.2): `true`, `false`, `1`, `0`.
    pub fn boolean(text: &str) -> Option<bool> {
        match trim(text) {
            "true" | "1" => Some(true),
            "false" | "0" => Some(false),
            _ => None,
        }
    }
    fn digits(text: &str) -> bool {
        !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
    }
    fn unpadded(digits: &str) -> &str {
        let kept = digits.trim_start_matches('0');
        if kept.is_empty() { "0" } else { kept }
    }
    /// `xsd:integer` (3.3.13), of any size, in the spelling the profile writes: no `+` and no leading zero.
    pub fn integer(text: &str) -> Option<String> {
        let text = trim(text);
        let (negative, rest) = match text.as_bytes().first() {
            Some(b'-') => (true, &text[1..]),
            Some(b'+') => (false, &text[1..]),
            _ => (false, text),
        };
        digits(rest).then(|| format!("{}{}", if negative { "-" } else { "" }, unpadded(rest)))
    }
    /// `xsd:double` (3.2.5): a decimal mantissa with an optional exponent, or `INF`, `-INF`, `NaN`. The
    /// lexeme is kept but for the three spellings JSON has no number for: a leading `+`, leading zeros,
    /// and a mantissa without digits on one side of its point (`.5`, `5.`).
    pub fn double(text: &str) -> Option<String> {
        let text = trim(text);
        if matches!(text, "INF" | "-INF" | "NaN") {
            return Some(text.to_owned());
        }
        let (negative, rest) = match text.as_bytes().first() {
            Some(b'-') => (true, &text[1..]),
            Some(b'+') => (false, &text[1..]),
            _ => (false, text),
        };
        let (mantissa, exponent) = match rest.find(['e', 'E']) {
            Some(at) => (&rest[..at], Some(&rest[at..])),
            None => (rest, None),
        };
        let (whole, fraction) = match mantissa.split_once('.') {
            Some((whole, fraction)) => (whole, Some(fraction)),
            None => (mantissa, None),
        };
        let numeric = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
        if !numeric(whole)
            || !fraction.is_none_or(numeric)
            || (whole.is_empty() && fraction.is_none_or(str::is_empty))
        {
            return None;
        }
        let mut out = String::with_capacity(text.len() + 1);
        if negative {
            out.push('-');
        }
        out.push_str(if whole.is_empty() {
            "0"
        } else {
            unpadded(whole)
        });
        if let Some(fraction) = fraction.filter(|fraction| !fraction.is_empty()) {
            out.push('.');
            out.push_str(fraction);
        }
        if let Some(exponent) = exponent {
            let power = exponent[1..]
                .strip_prefix(['+', '-'])
                .unwrap_or(&exponent[1..]);
            if !digits(power) {
                return None;
            }
            out.push_str(exponent);
        }
        Some(out)
    }
    /// `xs:language` (3.3.3): `[a-zA-Z]{1,8}(-[a-zA-Z0-9]{1,8})*`.
    pub fn language(text: &str) -> bool {
        let mut parts = trim(text).split('-');
        let part = |part: &str, letters: bool| {
            (1..=8).contains(&part.len())
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphabetic() || (!letters && byte.is_ascii_digit()))
        };
        parts.next().is_some_and(|first| part(first, true)) && parts.all(|other| part(other, false))
    }
    /// `xs:nonNegativeInteger` (3.3.20).
    pub fn non_negative(text: &str) -> bool {
        integer(text).is_some_and(|lexeme| !lexeme.starts_with('-') || lexeme == "-0")
    }
    pub fn finite(lexeme: &str) -> bool {
        !matches!(lexeme, "INF" | "-INF" | "NaN")
    }
    /// The value of a double lexeme this module accepted.
    pub fn double_value(lexeme: &str) -> f64 {
        match lexeme {
            "INF" => f64::INFINITY,
            "-INF" => f64::NEG_INFINITY,
            "NaN" => f64::NAN,
            other => other.parse().unwrap_or(f64::NAN),
        }
    }
    /// The order of two integer lexemes of any size.
    pub fn integer_order(left: &str, right: &str) -> Ordering {
        let part = |text: &'_ str| -> (bool, String) {
            let (negative, digits) = match text.strip_prefix('-') {
                Some(rest) => (true, rest),
                None => (false, text.strip_prefix('+').unwrap_or(text)),
            };
            let digits = unpadded(digits).to_owned();
            (negative && digits != "0", digits)
        };
        let ((left_negative, left), (right_negative, right)) = (part(left), part(right));
        let magnitude = left.len().cmp(&right.len()).then_with(|| left.cmp(&right));
        match (left_negative, right_negative) {
            (false, false) => magnitude,
            (true, true) => magnitude.reverse(),
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
        }
    }
    /// `xsd:dateTime` (3.2.7): `-?CCYY-MM-DDThh:mm:ss(.s+)?(Z|(+|-)hh:mm)?`, each field in its range.
    pub fn date_time(text: &str) -> bool {
        let text = trim(text);
        let rest = text.strip_prefix('-').unwrap_or(text);
        let Some((date, time)) = rest.split_once('T') else {
            return false;
        };
        let mut fields = date.rsplitn(3, '-');
        let (Some(day), Some(month), Some(year)) = (fields.next(), fields.next(), fields.next())
        else {
            return false;
        };
        let two = |field: &str| {
            if field.len() == 2 && digits(field) {
                field.parse::<u32>().ok()
            } else {
                None
            }
        };
        // 3.2.7.1: at least four digits, no leading zero beyond four, and no year 0000.
        if year.len() < 4
            || !digits(year)
            || (year.len() > 4 && year.starts_with('0'))
            || year.bytes().all(|byte| byte == b'0')
        {
            return false;
        }
        let (Some(month), Some(day)) = (two(month), two(day)) else {
            return false;
        };
        // The year modulo 400 decides the leap year; its last four digits suffice, since 10000 is a multiple of 400.
        let cycle = year[year.len() - 4..].parse::<u32>().unwrap_or(1) % 400;
        let leap = cycle % 4 == 0 && (cycle % 100 != 0 || cycle == 0);
        let days = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if leap => 29,
            2 => 28,
            _ => return false,
        };
        if day == 0 || day > days {
            return false;
        }
        let (clock, zone) = match time.find(['Z', '+', '-']) {
            Some(at) => (&time[..at], Some(&time[at..])),
            None => (time, None),
        };
        let (clock, fraction) = match clock.split_once('.') {
            Some((clock, fraction)) => (clock, Some(fraction)),
            None => (clock, None),
        };
        if fraction.is_some_and(|fraction| !digits(fraction)) {
            return false;
        }
        let mut parts = clock.split(':');
        let (Some(hour), Some(minute), Some(second), None) = (
            parts.next().and_then(two),
            parts.next().and_then(two),
            parts.next().and_then(two),
            parts.next(),
        ) else {
            return false;
        };
        let midnight = hour == 24
            && minute == 0
            && second == 0
            && fraction.is_none_or(|fraction| fraction.bytes().all(|byte| byte == b'0'));
        if !(midnight || (hour < 24 && minute < 60 && second < 60)) {
            return false;
        }
        match zone {
            None | Some("Z") => true,
            Some(zone) => match zone[1..].split_once(':') {
                Some((hours, minutes)) => {
                    matches!((two(hours), two(minutes)), (Some(hours), Some(minutes)) if (hours < 14 && minutes < 60) || (hours == 14 && minutes == 0))
                }
                None => false,
            },
        }
    }
}

/// Hold one value to its simple type.
pub(crate) fn simple(kind: Simple, value: &str, at: usize) -> Result<()> {
    let of = |valid: bool, name: &str| {
        if valid {
            Ok(())
        } else {
            Err(refuse("reqif_value", format!("{value:?} is no {name}"), at))
        }
    };
    match kind {
        Simple::String | Simple::GlobalRef => Ok(()),
        Simple::Boolean => of(lexical::boolean(value).is_some(), "xsd:boolean"),
        Simple::Integer => of(lexical::integer(value).is_some(), "xsd:integer"),
        Simple::Double => of(lexical::double(value).is_some(), "xsd:double"),
        Simple::DateTime => of(lexical::date_time(value), "xsd:dateTime"),
        Simple::Id => {
            if is_ncname(lexical::trim(value)) {
                Ok(())
            } else {
                Err(refuse(
                    "reqif_identifier",
                    format!("the identifier {value:?} is no NCName"),
                    at,
                ))
            }
        }
        Simple::LocalRef => {
            if is_ncname(lexical::trim(value)) {
                Ok(())
            } else {
                Err(refuse(
                    "reqif_reference",
                    format!("the reference {value:?} is no NCName"),
                    at,
                ))
            }
        }
    }
}

struct Checker<'d, 'a> {
    document: &'d Document<'a>,
    reqif: Namespace,
    xml: Option<Namespace>,
    xsi: Option<Namespace>,
    cancel: &'d dyn Cancellation,
}
fn schema(message: String, at: usize) -> Error {
    refuse("reqif_schema", message, at)
}
fn blank(text: &str) -> bool {
    text.bytes()
        .all(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
}
impl Checker<'_, '_> {
    fn complex(&self, index: usize, declared: &Complex, root: bool) -> Result<()> {
        check_cancel(self.cancel)?;
        let element = self.document.element(index);
        for attribute in &element.attributes {
            if attribute.namespace == 0 {
                match declared
                    .attributes
                    .iter()
                    .find(|known| known.name == attribute.local)
                {
                    Some(known) => simple(known.simple, &attribute.value, attribute.span.start)?,
                    None => {
                        return Err(schema(
                            format!("{} has no attribute {}", declared.name, attribute.name),
                            attribute.span.start,
                        ));
                    }
                }
            } else if root && Some(attribute.namespace) == self.xml && attribute.local == "lang" {
                // The schema declares xml:lang on REQ-IF; xml.xsd types it as xs:language or the empty string.
                if !(attribute.value.is_empty() || lexical::language(&attribute.value)) {
                    return Err(refuse(
                        "reqif_value",
                        format!("{:?} is no xs:language", attribute.value),
                        attribute.span.start,
                    ));
                }
            } else if !(root
                && Some(attribute.namespace) == self.xsi
                && attribute.local == "schemaLocation")
            {
                // xsi:schemaLocation is XML Schema's own hint (guide 2.23), carried and never fetched.
                return Err(schema(
                    format!("{} has no attribute {}", declared.name, attribute.name),
                    attribute.span.start,
                ));
            }
        }
        if let Some(missing) = declared.attributes.iter().find(|known| {
            known.required
                && !element
                    .attributes
                    .iter()
                    .any(|attribute| attribute.namespace == 0 && attribute.local == known.name)
        }) {
            return Err(schema(
                format!("{} requires the attribute {}", declared.name, missing.name),
                element.span.start,
            ));
        }
        if declared.any {
            // xsd:any namespace="##other": an element of a namespace other than the target namespace; none without a namespace.
            for child in &element.children {
                match child {
                    Node::Text(text) => {
                        if !blank(&self.document.text(*text).value) {
                            return Err(schema(
                                "a tool extension holds elements only".to_owned(),
                                self.document.text(*text).span.start,
                            ));
                        }
                    }
                    Node::Element(child) => {
                        let child = self.document.element(*child);
                        if child.namespace == 0 || child.namespace == self.reqif {
                            return Err(schema(
                                format!(
                                    "{} in a tool extension is not of another namespace",
                                    child.name
                                ),
                                child.span.start,
                            ));
                        }
                    }
                }
            }
            return Ok(());
        }
        let (mut seen, mut last) = ([false; 8], 0);
        for child in &element.children {
            match child {
                Node::Text(text) => {
                    if !blank(&self.document.text(*text).value) {
                        return Err(schema(
                            format!("{} holds character data", declared.name),
                            self.document.text(*text).span.start,
                        ));
                    }
                }
                Node::Element(child) => {
                    let found = self.document.element(*child);
                    let Some(position) = declared.children.iter().position(|known| {
                        found.namespace == self.reqif && known.name == found.local
                    }) else {
                        return Err(schema(
                            format!("{} does not hold {}", declared.name, found.name),
                            found.span.start,
                        ));
                    };
                    if std::mem::replace(&mut seen[position], true) {
                        return Err(schema(
                            format!("{} holds {} twice", declared.name, found.name),
                            found.span.start,
                        ));
                    }
                    if declared.ordered && position < last {
                        return Err(schema(
                            format!(
                                "{} stands out of the order of {}",
                                found.name, declared.name
                            ),
                            found.span.start,
                        ));
                    }
                    last = position;
                    self.content(*child, &declared.children[position])?;
                }
            }
        }
        match declared
            .children
            .iter()
            .enumerate()
            .find(|(position, known)| known.required && !seen[*position])
        {
            Some((_, missing)) => Err(schema(
                format!("{} requires {}", declared.name, missing.name),
                element.span.start,
            )),
            None => Ok(()),
        }
    }
    /// An element without attributes whose content is one value.
    fn value(&self, index: usize, kind: Simple) -> Result<()> {
        let element = self.document.element(index);
        if let Some(attribute) = element.attributes.first() {
            return Err(schema(
                format!("{} has no attribute {}", element.name, attribute.name),
                attribute.span.start,
            ));
        }
        match element.children.as_slice() {
            [] => simple(kind, "", element.span.start),
            [Node::Text(text)] => simple(
                kind,
                &self.document.text(*text).value,
                self.document.text(*text).span.start,
            ),
            _ => Err(schema(
                format!("{} holds one value and no element", element.name),
                element.span.start,
            )),
        }
    }
    fn content(&self, index: usize, declared: &Child) -> Result<()> {
        let element = self.document.element(index);
        match &declared.content {
            Content::Text(kind) => self.value(index, *kind),
            // The content is XHTML: the reader holds it to the driver's modules (`reqif_xhtml`).
            Content::Xhtml => match element.attributes.first() {
                Some(attribute) => Err(schema(
                    format!("{} has no attribute {}", element.name, attribute.name),
                    attribute.span.start,
                )),
                None => Ok(()),
            },
            Content::Choice(minimum, repeats, members) => {
                if let Some(attribute) = element.attributes.first() {
                    return Err(schema(
                        format!("{} has no attribute {}", element.name, attribute.name),
                        attribute.span.start,
                    ));
                }
                let mut count = 0;
                for child in &element.children {
                    match child {
                        Node::Text(text) => {
                            if !blank(&self.document.text(*text).value) {
                                return Err(schema(
                                    format!("{} holds character data", declared.name),
                                    self.document.text(*text).span.start,
                                ));
                            }
                        }
                        Node::Element(child) => {
                            let found = self.document.element(*child);
                            let Some((_, member)) = members.iter().find(|(name, _)| {
                                found.namespace == self.reqif && *name == found.local
                            }) else {
                                return Err(schema(
                                    format!("{} does not hold {}", declared.name, found.name),
                                    found.span.start,
                                ));
                            };
                            count += 1;
                            if count > 1 && !repeats {
                                return Err(schema(
                                    format!("{} holds one element", declared.name),
                                    found.span.start,
                                ));
                            }
                            match member {
                                Member::Ref(kind) => self.value(*child, *kind)?,
                                Member::Type(name) => self.complex(
                                    *child,
                                    complex(name).ok_or_else(|| {
                                        schema(
                                            format!("{name} is no type of the schema"),
                                            found.span.start,
                                        )
                                    })?,
                                    false,
                                )?,
                            }
                        }
                    }
                }
                if count < *minimum {
                    return Err(schema(
                        format!("{} is empty", declared.name),
                        element.span.start,
                    ));
                }
                Ok(())
            }
        }
    }
}
/// Hold a document to the schema. The root is `REQ-IF` in the ReqIF namespace.
pub(crate) fn validate(document: &Document<'_>, cancel: &dyn Cancellation) -> Result<()> {
    let root = document.element(document.root());
    let reqif = document
        .namespace(REQIF_NAMESPACE)
        .filter(|namespace| root.namespace == *namespace && root.local == "REQ-IF")
        .ok_or_else(|| {
            schema(
                format!(
                    "the root is {} and not REQ-IF in the namespace {REQIF_NAMESPACE}",
                    root.name
                ),
                root.span.start,
            )
        })?;
    let checker = Checker {
        document,
        reqif,
        xml: document.namespace(crate::xml::XML_NAMESPACE),
        xsi: document.namespace(XSI_NAMESPACE),
        cancel,
    };
    checker.complex(
        document.root(),
        complex("REQ-IF").expect("the schema declares its root"),
        true,
    )
}
