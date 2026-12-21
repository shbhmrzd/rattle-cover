//! Small, local observations for review-tier gaps. These cannot discharge
//! a postcondition. Never use them as evidence in a snapshot comparison.
use crate::{
    lexer::Tokens,
    next,
    shapes::{binder, parts, primitive},
    triage::Reason,
    AbstractKind, Function, Words,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Candidate,
    Explained,
    Open,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Signal {
    GuardedUpdate,
    ReturnedInput,
    DerivedCopy,
    CustomCloneReset,
    AssociatedConstant,
    IoOnly,
    DynamicState,
    InsufficientEvidence,
    FinalLiteral,
    FinalLength,
    FinalSome,
    ErrorRestore,
    FieldAssignment,
    CollectionEdit,
    MutableLoan,
    SharedProjection,
    NoLocalWrite,
}

impl Signal {
    fn status(self) -> Status {
        match self {
            Self::GuardedUpdate
            | Self::ReturnedInput
            | Self::DerivedCopy
            | Self::FinalLiteral
            | Self::FinalSome
            | Self::FinalLength
            | Self::ErrorRestore => Status::Candidate,
            Self::CustomCloneReset | Self::AssociatedConstant => Status::Explained,
            _ => Status::Open,
        }
    }

    pub fn explanation(self) -> &'static str {
        match self {
            Self::GuardedUpdate => "A single guarded assignment can keep the old value or take the argument.",
            Self::ReturnedInput => "The returned record puts a by-value argument directly in this field.",
            Self::DerivedCopy => "The record derives Clone and the returned field is a primitive.",
            Self::CustomCloneReset => "A nested clone sets this field to zero. Its clone relation only compares a different field.",
            Self::AssociatedConstant => "The clause fixes a scalar member of a trait with no receiver methods. It can describe the implementation independently of the instance.",
            Self::IoOnly => "The contract describes the IO log. What should callers know about the returned value?",
            Self::DynamicState => "Which changes may the trait object expose after this call?",
            Self::FinalLiteral => "A final assignment sets a literal. Check whether callers need that value on return.",
            Self::FinalSome => "A final assignment sets Some. Check whether callers rely on the presence of a value.",
            Self::FinalLength => "A final assignment records a collection length. Check its model and any conversion.",
            Self::ErrorRestore => "The error exit restores a saved vector. Check whether callers need rollback on Err.",
            Self::FieldAssignment => "An assignment targets this field. Check paths and subsequent writes.",
            Self::CollectionEdit => "A method name suggests an edit. Check the receiver and method contract.",
            Self::MutableLoan => "This path or an ancestor is borrowed mutably. Inspect the callee before inferring a change.",
            Self::SharedProjection => "This projection crosses a shared input. Check reference identity and interior state separately.",
            Self::NoLocalWrite => "No direct write detected. Aliases, helper calls and macros can still change state.",
            Self::InsufficientEvidence => "Check what callers need before adding a guarantee.",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Assessment {
    pub status: Status,
    pub signal: Signal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_line: Option<usize>,
}

impl Assessment {
    pub(crate) fn new(signal: Signal, source_line: Option<usize>) -> Self {
        Self {
            status: signal.status(),
            signal,
            source_line,
        }
    }

    pub(crate) fn open(f: &Function, field: &str, reason: Reason) -> Self {
        let signal = if f.abstract_outputs.get(field) == Some(&AbstractKind::DynTrait) {
            Signal::DynamicState
        } else if field == "result"
            && reason == Reason::OtherOutput
            && f.abstract_outputs.get("io.new") == Some(&AbstractKind::IoLog)
            && f.branches
                .iter()
                .all(|b| b.fields.keys().all(|k| k == "io.new" || k == "result"))
        {
            Signal::IoOnly
        } else {
            Signal::InsufficientEvidence
        };
        Self::new(signal, None)
    }
}

// Store token positions only for simple same-file declarations. Ambiguous
// names, imported traits and complex clone implementations stay unresolved.
type Sites<'a> = BTreeMap<&'a str, Option<usize>>;

fn insert<'a>(sites: &mut Sites<'a>, name: &'a str, at: usize) {
    sites
        .entry(name)
        .and_modify(|v| *v = None)
        .or_insert(Some(at));
}

pub(crate) struct Local<'a> {
    tokens: &'a Tokens<'a>,
    decls: Sites<'a>,
    clones: Sites<'a>,
    shadowed: BTreeSet<&'a str>,
    wildcard: bool,
}

type Observation = (Assessment, Option<String>);

impl<'a> Local<'a> {
    pub(crate) fn new(tokens: &'a Tokens<'a>) -> Self {
        let mut local = Self {
            tokens,
            decls: Sites::new(),
            clones: Sites::new(),
            shadowed: BTreeSet::new(),
            wildcard: false,
        };
        let w = &tokens.words;
        let mut i = 0;
        while i < w.len() {
            match &w[i..] {
                ["trait" | "struct" | "type" | "enum", name, ..] => {
                    insert(&mut local.decls, name, i)
                }
                ["impl", "Clone", "for", ty, "{", ..] => insert(&mut local.clones, ty, i + 4),
                ["impl", ty, "{", ..] => {
                    if w[i + 3..next(w, i + 2) - 1]
                        .windows(2)
                        .any(|p| p == ["fn", "clone"])
                    {
                        local.shadowed.insert(ty);
                    }
                }
                ["use", rest @ ..] if rest.first() != Some(&"<") => {
                    for &name in rest.iter().take_while(|&&t| t != ";") {
                        local.wildcard |= name == "*";
                        local.shadowed.insert(name);
                    }
                }
                _ => {}
            }
            i = next(w, i);
        }
        local
    }

    fn site(&self, name: &str) -> Option<usize> {
        if self.wildcard || self.shadowed.contains(name) {
            return None;
        }
        self.decls.get(name).copied().flatten()
    }

    // Inspect only unconditional, ordinary postconditions. A candidate for
    // a containing record must account for exactly one leaf.
    pub(crate) fn inspect(
        &self,
        f: &mut Function,
        params: Words,
        ret: Words,
        clauses: &[(usize, Words)],
        start: usize,
        bounds: Words,
    ) {
        let [branch] = &f.branches[..] else { return };
        if !f.specs.is_empty() || branch.condition != "all returns" {
            return;
        }
        let w = &self.tokens.words;
        if w[start] != "{" {
            return;
        }
        let body = &w[start + 1..next(w, start) - 1];
        let mut found = BTreeMap::new();
        for gap in f.triage() {
            use Reason::*;
            let item = match gap.reason {
                DirectWrite => self.guarded(params, body, gap.field, gap.write_line, bounds),
                TraitMember => self.constant(ret, clauses),
                PartialOutput if gap.field.starts_with("result.") => {
                    let path = &gap.field["result.".len()..];
                    self.clone_field(params, ret, body, path).or_else(|| {
                        let head = path.split('.').next()?;
                        let prefix = format!("result.{head}.");
                        if path.contains('.')
                            && branch
                                .fields
                                .keys()
                                .filter(|k| k.starts_with(&prefix))
                                .count()
                                != 1
                        {
                            return None;
                        }
                        returned_input(params, ret, body, head, self.tokens.lines[start + 1])
                    })
                }
                _ => None,
            };
            if let Some(item) = item {
                found.insert(gap.field.to_owned(), item);
            }
        }
        f.hints.assessments = found;
    }

    fn guarded(
        &self,
        params: Words,
        body: Words,
        field: &str,
        line: Option<usize>,
        bounds: Words,
    ) -> Option<Observation> {
        let ["if", guard @ .., "{", obj, ".", member, "=", value, ";", "}"] = body else {
            return None;
        };
        if field != format!("{obj}.new.{member}") || !by_value(params, value) {
            return None;
        }
        let simple = match guard {
            [flag] => parts(params).any(|p| p == [*flag, ":", "bool"]),
            [x, ".", a, "<" | ">", "=", v] => x == obj && a == member && v == value,
            [x, ".", a, ".", get, "(", ")", "<" | ">", "=", v, ".", other, "(", ")"] => {
                x == obj
                    && a == member
                    && v == value
                    && get == other
                    && self.shared_method(params, bounds, value, get).is_some()
            }
            _ => false,
        };
        if !simple {
            return None;
        }
        let old = format!("{obj}.old.{member}");
        Some((
            Assessment::new(Signal::GuardedUpdate, line),
            Some(format!(
                "ensures {{ ({field} ≡ {old}) ⊎ ({field} ≡ {value}) }}"
            )),
        ))
    }

    // Do not use an unrelated method with the same name as evidence.
    fn shared_method(&self, params: Words, bounds: Words, value: &str, method: &str) -> Option<()> {
        let ty = parts(params).find_map(|p| match p {
            [arg, ":", ty] if *arg == value => Some(*ty),
            _ => None,
        })?;
        let bound = parts(bounds).find_map(|p| match p {
            [t, ":", name] if *t == ty => Some(*name),
            _ => None,
        })?;
        let i = self.site(bound)?;
        let w = &self.tokens.words;
        if !w[i..].starts_with(&["trait", bound, "{"]) {
            return None;
        }
        let members = &w[i + 3..next(w, i + 2) - 1];
        members
            .windows(6)
            .any(|p| p == ["fn", method, "(", "&", "self", ")"])
            .then_some(())
    }

    fn constant(&self, ret: Words, clauses: &[(usize, Words)]) -> Option<Observation> {
        let ["impl", ty, ..] = ret else {
            return None;
        };
        let (_, end) = binder(ret, 2)?;
        if !matches!(&ret[end..], [] | ["+", "Drop"]) {
            return None;
        }
        let [(_, [bound, ".", member, "≡", n])] = clauses else {
            return None;
        };
        if bound.strip_prefix("result-") != Some(*ty) || !n.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let i = self.site(ty)?;
        let w = &self.tokens.words;
        if !w[i..].starts_with(&["trait", ty, "{"]) {
            return None;
        }
        let body = &w[i + 3..next(w, i + 2) - 1];
        if body
            .iter()
            .enumerate()
            .any(|(i, t)| *t == "self" || (*t == "Self" && !body[i + 1..].starts_with(&[":", ":"])))
        {
            return None;
        }
        let mut offset = 0;
        while !body[offset..].starts_with(&["ghost", *member, ":", "{", "ℕ", "}", ";"]) {
            body.get(offset)?;
            offset = next(body, offset);
        }
        Some((
            Assessment::new(
                Signal::AssociatedConstant,
                Some(self.tokens.lines[i + 3 + offset]),
            ),
            None,
        ))
    }

    fn clone_field(
        &self,
        params: Words,
        ret: Words,
        body: Words,
        path: &str,
    ) -> Option<Observation> {
        let ([ty], [arg, ".", "clone", "(", ")"]) = (ret, body) else {
            return None;
        };
        if !parts(params).any(|p| p == [*arg, ":", "&", *ty])
            || self.decls.contains_key("Clone")
            || self.shadowed.contains("Clone")
            || self.clones.contains_key(ty)
        {
            return None;
        }
        let i = self.site(ty)?;
        let w = &self.tokens.words;
        if !w[i..].starts_with(&["struct", ty, "{"]) {
            return None;
        }
        let before = w[..i].strip_suffix(&["pub"]).unwrap_or(&w[..i]);
        let attrs = before.strip_suffix(&[")", "]"])?;
        let open = attrs.iter().rposition(|&t| t == "(")?;
        if !attrs[..open].ends_with(&["#", "[", "derive"])
            || !parts(&attrs[open + 1..]).any(|p| p == ["Clone"])
        {
            return None;
        }
        let head = path.split('.').next()?;
        let fields = &w[i + 3..next(w, i + 2) - 1];
        let field_ty = parts(fields).find_map(|p| match p.strip_prefix(&["pub"]).unwrap_or(p) {
            [name, ":", t] if *name == head => Some(*t),
            _ => None,
        })?;
        if let Some((_, nested)) = path.split_once('.') {
            let line = self.reset(field_ty, nested)?;
            return Some((Assessment::new(Signal::CustomCloneReset, Some(line)), None));
        }
        if !primitive(field_ty)
            || self.decls.contains_key(field_ty)
            || self.shadowed.contains(field_ty)
        {
            return None;
        }
        Some((
            Assessment::new(Signal::DerivedCopy, Some(self.tokens.lines[i])),
            Some(format!("ensures {{ result.{path} ≡ {arg}.now.{path} }}")),
        ))
    }

    fn reset(&self, ty: &str, field: &str) -> Option<usize> {
        let i = self.site(ty)?;
        let w = &self.tokens.words;
        if !w[i..].starts_with(&["struct", ty, "{"]) {
            return None;
        }
        let at = (*self.clones.get(ty)?)?;
        let inner = &w[at + 1..next(w, at) - 1];
        let relation = inner.strip_prefix(&["ghost", "is_clone", "=", "{", "λ"])?;
        let [original, copy, ".", left, ".", key, "≡", right, ".", other, "}", ";", rest @ ..] =
            relation
        else {
            return None;
        };
        let constructor = rest.strip_prefix(&["fn", "clone", "(", "&", "self", ")", "->"])?;
        let [ret, "{", ctor, "{", fields @ .., "}", "}"] = constructor else {
            return None;
        };
        if original == copy
            || copy != left
            || original != right
            || key != other
            || *key == field
            || ![*ret, *ctor]
                .iter()
                .all(|name| *name == ty || *name == "Self")
        {
            return None;
        }
        let start = at + 1 + inner.len() - 2 - fields.len();
        let mut pos = start;
        for entry in parts(fields) {
            if entry == [field, ":", "0"] {
                return Some(self.tokens.lines[pos]);
            }
            pos += entry.len() + 1;
        }
        None
    }
}

fn by_value(params: Words, name: &str) -> bool {
    name.starts_with(char::is_alphabetic)
        && name.chars().all(|c| c.is_alphanumeric() || c == '_')
        && name != "result"
        && parts(params)
            .any(|p| matches!(p, [arg, ":", first, ..] if *arg == name && *first != "&"))
}

fn returned_input(
    params: Words,
    ret: Words,
    body: Words,
    field: &str,
    line: usize,
) -> Option<Observation> {
    let [ctor, "{", fields @ .., "}"] = body else {
        return None;
    };
    if ret.first() != Some(ctor) {
        return None;
    }
    let mut input = None;
    for entry in parts(fields) {
        let (name, arg) = match entry {
            [name, ":", arg] => (name, arg),
            [name] => (name, name),
            _ => return None,
        };
        if !by_value(params, arg) {
            return None;
        }
        if *name == field {
            input = Some(arg);
        }
    }
    let input = input?;
    Some((
        Assessment::new(Signal::ReturnedInput, Some(line)),
        Some(format!("ensures {{ result.{field} ≡ {input} }}")),
    ))
}
