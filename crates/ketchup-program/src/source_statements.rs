//! Reads the statements a program runs outside its functions, for an edit that takes
//! several of them out: what each binds, which names it reads, and the lists it writes.
use crate::source_edit::{parsed, span_bytes, whole_lines};
use starlark_syntax::syntax::ast::{AstExpr, AstLiteral, AstNoPayload, AstStmt, ExprP, StmtP};
use starlark_syntax::syntax::module::AstModuleFields;
use starlark_syntax::syntax::uniplate::Visit;
use std::collections::BTreeSet;
use std::ops::{Range, RangeInclusive};

/// A statement of a program that is neither a function nor a load.
#[derive(Clone, Debug, PartialEq)]
pub struct Statement {
    /// The whole lines it stands on, when nothing else stands there.
    pub bytes: Option<Range<usize>>,
    pub lines: RangeInclusive<usize>,
    /// An `if`, whose other branch is another program.
    pub conditional: bool,
    /// The variables it gives a value.
    pub binds: BTreeSet<String>,
    /// The variables and texts it names, elements of `lists` aside.
    pub reads: BTreeSet<Named>,
    pub lists: Vec<List>,
}

/// A variable or a text a program writes.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Named {
    Variable(String),
    Text(String),
}

/// A list literal, `[a, "b", c]`.
#[derive(Clone, Debug, PartialEq)]
pub struct List {
    /// Bytes between the brackets.
    pub inside: Range<usize>,
    /// The bytes of each element, and what it names when it is a name alone.
    pub elements: Vec<(Range<usize>, Option<Named>)>,
}

impl List {
    /// The bytes to delete so that the elements `dropped` holds are gone.
    #[must_use]
    pub fn without(&self, dropped: impl Fn(&Named) -> bool) -> Vec<Range<usize>> {
        let gone =
            |element: &(Range<usize>, Option<Named>)| element.1.as_ref().is_some_and(&dropped);
        let Some(last_kept) = self.elements.iter().rposition(|element| !gone(element)) else {
            return vec![self.inside.clone()];
        };
        let mut bytes: Vec<_> = (self.elements[..=last_kept].windows(2))
            .filter(|pair| gone(&pair[0]))
            .map(|pair| pair[0].0.start..pair[1].0.start)
            .collect();
        if let Some((last, _)) = self.elements[last_kept + 1..].last() {
            bytes.push(self.elements[last_kept].0.end..last.end);
        }
        bytes
    }
}

/// The statements `source` runs outside its functions, in order; `None` when it does not
/// parse.
#[must_use]
pub fn top_level_statements(file_name: &str, source: &str) -> Option<Vec<Statement>> {
    let ast = parsed(file_name, source)?;
    let statements = match &ast.statement().node {
        StmtP::Statements(statements) => statements.iter().collect::<Vec<_>>(),
        _ => vec![ast.statement()],
    };
    let run = statements
        .into_iter()
        .filter(|statement| !matches!(statement.node, StmtP::Def(_) | StmtP::Load(_)));
    Some(
        run.map(|statement| {
            let mut bytes = span_bytes(statement.span);
            // A block reaches to where the next statement starts.
            let text = source[bytes.clone()].trim_end();
            bytes.end = bytes.start + text.len();
            let first = ast.codemap().resolve_span(statement.span).begin.line + 1;
            let mut read = Statement {
                lines: first..=first + text.matches('\n').count(),
                bytes: whole_lines(source, bytes),
                conditional: matches!(statement.node, StmtP::If(..) | StmtP::IfElse(..)),
                binds: BTreeSet::new(),
                reads: BTreeSet::new(),
                lists: Vec::new(),
            };
            read.visit(Visit::Stmt(statement));
            read
        })
        .collect(),
    )
}

/// What `expression` names, when it is a variable or a text alone.
fn named(expression: &AstExpr) -> Option<Named> {
    match &expression.node {
        ExprP::Identifier(name) => Some(Named::Variable(name.ident.clone())),
        ExprP::Literal(AstLiteral::String(text)) => Some(Named::Text(text.node.clone())),
        _ => None,
    }
}

impl Statement {
    fn bind(&mut self, statement: &AstStmt) {
        let target = match &statement.node {
            StmtP::Assign(assign) => &assign.lhs,
            StmtP::AssignModify(target, ..) => target,
            StmtP::For(each) => &each.var,
            _ => return,
        };
        target.node.visit_lvalue(|name| {
            self.binds.insert(name.ident.clone());
        });
    }

    fn visit(&mut self, node: Visit<'_, AstNoPayload>) {
        match node {
            Visit::Stmt(statement) => self.bind(statement),
            Visit::Expr(expression) => {
                if let ExprP::List(elements) = &expression.node {
                    let bytes = span_bytes(expression.span);
                    self.lists.push(List {
                        inside: bytes.start + 1..bytes.end - 1,
                        elements: (elements.iter())
                            .map(|element| (span_bytes(element.span), named(element)))
                            .collect(),
                    });
                    for element in elements.iter().filter(|element| named(element).is_none()) {
                        self.visit(Visit::Expr(element));
                    }
                    return;
                }
                self.reads.extend(named(expression));
            }
        }
        node.visit_children(|child| self.visit(child));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_loses_the_elements_named_and_keeps_the_rest_as_written() {
        let left = |list: &str, gone: &[&str]| {
            let source = format!("group(\"g\", {list})\n");
            let statements = top_level_statements("p.star", &source).unwrap();
            let bytes = statements[0].lists[0].without(|named| {
                let (Named::Variable(name) | Named::Text(name)) = named;
                gone.contains(&name.as_str())
            });
            let mut left = source.clone();
            for range in bytes.into_iter().rev() {
                left.replace_range(range, "");
            }
            left[11..left.len() - 2].to_owned()
        };
        assert_eq!(left("[a, b, c]", &["a"]), "[b, c]");
        assert_eq!(left("[a, b, c]", &["b"]), "[a, c]");
        assert_eq!(left("[a, b, c]", &["c"]), "[a, b]");
        assert_eq!(left("[a, \"b\", c]", &["a", "b"]), "[c]");
        assert_eq!(left("[a, b, c,]", &["b", "c"]), "[a,]");
        assert_eq!(left("[a, b, c, d]", &["a", "c"]), "[b, d]");
        assert_eq!(left("[a,]", &["a"]), "[]");
        assert_eq!(left("[\n  a,  # left\n  b,\n]", &["b"]), "[\n  a,\n]");
        assert_eq!(left("[a[0], b]", &["a"]), "[a[0], b]");
    }

    #[test]
    fn statements_name_what_they_bind_and_read() {
        let source = "def f(x):\n    return x\na = f(\"a\")\nfor x in [a, 1]:\n    b = g(x)\n";
        let statements = top_level_statements("p.star", source).unwrap();
        assert_eq!(statements.len(), 2);
        assert_eq!(statements[0].lines, 3..=3);
        assert_eq!(statements[0].binds, BTreeSet::from(["a".to_owned()]));
        assert!(statements[0].reads.contains(&Named::Text("a".to_owned())));
        assert_eq!(statements[1].lines, 4..=5);
        assert_eq!(
            statements[1].binds,
            BTreeSet::from(["b".to_owned(), "x".to_owned()])
        );
        assert!(
            !statements[1]
                .reads
                .contains(&Named::Variable("a".to_owned()))
        );
    }
}
