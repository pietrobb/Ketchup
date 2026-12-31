//! Variables a loop outside the functions gives another value by mistake: set before the
//! loop, set again in it, and used after it as if they were still what they were. The
//! language allows it, and the parts made after the loop then stand elsewhere.
use crate::SourceLines;
use crate::validate::{Issue, Severity};
use serde::{Deserialize, Serialize};
use starlark::codemap::{CodeMap, Span};
use starlark::syntax::AstModule;
use starlark_syntax::syntax::ast::{
    AssignTargetP, AstAssignTargetP, AstExpr, AstNoPayload, AstStmt, ClauseP, DefP, ExprP,
    ForClauseP, StmtP,
};
use starlark_syntax::syntax::module::AstModuleFields;
use std::collections::{BTreeMap, BTreeSet};

/// Issue kind of a variable a loop overwrote.
pub const LOOP_OVERWRITES_VARIABLE: &str = "loop_overwrites_variable";

/// A variable a loop overwrote, by the lines of the program.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct LoopOverwrite {
    pub variable: String,
    /// Where it was set before the loop.
    pub set_line: usize,
    pub loop_line: usize,
    /// Where the loop sets it.
    pub overwritten_line: usize,
    /// The first use of what the loop left in it.
    pub used_line: usize,
}

pub(crate) fn issues(overwrites: &[LoopOverwrite]) -> impl Iterator<Item = Issue> + '_ {
    overwrites.iter().map(|found| {
        let LoopOverwrite {
            variable,
            set_line,
            loop_line,
            overwritten_line,
            used_line,
        } = found;
        let mut lines = vec![*set_line, *loop_line, *overwritten_line, *used_line];
        lines.sort_unstable();
        lines.dedup();
        Issue {
            measured: None,
            severity: Severity::Warning,
            kind: LOOP_OVERWRITES_VARIABLE,
            parts: Vec::new(),
            message: format!(
                "{variable} is set at line {set_line}, but the loop at line {loop_line} gives it another value at line {overwritten_line}, and line {used_line} uses what the loop left in it"
            ),
            where_mm: None,
            hint: format!(
                "Give the variable in the loop a name of its own. If the loop is meant to set {variable}, start it as None or name the earlier value differently."
            ),
            subject: Some(variable.clone()),
            source_lines: (lines.into_iter())
                .map(|line| SourceLines {
                    first: line,
                    last: line,
                    column: 0,
                })
                .collect(),
        }
    })
}

/// The variables the loops of `program` overwrite, in the order they are used after it.
pub(crate) fn loop_overwrites(program: &AstModule) -> Vec<LoopOverwrite> {
    let mut walk = Walk {
        codemap: program.codemap(),
        variables: BTreeMap::new(),
        functions: BTreeMap::new(),
        in_loop: None,
        found: Vec::new(),
    };
    walk.statement(program.statement());
    walk.found
}

/// A variable set outside the loops.
#[derive(Clone)]
struct Variable {
    set_line: usize,
    /// Set to None: a loop is to fill it.
    awaits_value: bool,
    /// Used since it was set.
    used: bool,
    /// The lines of the loop that overwrote it and of where it did.
    overwritten: Option<(usize, usize)>,
}

/// The outermost loop the walk is in.
struct Loop {
    line: usize,
    /// Where it sets each variable first, and whether as what it loops over.
    sets: BTreeMap<String, (usize, bool)>,
    pass: Pass,
    /// Used in a pass before it is set there: the loop carries it on, as a sum does.
    carried: BTreeSet<String>,
    /// Where a function called in the loop uses a variable.
    used_by_function: BTreeMap<String, usize>,
    /// This loop and those in it the walk is in, the innermost last.
    ends: Vec<Ends>,
}

/// What a pass of the outermost loop has set by now.
#[derive(Clone, Default)]
struct Pass {
    set: BTreeSet<String>,
    /// Those of `set` no `break` or `continue` leaves unset.
    always: BTreeSet<String>,
}

/// How the passes of a loop may end early.
struct Ends {
    /// Always set before the loop.
    before: BTreeSet<String>,
    /// Always set at each `continue` so far.
    at_continue: Option<BTreeSet<String>>,
    breaks: bool,
}

struct Walk<'a> {
    codemap: &'a CodeMap,
    variables: BTreeMap<String, Variable>,
    /// The variables of the program each of its functions uses.
    functions: BTreeMap<String, BTreeSet<String>>,
    in_loop: Option<Loop>,
    found: Vec<LoopOverwrite>,
}

impl Walk<'_> {
    fn line(&self, span: Span) -> usize {
        self.codemap.resolve_span(span).begin.line + 1
    }

    fn statement(&mut self, statement: &AstStmt) {
        match &statement.node {
            StmtP::Statements(statements) => {
                for statement in statements {
                    self.statement(statement);
                }
            }
            StmtP::Expression(expression) => self.reads(expression),
            StmtP::Assign(assign) => {
                self.reads(&assign.rhs);
                let none =
                    matches!(&assign.rhs.node, ExprP::Identifier(name) if name.ident == "None");
                self.target(&assign.lhs, none, false);
            }
            StmtP::AssignModify(target, _, value) => {
                if let AssignTargetP::Identifier(name) = &target.node {
                    self.read(&name.ident, self.line(name.span));
                }
                self.reads(value);
                self.target(target, false, false);
            }
            StmtP::If(condition, then) => {
                self.reads(condition);
                self.branches(then, None);
            }
            StmtP::IfElse(condition, branches) => {
                self.reads(condition);
                self.branches(&branches.0, Some(&branches.1));
            }
            StmtP::For(each) => {
                self.reads(&each.over);
                let outermost = self.in_loop.is_none();
                if outermost {
                    self.in_loop = Some(Loop {
                        line: self.line(statement.span),
                        sets: BTreeMap::new(),
                        pass: Pass::default(),
                        carried: BTreeSet::new(),
                        used_by_function: BTreeMap::new(),
                        ends: Vec::new(),
                    });
                }
                if let Some(each) = &mut self.in_loop {
                    each.ends.push(Ends {
                        before: each.pass.always.clone(),
                        at_continue: None,
                        breaks: false,
                    });
                }
                self.target(&each.var, false, true);
                self.statement(&each.body);
                if let Some(each) = &mut self.in_loop
                    && let Some(ends) = each.ends.pop()
                {
                    // What a loop with a `break` sets is what it searches for.
                    if ends.breaks {
                        each.pass.always = ends.before;
                    } else if let Some(set) = ends.at_continue {
                        each.pass.always.retain(|name| set.contains(name));
                    }
                }
                if outermost {
                    self.leave_loop();
                }
            }
            StmtP::Def(def) => {
                for default in def
                    .params
                    .iter()
                    .filter_map(|parameter| parameter.split().2)
                {
                    self.reads(default);
                }
                let name = &def.name;
                self.set(&name.ident, self.line(name.span), false, false);
                self.functions.insert(name.ident.clone(), used_by(def));
            }
            StmtP::Load(load) => {
                for argument in &load.args {
                    let name = &argument.local;
                    self.set(&name.ident, self.line(name.span), false, false);
                }
            }
            StmtP::Break => {
                if let Some(ends) = self.in_loop.as_mut().and_then(|each| each.ends.last_mut()) {
                    ends.breaks = true;
                }
            }
            StmtP::Continue => {
                if let Some(each) = &mut self.in_loop
                    && let Some(ends) = each.ends.last_mut()
                {
                    let always = &each.pass.always;
                    match &mut ends.at_continue {
                        Some(set) => set.retain(|name| always.contains(name)),
                        None => ends.at_continue = Some(always.clone()),
                    }
                }
            }
            StmtP::Return(_) | StmtP::Pass => {}
        }
    }

    /// Either branch may have run: what one of them did to a variable may be so.
    fn branches(&mut self, then: &AstStmt, otherwise: Option<&AstStmt>) {
        let pass = |walk: &Self| (walk.in_loop.as_ref()).map(|each| each.pass.clone());
        // A loop changes the variables only once it is left.
        let variables = (self.in_loop.is_none()).then(|| self.variables.clone());
        let before = pass(self);
        self.statement(then);
        let after_then = variables.map_or_else(BTreeMap::new, |variables| {
            std::mem::replace(&mut self.variables, variables)
        });
        let by_then = pass(self);
        if let (Some(each), Some(before)) = (&mut self.in_loop, before) {
            each.pass = before;
        }
        if let Some(otherwise) = otherwise {
            self.statement(otherwise);
        }
        if let (Some(each), Some(then)) = (&mut self.in_loop, by_then) {
            each.pass.set.retain(|name| then.set.contains(name));
            (each.pass.always).retain(|name| then.always.contains(name));
        }
        for (name, then) in after_then {
            match self.variables.get_mut(&name) {
                None => {
                    self.variables.insert(name, then);
                }
                Some(variable) => {
                    let used = variable.used || then.used;
                    if variable.overwritten.is_none() && then.overwritten.is_some() {
                        *variable = then;
                    }
                    variable.used = used;
                }
            }
        }
    }

    fn target(&mut self, target: &AstAssignTargetP<AstNoPayload>, none: bool, looped: bool) {
        target.node.visit_expr(|expression| self.reads(expression));
        let mut names = Vec::new();
        target
            .node
            .visit_lvalue(|name| names.push((name.ident.clone(), self.line(name.span))));
        for (name, line) in names {
            self.set(&name, line, none, looped);
        }
    }

    fn set(&mut self, name: &str, line: usize, none: bool, looped: bool) {
        self.functions.remove(name);
        if let Some(each) = &mut self.in_loop {
            let first = each.sets.entry(name.to_owned()).or_insert((line, looped));
            first.1 |= looped;
            each.pass.set.insert(name.to_owned());
            each.pass.always.insert(name.to_owned());
            return;
        }
        let variable = Variable {
            set_line: line,
            awaits_value: none,
            used: false,
            overwritten: None,
        };
        self.variables.insert(name.to_owned(), variable);
    }

    fn reads(&mut self, expression: &AstExpr) {
        let mut names = Vec::new();
        free_names(expression, &BTreeSet::new(), &mut |name, span| {
            names.push((name.to_owned(), span));
        });
        for (name, span) in names {
            self.read(&name, self.line(span));
        }
    }

    /// `name` stands in the program at `line`; a function uses its own variables there.
    fn read(&mut self, name: &str, line: usize) {
        let mut reached = BTreeSet::from([name.to_owned()]);
        let mut left = vec![name.to_owned()];
        while let Some(name) = left.pop() {
            for used in self.functions.get(&name).into_iter().flatten() {
                if reached.insert(used.clone()) {
                    left.push(used.clone());
                }
            }
        }
        for used in &reached {
            self.value_read(used, line, used != name);
        }
    }

    fn value_read(&mut self, name: &str, line: usize, by_function: bool) {
        if let Some(each) = &mut self.in_loop {
            if by_function {
                each.used_by_function.entry(name.to_owned()).or_insert(line);
            } else if !each.pass.set.contains(name) {
                each.carried.insert(name.to_owned());
            }
            if each.pass.set.contains(name) {
                return;
            }
        }
        let Some(variable) = self.variables.get_mut(name) else {
            return;
        };
        variable.used = true;
        let set_line = variable.set_line;
        if let Some((loop_line, overwritten_line)) = variable.overwritten {
            self.tell(LoopOverwrite {
                variable: name.to_owned(),
                set_line,
                loop_line,
                overwritten_line,
                used_line: line,
            });
        }
    }

    /// Each variable is told once, at its first use.
    fn tell(&mut self, overwrite: LoopOverwrite) {
        if !(self.found.iter()).any(|found| found.variable == overwrite.variable) {
            self.found.push(overwrite);
        }
    }

    fn leave_loop(&mut self) {
        let Some(each) = self.in_loop.take() else {
            return;
        };
        for (name, (line, looped)) in each.sets {
            let Some(variable) = self.variables.get_mut(&name) else {
                continue;
            };
            // One set only in some passes and not used before is what a search finds.
            let always = looped || each.pass.always.contains(&name);
            let meant =
                each.carried.contains(&name) || variable.awaits_value || !(variable.used || always);
            if meant {
                *variable = Variable {
                    set_line: line,
                    awaits_value: false,
                    used: false,
                    overwritten: None,
                };
                continue;
            }
            variable.overwritten = Some((each.line, line));
            let set_line = variable.set_line;
            if let Some(&used_line) = each.used_by_function.get(&name) {
                self.tell(LoopOverwrite {
                    variable: name,
                    set_line,
                    loop_line: each.line,
                    overwritten_line: line,
                    used_line,
                });
            }
        }
    }
}

/// The variables of the program `def` uses: those it neither takes nor sets itself.
fn used_by(def: &DefP<AstNoPayload>) -> BTreeSet<String> {
    let mut used = BTreeSet::new();
    names_of_function(def, &BTreeSet::new(), &mut |name, _| {
        used.insert(name.to_owned());
    });
    used
}

fn names_of_function(
    def: &DefP<AstNoPayload>,
    outer: &BTreeSet<String>,
    told: &mut dyn FnMut(&str, Span),
) {
    let mut own = outer.clone();
    own.extend(
        (def.params.iter()).filter_map(|parameter| Some(parameter.split().0?.ident.clone())),
    );
    names_set(&def.body, &mut own);
    names_in(&def.body, &own, told);
}

/// The names `statement` sets in its own scope.
fn names_set(statement: &AstStmt, names: &mut BTreeSet<String>) {
    let target = match &statement.node {
        StmtP::Assign(assign) => Some(&assign.lhs),
        StmtP::AssignModify(target, ..) => Some(target),
        StmtP::For(each) => Some(&each.var),
        StmtP::Def(def) => {
            names.insert(def.name.ident.clone());
            return;
        }
        _ => None,
    };
    if let Some(target) = target {
        target.node.visit_lvalue(|name| {
            names.insert(name.ident.clone());
        });
    }
    statement.node.visit_stmt(|inner| names_set(inner, names));
}

fn names_in(statement: &AstStmt, own: &BTreeSet<String>, told: &mut dyn FnMut(&str, Span)) {
    use starlark_syntax::syntax::uniplate::Visit;
    if let StmtP::Def(def) = &statement.node {
        names_of_function(def, own, told);
        return;
    }
    statement.node.visit_children(|child| match child {
        Visit::Stmt(inner) => names_in(inner, own, told),
        Visit::Expr(expression) => free_names(expression, own, told),
    });
}

/// The names `expression` uses, but for those in `own` and those a comprehension or a
/// lambda in it makes for itself.
fn free_names(expression: &AstExpr, own: &BTreeSet<String>, told: &mut dyn FnMut(&str, Span)) {
    let mut comprehension =
        |first: &ForClauseP<AstNoPayload>, clauses: &[ClauseP<AstNoPayload>], made: &[&AstExpr]| {
            free_names(&first.over, own, told);
            let mut inner = own.clone();
            let mut looped = |target: &AstAssignTargetP<AstNoPayload>| {
                target.node.visit_lvalue(|name| {
                    inner.insert(name.ident.clone());
                });
            };
            looped(&first.var);
            for clause in clauses {
                if let ClauseP::For(each) = clause {
                    looped(&each.var);
                }
            }
            for clause in clauses {
                match clause {
                    ClauseP::For(each) => free_names(&each.over, &inner, told),
                    ClauseP::If(condition) => free_names(condition, &inner, told),
                }
            }
            for expression in made {
                free_names(expression, &inner, told);
            }
        };
    match &expression.node {
        ExprP::Identifier(name) => {
            if !own.contains(&name.ident) {
                told(&name.ident, name.span);
            }
        }
        ExprP::ListComprehension(made, first, clauses) => comprehension(first, clauses, &[made]),
        ExprP::DictComprehension(made, first, clauses) => {
            comprehension(first, clauses, &[&made.0, &made.1]);
        }
        ExprP::Lambda(lambda) => {
            let mut inner = own.clone();
            for parameter in &lambda.params {
                let (name, _, default) = parameter.split();
                if let Some(default) = default {
                    free_names(default, own, told);
                }
                inner.extend(name.map(|name| name.ident.clone()));
            }
            free_names(&lambda.body, &inner, told);
        }
        other => other.visit_expr(|child| free_names(child, own, told)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each variable told, with its lines: set, loop, overwritten, used.
    fn told(source: &str) -> Vec<(String, [usize; 4])> {
        let ast = crate::source_edit::parsed("p.star", source).expect("the program parses");
        loop_overwrites(&ast)
            .into_iter()
            .map(|found| {
                let lines = [
                    found.set_line,
                    found.loop_line,
                    found.overwritten_line,
                    found.used_line,
                ];
                (found.variable, lines)
            })
            .collect()
    }

    fn one(name: &str, lines: [usize; 4]) -> Vec<(String, [usize; 4])> {
        vec![(name.to_owned(), lines)]
    }

    #[test]
    fn a_variable_set_before_a_loop_and_used_after_it_is_told() {
        // As the box had it: the axis of the rail, used at once, then a pair in a loop.
        let rail = "LY = 60\nLF0 = LY - 17\nfor r in [1, 2]:\n    LX, LY = r, 81\n    print(LX, LY)\nprint(LY)\n";
        assert_eq!(told(rail), one("LY", [1, 3, 4, 6]));
        // Not used before the loop.
        assert_eq!(
            told("y = 5\nfor r in [1]:\n    y = r\nprint(y)\n"),
            one("y", [1, 2, 3, 4])
        );
        // What the loop runs over, also with an early end.
        assert_eq!(
            told("i = 5\nfor i in [1]:\n    if i:\n        break\nprint(i)\n"),
            one("i", [1, 2, 2, 5])
        );
        // In some passes only, of a value that was in use.
        assert_eq!(
            told("h = 5\nprint(h)\nfor r in [1]:\n    if r:\n        h = r\nprint(h)\n"),
            one("h", [1, 3, 5, 6])
        );
        // By a loop in a loop, under an `if`, and used in a later loop.
        assert_eq!(
            told(
                "y = 5\nif y:\n    for a in [1]:\n        for b in [2]:\n            y = b\nfor c in [1]:\n    print(y)\n"
            ),
            one("y", [1, 3, 5, 7])
        );
        // Set in every pass, though some end early after it or a loop in the loop does.
        assert_eq!(
            told(
                "y = 5\nfor r in [1, 2]:\n    y = r\n    if r == 2:\n        continue\n    print(r)\nprint(y)\n"
            ),
            one("y", [1, 2, 3, 7])
        );
        assert_eq!(
            told(
                "y = 5\nfor a in [1]:\n    y = a\n    for b in [2]:\n        if b:\n            break\nprint(y)\n"
            ),
            one("y", [1, 2, 3, 7])
        );
        // Told once, whatever uses it.
        assert_eq!(
            told("y = 5\nfor r in [1]:\n    y = r\nprint(y)\nprint(y)\n"),
            one("y", [1, 2, 3, 4])
        );
    }

    #[test]
    fn a_use_by_a_function_is_a_use_where_it_is_called() {
        let functions = "y = 5\ndef low():\n    return y\ndef high(x):\n    return low() + x\n";
        assert_eq!(
            told(&format!(
                "{functions}for r in [1]:\n    y = r\nprint(high(1))\n"
            )),
            one("y", [1, 6, 7, 8])
        );
        // In the loop: from its second pass on the function gets the loop's value.
        assert_eq!(
            told(&format!(
                "{functions}for r in [1]:\n    print(high(1))\n    y = r\n"
            )),
            one("y", [1, 6, 8, 7])
        );
        // A variable of the function's own is another one.
        let own =
            "y = 5\ndef f(z):\n    y = z\n    return y\nfor r in [1]:\n    y = r\nprint(f(1))\n";
        assert_eq!(told(own), []);
        let taken = "y = 5\ndef f(y):\n    return [y for r in [1]]\nfor r in [1]:\n    y = r\nprint(f(1))\n";
        assert_eq!(told(taken), []);
    }

    #[test]
    fn a_loop_that_is_meant_to_set_a_variable_is_not_told() {
        for meant in [
            // A sum, a running position and the one before.
            "x = 0\nfor r in [1]:\n    x += r\nprint(x)\n",
            "x = 0\nprint(x)\nfor r in [1]:\n    x = x + r\nprint(x)\n",
            "p = 0\nprint(p)\nfor r in [1]:\n    print(p, r)\n    p = r\nprint(p)\n",
            // A search, and one told to await its value.
            "f = 0\nfor r in [1]:\n    if r:\n        f = r\nprint(f)\n",
            "f = 0\nfor r in [1]:\n    f = r\n    if r:\n        break\nprint(f)\n",
            "f = 0\nfor r in [1]:\n    if r:\n        continue\n    f = r\nprint(f)\n",
            "f = 0\nfor a in [1]:\n    for b in [2]:\n        if b:\n            continue\n        f = b\nprint(f)\n",
            "f = 0\nfor a in [1]:\n    for b in [2]:\n        f = b\n        if b:\n            break\nprint(f)\n",
            "f = None\nfor r in [1]:\n    f = r\nprint(f)\n",
            "f = None\nfor f in [1]:\n    pass\nprint(f)\n",
            // Set again before it is used, or not used again.
            "y = 5\nfor r in [1]:\n    y = r\ny = 6\nprint(y)\n",
            "y = 5\nprint(y)\nfor r in [1]:\n    y = r\n    print(y)\n",
            // Never set outside a loop.
            "for i in [1]:\n    y = i\nfor i in [2]:\n    y = i\nprint(i, y)\n",
            // A comprehension and a lambda keep their variables to themselves.
            "y = 5\na = [y for y in [1]]\nprint(y)\n",
            "y = 5\nfor r in [1]:\n    y = r\nprint([y for y in [1]], (lambda y: y)(2))\n",
            // An element of a list is no variable.
            "y = [5]\nfor r in [1]:\n    y[0] = r\nprint(y)\n",
            // A keyword is no use.
            "at = 5\nfor r in [1]:\n    at = r\nprint(dict(at = 1))\n",
        ] {
            assert_eq!(told(meant), [], "{meant}");
        }
    }

    #[test]
    fn a_branch_that_sets_the_variable_again_leaves_the_other_told() {
        assert_eq!(
            told("y = 5\nfor r in [1]:\n    y = r\nif y > 2:\n    y = 6\nprint(y)\n"),
            one("y", [1, 2, 3, 4])
        );
        assert_eq!(
            told("y = 5\nc = 1\nfor r in [1]:\n    y = r\nif c:\n    y = 6\nprint(y)\n"),
            one("y", [1, 3, 4, 7])
        );
        assert_eq!(
            told(
                "y = 5\nc = 1\nfor r in [1]:\n    y = r\nif c:\n    y = 6\nelse:\n    y = 7\nprint(y)\n"
            ),
            []
        );
        // One branch of the loop uses what the other sets: it is carried on.
        assert_eq!(
            told(
                "y = 5\nfor r in [1]:\n    if r:\n        y = r\n    else:\n        print(y)\nprint(y)\n"
            ),
            []
        );
    }
}
