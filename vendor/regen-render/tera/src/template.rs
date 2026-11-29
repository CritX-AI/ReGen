use std::collections::HashMap;

use crate::errors::{Error, Result};
use crate::parser::ast::{Block, MacroDefinition, Node};
use crate::parser::{parse_bounded, remove_whitespace};
use crate::storage::{Budget, Owned};

/// This is the parsed equivalent of a template file.
/// It also does some pre-processing to ensure it does as little as possible at runtime
/// Not meant to be used directly.
#[derive(Debug, Clone)]
pub struct Template {
    /// Name of the template, usually very similar to the path
    pub name: String,
    /// Original path of the file. A template doesn't necessarily have
    /// a file associated with it though so it's optional.
    pub path: Option<String>,
    /// Parsed AST, after whitespace removal
    pub ast: Vec<Node>,
    /// Whether this template came from a call to `Tera::extend`, so we do
    /// not remove it when we are doing a template reload
    pub from_extend: bool,

    /// Macros defined in that file: name -> definition ast
    pub macros: HashMap<String, MacroDefinition>,
    /// (filename, namespace) for the macros imported in that file
    pub imported_macro_files: Vec<(String, String)>,

    /// Only used during initial parsing. Rendering will use `self.parents`
    pub parent: Option<String>,
    /// Only used during initial parsing. Rendering will use `self.blocks_definitions`
    pub blocks: HashMap<String, Block>,

    // Below are filled when all templates have been parsed so we know the full hierarchy of templates
    /// The full list of parent templates
    pub parents: Vec<String>,
    /// The definition of all the blocks for the current template and the definition of those blocks
    /// in parent templates if there are some.
    /// Needed for super() to work without having to find them each time.
    /// The type corresponds to the following `block_name -> [(template name, definition)]`
    /// The order of the Vec is from the first in hierarchy to the current template and the template
    /// name is needed in order to load its macros if necessary.
    pub blocks_definitions: HashMap<String, Vec<(String, Block)>>,
}

impl Template {
    /// Parse the template string given
    pub fn new(tpl_name: &str, tpl_path: Option<String>, input: &str) -> Result<Template> {
        Self::new_bounded(
            tpl_name,
            tpl_path,
            input,
            usize::MAX,
            usize::MAX,
            None,
            None,
        )
    }

    /// Preserve the sole native grammar, applying a scope-local guard before
    /// parsing and bounded retained metadata before recursive AST construction.
    pub fn new_bounded(
        tpl_name: &str,
        tpl_path: Option<String>,
        input: &str,
        maximum: usize,
        depth: usize,
        guard: Option<&dyn pest::ParseGuard>,
        storage: Option<&dyn crate::observation::StorageGuard>,
    ) -> Result<Template> {
        let budget = Budget::new(storage);
        budget.reserve(std::mem::size_of::<Template>())?;
        budget.reserve(tpl_path.owned()?)?;
        let parsed = parse_bounded(input, maximum, depth, guard, &budget)?;
        // Whitespace rewriting moves values but allocates replacement vectors,
        // located boxes and trimmed strings. One complete additional owned
        // representation bounds their simultaneous peak, not grammar depth.
        budget.reserve(parsed.owned()?)?;
        let mut ast = remove_whitespace(parsed, None);
        let source = budget.source(tpl_name)?;
        for node in &mut ast {
            node.bind_source(&source);
        }

        // First we want all the blocks used in that template
        // This is recursive as we can have blocks inside blocks
        let mut blocks = HashMap::new();
        fn find_blocks(
            ast: &[Node],
            blocks: &mut HashMap<String, Block>,
            budget: &Budget<'_>,
        ) -> Result<()> {
            for node in ast {
                match node.semantic() {
                    Node::Block(_, block, _) => {
                        if blocks.contains_key(&block.name) {
                            return Err(Error::msg(format!(
                                "Block `{}` is duplicated",
                                block.name
                            )));
                        }

                        let name = budget.string(&block.name)?;
                        let definition = budget.cloned(block)?;
                        budget.insert(blocks, name, definition)?;
                        find_blocks(&block.body, blocks, budget)?;
                    }
                    _ => continue,
                };
            }

            Ok(())
        }
        find_blocks(&ast, &mut blocks, &budget)?;

        // And now we find the potential parent and everything macro related (definition, import)
        let mut macros = HashMap::new();
        let mut imported_macro_files = vec![];
        let mut parent = None;

        for node in &ast {
            match node.semantic() {
                Node::Extends(_, name) => parent = Some(budget.string(name)?),
                Node::MacroDefinition(_, macro_def, _) => {
                    if macros.contains_key(&macro_def.name) {
                        return Err(Error::msg(format!(
                            "Macro `{}` is duplicated",
                            macro_def.name
                        )));
                    }
                    let name = budget.string(&macro_def.name)?;
                    let definition = budget.cloned(macro_def)?;
                    budget.insert(&mut macros, name, definition)?;
                }
                Node::ImportMacro(_, tpl_name, namespace) => {
                    let import = (budget.string(tpl_name)?, budget.string(namespace)?);
                    budget.push(&mut imported_macro_files, import)?;
                }
                _ => continue,
            }
        }

        Ok(Template {
            name: budget.string(tpl_name)?,
            path: tpl_path,
            ast,
            parent,
            blocks,
            macros,
            imported_macro_files,
            parents: vec![],
            blocks_definitions: HashMap::new(),
            from_extend: false,
        })
    }

    /// Requested native payload layouts retained by this parsed template.
    /// Shared occurrence source names are counted once, not once per Arc.
    /// Hash table control/padding layouts are bounded for the selected std table.
    pub fn storage_bytes(&self) -> Result<usize> {
        let fields = [
            self.name.owned()?,
            self.path.owned()?,
            self.ast.owned()?,
            self.macros.owned()?,
            self.imported_macro_files.owned()?,
            self.parent.owned()?,
            self.blocks.owned()?,
            self.parents.owned()?,
            self.blocks_definitions.owned()?,
            crate::storage::source_layout(self.name.len())?,
        ];
        fields
            .iter()
            .copied()
            .try_fold(std::mem::size_of::<Self>(), |a, b| {
                a.checked_add(b)
                    .ok_or_else(|| Error::resource_limit("native template ownership overflow"))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::Template;

    #[test]
    fn can_parse_ok_template() {
        Template::new("hello", None, "Hello {{ world }}.").unwrap();
    }

    #[test]
    fn can_find_parent_template() {
        let tpl = Template::new("hello", None, "{% extends \"base.html\" %}").unwrap();

        assert_eq!(tpl.parent.unwrap(), "base.html".to_string());
    }

    #[test]
    fn can_find_blocks() {
        let tpl = Template::new(
            "hello",
            None,
            "{% extends \"base.html\" %}{% block hey %}{% endblock hey %}",
        )
        .unwrap();

        assert_eq!(tpl.parent.unwrap(), "base.html".to_string());
        assert!(tpl.blocks.contains_key("hey"));
    }

    #[test]
    fn can_find_nested_blocks() {
        let tpl = Template::new(
            "hello",
            None,
            "{% extends \"base.html\" %}{% block hey %}{% block extrahey %}{% endblock extrahey %}{% endblock hey %}",
        ).unwrap();

        assert_eq!(tpl.parent.unwrap(), "base.html".to_string());
        assert!(tpl.blocks.contains_key("hey"));
        assert!(tpl.blocks.contains_key("extrahey"));
    }

    #[test]
    fn can_find_macros() {
        let tpl = Template::new("hello", None, "{% macro hey() %}{% endmacro hey %}").unwrap();
        assert!(tpl.macros.contains_key("hey"));
    }

    #[test]
    fn can_find_imported_macros() {
        let tpl = Template::new("hello", None, "{% import \"macros.html\" as macros %}").unwrap();
        assert_eq!(
            tpl.imported_macro_files,
            vec![("macros.html".to_string(), "macros".to_string())]
        );
    }
}
