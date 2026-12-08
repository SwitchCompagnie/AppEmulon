use super::libxml::{self as x, rd};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    namespaces: HashMap<GuestPtr, HashMap<String, String>>,
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    LParen,
    RParen,
    LBrack,
    RBrack,
    Dot,
    DotDot,
    At,
    Comma,
    ColonColon,
    Slash,
    DSlash,
    Pipe,
    Plus,
    Minus,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Star,
    Mul,
    Lit(String),
    Num(f64),
    Name(String),
    Var(String),
    Op(String),
}

fn is_name_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || !c.is_ascii()
}

fn is_name_char(c: char) -> bool {
    is_name_start(c) || c.is_ascii_digit() || c == '.' || c == '-'
}

fn lex(src: &str) -> Result<Vec<Tok>, String> {
    let s: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut out: Vec<Tok> = Vec::new();
    while i < s.len() {
        let c = s[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        let operator_context = match out.last() {
            None => false,
            Some(t) => !matches!(
                t,
                Tok::At | Tok::ColonColon | Tok::LParen | Tok::LBrack | Tok::Comma | Tok::Slash | Tok::DSlash | Tok::Pipe | Tok::Plus | Tok::Minus | Tok::Eq | Tok::Ne | Tok::Lt | Tok::Le | Tok::Gt | Tok::Ge | Tok::Mul | Tok::Op(_)
            ),
        };
        let two: String = s[i..(i + 2).min(s.len())].iter().collect();
        let tok = match c {
            '(' => Tok::LParen,
            ')' => Tok::RParen,
            '[' => Tok::LBrack,
            ']' => Tok::RBrack,
            '@' => Tok::At,
            ',' => Tok::Comma,
            '|' => Tok::Pipe,
            '+' => Tok::Plus,
            '-' => Tok::Minus,
            '=' => Tok::Eq,
            '*' => {
                if operator_context {
                    Tok::Mul
                } else {
                    Tok::Star
                }
            }
            '/' if two == "//" => {
                i += 1;
                Tok::DSlash
            }
            '/' => Tok::Slash,
            ':' if two == "::" => {
                i += 1;
                Tok::ColonColon
            }
            '!' if two == "!=" => {
                i += 1;
                Tok::Ne
            }
            '<' if two == "<=" => {
                i += 1;
                Tok::Le
            }
            '<' => Tok::Lt,
            '>' if two == ">=" => {
                i += 1;
                Tok::Ge
            }
            '>' => Tok::Gt,
            '.' if two == ".." => {
                i += 1;
                Tok::DotDot
            }
            '.' if !s.get(i + 1).is_some_and(|d| d.is_ascii_digit()) => Tok::Dot,
            '"' | '\'' => {
                let q = c;
                let start = i + 1;
                let Some(end) = s[start..].iter().position(|ch| *ch == q) else {
                    return Err("Unfinished literal".into());
                };
                i = start + end;
                Tok::Lit(s[start..start + end].iter().collect())
            }
            '$' => {
                let start = i + 1;
                let mut j = start;
                while j < s.len() && (is_name_char(s[j]) || s[j] == ':') {
                    j += 1;
                }
                i = j - 1;
                Tok::Var(s[start..j].iter().collect())
            }
            d if d.is_ascii_digit() || d == '.' => {
                let start = i;
                let mut j = i;
                while j < s.len() && (s[j].is_ascii_digit() || s[j] == '.') {
                    j += 1;
                }
                let text: String = s[start..j].iter().collect();
                i = j - 1;
                Tok::Num(text.parse().map_err(|_| format!("Invalid number {text}"))?)
            }
            n if is_name_start(n) => {
                let start = i;
                let mut j = i;
                while j < s.len() && is_name_char(s[j]) {
                    j += 1;
                }
                if j + 1 < s.len() && s[j] == ':' && s[j + 1] != ':' {
                    if s[j + 1] == '*' {
                        j += 2;
                    } else if is_name_start(s[j + 1]) {
                        j += 1;
                        while j < s.len() && is_name_char(s[j]) {
                            j += 1;
                        }
                    }
                }
                let name: String = s[start..j].iter().collect();
                i = j - 1;
                if operator_context && matches!(name.as_str(), "and" | "or" | "mod" | "div") {
                    Tok::Op(name)
                } else {
                    Tok::Name(name)
                }
            }
            other => return Err(format!("Invalid expression character '{other}'")),
        };
        out.push(tok);
        i += 1;
    }
    Ok(out)
}

#[derive(Clone, Copy, PartialEq)]
enum Axis {
    Child,
    Descendant,
    DescendantOrSelf,
    Parent,
    Ancestor,
    AncestorOrSelf,
    FollowingSibling,
    PrecedingSibling,
    Following,
    Preceding,
    Attribute,
    SelfAxis,
}

enum Test {
    Name(Option<String>, String),
    Any,
    PrefixAny(String),
    Node,
    Text,
    Comment,
    Pi(Option<String>),
}

struct Step {
    axis: Axis,
    test: Test,
    preds: Vec<Ex>,
}

enum Start {
    Root,
    Context,
    Filter(Box<Ex>),
}

enum Ex {
    Or(Box<Ex>, Box<Ex>),
    And(Box<Ex>, Box<Ex>),
    Cmp(Tok, Box<Ex>, Box<Ex>),
    Arith(Tok, Box<Ex>, Box<Ex>),
    Neg(Box<Ex>),
    Union(Box<Ex>, Box<Ex>),
    Path(Start, Vec<Step>),
    Filter(Box<Ex>, Vec<Ex>),
    Lit(String),
    Num(f64),
    Call(String, Vec<Ex>),
    Var(String),
}

struct Parser {
    t: Vec<Tok>,
    i: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }
    fn peek2(&self) -> Option<&Tok> {
        self.t.get(self.i + 1)
    }
    fn next(&mut self) -> Option<Tok> {
        let t = self.t.get(self.i).cloned();
        self.i += 1;
        t
    }
    fn eat(&mut self, t: &Tok) -> bool {
        if self.peek() == Some(t) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, t: &Tok) -> Result<(), String> {
        if self.eat(t) {
            Ok(())
        } else {
            Err("Invalid expression".into())
        }
    }
    fn is_op(&self, name: &str) -> bool {
        matches!(self.peek(), Some(Tok::Op(n)) if n == name)
    }

    fn expr(&mut self) -> Result<Ex, String> {
        let mut l = self.and()?;
        while self.is_op("or") {
            self.i += 1;
            l = Ex::Or(Box::new(l), Box::new(self.and()?));
        }
        Ok(l)
    }
    fn and(&mut self) -> Result<Ex, String> {
        let mut l = self.equality()?;
        while self.is_op("and") {
            self.i += 1;
            l = Ex::And(Box::new(l), Box::new(self.equality()?));
        }
        Ok(l)
    }
    fn equality(&mut self) -> Result<Ex, String> {
        let mut l = self.relational()?;
        while let Some(op @ (Tok::Eq | Tok::Ne)) = self.peek().cloned() {
            self.i += 1;
            l = Ex::Cmp(op, Box::new(l), Box::new(self.relational()?));
        }
        Ok(l)
    }
    fn relational(&mut self) -> Result<Ex, String> {
        let mut l = self.additive()?;
        while let Some(op @ (Tok::Lt | Tok::Le | Tok::Gt | Tok::Ge)) = self.peek().cloned() {
            self.i += 1;
            l = Ex::Cmp(op, Box::new(l), Box::new(self.additive()?));
        }
        Ok(l)
    }
    fn additive(&mut self) -> Result<Ex, String> {
        let mut l = self.multiplicative()?;
        while let Some(op @ (Tok::Plus | Tok::Minus)) = self.peek().cloned() {
            self.i += 1;
            l = Ex::Arith(op, Box::new(l), Box::new(self.multiplicative()?));
        }
        Ok(l)
    }
    fn multiplicative(&mut self) -> Result<Ex, String> {
        let mut l = self.unary()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Mul) => Tok::Mul,
                Some(Tok::Op(n)) if n == "div" || n == "mod" => Tok::Op(n.clone()),
                _ => break,
            };
            self.i += 1;
            l = Ex::Arith(op, Box::new(l), Box::new(self.unary()?));
        }
        Ok(l)
    }
    fn unary(&mut self) -> Result<Ex, String> {
        if self.eat(&Tok::Minus) {
            return Ok(Ex::Neg(Box::new(self.unary()?)));
        }
        self.union()
    }
    fn union(&mut self) -> Result<Ex, String> {
        let mut l = self.path()?;
        while self.eat(&Tok::Pipe) {
            l = Ex::Union(Box::new(l), Box::new(self.path()?));
        }
        Ok(l)
    }
    fn starts_step(&self) -> bool {
        match self.peek() {
            Some(Tok::Dot | Tok::DotDot | Tok::At | Tok::Star) => true,
            Some(Tok::Name(n)) => match self.peek2() {
                Some(Tok::LParen) => matches!(n.as_str(), "node" | "text" | "comment" | "processing-instruction"),
                _ => true,
            },
            _ => false,
        }
    }
    fn path(&mut self) -> Result<Ex, String> {
        if self.eat(&Tok::Slash) {
            let steps = if self.starts_step() { self.steps()? } else { Vec::new() };
            return Ok(Ex::Path(Start::Root, steps));
        }
        if self.eat(&Tok::DSlash) {
            let mut steps = vec![Step { axis: Axis::DescendantOrSelf, test: Test::Node, preds: Vec::new() }];
            steps.extend(self.steps()?);
            return Ok(Ex::Path(Start::Root, steps));
        }
        if self.starts_step() {
            return Ok(Ex::Path(Start::Context, self.steps()?));
        }
        let prim = self.primary()?;
        let mut preds = Vec::new();
        while self.eat(&Tok::LBrack) {
            preds.push(self.expr()?);
            self.expect(&Tok::RBrack)?;
        }
        let filter = if preds.is_empty() { prim } else { Ex::Filter(Box::new(prim), preds) };
        if self.peek() == Some(&Tok::Slash) || self.peek() == Some(&Tok::DSlash) {
            let mut steps = Vec::new();
            if self.eat(&Tok::DSlash) {
                steps.push(Step { axis: Axis::DescendantOrSelf, test: Test::Node, preds: Vec::new() });
            } else {
                self.i += 1;
            }
            steps.extend(self.steps()?);
            return Ok(Ex::Path(Start::Filter(Box::new(filter)), steps));
        }
        Ok(filter)
    }
    fn steps(&mut self) -> Result<Vec<Step>, String> {
        let mut v = vec![self.step()?];
        loop {
            if self.eat(&Tok::Slash) {
                v.push(self.step()?);
            } else if self.eat(&Tok::DSlash) {
                v.push(Step { axis: Axis::DescendantOrSelf, test: Test::Node, preds: Vec::new() });
                v.push(self.step()?);
            } else {
                break;
            }
        }
        Ok(v)
    }
    fn step(&mut self) -> Result<Step, String> {
        if self.eat(&Tok::Dot) {
            return Ok(Step { axis: Axis::SelfAxis, test: Test::Node, preds: Vec::new() });
        }
        if self.eat(&Tok::DotDot) {
            return Ok(Step { axis: Axis::Parent, test: Test::Node, preds: Vec::new() });
        }
        let mut axis = Axis::Child;
        if self.eat(&Tok::At) {
            axis = Axis::Attribute;
        } else if let (Some(Tok::Name(n)), Some(Tok::ColonColon)) = (self.peek().cloned(), self.peek2()) {
            axis = match n.as_str() {
                "child" => Axis::Child,
                "descendant" => Axis::Descendant,
                "descendant-or-self" => Axis::DescendantOrSelf,
                "parent" => Axis::Parent,
                "ancestor" => Axis::Ancestor,
                "ancestor-or-self" => Axis::AncestorOrSelf,
                "following-sibling" => Axis::FollowingSibling,
                "preceding-sibling" => Axis::PrecedingSibling,
                "following" => Axis::Following,
                "preceding" => Axis::Preceding,
                "attribute" => Axis::Attribute,
                "self" => Axis::SelfAxis,
                "namespace" => return Err("XPath namespace axis is not implemented yet".into()),
                _ => return Err(format!("Invalid axis {n}")),
            };
            self.i += 2;
        }
        let test = match self.next() {
            Some(Tok::Star) => Test::Any,
            Some(Tok::Name(n)) => {
                if self.peek() == Some(&Tok::LParen) && matches!(n.as_str(), "node" | "text" | "comment" | "processing-instruction") {
                    self.i += 1;
                    let t = match n.as_str() {
                        "node" => Test::Node,
                        "text" => Test::Text,
                        "comment" => Test::Comment,
                        _ => {
                            let lit = match self.peek().cloned() {
                                Some(Tok::Lit(l)) => {
                                    self.i += 1;
                                    Some(l)
                                }
                                _ => None,
                            };
                            Test::Pi(lit)
                        }
                    };
                    self.expect(&Tok::RParen)?;
                    t
                } else if let Some(p) = n.strip_suffix(":*") {
                    Test::PrefixAny(p.to_string())
                } else if let Some((p, l)) = n.split_once(':') {
                    Test::Name(Some(p.to_string()), l.to_string())
                } else {
                    Test::Name(None, n)
                }
            }
            _ => return Err("Invalid expression".into()),
        };
        let mut preds = Vec::new();
        while self.eat(&Tok::LBrack) {
            preds.push(self.expr()?);
            self.expect(&Tok::RBrack)?;
        }
        Ok(Step { axis, test, preds })
    }
    fn primary(&mut self) -> Result<Ex, String> {
        match self.next() {
            Some(Tok::LParen) => {
                let e = self.expr()?;
                self.expect(&Tok::RParen)?;
                Ok(e)
            }
            Some(Tok::Lit(s)) => Ok(Ex::Lit(s)),
            Some(Tok::Num(n)) => Ok(Ex::Num(n)),
            Some(Tok::Var(v)) => Ok(Ex::Var(v)),
            Some(Tok::Name(n)) if self.peek() == Some(&Tok::LParen) => {
                self.i += 1;
                let mut args = Vec::new();
                if !self.eat(&Tok::RParen) {
                    loop {
                        args.push(self.expr()?);
                        if self.eat(&Tok::RParen) {
                            break;
                        }
                        self.expect(&Tok::Comma)?;
                    }
                }
                Ok(Ex::Call(n, args))
            }
            _ => Err("Invalid expression".into()),
        }
    }
}

#[derive(Clone)]
enum V {
    N(Vec<u32>),
    B(bool),
    F(f64),
    S(String),
}

struct Env<'a> {
    m: &'a Machine,
    ns: &'a HashMap<String, String>,
    order: HashMap<u32, usize>,
    all: Vec<u32>,
    root: u32,
}

struct Cx {
    node: u32,
    pos: usize,
    size: usize,
}

fn kind(m: &Machine, n: u32) -> u32 {
    x::node_type(m, n)
}

fn parent(m: &Machine, n: u32) -> u32 {
    rd(m, n, x::N_PARENT)
}

fn kids(m: &Machine, n: u32) -> Vec<u32> {
    match kind(m, n) {
        x::ELEMENT | x::DOCUMENT | x::HTML_DOCUMENT => x::children(m, n),
        _ => Vec::new(),
    }
}

impl<'a> Env<'a> {
    fn new(m: &'a Machine, ns: &'a HashMap<String, String>, ctx: u32) -> Self {
        let mut root = ctx;
        while parent(m, root) != 0 {
            root = parent(m, root);
        }
        let mut env = Env { m, ns, order: HashMap::new(), all: Vec::new(), root };
        env.visit(root);
        env
    }
    fn visit(&mut self, n: u32) {
        self.order.insert(n, self.all.len());
        self.all.push(n);
        if kind(self.m, n) == x::ELEMENT {
            for a in x::attributes(self.m, n) {
                self.order.insert(a, self.all.len());
                self.all.push(a);
            }
        }
        for c in kids(self.m, n) {
            self.visit(c);
        }
    }
    fn sort(&self, mut v: Vec<u32>) -> Vec<u32> {
        v.sort_by_key(|n| self.order.get(n).copied().unwrap_or(usize::MAX));
        v.dedup();
        v
    }
    fn descendants(&self, n: u32, out: &mut Vec<u32>) {
        for c in kids(self.m, n) {
            out.push(c);
            self.descendants(c, out);
        }
    }
    fn is_descendant(&self, n: u32, of: u32) -> bool {
        let mut p = parent(self.m, n);
        while p != 0 {
            if p == of {
                return true;
            }
            p = parent(self.m, p);
        }
        false
    }
    fn axis(&self, axis: Axis, n: u32) -> Vec<u32> {
        let m = self.m;
        match axis {
            Axis::Child => kids(m, n),
            Axis::Descendant => {
                let mut v = Vec::new();
                self.descendants(n, &mut v);
                v
            }
            Axis::DescendantOrSelf => {
                let mut v = vec![n];
                self.descendants(n, &mut v);
                v
            }
            Axis::Parent => {
                let p = parent(m, n);
                if p == 0 { Vec::new() } else { vec![p] }
            }
            Axis::Ancestor | Axis::AncestorOrSelf => {
                let mut v = if axis == Axis::AncestorOrSelf { vec![n] } else { Vec::new() };
                let mut p = parent(m, n);
                while p != 0 {
                    v.push(p);
                    p = parent(m, p);
                }
                v
            }
            Axis::FollowingSibling => {
                if kind(m, n) == x::ATTRIBUTE {
                    return Vec::new();
                }
                let mut v = Vec::new();
                let mut s = rd(m, n, x::N_NEXT);
                while s != 0 {
                    v.push(s);
                    s = rd(m, s, x::N_NEXT);
                }
                v
            }
            Axis::PrecedingSibling => {
                if kind(m, n) == x::ATTRIBUTE {
                    return Vec::new();
                }
                let mut v = Vec::new();
                let mut s = rd(m, n, x::N_PREV);
                while s != 0 {
                    v.push(s);
                    s = rd(m, s, x::N_PREV);
                }
                v
            }
            Axis::Following => {
                let o = self.order.get(&n).copied().unwrap_or(0);
                let base = if kind(m, n) == x::ATTRIBUTE { parent(m, n) } else { n };
                self.all[o + 1..].iter().copied().filter(|c| kind(m, *c) != x::ATTRIBUTE && !self.is_descendant(*c, base)).collect()
            }
            Axis::Preceding => {
                let o = self.order.get(&n).copied().unwrap_or(0);
                let mut v: Vec<u32> = self.all[..o].iter().copied().filter(|c| kind(m, *c) != x::ATTRIBUTE && !self.is_descendant(n, *c)).collect();
                v.reverse();
                v
            }
            Axis::Attribute => x::attributes(m, n),
            Axis::SelfAxis => vec![n],
        }
    }
    fn uri(&self, prefix: &str) -> Result<String, String> {
        if prefix == "xml" {
            return Ok("http://www.w3.org/XML/1998/namespace".into());
        }
        self.ns.get(prefix).cloned().ok_or_else(|| format!("Undefined namespace prefix {prefix}"))
    }
    fn test(&self, t: &Test, axis: Axis, n: u32) -> Result<bool, String> {
        let m = self.m;
        let k = kind(m, n);
        let principal = if axis == Axis::Attribute { x::ATTRIBUTE } else { x::ELEMENT };
        Ok(match t {
            Test::Node => true,
            Test::Text => k == x::TEXT || k == x::CDATA,
            Test::Comment => k == x::COMMENT,
            Test::Pi(name) => k == x::PI && name.as_ref().is_none_or(|w| x::node_name(m, n) == *w),
            Test::Any => k == principal,
            Test::PrefixAny(p) => k == principal && x::ns_href(m, rd(m, n, x::N_NS)) == Some(self.uri(p)?),
            Test::Name(p, l) => {
                if k != principal || x::node_name(m, n) != *l {
                    false
                } else {
                    let href = x::ns_href(m, rd(m, n, x::N_NS));
                    match p {
                        Some(p) => href == Some(self.uri(p)?),
                        None => href.is_none(),
                    }
                }
            }
        })
    }
    fn filter(&self, nodes: Vec<u32>, preds: &[Ex]) -> Result<Vec<u32>, String> {
        let mut cur = nodes;
        for p in preds {
            let size = cur.len();
            let mut keep = Vec::new();
            for (i, n) in cur.iter().enumerate() {
                let v = self.eval(p, &Cx { node: *n, pos: i + 1, size })?;
                let ok = match v {
                    V::F(f) => f == (i + 1) as f64,
                    other => self.boolean(&other),
                };
                if ok {
                    keep.push(*n);
                }
            }
            cur = keep;
        }
        Ok(cur)
    }
    fn steps(&self, input: Vec<u32>, steps: &[Step]) -> Result<Vec<u32>, String> {
        let mut cur = input;
        for s in steps {
            let mut out = Vec::new();
            for n in &cur {
                let mut cand = Vec::new();
                for c in self.axis(s.axis, *n) {
                    if self.test(&s.test, s.axis, c)? {
                        cand.push(c);
                    }
                }
                out.extend(self.filter(cand, &s.preds)?);
            }
            cur = self.sort(out);
        }
        Ok(cur)
    }
    fn string_of(&self, n: u32) -> String {
        x::string_value(self.m, n)
    }
    fn string(&self, v: &V) -> String {
        match v {
            V::S(s) => s.clone(),
            V::B(b) => if *b { "true" } else { "false" }.into(),
            V::F(f) => num_to_string(*f),
            V::N(ns) => ns.first().map(|n| self.string_of(*n)).unwrap_or_default(),
        }
    }
    fn number(&self, v: &V) -> f64 {
        match v {
            V::F(f) => *f,
            V::B(b) => {
                if *b {
                    1.0
                } else {
                    0.0
                }
            }
            other => str_to_num(&self.string(other)),
        }
    }
    fn boolean(&self, v: &V) -> bool {
        match v {
            V::B(b) => *b,
            V::F(f) => *f != 0.0 && !f.is_nan(),
            V::S(s) => !s.is_empty(),
            V::N(n) => !n.is_empty(),
        }
    }
    fn nodes(&self, v: V) -> Result<Vec<u32>, String> {
        match v {
            V::N(n) => Ok(n),
            _ => Err("Invalid type: a node-set was expected".into()),
        }
    }
    fn eval(&self, e: &Ex, cx: &Cx) -> Result<V, String> {
        Ok(match e {
            Ex::Or(a, b) => V::B(self.boolean(&self.eval(a, cx)?) || self.boolean(&self.eval(b, cx)?)),
            Ex::And(a, b) => V::B(self.boolean(&self.eval(a, cx)?) && self.boolean(&self.eval(b, cx)?)),
            Ex::Cmp(op, a, b) => {
                let l = self.eval(a, cx)?;
                let r = self.eval(b, cx)?;
                V::B(self.compare(op, &l, &r))
            }
            Ex::Arith(op, a, b) => {
                let l = self.number(&self.eval(a, cx)?);
                let r = self.number(&self.eval(b, cx)?);
                V::F(match op {
                    Tok::Plus => l + r,
                    Tok::Minus => l - r,
                    Tok::Mul => l * r,
                    Tok::Op(o) if o == "div" => l / r,
                    _ => l % r,
                })
            }
            Ex::Neg(a) => V::F(-self.number(&self.eval(a, cx)?)),
            Ex::Union(a, b) => {
                let mut l = self.nodes(self.eval(a, cx)?)?;
                l.extend(self.nodes(self.eval(b, cx)?)?);
                V::N(self.sort(l))
            }
            Ex::Path(start, steps) => {
                let input = match start {
                    Start::Root => vec![self.root],
                    Start::Context => vec![cx.node],
                    Start::Filter(f) => self.nodes(self.eval(f, cx)?)?,
                };
                V::N(self.steps(input, steps)?)
            }
            Ex::Filter(p, preds) => {
                let n = self.nodes(self.eval(p, cx)?)?;
                V::N(self.filter(n, preds)?)
            }
            Ex::Lit(s) => V::S(s.clone()),
            Ex::Num(n) => V::F(*n),
            Ex::Var(v) => return Err(format!("Undefined variable {v}")),
            Ex::Call(name, args) => self.call(name, args, cx)?,
        })
    }
    fn compare(&self, op: &Tok, l: &V, r: &V) -> bool {
        let rel = |a: f64, b: f64| match op {
            Tok::Lt => a < b,
            Tok::Le => a <= b,
            Tok::Gt => a > b,
            Tok::Ge => a >= b,
            Tok::Eq => a == b,
            _ => a != b,
        };
        let eq_str = |a: &str, b: &str| if *op == Tok::Eq { a == b } else { a != b };
        let is_eq = matches!(op, Tok::Eq | Tok::Ne);
        match (l, r) {
            (V::N(a), V::N(b)) => a.iter().any(|x| {
                let sx = self.string_of(*x);
                b.iter().any(|y| {
                    let sy = self.string_of(*y);
                    if is_eq { eq_str(&sx, &sy) } else { rel(str_to_num(&sx), str_to_num(&sy)) }
                })
            }),
            (V::N(a), other) | (other, V::N(a)) => {
                let swapped = matches!(r, V::N(_)) && !matches!(l, V::N(_));
                match other {
                    V::B(b) => {
                        let nb = !a.is_empty();
                        if is_eq { if *op == Tok::Eq { nb == *b } else { nb != *b } } else {
                            let (x1, y1) = if swapped { (*b as u8 as f64, nb as u8 as f64) } else { (nb as u8 as f64, *b as u8 as f64) };
                            rel(x1, y1)
                        }
                    }
                    V::F(f) => a.iter().any(|n| {
                        let v = str_to_num(&self.string_of(*n));
                        if swapped { rel(*f, v) } else { rel(v, *f) }
                    }),
                    V::S(s) => a.iter().any(|n| {
                        let v = self.string_of(*n);
                        if is_eq { eq_str(&v, s) } else if swapped { rel(str_to_num(s), str_to_num(&v)) } else { rel(str_to_num(&v), str_to_num(s)) }
                    }),
                    V::N(_) => false,
                }
            }
            _ => {
                if is_eq {
                    if matches!(l, V::B(_)) || matches!(r, V::B(_)) {
                        let (a, b) = (self.boolean(l), self.boolean(r));
                        if *op == Tok::Eq { a == b } else { a != b }
                    } else if matches!(l, V::F(_)) || matches!(r, V::F(_)) {
                        rel(self.number(l), self.number(r))
                    } else {
                        eq_str(&self.string(l), &self.string(r))
                    }
                } else {
                    rel(self.number(l), self.number(r))
                }
            }
        }
    }
    fn arg(&self, args: &[Ex], i: usize, cx: &Cx) -> Result<V, String> {
        match args.get(i) {
            Some(a) => self.eval(a, cx),
            None => Err("Invalid number of arguments".into()),
        }
    }
    fn str_arg(&self, args: &[Ex], i: usize, cx: &Cx) -> Result<String, String> {
        if args.is_empty() && i == 0 {
            return Ok(self.string_of(cx.node));
        }
        Ok(self.string(&self.arg(args, i, cx)?))
    }
    fn node_arg(&self, args: &[Ex], cx: &Cx) -> Result<Option<u32>, String> {
        if args.is_empty() {
            return Ok(Some(cx.node));
        }
        let n = self.nodes(self.arg(args, 0, cx)?)?;
        Ok(n.first().copied())
    }
    fn call(&self, name: &str, args: &[Ex], cx: &Cx) -> Result<V, String> {
        let m = self.m;
        Ok(match name {
            "last" => V::F(cx.size as f64),
            "position" => V::F(cx.pos as f64),
            "count" => V::F(self.nodes(self.arg(args, 0, cx)?)?.len() as f64),
            "local-name" => V::S(self.node_arg(args, cx)?.filter(|n| matches!(kind(m, *n), x::ELEMENT | x::ATTRIBUTE | x::PI)).map(|n| x::node_name(m, n)).unwrap_or_default()),
            "namespace-uri" => V::S(self.node_arg(args, cx)?.filter(|n| matches!(kind(m, *n), x::ELEMENT | x::ATTRIBUTE)).and_then(|n| x::ns_href(m, rd(m, n, x::N_NS))).unwrap_or_default()),
            "name" => V::S(
                self.node_arg(args, cx)?
                    .filter(|n| matches!(kind(m, *n), x::ELEMENT | x::ATTRIBUTE | x::PI))
                    .map(|n| match x::ns_prefix(m, rd(m, n, x::N_NS)) {
                        Some(p) => format!("{p}:{}", x::node_name(m, n)),
                        None => x::node_name(m, n),
                    })
                    .unwrap_or_default(),
            ),
            "string" => V::S(self.str_arg(args, 0, cx)?),
            "concat" => {
                if args.len() < 2 {
                    return Err("Invalid number of arguments".into());
                }
                let mut s = String::new();
                for i in 0..args.len() {
                    s.push_str(&self.str_arg(args, i, cx)?);
                }
                V::S(s)
            }
            "starts-with" => V::B(self.str_arg(args, 0, cx)?.starts_with(&self.str_arg(args, 1, cx)?)),
            "contains" => V::B(self.str_arg(args, 0, cx)?.contains(&self.str_arg(args, 1, cx)?)),
            "substring-before" => {
                let a = self.str_arg(args, 0, cx)?;
                let b = self.str_arg(args, 1, cx)?;
                V::S(a.find(&b).map(|i| a[..i].to_string()).unwrap_or_default())
            }
            "substring-after" => {
                let a = self.str_arg(args, 0, cx)?;
                let b = self.str_arg(args, 1, cx)?;
                V::S(a.find(&b).map(|i| a[i + b.len()..].to_string()).unwrap_or_default())
            }
            "substring" => {
                let s: Vec<char> = self.str_arg(args, 0, cx)?.chars().collect();
                let start = round_half(self.number(&self.arg(args, 1, cx)?));
                let end = if args.len() > 2 { start + round_half(self.number(&self.arg(args, 2, cx)?)) } else { f64::INFINITY };
                V::S(s.iter().enumerate().filter(|(i, _)| {
                    let p = (*i + 1) as f64;
                    p >= start && p < end
                }).map(|(_, c)| *c).collect())
            }
            "string-length" => V::F(self.str_arg(args, 0, cx)?.chars().count() as f64),
            "normalize-space" => V::S(self.str_arg(args, 0, cx)?.split_whitespace().collect::<Vec<_>>().join(" ")),
            "translate" => {
                let s = self.str_arg(args, 0, cx)?;
                let from: Vec<char> = self.str_arg(args, 1, cx)?.chars().collect();
                let to: Vec<char> = self.str_arg(args, 2, cx)?.chars().collect();
                V::S(s.chars().filter_map(|c| match from.iter().position(|f| *f == c) {
                    Some(i) => to.get(i).copied(),
                    None => Some(c),
                }).collect())
            }
            "boolean" => V::B(self.boolean(&self.arg(args, 0, cx)?)),
            "not" => V::B(!self.boolean(&self.arg(args, 0, cx)?)),
            "true" => V::B(true),
            "false" => V::B(false),
            "lang" => {
                let want = self.str_arg(args, 0, cx)?.to_lowercase();
                let mut n = cx.node;
                let mut found = None;
                while n != 0 && found.is_none() {
                    if kind(m, n) == x::ELEMENT {
                        for a in x::attributes(m, n) {
                            if x::node_name(m, a) == "lang" && x::ns_prefix(m, rd(m, a, x::N_NS)).as_deref() == Some("xml") {
                                found = Some(x::string_value(m, a).to_lowercase());
                            }
                        }
                    }
                    n = parent(m, n);
                }
                V::B(found.is_some_and(|l| l == want || l.starts_with(&format!("{want}-"))))
            }
            "number" => {
                if args.is_empty() {
                    V::F(str_to_num(&self.string_of(cx.node)))
                } else {
                    V::F(self.number(&self.arg(args, 0, cx)?))
                }
            }
            "sum" => V::F(self.nodes(self.arg(args, 0, cx)?)?.iter().map(|n| str_to_num(&self.string_of(*n))).sum()),
            "floor" => V::F(self.number(&self.arg(args, 0, cx)?).floor()),
            "ceiling" => V::F(self.number(&self.arg(args, 0, cx)?).ceil()),
            "round" => V::F(round_half(self.number(&self.arg(args, 0, cx)?))),
            "id" => return Err("XPath id() is not implemented yet (needs DTD ID attributes)".into()),
            other => return Err(format!("Unregistered function {other}")),
        })
    }
}

fn round_half(f: f64) -> f64 {
    if f.is_nan() || f.is_infinite() {
        f
    } else {
        (f + 0.5).floor()
    }
}

fn num_to_string(f: f64) -> String {
    if f.is_nan() {
        "NaN".into()
    } else if f.is_infinite() {
        if f > 0.0 { "Infinity" } else { "-Infinity" }.into()
    } else if f == f.trunc() && f.abs() < 1e15 {
        format!("{}", f as i64)
    } else {
        format!("{f}")
    }
}

fn str_to_num(s: &str) -> f64 {
    let t = s.trim();
    let body = t.strip_prefix('-').unwrap_or(t);
    let valid = !body.is_empty() && body.chars().all(|c| c.is_ascii_digit() || c == '.') && body.matches('.').count() <= 1 && body != ".";
    if valid {
        t.parse().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}

fn new_context(m: &mut Machine) {
    let (doc,): (GuestPtr,) = m.args();
    let c = m.heap.alloc(256);
    m.mem_mut().fill(c, 0, 256);
    m.mem_mut().write_u32(c, doc);
    m.mem_mut().write_u32(c + 68, u32::MAX);
    m.mem_mut().write_u32(c + 72, u32::MAX);
    m.fw.xpath.namespaces.insert(c, HashMap::new());
    m.ret_u32(c);
}

fn free_context(m: &mut Machine) {
    let (c,): (GuestPtr,) = m.args();
    if c != 0 && m.fw.xpath.namespaces.remove(&c).is_some() {
        m.heap.free(c);
    }
}

fn register_ns(m: &mut Machine) {
    let (c, prefix, href): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let Some(p) = x::rstr(m, prefix) else {
        m.ret_i32(-1);
        return;
    };
    let h = x::rstr(m, href);
    let Some(map) = m.fw.xpath.namespaces.get_mut(&c) else {
        m.ret_i32(-1);
        return;
    };
    match h {
        Some(h) => {
            map.insert(p, h);
        }
        None => {
            map.remove(&p);
        }
    }
    m.ret_i32(0);
}

fn evaluate(m: &mut Machine, expr: GuestPtr, c: GuestPtr) -> GuestPtr {
    let Some(src) = x::rstr(m, expr) else { return 0 };
    let Some(ns) = m.fw.xpath.namespaces.get(&c).cloned() else {
        m.crash(&format!("xmlXPathEval with an unknown context {c:#x}"));
    };
    let doc = rd(m, c, 0);
    let node = rd(m, c, 4);
    let ctx_node = if node != 0 { node } else { doc };
    let parsed = lex(&src).and_then(|t| {
        let mut p = Parser { t, i: 0 };
        let e = p.expr()?;
        if p.i != p.t.len() {
            return Err("Invalid expression".into());
        }
        Ok(e)
    });
    let result = parsed.and_then(|e| {
        if ctx_node == 0 {
            return Err("Invalid context".into());
        }
        let env = Env::new(m, &ns, ctx_node);
        env.eval(&e, &Cx { node: ctx_node, pos: 1, size: 1 })
    });
    let v = match result {
        Ok(v) => v,
        Err(msg) => {
            if msg.contains("not implemented yet") {
                m.crash(&format!("XPath \"{src}\": {msg}"));
            }
            x::set_xml_error(m, 1207, &format!("XPath error : {msg} in \"{src}\""));
            return 0;
        }
    };
    let o = m.heap.alloc(40);
    m.mem_mut().fill(o, 0, 40);
    match v {
        V::N(nodes) => {
            m.mem_mut().write_u32(o, 1);
            let set = m.heap.alloc(12);
            let tab = if nodes.is_empty() { 0 } else { m.heap.alloc(nodes.len() as u32 * 4) };
            for (i, n) in nodes.iter().enumerate() {
                m.mem_mut().write_u32(tab + i as u32 * 4, *n);
            }
            m.mem_mut().write_u32(set, nodes.len() as u32);
            m.mem_mut().write_u32(set + 4, nodes.len() as u32);
            m.mem_mut().write_u32(set + 8, tab);
            m.mem_mut().write_u32(o + 4, set);
        }
        V::B(b) => {
            m.mem_mut().write_u32(o, 2);
            m.mem_mut().write_u32(o + 8, b as u32);
        }
        V::F(f) => {
            m.mem_mut().write_u32(o, 3);
            m.mem_mut().write_f64(o + 12, f);
        }
        V::S(s) => {
            m.mem_mut().write_u32(o, 4);
            let p = x::new_gstr(m, &s);
            m.mem_mut().write_u32(o + 20, p);
        }
    }
    o
}

fn eval_fn(m: &mut Machine) {
    let (expr, c): (GuestPtr, GuestPtr) = m.args();
    let r = evaluate(m, expr, c);
    m.ret_u32(r);
}

fn compile(m: &mut Machine) {
    let (expr,): (GuestPtr,) = m.args();
    let Some(src) = x::rstr(m, expr) else {
        m.ret_u32(0);
        return;
    };
    let parsed = lex(&src).and_then(|t| {
        let mut p = Parser { t, i: 0 };
        p.expr()?;
        if p.i != p.t.len() {
            return Err("Invalid expression".to_string());
        }
        Ok(())
    });
    if let Err(msg) = parsed {
        x::set_xml_error(m, 1207, &format!("XPath error : {msg} in \"{src}\""));
        m.ret_u32(0);
        return;
    }
    let comp = m.heap.alloc(4);
    let s = x::new_gstr(m, &src);
    m.mem_mut().write_u32(comp, s);
    m.ret_u32(comp);
}

fn compiled_eval(m: &mut Machine) {
    let (comp, c): (GuestPtr, GuestPtr) = m.args();
    if comp == 0 {
        m.ret_u32(0);
        return;
    }
    let expr = m.mem().read_u32(comp);
    let r = evaluate(m, expr, c);
    m.ret_u32(r);
}

fn free_comp_expr(m: &mut Machine) {
    let (comp,): (GuestPtr,) = m.args();
    if comp == 0 {
        return;
    }
    let s = m.mem().read_u32(comp);
    if s != 0 {
        m.heap.free(s);
    }
    m.heap.free(comp);
}

fn object_string(m: &Machine, o: GuestPtr) -> String {
    match m.mem().read_u32(o) {
        1 => {
            let set = m.mem().read_u32(o + 4);
            let n = if set == 0 { 0 } else { m.mem().read_u32(set) };
            if n == 0 {
                String::new()
            } else {
                x::string_value(m, m.mem().read_u32(m.mem().read_u32(set + 8)))
            }
        }
        2 => (if m.mem().read_u32(o + 8) != 0 { "true" } else { "false" }).to_string(),
        3 => num_to_string(m.mem().read_f64(o + 12)),
        4 => x::rstr(m, m.mem().read_u32(o + 20)).unwrap_or_default(),
        _ => String::new(),
    }
}

fn cast_to_boolean(m: &mut Machine) {
    let (o,): (GuestPtr,) = m.args();
    let r = o != 0
        && match m.mem().read_u32(o) {
            1 => {
                let set = m.mem().read_u32(o + 4);
                set != 0 && m.mem().read_u32(set) > 0
            }
            2 => m.mem().read_u32(o + 8) != 0,
            3 => {
                let f = m.mem().read_f64(o + 12);
                f != 0.0 && !f.is_nan()
            }
            4 => !object_string(m, o).is_empty(),
            _ => false,
        };
    m.ret_i32(r as i32);
}

fn cast_to_number(m: &mut Machine) {
    let (o,): (GuestPtr,) = m.args();
    let r = if o == 0 {
        f64::NAN
    } else {
        match m.mem().read_u32(o) {
            2 => (m.mem().read_u32(o + 8) != 0) as u32 as f64,
            3 => m.mem().read_f64(o + 12),
            _ => str_to_num(&object_string(m, o)),
        }
    };
    m.ret_f64(r);
}

fn cast_to_string(m: &mut Machine) {
    let (o,): (GuestPtr,) = m.args();
    let s = if o == 0 { String::new() } else { object_string(m, o) };
    let r = x::new_gstr(m, &s);
    m.ret_u32(r);
}

fn free_object(m: &mut Machine) {
    let (o,): (GuestPtr,) = m.args();
    if o == 0 {
        return;
    }
    match m.mem().read_u32(o) {
        1 => {
            let set = m.mem().read_u32(o + 4);
            if set != 0 {
                let tab = m.mem().read_u32(set + 8);
                if tab != 0 {
                    m.heap.free(tab);
                }
                m.heap.free(set);
            }
        }
        4 => {
            let s = m.mem().read_u32(o + 20);
            if s != 0 {
                m.heap.free(s);
            }
        }
        _ => {}
    }
    m.heap.free(o);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_xmlXPathNewContext", new_context),
    ("_xmlXPathFreeContext", free_context),
    ("_xmlXPathRegisterNs", register_ns),
    ("_xmlXPathEval", eval_fn),
    ("_xmlXPathEvalExpression", eval_fn),
    ("_xmlXPathFreeObject", free_object),
    ("_xmlXPathCompile", compile),
    ("_xmlXPathCompiledEval", compiled_eval),
    ("_xmlXPathFreeCompExpr", free_comp_expr),
    ("_xmlXPathCastToBoolean", cast_to_boolean),
    ("_xmlXPathCastToNumber", cast_to_number),
    ("_xmlXPathCastToString", cast_to_string),
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn compiled_expressions_and_casts() {
        let mut b = Bench::new();
        let xml = b"<r><a>first</a><a>second</a></r>";
        let buf = b.alloc(xml.len() as u32);
        b.write(buf, xml);
        let doc = b.call_u32("_xmlReadMemory", &[buf, xml.len() as u32, 0, 0, 0]);
        let ctx = b.call_u32("_xmlXPathNewContext", &[doc]);
        let count = b.cstr("count(//a)");
        let comp = b.call_u32("_xmlXPathCompile", &[count]);
        let o = b.call_u32("_xmlXPathCompiledEval", &[comp, ctx]);
        let s = b.call_u32("_xmlXPathCastToString", &[o]);
        assert_eq!(b.read_cstr(s), "2");
        assert_eq!(b.call_u32("_xmlXPathCastToBoolean", &[o]), 1);
        b.call("_xmlXPathFreeObject", &[o]);
        b.call("_xmlXPathFreeCompExpr", &[comp]);
        let all = b.cstr("//a");
        let comp = b.call_u32("_xmlXPathCompile", &[all]);
        let o = b.call_u32("_xmlXPathCompiledEval", &[comp, ctx]);
        let s = b.call_u32("_xmlXPathCastToString", &[o]);
        assert_eq!(b.read_cstr(s), "first");
        let bad = b.cstr("//a[");
        assert_eq!(b.call_u32("_xmlXPathCompile", &[bad]), 0);
    }
}
