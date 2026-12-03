use cassowary::strength::{create, REQUIRED};
use cassowary::WeightedRelation::{EQ, GE, LE};
use cassowary::{Expression, Solver, Variable};
use std::collections::HashMap;

pub const MARGIN: f64 = 8.0;
pub const SIBLING_SPACING: f64 = 8.0;
pub const SUPERVIEW_SPACING: f64 = 20.0;
pub const NO_METRIC: f64 = -1.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub frame: Frame,
    pub fixed: bool,
    pub intrinsic: (f64, f64),
    pub hugging: (f32, f32),
    pub resistance: (f32, f32),
}

impl Item {
    pub fn fixed(frame: Frame) -> Item {
        Item { frame, fixed: true, intrinsic: (NO_METRIC, NO_METRIC), hugging: (250.0, 250.0), resistance: (750.0, 750.0) }
    }

    pub fn free(frame: Frame) -> Item {
        Item { frame, fixed: false, intrinsic: (NO_METRIC, NO_METRIC), hugging: (250.0, 250.0), resistance: (750.0, 750.0) }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub first: usize,
    pub first_attr: i32,
    pub relation: i32,
    pub second: Option<usize>,
    pub second_attr: i32,
    pub multiplier: f64,
    pub constant: f64,
    pub priority: f32,
}

struct Vars {
    x: Variable,
    y: Variable,
    w: Variable,
    h: Variable,
}

fn attr_expr(v: &Vars, attr: i32) -> Option<Expression> {
    let e = match attr {
        1 | 5 => Expression::from(v.x),
        2 | 6 => v.x + v.w,
        3 | 12 => Expression::from(v.y),
        4 | 11 => v.y + v.h,
        7 => Expression::from(v.w),
        8 => Expression::from(v.h),
        9 | 19 => v.x + v.w * 0.5,
        10 | 20 => v.y + v.h * 0.5,
        13 | 17 => v.x + MARGIN,
        14 | 18 => v.x + v.w - MARGIN,
        15 => v.y + MARGIN,
        16 => v.y + v.h - MARGIN,
        _ => return None,
    };
    Some(e)
}

pub fn strength_of(priority: f32) -> f64 {
    if priority >= 1000.0 || priority <= 0.0 {
        REQUIRED
    } else {
        create(0.0, priority as f64, 0.0, 1.0)
    }
}

fn add(solver: &mut Solver, lhs: Expression, relation: i32, rhs: Expression, strength: f64) {
    let c = match relation {
        r if r < 0 => lhs | LE(strength) | rhs,
        r if r > 0 => lhs | GE(strength) | rhs,
        _ => lhs | EQ(strength) | rhs,
    };
    let _ = solver.add_constraint(c);
}

pub fn solve(items: &[Item], specs: &[Spec]) -> Vec<Frame> {
    let mut solver = Solver::new();
    let vars: Vec<Vars> = items.iter().map(|_| Vars { x: Variable::new(), y: Variable::new(), w: Variable::new(), h: Variable::new() }).collect();
    for (it, v) in items.iter().zip(&vars) {
        let f = it.frame;
        let pin = if it.fixed { REQUIRED } else { create(0.0, 0.0, 1.0, 1.0) };
        add(&mut solver, Expression::from(v.x), 0, Expression::from_constant(f.x), pin);
        add(&mut solver, Expression::from(v.y), 0, Expression::from_constant(f.y), pin);
        add(&mut solver, Expression::from(v.w), 0, Expression::from_constant(f.w), pin);
        add(&mut solver, Expression::from(v.h), 0, Expression::from_constant(f.h), pin);
        if it.fixed {
            continue;
        }
        add(&mut solver, Expression::from(v.w), 1, Expression::from_constant(0.0), REQUIRED);
        add(&mut solver, Expression::from(v.h), 1, Expression::from_constant(0.0), REQUIRED);
        for (var, size, hug, resist) in [(v.w, it.intrinsic.0, it.hugging.0, it.resistance.0), (v.h, it.intrinsic.1, it.hugging.1, it.resistance.1)] {
            if size < 0.0 {
                continue;
            }
            add(&mut solver, Expression::from(var), -1, Expression::from_constant(size), strength_of(hug.min(999.0)));
            add(&mut solver, Expression::from(var), 1, Expression::from_constant(size), strength_of(resist.min(999.0)));
        }
    }
    for s in specs {
        let Some(fv) = vars.get(s.first) else { continue };
        let Some(lhs) = attr_expr(fv, s.first_attr) else { continue };
        let rhs = match s.second.and_then(|i| vars.get(i)).and_then(|sv| attr_expr(sv, s.second_attr)) {
            Some(e) => e * s.multiplier + s.constant,
            None => Expression::from_constant(s.constant),
        };
        add(&mut solver, lhs, s.relation, rhs, strength_of(s.priority));
    }
    vars.iter()
        .map(|v| Frame { x: solver.get_value(v.x), y: solver.get_value(v.y), w: solver.get_value(v.w), h: solver.get_value(v.h) })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub enum VflItem {
    Superview,
    View(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct VflConstraint {
    pub first: VflItem,
    pub first_attr: i32,
    pub relation: i32,
    pub second: Option<VflItem>,
    pub second_attr: i32,
    pub constant: f64,
    pub priority: f32,
}

#[derive(Clone, Debug)]
struct Predicate {
    relation: i32,
    value: PredicateValue,
    priority: f32,
}

#[derive(Clone, Debug)]
enum PredicateValue {
    Constant(f64),
    View(String),
}

struct Cursor<'a> {
    s: &'a [u8],
    i: usize,
}

impl Cursor<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(|c| c.is_ascii_whitespace()) {
            self.i += 1;
        }
    }

    fn eat(&mut self, c: u8) -> bool {
        self.skip_ws();
        if self.peek() == Some(c) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn ident(&mut self) -> Option<String> {
        self.skip_ws();
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_') {
            self.i += 1;
        }
        (self.i > start).then(|| String::from_utf8_lossy(&self.s[start..self.i]).into_owned())
    }

    fn number(&mut self) -> Option<f64> {
        self.skip_ws();
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        while self.peek().is_some_and(|c| c.is_ascii_digit() || c == b'.') {
            self.i += 1;
        }
        let r = std::str::from_utf8(&self.s[start..self.i]).ok().and_then(|t| t.parse().ok());
        if r.is_none() {
            self.i = start;
        }
        r
    }

    fn relation(&mut self) -> i32 {
        self.skip_ws();
        let rest = &self.s[self.i..];
        let r = if rest.starts_with(b"==") {
            0
        } else if rest.starts_with(b"<=") {
            -1
        } else if rest.starts_with(b">=") {
            1
        } else {
            return 0;
        };
        self.i += 2;
        r
    }

    fn scalar(&mut self, metrics: &HashMap<String, f64>) -> Result<f64, String> {
        if let Some(n) = self.number() {
            return Ok(n);
        }
        let name = self.ident().ok_or_else(|| format!("expected a number or metric at {}", self.i))?;
        metrics.get(&name).copied().ok_or_else(|| format!("unknown metric {name}"))
    }

    fn predicate(&mut self, metrics: &HashMap<String, f64>) -> Result<Predicate, String> {
        let relation = self.relation();
        let value = if let Some(n) = self.number() {
            PredicateValue::Constant(n)
        } else {
            let name = self.ident().ok_or_else(|| format!("expected a predicate at {}", self.i))?;
            match metrics.get(&name) {
                Some(v) => PredicateValue::Constant(*v),
                None => PredicateValue::View(name),
            }
        };
        let priority = if self.eat(b'@') { self.scalar(metrics)? as f32 } else { 1000.0 };
        Ok(Predicate { relation, value, priority })
    }

    fn predicate_list(&mut self, metrics: &HashMap<String, f64>) -> Result<Vec<Predicate>, String> {
        if self.eat(b'(') {
            let mut list = vec![self.predicate(metrics)?];
            while self.eat(b',') {
                list.push(self.predicate(metrics)?);
            }
            if !self.eat(b')') {
                return Err(format!("expected ) at {}", self.i));
            }
            Ok(list)
        } else {
            Ok(vec![self.predicate(metrics)?])
        }
    }
}

enum Gap {
    Flush,
    Standard,
    Predicates(Vec<Predicate>),
}

pub fn parse_vfl(format: &str, metrics: &HashMap<String, f64>) -> Result<Vec<VflConstraint>, String> {
    let (vertical, body) = if let Some(b) = format.strip_prefix("V:") {
        (true, b)
    } else {
        (false, format.strip_prefix("H:").unwrap_or(format))
    };
    let (lead, trail, size) = if vertical { (3, 4, 8) } else { (5, 6, 7) };
    let mut c = Cursor { s: body.as_bytes(), i: 0 };
    let mut out = Vec::new();
    let mut prev: Option<VflItem> = None;
    if c.eat(b'|') {
        prev = Some(VflItem::Superview);
    }
    loop {
        c.skip_ws();
        if c.peek().is_none() {
            break;
        }
        let gap = if c.eat(b'-') {
            if c.eat(b'[') || c.eat(b'|') {
                c.i -= 1;
                Gap::Standard
            } else {
                let p = c.predicate_list(metrics)?;
                if !c.eat(b'-') {
                    return Err(format!("expected - at {}", c.i));
                }
                Gap::Predicates(p)
            }
        } else {
            Gap::Flush
        };
        let next = if c.eat(b'|') {
            VflItem::Superview
        } else if c.eat(b'[') {
            let name = c.ident().ok_or_else(|| format!("expected a view name at {}", c.i))?;
            let preds = if c.peek() == Some(b'(') { c.predicate_list(metrics)? } else { Vec::new() };
            if !c.eat(b']') {
                return Err(format!("expected ] at {}", c.i));
            }
            for p in preds {
                let (second, second_attr, constant) = match p.value {
                    PredicateValue::Constant(v) => (None, 0, v),
                    PredicateValue::View(other) => (Some(VflItem::View(other)), size, 0.0),
                };
                out.push(VflConstraint { first: VflItem::View(name.clone()), first_attr: size, relation: p.relation, second, second_attr, constant, priority: p.priority });
            }
            VflItem::View(name)
        } else {
            return Err(format!("expected a view or | at {}", c.i));
        };
        if let Some(p) = prev.take() {
            let to_super = p == VflItem::Superview || next == VflItem::Superview;
            let preds = match gap {
                Gap::Flush => vec![Predicate { relation: 0, value: PredicateValue::Constant(0.0), priority: 1000.0 }],
                Gap::Standard => {
                    let v = if to_super { SUPERVIEW_SPACING } else { SIBLING_SPACING };
                    vec![Predicate { relation: 0, value: PredicateValue::Constant(v), priority: 1000.0 }]
                }
                Gap::Predicates(list) => list,
            };
            for pr in preds {
                let PredicateValue::Constant(v) = pr.value else {
                    return Err("a view can not be used as a spacing".into());
                };
                let prev_attr = if p == VflItem::Superview { lead } else { trail };
                let next_attr = if next == VflItem::Superview { trail } else { lead };
                out.push(VflConstraint { first: next.clone(), first_attr: next_attr, relation: pr.relation, second: Some(p.clone()), second_attr: prev_attr, constant: v, priority: pr.priority });
            }
        } else if !matches!(gap, Gap::Flush) {
            return Err("a spacing needs a view on both sides".into());
        }
        prev = Some(next);
        if prev == Some(VflItem::Superview) {
            break;
        }
    }
    for x in out.iter_mut() {
        if x.first == VflItem::Superview {
            if let Some(s) = x.second.take() {
                x.second = Some(VflItem::Superview);
                x.first = s;
                std::mem::swap(&mut x.first_attr, &mut x.second_attr);
                x.constant = -x.constant;
                x.relation = -x.relation;
            }
        }
    }
    Ok(out)
}

pub fn vfl_views(cs: &[VflConstraint]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for c in cs {
        for it in [Some(&c.first), c.second.as_ref()].into_iter().flatten() {
            if let VflItem::View(n) = it {
                if !names.contains(n) {
                    names.push(n.clone());
                }
            }
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Frame, b: Frame) -> bool {
        (a.x - b.x).abs() < 1e-3 && (a.y - b.y).abs() < 1e-3 && (a.w - b.w).abs() < 1e-3 && (a.h - b.h).abs() < 1e-3
    }

    fn eq(first: usize, fa: i32, second: Option<usize>, sa: i32, constant: f64) -> Spec {
        Spec { first, first_attr: fa, relation: 0, second, second_attr: sa, multiplier: 1.0, constant, priority: 1000.0 }
    }

    #[test]
    fn pinned_views_with_margins_and_centered_view() {
        let zero = Frame { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
        let items = [Item::fixed(Frame { x: 0.0, y: 0.0, w: 320.0, h: 480.0 }), Item::free(zero), Item::free(zero), Item::free(zero)];
        let specs = [
            eq(1, 5, Some(0), 5, 20.0),
            eq(1, 3, Some(0), 3, 30.0),
            eq(1, 8, None, 0, 44.0),
            eq(2, 5, Some(1), 6, 8.0),
            eq(2, 6, Some(0), 6, -20.0),
            eq(2, 10, Some(1), 10, 0.0),
            eq(2, 8, Some(1), 8, 0.0),
            eq(1, 7, Some(2), 7, 0.0),
            eq(3, 9, Some(0), 9, 0.0),
            eq(3, 10, Some(0), 10, 0.0),
            eq(3, 7, None, 0, 100.0),
            Spec { first: 3, first_attr: 8, relation: 0, second: Some(3), second_attr: 7, multiplier: 0.5, constant: 0.0, priority: 1000.0 },
        ];
        let r = solve(&items, &specs);
        assert!(close(r[0], Frame { x: 0.0, y: 0.0, w: 320.0, h: 480.0 }));
        assert!(close(r[1], Frame { x: 20.0, y: 30.0, w: 136.0, h: 44.0 }));
        assert!(close(r[2], Frame { x: 164.0, y: 30.0, w: 136.0, h: 44.0 }));
        assert!(close(r[3], Frame { x: 110.0, y: 215.0, w: 100.0, h: 50.0 }));
    }

    #[test]
    fn priorities_inequalities_and_intrinsic_size() {
        let zero = Frame { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
        let mut label = Item::free(zero);
        label.intrinsic = (60.0, 20.0);
        let items = [Item::fixed(Frame { x: 0.0, y: 0.0, w: 200.0, h: 100.0 }), label, Item::free(zero)];
        let specs = [
            eq(1, 1, Some(0), 1, 10.0),
            eq(1, 4, Some(0), 11, -10.0),
            Spec { first: 2, first_attr: 7, relation: 0, second: None, second_attr: 0, multiplier: 1.0, constant: 500.0, priority: 500.0 },
            Spec { first: 2, first_attr: 7, relation: -1, second: Some(0), second_attr: 7, multiplier: 1.0, constant: 0.0, priority: 1000.0 },
            Spec { first: 2, first_attr: 8, relation: 1, second: None, second_attr: 0, multiplier: 1.0, constant: 30.0, priority: 1000.0 },
        ];
        let r = solve(&items, &specs);
        assert!(close(r[1], Frame { x: 10.0, y: 70.0, w: 60.0, h: 20.0 }));
        assert!((r[2].w - 200.0).abs() < 1e-3);
        assert!((r[2].h - 30.0).abs() < 1e-3);
    }

    #[test]
    fn visual_format_language() {
        let mut metrics = HashMap::new();
        metrics.insert("pad".to_string(), 15.0);
        let cs = parse_vfl("H:|-pad-[a(==50)]-[b(>=a@750)]-|", &metrics).unwrap();
        let view = |n: &str| VflItem::View(n.to_string());
        assert_eq!(cs.len(), 5);
        assert_eq!(cs[0], VflConstraint { first: view("a"), first_attr: 7, relation: 0, second: None, second_attr: 0, constant: 50.0, priority: 1000.0 });
        assert_eq!(cs[1], VflConstraint { first: view("a"), first_attr: 5, relation: 0, second: Some(VflItem::Superview), second_attr: 5, constant: 15.0, priority: 1000.0 });
        assert_eq!(cs[2], VflConstraint { first: view("b"), first_attr: 7, relation: 1, second: Some(view("a")), second_attr: 7, constant: 0.0, priority: 750.0 });
        assert_eq!(cs[3], VflConstraint { first: view("b"), first_attr: 5, relation: 0, second: Some(view("a")), second_attr: 6, constant: 8.0, priority: 1000.0 });
        assert_eq!(cs[4], VflConstraint { first: view("b"), first_attr: 6, relation: 0, second: Some(VflItem::Superview), second_attr: 6, constant: -20.0, priority: 1000.0 });
        let v = parse_vfl("V:[top][bottom(<=40)]|", &metrics).unwrap();
        assert_eq!(v[0], VflConstraint { first: view("bottom"), first_attr: 8, relation: -1, second: None, second_attr: 0, constant: 40.0, priority: 1000.0 });
        assert_eq!(v[1], VflConstraint { first: view("bottom"), first_attr: 3, relation: 0, second: Some(view("top")), second_attr: 4, constant: 0.0, priority: 1000.0 });
        assert_eq!(v[2], VflConstraint { first: view("bottom"), first_attr: 4, relation: 0, second: Some(VflItem::Superview), second_attr: 4, constant: 0.0, priority: 1000.0 });
        assert_eq!(vfl_views(&cs), vec!["a".to_string(), "b".to_string()]);
        assert!(parse_vfl("H:[a]-(", &metrics).is_err());
    }
}
