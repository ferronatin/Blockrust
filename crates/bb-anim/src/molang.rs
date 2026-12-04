//! A Molang interpreter covering what animation keyframes use, with the
//! semantics of Blockbench's MolangJS: trigonometry in degrees, variables
//! (`variable.`/`v.`, `temp.`/`t.`), queries supplied by the caller,
//! statements with `;` and `return`, the ternary and `??` operators.
//! Unknown names evaluate to 0, as in Minecraft.

use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
enum Expr {
    Num(f64),
    Var(String),
    Call(String, Vec<Expr>),
    Neg(Box<Expr>),
    Not(Box<Expr>),
    Bin(Op, Box<Expr>, Box<Expr>),
    Ternary(Box<Expr>, Box<Expr>, Box<Expr>),
    /// Binary ternary `a ? b` (b if a, else 0).
    Cond(Box<Expr>, Box<Expr>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    And,
    Or,
    Coalesce,
}

#[derive(Clone, Debug, PartialEq)]
enum Stmt {
    Expr(Expr),
    Assign(String, Expr),
    Return(Expr),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    stmts: Vec<Stmt>,
    /// A single expression without `;`: its value is the result.
    simple: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Ident(String),
    Str,
    Sym(&'static str),
}

fn tokenize(src: &str) -> Vec<Tok> {
    const SYMS: [&str; 22] = [
        "??", "==", "!=", "<=", ">=", "&&", "||", "->", "+", "-", "*", "/", "(", ")", ",", "?",
        ":", ";", "=", "<", ">", "!",
    ];
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() || matches!(c, '{' | '}' | '[' | ']') {
            i += 1;
        } else if c.is_ascii_digit()
            || (c == '.' && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit()))
        {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            // Optional "f" suffix seen in some packs.
            let text: String = chars[start..i].iter().collect();
            if i < chars.len() && chars[i] == 'f' {
                i += 1;
            }
            out.push(Tok::Num(text.parse().unwrap_or(0.0)));
        } else if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len()
                && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '.')
            {
                i += 1;
            }
            out.push(Tok::Ident(
                chars[start..i].iter().collect::<String>().to_lowercase(),
            ));
        } else if c == '\'' {
            i += 1;
            while i < chars.len() && chars[i] != '\'' {
                i += 1;
            }
            i += 1;
            out.push(Tok::Str);
        } else {
            let rest: String = chars[i..chars.len().min(i + 2)].iter().collect();
            match SYMS.iter().find(|s| rest.starts_with(**s)) {
                Some(s) => {
                    out.push(Tok::Sym(s));
                    i += s.len();
                }
                None => i += 1,
            }
        }
    }
    out
}

/// Expands the short prefixes `v.`, `t.`, `q.`, `c.`.
fn canonical(name: &str) -> String {
    for (short, long) in [
        ("v.", "variable."),
        ("t.", "temp."),
        ("q.", "query."),
        ("c.", "context."),
    ] {
        if let Some(rest) = name.strip_prefix(short) {
            return format!("{long}{rest}");
        }
    }
    name.to_owned()
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn eat(&mut self, sym: &str) -> bool {
        if matches!(self.peek(), Some(Tok::Sym(s)) if *s == sym) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn stmt(&mut self) -> Stmt {
        if let Some(Tok::Ident(name)) = self.peek().cloned() {
            if name == "return" {
                self.pos += 1;
                return Stmt::Return(self.expr());
            }
            if matches!(self.toks.get(self.pos + 1), Some(Tok::Sym("="))) {
                self.pos += 2;
                return Stmt::Assign(canonical(&name), self.expr());
            }
        }
        Stmt::Expr(self.expr())
    }

    fn expr(&mut self) -> Expr {
        let cond = self.coalesce();
        if self.eat("?") {
            let a = self.expr();
            if self.eat(":") {
                let b = self.expr();
                return Expr::Ternary(Box::new(cond), Box::new(a), Box::new(b));
            }
            return Expr::Cond(Box::new(cond), Box::new(a));
        }
        cond
    }

    fn binary(&mut self, ops: &[(&str, Op)], next: fn(&mut Parser) -> Expr) -> Expr {
        let mut left = next(self);
        'outer: loop {
            for (sym, op) in ops {
                if self.eat(sym) {
                    let right = next(self);
                    left = Expr::Bin(*op, Box::new(left), Box::new(right));
                    continue 'outer;
                }
            }
            return left;
        }
    }

    fn coalesce(&mut self) -> Expr {
        self.binary(&[("??", Op::Coalesce)], Parser::or)
    }
    fn or(&mut self) -> Expr {
        self.binary(&[("||", Op::Or)], Parser::and)
    }
    fn and(&mut self) -> Expr {
        self.binary(&[("&&", Op::And)], Parser::equality)
    }
    fn equality(&mut self) -> Expr {
        self.binary(&[("==", Op::Eq), ("!=", Op::Ne)], Parser::comparison)
    }
    fn comparison(&mut self) -> Expr {
        self.binary(
            &[("<=", Op::Le), (">=", Op::Ge), ("<", Op::Lt), (">", Op::Gt)],
            Parser::additive,
        )
    }
    fn additive(&mut self) -> Expr {
        self.binary(&[("+", Op::Add), ("-", Op::Sub)], Parser::multiplicative)
    }
    fn multiplicative(&mut self) -> Expr {
        self.binary(&[("*", Op::Mul), ("/", Op::Div)], Parser::unary)
    }

    fn unary(&mut self) -> Expr {
        if self.eat("-") {
            return Expr::Neg(Box::new(self.unary()));
        }
        if self.eat("+") {
            return self.unary();
        }
        if self.eat("!") {
            return Expr::Not(Box::new(self.unary()));
        }
        self.primary()
    }

    fn primary(&mut self) -> Expr {
        match self.peek().cloned() {
            Some(Tok::Num(n)) => {
                self.pos += 1;
                Expr::Num(n)
            }
            Some(Tok::Str) => {
                self.pos += 1;
                Expr::Num(0.0)
            }
            Some(Tok::Ident(name)) => {
                self.pos += 1;
                match name.as_str() {
                    "true" => return Expr::Num(1.0),
                    "false" => return Expr::Num(0.0),
                    _ => {}
                }
                let name = canonical(&name);
                if self.eat("(") {
                    let mut args = Vec::new();
                    if !self.eat(")") {
                        loop {
                            args.push(self.expr());
                            if self.eat(",") {
                                continue;
                            }
                            self.eat(")");
                            break;
                        }
                    }
                    Expr::Call(name, args)
                } else {
                    Expr::Var(name)
                }
            }
            Some(Tok::Sym("(")) => {
                self.pos += 1;
                let e = self.expr();
                self.eat(")");
                e
            }
            _ => {
                self.pos += 1;
                Expr::Num(0.0)
            }
        }
    }
}

pub fn parse(src: &str) -> Program {
    let toks = tokenize(src);
    let simple = !toks.contains(&Tok::Sym(";"));
    let mut p = Parser { toks, pos: 0 };
    let mut stmts = Vec::new();
    while p.pos < p.toks.len() {
        let before = p.pos;
        stmts.push(p.stmt());
        while p.eat(";") {}
        if p.pos == before {
            p.pos += 1; // skip a token the grammar does not know
        }
    }
    Program { stmts, simple }
}

/// Evaluation state: queries set by the caller, variables set by scripts.
#[derive(Clone, Debug, Default)]
pub struct Context {
    pub queries: HashMap<String, f64>,
    pub variables: HashMap<String, f64>,
    random_state: u64,
}

impl Context {
    pub fn with_anim_time(time: f64) -> Context {
        let mut c = Context::default();
        c.queries.insert("query.anim_time".into(), time);
        c.queries.insert("query.life_time".into(), time);
        c.queries.insert("query.delta_time".into(), 1.0 / 20.0);
        c
    }

    fn random(&mut self) -> f64 {
        // Deterministic so previews do not flicker between frames.
        self.random_state = self
            .random_state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.random_state >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn truthy(v: f64) -> bool {
    v != 0.0
}

fn eval(e: &Expr, ctx: &mut Context) -> f64 {
    match e {
        Expr::Num(n) => *n,
        Expr::Var(name) => {
            if name == "math.pi" {
                return std::f64::consts::PI;
            }
            ctx.variables
                .get(name)
                .or_else(|| ctx.queries.get(name))
                .copied()
                .unwrap_or(0.0)
        }
        Expr::Neg(a) => -eval(a, ctx),
        Expr::Not(a) => f64::from(!truthy(eval(a, ctx))),
        Expr::Ternary(c, a, b) => {
            if truthy(eval(c, ctx)) {
                eval(a, ctx)
            } else {
                eval(b, ctx)
            }
        }
        Expr::Cond(c, a) => {
            if truthy(eval(c, ctx)) {
                eval(a, ctx)
            } else {
                0.0
            }
        }
        Expr::Bin(op, a, b) => {
            if *op == Op::Coalesce {
                if let Expr::Var(name) = a.as_ref()
                    && !ctx.variables.contains_key(name)
                    && !ctx.queries.contains_key(name)
                {
                    return eval(b, ctx);
                }
                return eval(a, ctx);
            }
            let (x, y) = (eval(a, ctx), eval(b, ctx));
            match op {
                Op::Add => x + y,
                Op::Sub => x - y,
                Op::Mul => x * y,
                Op::Div => {
                    if y == 0.0 {
                        0.0
                    } else {
                        x / y
                    }
                }
                Op::Lt => f64::from(x < y),
                Op::Le => f64::from(x <= y),
                Op::Gt => f64::from(x > y),
                Op::Ge => f64::from(x >= y),
                Op::Eq => f64::from(x == y),
                Op::Ne => f64::from(x != y),
                Op::And => f64::from(truthy(x) && truthy(y)),
                Op::Or => f64::from(truthy(x) || truthy(y)),
                Op::Coalesce => unreachable!("handled above"),
            }
        }
        Expr::Call(name, args) => {
            let a: Vec<f64> = args.iter().map(|e| eval(e, ctx)).collect();
            let arg = |i: usize| a.get(i).copied().unwrap_or(0.0);
            let deg = |v: f64| v.to_radians();
            match name.as_str() {
                "math.abs" => arg(0).abs(),
                "math.ceil" => arg(0).ceil(),
                "math.floor" => arg(0).floor(),
                "math.round" => arg(0).round(),
                "math.trunc" => arg(0).trunc(),
                "math.sqrt" => arg(0).sqrt(),
                "math.exp" => arg(0).exp(),
                "math.ln" => arg(0).ln(),
                "math.pow" => arg(0).powf(arg(1)),
                "math.mod" => {
                    if arg(1) == 0.0 {
                        0.0
                    } else {
                        arg(0) % arg(1)
                    }
                }
                "math.min" => arg(0).min(arg(1)),
                "math.max" => arg(0).max(arg(1)),
                "math.clamp" => arg(0).clamp(arg(1).min(arg(2)), arg(2).max(arg(1))),
                "math.lerp" => arg(0) + (arg(1) - arg(0)) * arg(2),
                "math.lerprotate" => {
                    let mut d = (arg(1) - arg(0)) % 360.0;
                    if d > 180.0 {
                        d -= 360.0;
                    } else if d < -180.0 {
                        d += 360.0;
                    }
                    arg(0) + d * arg(2)
                }
                "math.min_angle" => {
                    let mut v = arg(0) % 360.0;
                    if v >= 180.0 {
                        v -= 360.0;
                    } else if v < -180.0 {
                        v += 360.0;
                    }
                    v
                }
                "math.hermite_blend" => {
                    let t = arg(0);
                    3.0 * t * t - 2.0 * t * t * t
                }
                "math.sin" => deg(arg(0)).sin(),
                "math.cos" => deg(arg(0)).cos(),
                "math.asin" => arg(0).asin().to_degrees(),
                "math.acos" => arg(0).acos().to_degrees(),
                "math.atan" => arg(0).atan().to_degrees(),
                "math.atan2" => arg(0).atan2(arg(1)).to_degrees(),
                "math.random" => {
                    let r = ctx.random();
                    arg(0) + r * (arg(1) - arg(0))
                }
                "math.random_integer" => {
                    let r = ctx.random();
                    (arg(0) + r * (arg(1) - arg(0) + 1.0)).floor()
                }
                "math.die_roll" | "math.die_roll_integer" => {
                    let integer = name.ends_with("integer");
                    let mut sum = 0.0;
                    for _ in 0..(arg(0).max(0.0) as usize).min(1000) {
                        let r = ctx.random();
                        let v = arg(1) + r * (arg(2) - arg(1) + if integer { 1.0 } else { 0.0 });
                        sum += if integer { v.floor() } else { v };
                    }
                    sum
                }
                _ => 0.0,
            }
        }
    }
}

impl Program {
    pub fn eval(&self, ctx: &mut Context) -> f64 {
        if self.simple {
            return match self.stmts.first() {
                Some(Stmt::Expr(e)) | Some(Stmt::Return(e)) => eval(e, ctx),
                Some(Stmt::Assign(name, e)) => {
                    let v = eval(e, ctx);
                    ctx.variables.insert(name.clone(), v);
                    v
                }
                None => 0.0,
            };
        }
        for s in &self.stmts {
            match s {
                Stmt::Expr(e) => {
                    eval(e, ctx);
                }
                Stmt::Assign(name, e) => {
                    let v = eval(e, ctx);
                    ctx.variables.insert(name.clone(), v);
                }
                Stmt::Return(e) => return eval(e, ctx),
            }
        }
        0.0
    }
}

/// Parses each distinct expression once.
#[derive(Default)]
pub struct Molang {
    cache: HashMap<String, Program>,
}

impl Molang {
    pub fn eval(&mut self, src: &str, ctx: &mut Context) -> f64 {
        let src = src.trim();
        if src.is_empty() {
            return 0.0;
        }
        if let Ok(n) = src.parse::<f64>() {
            return n;
        }
        if !self.cache.contains_key(src) {
            self.cache.insert(src.to_owned(), parse(src));
        }
        self.cache[src].eval(ctx)
    }
}

/// Evaluates an expression once (convenience for tests and tools).
pub fn evaluate(src: &str, anim_time: f64) -> f64 {
    Molang::default().eval(src, &mut Context::with_anim_time(anim_time))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn arithmetic_and_precedence() {
        assert!(close(evaluate("1 + 2 * 3", 0.0), 7.0));
        assert!(close(evaluate("(1 + 2) * 3", 0.0), 9.0));
        assert!(close(evaluate("-2 * -3", 0.0), 6.0));
        assert!(close(evaluate("10 / 4", 0.0), 2.5));
        assert!(close(evaluate("1 / 0", 0.0), 0.0));
    }

    #[test]
    fn trig_is_in_degrees() {
        assert!(close(evaluate("math.sin(90)", 0.0), 1.0));
        assert!(close(evaluate("Math.cos(180)", 0.0), -1.0));
        assert!(close(evaluate("math.atan2(1, 1)", 0.0), 45.0));
    }

    #[test]
    fn queries_and_shorthands() {
        assert!(close(evaluate("query.anim_time * 2", 1.5), 3.0));
        assert!(close(evaluate("q.anim_time", 0.25), 0.25));
        assert!(close(
            evaluate("math.sin(query.anim_time*360)*20", 0.25),
            20.0
        ));
        assert!(close(evaluate("q.unknown_thing + 1", 0.0), 1.0));
    }

    #[test]
    fn logic_ternary_and_coalesce() {
        assert!(close(evaluate("q.anim_time > 1 ? 10 : 20", 2.0), 10.0));
        assert!(close(evaluate("q.anim_time > 1 ? 10 : 20", 0.5), 20.0));
        assert!(close(evaluate("1 && 0 || 1", 0.0), 1.0));
        assert!(close(evaluate("!0", 0.0), 1.0));
        assert!(close(evaluate("v.missing ?? 5", 0.0), 5.0));
    }

    #[test]
    fn statements_variables_return() {
        assert!(close(
            evaluate("v.a = 3; v.b = v.a * 2; return v.b + 1;", 0.0),
            7.0
        ));
        assert!(close(
            evaluate("t.x = 2; return t.x * q.anim_time;", 4.0),
            8.0
        ));
        assert!(close(evaluate("v.a = 3;", 0.0), 0.0));
    }

    #[test]
    fn math_functions() {
        assert!(close(evaluate("math.clamp(5, 0, 2)", 0.0), 2.0));
        assert!(close(evaluate("math.lerp(0, 10, 0.25)", 0.0), 2.5));
        assert!(close(evaluate("math.mod(7, 3)", 0.0), 1.0));
        assert!(close(evaluate("math.pow(2, 10)", 0.0), 1024.0));
        assert!(close(evaluate("math.hermite_blend(0.5)", 0.0), 0.5));
        let r = evaluate("math.random(5, 6)", 0.0);
        assert!((5.0..=6.0).contains(&r));
    }
}
