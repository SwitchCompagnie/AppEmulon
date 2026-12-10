use super::string::{new_autoreleased, to_rust};
use crate::abi::VaList;
use crate::objc::{self, alloc_object, autorelease, free_object, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum Expr {
    SelfObj,
    KeyPath(String),
    Const(Id),
    Str(String),
    Num(f64),
    Bool(bool),
    Nil,
    Aggregate(Vec<Expr>),
    Var(String),
    Func(String, Vec<Expr>),
    Invoke(Box<Expr>, String, Vec<Expr>),
    Symbol(String),
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Begins,
    Ends,
    Contains,
    Like,
    Matches,
    In,
    Between,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Quant {
    None,
    Any,
    All,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum Pred {
    True,
    False,
    Not(Box<Pred>),
    And(Vec<Pred>),
    Or(Vec<Pred>),
    Cmp { left: Expr, op: Op, right: Expr, quant: Quant, case_insensitive: bool, diacritic_insensitive: bool },
    Block(u32),
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct PredicateData {
    pub pred: Pred,
    pub retained: Vec<Id>,
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Ident(String),
    Str(String),
    Num(f64),
    Sym(String),
    Arg(char),
    Var(String),
}

fn lex(s: &str) -> Result<Vec<Tok>, String> {
    let c: Vec<char> = s.chars().collect();
    let mut i = 0;
    let mut out = Vec::new();
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch == '\'' || ch == '"' {
            let q = ch;
            i += 1;
            let mut v = String::new();
            while i < c.len() && c[i] != q {
                if c[i] == '\\' && i + 1 < c.len() {
                    i += 1;
                    v.push(match c[i] {
                        'n' => '\n',
                        't' => '\t',
                        other => other,
                    });
                } else {
                    v.push(c[i]);
                }
                i += 1;
            }
            if i >= c.len() {
                return Err("unterminated string literal".into());
            }
            i += 1;
            out.push(Tok::Str(v));
        } else if ch.is_ascii_digit() || (ch == '-' && c.get(i + 1).is_some_and(|d| d.is_ascii_digit()) && !follows_operand(out.last())) {
            let st = i;
            i += 1;
            while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.' || c[i] == 'e' || c[i] == 'E') {
                i += 1;
            }
            let t: String = c[st..i].iter().collect();
            out.push(Tok::Num(t.parse().map_err(|_| format!("bad number {t}"))?));
        } else if ch == '%' {
            let mut j = i + 1;
            while j < c.len() && "lhqz".contains(c[j]) {
                j += 1;
            }
            let k = *c.get(j).ok_or("dangling % in predicate format")?;
            out.push(Tok::Arg(k));
            i = j + 1;
        } else if ch == '$' {
            let st = i + 1;
            i += 1;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            out.push(Tok::Var(c[st..i].iter().collect()));
        } else if ch.is_alphabetic() || ch == '_' || ch == '@' || ch == '#' {
            let st = i;
            i += 1;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_' || c[i] == '.' || c[i] == '@' || (c[i] == ':' && c.get(i + 1).is_some_and(|n| n.is_alphabetic() || *n == '('))) {
                i += 1;
            }
            out.push(Tok::Ident(c[st..i].iter().collect()));
        } else {
            let two: String = c[i..(i + 2).min(c.len())].iter().collect();
            if ["==", "!=", "<>", "<=", ">=", "=<", "=>", "&&", "||", "**"].contains(&two.as_str()) {
                out.push(Tok::Sym(two));
                i += 2;
            } else {
                out.push(Tok::Sym(ch.to_string()));
                i += 1;
            }
        }
    }
    Ok(out)
}

fn follows_operand(t: Option<&Tok>) -> bool {
    match t {
        Some(Tok::Ident(_) | Tok::Num(_) | Tok::Str(_) | Tok::Arg(_) | Tok::Var(_)) => true,
        Some(Tok::Sym(s)) => matches!(s.as_str(), ")" | "]" | "}"),
        None => false,
    }
}

struct Parser<'a> {
    toks: Vec<Tok>,
    pos: usize,
    args: &'a mut dyn FnMut(char) -> Expr,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn kw(&self, k: &str) -> bool {
        matches!(self.peek(), Some(Tok::Ident(s)) if s.eq_ignore_ascii_case(k))
    }

    fn sym(&self, k: &str) -> bool {
        matches!(self.peek(), Some(Tok::Sym(s)) if s == k)
    }

    fn or(&mut self) -> Result<Pred, String> {
        let mut v = vec![self.and()?];
        while self.kw("OR") || self.sym("||") {
            self.pos += 1;
            v.push(self.and()?);
        }
        Ok(if v.len() == 1 { v.remove(0) } else { Pred::Or(v) })
    }

    fn and(&mut self) -> Result<Pred, String> {
        let mut v = vec![self.not()?];
        while self.kw("AND") || self.sym("&&") {
            self.pos += 1;
            v.push(self.not()?);
        }
        Ok(if v.len() == 1 { v.remove(0) } else { Pred::And(v) })
    }

    fn not(&mut self) -> Result<Pred, String> {
        if self.kw("NOT") || self.sym("!") {
            self.pos += 1;
            return Ok(Pred::Not(Box::new(self.not()?)));
        }
        if self.kw("TRUEPREDICATE") {
            self.pos += 1;
            return Ok(Pred::True);
        }
        if self.kw("FALSEPREDICATE") {
            self.pos += 1;
            return Ok(Pred::False);
        }
        if self.sym("(") {
            let save = self.pos;
            self.pos += 1;
            if let Ok(p) = self.or() {
                if self.sym(")") {
                    self.pos += 1;
                    return Ok(p);
                }
            }
            self.pos = save;
        }
        self.comparison()
    }

    fn comparison(&mut self) -> Result<Pred, String> {
        let mut quant = Quant::None;
        if self.kw("ANY") || self.kw("SOME") {
            quant = Quant::Any;
            self.pos += 1;
        } else if self.kw("ALL") {
            quant = Quant::All;
            self.pos += 1;
        } else if self.kw("NONE") {
            self.pos += 1;
            let inner = self.comparison_with(Quant::Any)?;
            return Ok(Pred::Not(Box::new(inner)));
        }
        self.comparison_with(quant)
    }

    fn comparison_with(&mut self, quant: Quant) -> Result<Pred, String> {
        let left = self.expr()?;
        let (op, negate) = match self.peek().cloned() {
            Some(Tok::Sym(s)) => {
                self.pos += 1;
                match s.as_str() {
                    "=" | "==" => (Op::Eq, false),
                    "!=" | "<>" => (Op::Ne, false),
                    "<" => (Op::Lt, false),
                    "<=" | "=<" => (Op::Le, false),
                    ">" => (Op::Gt, false),
                    ">=" | "=>" => (Op::Ge, false),
                    other => return Err(format!("unexpected operator {other}")),
                }
            }
            Some(Tok::Ident(s)) => {
                self.pos += 1;
                match s.to_uppercase().as_str() {
                    "BEGINSWITH" => (Op::Begins, false),
                    "ENDSWITH" => (Op::Ends, false),
                    "CONTAINS" => (Op::Contains, false),
                    "LIKE" => (Op::Like, false),
                    "MATCHES" => (Op::Matches, false),
                    "IN" => (Op::In, false),
                    "BETWEEN" => (Op::Between, false),
                    other => return Err(format!("unknown operator {other}")),
                }
            }
            other => return Err(format!("expected an operator, found {other:?}")),
        };
        let (mut ci, mut di) = (false, false);
        if self.sym("[") {
            self.pos += 1;
            if let Some(Tok::Ident(o)) = self.peek().cloned() {
                ci = o.contains('c');
                di = o.contains('d');
                self.pos += 1;
            }
            if !self.sym("]") {
                return Err("unterminated comparison options".into());
            }
            self.pos += 1;
        }
        let right = self.expr()?;
        let p = Pred::Cmp { left, op, right, quant, case_insensitive: ci, diacritic_insensitive: di };
        Ok(if negate { Pred::Not(Box::new(p)) } else { p })
    }

    fn expr(&mut self) -> Result<Expr, String> {
        let mut left = self.term()?;
        loop {
            let name = if self.sym("+") {
                "add:to:"
            } else if self.sym("-") {
                "from:subtract:"
            } else {
                return Ok(left);
            };
            self.pos += 1;
            let right = self.term()?;
            left = Expr::Func(name.into(), vec![left, right]);
        }
    }

    fn term(&mut self) -> Result<Expr, String> {
        let mut left = self.power()?;
        loop {
            let name = if self.sym("*") {
                "multiply:by:"
            } else if self.sym("/") {
                "divide:by:"
            } else {
                return Ok(left);
            };
            self.pos += 1;
            let right = self.power()?;
            left = Expr::Func(name.into(), vec![left, right]);
        }
    }

    fn power(&mut self) -> Result<Expr, String> {
        let base = self.unary()?;
        if self.sym("**") {
            self.pos += 1;
            let exponent = self.power()?;
            return Ok(Expr::Func("raise:toPower:".into(), vec![base, exponent]));
        }
        Ok(base)
    }

    fn unary(&mut self) -> Result<Expr, String> {
        if self.sym("-") {
            self.pos += 1;
            let operand = self.unary()?;
            return Ok(Expr::Func("from:subtract:".into(), vec![Expr::Num(0.0), operand]));
        }
        let mut e = self.primary()?;
        while self.sym("[") {
            self.pos += 1;
            let index = match self.peek().cloned() {
                Some(Tok::Ident(k)) if ["FIRST", "LAST", "SIZE"].iter().any(|s| k.eq_ignore_ascii_case(s)) => {
                    self.pos += 1;
                    Expr::Symbol(k.to_uppercase())
                }
                _ => self.expr()?,
            };
            if !self.sym("]") {
                return Err("expected ] after index".into());
            }
            self.pos += 1;
            e = Expr::Func("objectFrom:withIndex:".into(), vec![e, index]);
        }
        Ok(e)
    }

    fn call_args(&mut self) -> Result<Vec<Expr>, String> {
        self.pos += 1;
        let mut args = Vec::new();
        while !self.sym(")") {
            args.push(self.expr()?);
            if self.sym(",") {
                self.pos += 1;
            } else if !self.sym(")") {
                return Err("expected , or ) in function arguments".into());
            }
        }
        self.pos += 1;
        Ok(args)
    }

    fn primary(&mut self) -> Result<Expr, String> {
        let t = self.peek().cloned().ok_or("unexpected end of predicate")?;
        self.pos += 1;
        Ok(match t {
            Tok::Str(s) => Expr::Str(s),
            Tok::Num(n) => Expr::Num(n),
            Tok::Arg(k) => (self.args)(k),
            Tok::Var(v) => Expr::Var(v),
            Tok::Ident(s) if self.sym("(") => {
                let args = self.call_args()?;
                function_call(&s, args)?
            }
            Tok::Ident(s) => match s.to_uppercase().as_str() {
                "SELF" => Expr::SelfObj,
                "TRUE" | "YES" => Expr::Bool(true),
                "FALSE" | "NO" => Expr::Bool(false),
                "NIL" | "NULL" => Expr::Nil,
                _ => Expr::KeyPath(s),
            },
            Tok::Sym(s) if s == "(" => {
                let e = self.expr()?;
                if !self.sym(")") {
                    return Err("expected )".into());
                }
                self.pos += 1;
                e
            }
            Tok::Sym(s) if s == "{" => {
                let mut items = Vec::new();
                while !self.sym("}") {
                    items.push(self.expr()?);
                    if self.sym(",") {
                        self.pos += 1;
                    } else if !self.sym("}") {
                        return Err("expected , or } in aggregate".into());
                    }
                }
                self.pos += 1;
                Expr::Aggregate(items)
            }
            Tok::Sym(s) => return Err(format!("unexpected {s}")),
        })
    }
}

fn function_call(name: &str, mut args: Vec<Expr>) -> Result<Expr, String> {
    if name.eq_ignore_ascii_case("FUNCTION") {
        if args.len() < 2 {
            return Err("FUNCTION needs a target and a selector name".into());
        }
        let rest = args.split_off(2);
        let selector = match args.pop() {
            Some(Expr::Str(s)) => s,
            _ => return Err("the selector of FUNCTION must be a string".into()),
        };
        let target = args.pop().unwrap_or(Expr::Nil);
        return Ok(Expr::Invoke(Box::new(target), selector, rest));
    }
    if name.eq_ignore_ascii_case("CAST") {
        if args.len() != 2 {
            return Err("CAST takes an expression and a class name".into());
        }
        return Ok(Expr::Func("castObject:toType:".into(), args));
    }
    let resolved = super::expression::resolve_function(name, args.len()).ok_or_else(|| format!("unsupported function {name}"))?;
    Ok(Expr::Func(resolved, args))
}

pub fn parse(format: &str, args: &mut dyn FnMut(char) -> Expr) -> Result<Pred, String> {
    let toks = lex(format)?;
    let mut p = Parser { toks, pos: 0, args };
    let r = p.or()?;
    if p.pos != p.toks.len() {
        return Err(format!("unexpected trailing tokens in \"{format}\""));
    }
    Ok(r)
}

pub fn parse_expression(format: &str, args: &mut dyn FnMut(char) -> Expr) -> Result<Expr, String> {
    let toks = lex(format)?;
    let mut p = Parser { toks, pos: 0, args };
    let r = p.expr()?;
    if p.pos != p.toks.len() {
        return Err(format!("unexpected trailing tokens in \"{format}\""));
    }
    Ok(r)
}

#[derive(Clone, Debug)]
enum V {
    Nil,
    Num(f64),
    Str(String),
    Obj(Id),
    List(Vec<V>),
}

fn to_v(m: &mut Machine, o: Id) -> V {
    if o == NIL {
        return V::Nil;
    }
    if objc::is_kind_of(m, o, "NSNull") {
        return V::Nil;
    }
    if objc::is_kind_of(m, o, "NSString") {
        return V::Str(to_rust(m, o));
    }
    if objc::is_kind_of(m, o, "NSNumber") {
        return V::Num(super::number::number_of(m, o).map(|n| n.as_f64()).unwrap_or(0.0));
    }
    if objc::is_kind_of(m, o, "NSArray") {
        let items = super::array::items_of(m, o);
        return V::List(items.into_iter().map(|x| to_v(m, x)).collect());
    }
    if objc::is_kind_of(m, o, "NSSet") {
        let items = super::set::items_of(m, o);
        return V::List(items.into_iter().map(|x| to_v(m, x)).collect());
    }
    V::Obj(o)
}

fn eval_expr(m: &mut Machine, e: &Expr, obj: Id) -> V {
    match e {
        Expr::SelfObj => to_v(m, obj),
        Expr::KeyPath(k) => {
            if obj == NIL {
                return V::Nil;
            }
            let key = new_autoreleased(m, k);
            let r = msg(m, obj, "valueForKeyPath:", &[key]);
            to_v(m, r)
        }
        Expr::Const(o) => to_v(m, *o),
        Expr::Str(s) => V::Str(s.clone()),
        Expr::Num(n) => V::Num(*n),
        Expr::Bool(b) => V::Num(*b as i32 as f64),
        Expr::Nil => V::Nil,
        Expr::Aggregate(items) => V::List(items.iter().map(|x| eval_expr(m, x, obj)).collect()),
        Expr::Var(v) => objc::raise_exception(m, "NSInvalidArgumentException", &format!("Can't get value for '{v}' in bindings {{\n}}.")),
        Expr::Func(..) | Expr::Invoke(..) | Expr::Symbol(_) => {
            let o = super::expression::value_of(m, e, obj, NIL);
            to_v(m, o)
        }
    }
}

fn fold(s: &str, ci: bool, di: bool) -> String {
    let mut out: String = if di {
        s.chars()
            .map(|c| match c {
                'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
                'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' => 'A',
                'è' | 'é' | 'ê' | 'ë' => 'e',
                'È' | 'É' | 'Ê' | 'Ë' => 'E',
                'ì' | 'í' | 'î' | 'ï' => 'i',
                'Ì' | 'Í' | 'Î' | 'Ï' => 'I',
                'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
                'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' => 'O',
                'ù' | 'ú' | 'û' | 'ü' => 'u',
                'Ù' | 'Ú' | 'Û' | 'Ü' => 'U',
                'ç' => 'c',
                'Ç' => 'C',
                'ñ' => 'n',
                'Ñ' => 'N',
                other => other,
            })
            .collect()
    } else {
        s.to_string()
    };
    if ci {
        out = out.to_lowercase();
    }
    out
}

fn like(pattern: &[char], text: &[char]) -> bool {
    match pattern.first() {
        None => text.is_empty(),
        Some('*') => (0..=text.len()).any(|i| like(&pattern[1..], &text[i..])),
        Some('?') => !text.is_empty() && like(&pattern[1..], &text[1..]),
        Some(c) => text.first() == Some(c) && like(&pattern[1..], &text[1..]),
    }
}

fn eq(m: &mut Machine, a: &V, b: &V, ci: bool, di: bool) -> bool {
    match (a, b) {
        (V::Nil, V::Nil) => true,
        (V::Num(x), V::Num(y)) => x == y,
        (V::Str(x), V::Str(y)) => fold(x, ci, di) == fold(y, ci, di),
        (V::Obj(x), V::Obj(y)) => msg(m, *x, "isEqual:", &[*y]) & 0xff != 0,
        (V::List(x), V::List(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| eq(m, p, q, ci, di)),
        _ => false,
    }
}

fn order(a: &V, b: &V, ci: bool, di: bool) -> Option<std::cmp::Ordering> {
    match (a, b) {
        (V::Num(x), V::Num(y)) => x.partial_cmp(y),
        (V::Str(x), V::Str(y)) => Some(fold(x, ci, di).cmp(&fold(y, ci, di))),
        _ => None,
    }
}

fn compare(m: &mut Machine, l: &V, op: Op, r: &V, ci: bool, di: bool) -> bool {
    use std::cmp::Ordering::*;
    match op {
        Op::Eq => eq(m, l, r, ci, di),
        Op::Ne => !eq(m, l, r, ci, di),
        Op::Lt => order(l, r, ci, di) == Some(Less),
        Op::Le => matches!(order(l, r, ci, di), Some(Less | Equal)),
        Op::Gt => order(l, r, ci, di) == Some(Greater),
        Op::Ge => matches!(order(l, r, ci, di), Some(Greater | Equal)),
        Op::Begins | Op::Ends | Op::Contains | Op::Like | Op::Matches => match (l, r) {
            (V::Str(a), V::Str(b)) => {
                let (a, b) = (fold(a, ci, di), fold(b, ci, di));
                match op {
                    Op::Begins => a.starts_with(&b),
                    Op::Ends => a.ends_with(&b),
                    Op::Contains => a.contains(&b),
                    Op::Like => like(&b.chars().collect::<Vec<_>>(), &a.chars().collect::<Vec<_>>()),
                    _ => {
                        let pat: Vec<char> = b.replace(".*", "*").replace('.', "?").chars().collect();
                        like(&pat, &a.chars().collect::<Vec<_>>())
                    }
                }
            }
            (V::List(items), x) if op == Op::Contains => items.iter().any(|i| eq(m, i, x, ci, di)),
            _ => false,
        },
        Op::In => match r {
            V::List(items) => items.iter().any(|i| eq(m, l, i, ci, di)),
            V::Str(s) => match l {
                V::Str(x) => fold(s, ci, di).contains(&fold(x, ci, di)),
                _ => false,
            },
            _ => false,
        },
        Op::Between => match r {
            V::List(b) if b.len() == 2 => {
                matches!(order(l, &b[0], ci, di), Some(Greater | Equal)) && matches!(order(l, &b[1], ci, di), Some(Less | Equal))
            }
            _ => false,
        },
    }
}

pub fn evaluate(m: &mut Machine, p: &Pred, obj: Id) -> bool {
    match p {
        Pred::True => true,
        Pred::False => false,
        Pred::Not(i) => !evaluate(m, i, obj),
        Pred::And(v) => v.iter().all(|x| evaluate(m, x, obj)),
        Pred::Or(v) => v.iter().any(|x| evaluate(m, x, obj)),
        Pred::Block(b) => {
            let invoke = m.mem().read_u32(*b + 12);
            m.call_guest(invoke, &[*b, obj, NIL]).0 & 0xff != 0
        }
        Pred::Cmp { left, op, right, quant, case_insensitive, diacritic_insensitive } => {
            let l = eval_expr(m, left, obj);
            let r = eval_expr(m, right, obj);
            match (quant, l) {
                (Quant::Any, V::List(items)) => items.iter().any(|x| compare(m, x, *op, &r, *case_insensitive, *diacritic_insensitive)),
                (Quant::All, V::List(items)) => items.iter().all(|x| compare(m, x, *op, &r, *case_insensitive, *diacritic_insensitive)),
                (_, l) => compare(m, &l, *op, &r, *case_insensitive, *diacritic_insensitive),
            }
        }
    }
}

fn op_str(op: Op) -> &'static str {
    match op {
        Op::Eq => "==",
        Op::Ne => "!=",
        Op::Lt => "<",
        Op::Le => "<=",
        Op::Gt => ">",
        Op::Ge => ">=",
        Op::Begins => "BEGINSWITH",
        Op::Ends => "ENDSWITH",
        Op::Contains => "CONTAINS",
        Op::Like => "LIKE",
        Op::Matches => "MATCHES",
        Op::In => "IN",
        Op::Between => "BETWEEN",
    }
}

pub(super) fn expr_str(m: &mut Machine, e: &Expr) -> String {
    match e {
        Expr::SelfObj => "SELF".into(),
        Expr::KeyPath(k) => k.clone(),
        Expr::Const(o) => {
            if *o == NIL {
                return "nil".into();
            }
            let d = msg(m, *o, "description", &[]);
            let s = to_rust(m, d);
            if objc::is_kind_of(m, *o, "NSString") {
                format!("{s:?}")
            } else {
                s
            }
        }
        Expr::Str(s) => format!("{s:?}"),
        Expr::Num(n) => format!("{n}"),
        Expr::Bool(b) => if *b { "1".into() } else { "0".into() },
        Expr::Nil => "nil".into(),
        Expr::Aggregate(v) => format!("{{{}}}", v.iter().map(|x| expr_str(m, x)).collect::<Vec<_>>().join(", ")),
        Expr::Var(v) => format!("${v}"),
        Expr::Symbol(s) => s.clone(),
        Expr::Invoke(target, selector, args) => {
            let mut parts = vec![expr_str(m, target), format!("{selector:?}")];
            parts.extend(args.iter().map(|a| expr_str(m, a)));
            format!("FUNCTION({})", parts.join(", "))
        }
        Expr::Func(name, args) => {
            let parts: Vec<String> = args.iter().map(|a| operand_str(m, a)).collect();
            match (name.as_str(), parts.as_slice()) {
                ("add:to:", [a, b]) => format!("{a} + {b}"),
                ("from:subtract:", [a, b]) => format!("{a} - {b}"),
                ("multiply:by:", [a, b]) => format!("{a} * {b}"),
                ("divide:by:", [a, b]) => format!("{a} / {b}"),
                ("raise:toPower:", [a, b]) => format!("{a} ** {b}"),
                ("objectFrom:withIndex:", [a, b]) => format!("{a}[{b}]"),
                ("castObject:toType:", [a, b]) => format!("CAST({a}, {b})"),
                _ => format!("{name}({})", args.iter().map(|a| expr_str(m, a)).collect::<Vec<_>>().join(", ")),
            }
        }
    }
}

fn operand_str(m: &mut Machine, e: &Expr) -> String {
    let s = expr_str(m, e);
    match e {
        Expr::Func(name, _) if ["add:to:", "from:subtract:", "multiply:by:", "divide:by:", "raise:toPower:"].contains(&name.as_str()) => format!("({s})"),
        _ => s,
    }
}

fn pred_str(m: &mut Machine, p: &Pred) -> String {
    match p {
        Pred::True => "TRUEPREDICATE".into(),
        Pred::False => "FALSEPREDICATE".into(),
        Pred::Not(i) => format!("NOT {}", pred_str(m, i)),
        Pred::And(v) => v.iter().map(|x| pred_str(m, x)).collect::<Vec<_>>().join(" AND "),
        Pred::Or(v) => v.iter().map(|x| pred_str(m, x)).collect::<Vec<_>>().join(" OR "),
        Pred::Block(b) => format!("BLOCKPREDICATE({b:#x})"),
        Pred::Cmp { left, op, right, quant, case_insensitive, diacritic_insensitive } => {
            let q = match quant {
                Quant::Any => "ANY ",
                Quant::All => "ALL ",
                Quant::None => "",
            };
            let mut opts = String::new();
            if *case_insensitive || *diacritic_insensitive {
                opts = format!("[{}{}]", if *case_insensitive { "c" } else { "" }, if *diacritic_insensitive { "d" } else { "" });
            }
            format!("{q}{} {}{opts} {}", expr_str(m, left), op_str(*op), expr_str(m, right))
        }
    }
}

fn make(m: &mut Machine, cls: Class, pred: Pred, retained: Vec<Id>) -> Id {
    let o = alloc_object(m, cls);
    m.objc.set_host(o, PredicateData { pred, retained });
    autorelease(m, o)
}

fn arg_reader<'a>(m: &'a mut Machine, retained: &'a mut Vec<Id>, mut next: impl FnMut(&mut Machine, char) -> Option<(u32, f64)> + 'a) -> impl FnMut(char) -> Expr + 'a {
    move |k: char| match k {
        '@' | 'K' => {
            let (w, _) = next(m, k).unwrap_or((0, 0.0));
            if k == 'K' {
                let s = if w == NIL { String::new() } else { to_rust(m, w) };
                Expr::KeyPath(s)
            } else {
                let o = objc::retain(m, w);
                retained.push(o);
                Expr::Const(o)
            }
        }
        's' => {
            let (w, _) = next(m, k).unwrap_or((0, 0.0));
            Expr::Str(if w == 0 { String::new() } else { m.mem().cstr(w) })
        }
        'f' | 'e' | 'g' => Expr::Num(next(m, k).map(|x| x.1).unwrap_or(0.0)),
        'c' => Expr::Num(next(m, k).map(|x| x.0 as u8 as f64).unwrap_or(0.0)),
        'u' | 'x' | 'X' => Expr::Num(next(m, k).map(|x| x.0 as f64).unwrap_or(0.0)),
        _ => Expr::Num(next(m, k).map(|x| x.0 as i32 as f64).unwrap_or(0.0)),
    }
}

pub(super) fn parse_format<T>(m: &mut Machine, format: &str, next: impl FnMut(&mut Machine, char) -> Option<(u32, f64)>, parse_with: impl FnOnce(&str, &mut dyn FnMut(char) -> Expr) -> Result<T, String>) -> (T, Vec<Id>) {
    let mut retained = Vec::new();
    let result = {
        let mut reader = arg_reader(m, &mut retained, next);
        parse_with(format, &mut reader)
    };
    match result {
        Ok(p) => (p, retained),
        Err(e) => {
            super::util::release_all(m, &retained);
            let reason = format!("Unable to parse the format string \"{format}\": {e}");
            objc::raise_exception(m, "NSInvalidArgumentException", &reason);
        }
    }
}

pub(super) fn va_reader(mut va: VaList) -> impl FnMut(&mut Machine, char) -> Option<(u32, f64)> {
    move |m, k| {
        if matches!(k, 'f' | 'e' | 'g') {
            let v: f64 = va.next(m);
            Some((0, v))
        } else {
            let w: u32 = va.next(m);
            Some((w, 0.0))
        }
    }
}

pub(super) fn array_reader(items: Vec<Id>) -> impl FnMut(&mut Machine, char) -> Option<(u32, f64)> {
    let mut it = items.into_iter();
    move |m, k| {
        let o = it.next()?;
        if matches!(k, '@' | 'K') {
            return Some((o, 0.0));
        }
        let v = super::number::number_of(m, o).map(|n| n.as_f64()).unwrap_or(0.0);
        Some((v as i64 as u32, v))
    }
}

fn build(m: &mut Machine, cls: Class, format: &str, next: impl FnMut(&mut Machine, char) -> Option<(u32, f64)>) -> Id {
    let (p, retained) = parse_format(m, format, next, parse);
    make(m, cls, p, retained)
}

fn predicate_with_format(m: &mut Machine) {
    let (cls, _sel, fmt, va): (Class, Sel, Id, VaList) = m.args();
    let r = predicate_from_va_list(m, cls, fmt, va);
    m.ret_u32(r);
}

fn predicate_with_format_arguments(m: &mut Machine) {
    let (cls, _sel, fmt, ap): (Class, Sel, Id, u32) = m.args();
    let r = predicate_from_va_list(m, cls, fmt, VaList::from_pointer(ap));
    m.ret_u32(r);
}

fn predicate_from_va_list(m: &mut Machine, cls: Class, fmt: Id, va: VaList) -> Id {
    let f = to_rust(m, fmt);
    build(m, cls, &f, va_reader(va))
}

fn predicate_with_format_array(m: &mut Machine) {
    let (cls, _sel, fmt, arr): (Class, Sel, Id, Id) = m.args();
    let f = to_rust(m, fmt);
    let items = super::array::items_of(m, arr);
    let r = build(m, cls, &f, array_reader(items));
    m.ret_u32(r);
}

fn predicate_with_value(m: &mut Machine) {
    let (cls, _sel, v): (Class, Sel, bool) = m.args();
    let r = make(m, cls, if v { Pred::True } else { Pred::False }, Vec::new());
    m.ret_u32(r);
}

fn predicate_with_block(m: &mut Machine) {
    let (cls, _sel, block): (Class, Sel, u32) = m.args();
    let b = crate::libc::blocks::copy_block(m, block);
    let r = make(m, cls, Pred::Block(b), Vec::new());
    m.ret_u32(r);
}

fn compound(m: &mut Machine, kind: u32, subs: Id) -> Option<(Pred, Vec<Id>)> {
    let items = super::array::items_of(m, subs);
    let preds: Vec<Pred> = items.iter().map(|p| pred_of(m, *p)).collect();
    let pred = match kind {
        0 => match preds.as_slice() {
            [one] => Pred::Not(Box::new(one.clone())),
            _ => return None,
        },
        1 => Pred::And(preds),
        2 => Pred::Or(preds),
        _ => return None,
    };
    for p in &items {
        objc::retain(m, *p);
    }
    Some((pred, items))
}

fn compound_with(m: &mut Machine, cls: Class, kind: u32, subs: Id) -> Id {
    match compound(m, kind, subs) {
        Some((pred, items)) => make(m, cls, pred, items),
        None => m.crash(&format!("NSCompoundPredicate of type {kind} cannot be made from these subpredicates")),
    }
}

fn and_predicate(m: &mut Machine) {
    let (cls, _sel, subs): (Class, Sel, Id) = m.args();
    let r = compound_with(m, cls, 1, subs);
    m.ret_u32(r);
}

fn or_predicate(m: &mut Machine) {
    let (cls, _sel, subs): (Class, Sel, Id) = m.args();
    let r = compound_with(m, cls, 2, subs);
    m.ret_u32(r);
}

fn not_predicate(m: &mut Machine) {
    let (cls, _sel, sub): (Class, Sel, Id) = m.args();
    let subs = super::array::new_array_autoreleased(m, &[sub]);
    let r = compound_with(m, cls, 0, subs);
    m.ret_u32(r);
}

fn compound_init(m: &mut Machine) {
    let (this, _sel, kind, subs): (Id, Sel, u32, Id) = m.args();
    match compound(m, kind, subs) {
        Some((pred, retained)) => {
            m.objc.set_host(this, PredicateData { pred, retained });
            m.ret_u32(this);
        }
        None => m.crash(&format!("-[NSCompoundPredicate initWithType:{kind} subpredicates:] with these subpredicates is not valid")),
    }
}

fn compound_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let t = match pred_of(m, this) {
        Pred::Not(_) => 0,
        Pred::And(_) => 1,
        Pred::Or(_) => 2,
        _ => m.crash("compoundPredicateType on a predicate that is not compound"),
    };
    m.ret_u32(t);
}

fn subpredicates(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = m.objc.host::<PredicateData>(this).map(|d| d.retained.clone()).unwrap_or_default();
    let r = super::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn pred_of(m: &mut Machine, p: Id) -> Pred {
    match m.objc.host::<PredicateData>(p) {
        Some(d) => d.pred.clone(),
        None => m.crash("NSPredicate method on an uninitialised predicate"),
    }
}

fn substitute_expr(m: &mut Machine, e: &Expr, vars: &[(String, Id)], retained: &mut Vec<Id>) -> Expr {
    match e {
        Expr::Var(v) => match vars.iter().find(|(k, _)| k == v) {
            Some((_, o)) => {
                let o = objc::retain(m, *o);
                retained.push(o);
                Expr::Const(o)
            }
            None => objc::raise_exception(m, "NSInvalidArgumentException", &format!("Can't get value for '{v}' in bindings {{\n}}.")),
        },
        Expr::Aggregate(items) => Expr::Aggregate(items.iter().map(|x| substitute_expr(m, x, vars, retained)).collect()),
        Expr::Func(name, args) => Expr::Func(name.clone(), args.iter().map(|x| substitute_expr(m, x, vars, retained)).collect()),
        Expr::Invoke(target, selector, args) => Expr::Invoke(Box::new(substitute_expr(m, target, vars, retained)), selector.clone(), args.iter().map(|x| substitute_expr(m, x, vars, retained)).collect()),
        other => other.clone(),
    }
}

fn substitute(m: &mut Machine, p: &Pred, vars: &[(String, Id)], retained: &mut Vec<Id>) -> Pred {
    match p {
        Pred::Not(i) => Pred::Not(Box::new(substitute(m, i, vars, retained))),
        Pred::And(v) => Pred::And(v.iter().map(|x| substitute(m, x, vars, retained)).collect()),
        Pred::Or(v) => Pred::Or(v.iter().map(|x| substitute(m, x, vars, retained)).collect()),
        Pred::Cmp { left, op, right, quant, case_insensitive, diacritic_insensitive } => Pred::Cmp {
            left: substitute_expr(m, left, vars, retained),
            op: *op,
            right: substitute_expr(m, right, vars, retained),
            quant: *quant,
            case_insensitive: *case_insensitive,
            diacritic_insensitive: *diacritic_insensitive,
        },
        other => other.clone(),
    }
}

fn bindings(m: &mut Machine, dict: Id) -> Vec<(String, Id)> {
    if dict == NIL {
        return Vec::new();
    }
    super::dictionary::entries(m, dict).into_iter().map(|(k, v)| (to_rust(m, k), v)).collect()
}

fn with_substitution_variables(m: &mut Machine) {
    let (this, _sel, dict): (Id, Sel, Id) = m.args();
    let vars = bindings(m, dict);
    let (p, old) = match m.objc.host::<PredicateData>(this) {
        Some(d) => (d.pred.clone(), d.retained.clone()),
        None => m.crash("NSPredicate method on an uninitialised predicate"),
    };
    let mut retained = Vec::new();
    let mut q = substitute(m, &p, &vars, &mut retained);
    if let Pred::Block(b) = q {
        q = Pred::Block(crate::libc::blocks::copy_block(m, b));
    }
    for o in &old {
        objc::retain(m, *o);
    }
    retained.extend(old);
    let cls = objc::isa(m, this);
    let r = make(m, cls, q, retained);
    m.ret_u32(r);
}

fn evaluate_with_substitution_variables(m: &mut Machine) {
    let (this, _sel, obj, dict): (Id, Sel, Id, Id) = m.args();
    let vars = bindings(m, dict);
    let p = pred_of(m, this);
    let mut retained = Vec::new();
    let q = substitute(m, &p, &vars, &mut retained);
    let r = evaluate(m, &q, obj);
    super::util::release_all(m, &retained);
    m.ret_bool(r);
}

fn evaluate_with_object(m: &mut Machine) {
    let (this, _sel, obj): (Id, Sel, Id) = m.args();
    let p = pred_of(m, this);
    let r = evaluate(m, &p, obj);
    m.ret_bool(r);
}

fn predicate_format(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let p = pred_of(m, this);
    let s = pred_str(m, &p);
    let r = new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(r) = m.objc.host::<PredicateData>(this).map(|d| d.retained.clone()) {
        super::util::release_all(m, &r);
    }
    if let Some(Pred::Block(b)) = m.objc.host::<PredicateData>(this).map(|d| d.pred.clone()) {
        crate::libc::blocks::release_block(m, b);
    }
    free_object(m, this);
}

fn copy_with_zone(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

fn filter_items(m: &mut Machine, items: Vec<Id>, pred: Id) -> Vec<Id> {
    let p = pred_of(m, pred);
    items.into_iter().filter(|o| evaluate(m, &p, *o)).collect()
}

pub fn array_filtered(m: &mut Machine) {
    let (this, _sel, pred): (Id, Sel, Id) = m.args();
    let items = super::array::items_of(m, this);
    let keep = filter_items(m, items, pred);
    let r = super::array::new_array_autoreleased(m, &keep);
    m.ret_u32(r);
}

pub fn array_filter_in_place(m: &mut Machine) {
    let (this, _sel, pred): (Id, Sel, Id) = m.args();
    let items = super::array::items_of(m, this);
    let keep = filter_items(m, items, pred);
    super::util::retain_all(m, &keep);
    msg(m, this, "removeAllObjects", &[]);
    for o in &keep {
        msg(m, this, "addObject:", &[*o]);
    }
    super::util::release_all(m, &keep);
}

pub fn set_filtered(m: &mut Machine) {
    let (this, _sel, pred): (Id, Sel, Id) = m.args();
    let items = super::set::items_of(m, this);
    let keep = filter_items(m, items, pred);
    let cls = objc::class_named(m, "NSSet");
    let s = super::set::new_set_of_class(m, cls, &keep);
    let r = autorelease(m, s);
    m.ret_u32(r);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSPredicate",
        superclass: Some("NSObject"),
        class_methods: &[
            ("predicateWithFormat:", predicate_with_format),
            ("predicateWithFormat:argumentArray:", predicate_with_format_array),
            ("predicateWithFormat:arguments:", predicate_with_format_arguments),
            ("predicateWithValue:", predicate_with_value),
            ("predicateWithBlock:", predicate_with_block),
        ],
        instance_methods: &[
            ("evaluateWithObject:", evaluate_with_object),
            ("evaluateWithObject:substitutionVariables:", evaluate_with_substitution_variables),
            ("predicateWithSubstitutionVariables:", with_substitution_variables),
            ("predicateFormat", predicate_format),
            ("description", predicate_format),
            ("copyWithZone:", copy_with_zone),
            ("dealloc", dealloc),
        ],
    },
    ClassTemplate { name: "NSComparisonPredicate", superclass: Some("NSPredicate"), class_methods: &[], instance_methods: &[] },
    ClassTemplate {
        name: "NSCompoundPredicate",
        superclass: Some("NSPredicate"),
        class_methods: &[
            ("andPredicateWithSubpredicates:", and_predicate),
            ("orPredicateWithSubpredicates:", or_predicate),
            ("notPredicateWithSubpredicate:", not_predicate),
        ],
        instance_methods: &[
            ("initWithType:subpredicates:", compound_init),
            ("compoundPredicateType", compound_type),
            ("subpredicates", subpredicates),
        ],
    },
];

#[cfg(test)]
mod substitution_tests {
    use crate::testbench::Bench;

    #[test]
    fn variables_are_replaced_by_their_bindings() {
        let mut b = Bench::new();
        let f = b.string("name == $NAME AND age > $MIN");
        let empty = b.class_msg("NSArray", "array", &[]);
        let template = b.class_msg("NSPredicate", "predicateWithFormat:argumentArray:", &[f, empty]);
        let vars = b.class_msg("NSMutableDictionary", "dictionary", &[]);
        let bob = b.string("Bob");
        let k = b.string("NAME");
        b.msg(vars, "setObject:forKey:", &[bob, k]);
        let min = b.class_msg("NSNumber", "numberWithInt:", &[30]);
        let k = b.string("MIN");
        b.msg(vars, "setObject:forKey:", &[min, k]);
        let p = b.msg(template, "predicateWithSubstitutionVariables:", &[vars]);
        let format = b.msg(p, "predicateFormat", &[]);
        assert_eq!(b.to_string(format).as_deref(), Some("name == \"Bob\" AND age > 30"));
        let person = b.class_msg("NSMutableDictionary", "dictionary", &[]);
        let k = b.string("name");
        b.msg(person, "setObject:forKey:", &[bob, k]);
        let age = b.class_msg("NSNumber", "numberWithInt:", &[41]);
        let k = b.string("age");
        b.msg(person, "setObject:forKey:", &[age, k]);
        assert_eq!(b.msg(p, "evaluateWithObject:", &[person]) & 0xff, 1);
        assert_eq!(b.msg(template, "evaluateWithObject:substitutionVariables:", &[person, vars]) & 0xff, 1);
        let template_format = b.msg(template, "predicateFormat", &[]);
        assert_eq!(b.to_string(template_format).as_deref(), Some("name == $NAME AND age > $MIN"));
    }
}
