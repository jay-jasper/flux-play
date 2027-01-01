//! The part of XPath 1.0 that rules for web pages are written in.

use std::collections::HashSet;

use flux_core::{FluxError, FluxResult};
use scraper::ElementRef;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Axis {
    Child,
    Parent,
    Itself,
    After,
    Before,
}

#[derive(Debug, Clone, PartialEq)]
enum Test {
    Any,
    Name(String),
    Text,
    Attr(String),
}

#[derive(Debug, Clone)]
struct Step {
    /// After `//`.
    deep: bool,
    axis: Axis,
    test: Test,
    wants: Vec<Expr>,
}

#[derive(Debug, Clone)]
enum Expr {
    Or(Vec<Expr>),
    And(Vec<Expr>),
    Compare(&'static str, Box<Expr>, Box<Expr>),
    Num(f64),
    Str(String),
    Path(Vec<Step>),
    Call(String, Vec<Expr>),
}

#[derive(Debug, Clone)]
enum Value {
    Num(f64),
    Bool(bool),
    Str(String),
    Each(Vec<String>),
}

impl Value {
    fn holds(&self) -> bool {
        match self {
            Value::Num(n) => *n != 0.0,
            Value::Bool(b) => *b,
            Value::Str(s) => !s.is_empty(),
            Value::Each(all) => !all.is_empty(),
        }
    }
    fn text(&self) -> String {
        match self {
            Value::Num(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
            Value::Str(s) => s.clone(),
            Value::Each(all) => all.first().cloned().unwrap_or_default(),
        }
    }
    fn all(&self) -> Vec<String> {
        match self {
            Value::Each(all) => all.clone(),
            one => vec![one.text()],
        }
    }
}

/// How deep brackets may stand in each other: both reading and asking go down once for each.
const DEEPEST: usize = 64;

struct Reader<'a> {
    rest: &'a str,
    depth: usize,
}

impl Reader<'_> {
    fn space(&mut self) {
        self.rest = self.rest.trim_start();
    }
    fn take(&mut self, what: &str) -> bool {
        self.space();
        match self.rest.strip_prefix(what) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }
    /// A word such as `and`, which is no part of a longer name.
    fn word(&mut self, what: &str) -> bool {
        self.space();
        match self.rest.strip_prefix(what) {
            Some(rest) if !rest.starts_with(|c: char| c.is_alphanumeric() || c == '-' || c == '_') => {
                self.rest = rest;
                true
            }
            _ => false,
        }
    }
    fn name(&mut self) -> Option<String> {
        self.space();
        let end = self.rest.find(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_')).unwrap_or(self.rest.len());
        let (name, rest) = self.rest.split_at(end);
        self.rest = rest;
        (!name.is_empty()).then(|| name.to_string())
    }

    fn path(&mut self) -> Option<Vec<Step>> {
        let mut steps = vec![];
        let mut deep = false;
        if self.take("//") {
            deep = true;
        } else {
            self.take("/");
        }
        loop {
            steps.push(self.step(deep)?);
            if self.take("//") {
                deep = true;
            } else if self.take("/") {
                deep = false;
            } else {
                return Some(steps);
            }
        }
    }

    fn step(&mut self, deep: bool) -> Option<Step> {
        let plain = |axis, test| Step { deep, axis, test, wants: vec![] };
        if self.take("..") {
            return Some(plain(Axis::Parent, Test::Any));
        }
        if self.take(".") {
            return Some(plain(Axis::Itself, Test::Any));
        }
        let mut axis = Axis::Child;
        for (name, a) in [
            ("child::", Axis::Child),
            ("parent::", Axis::Parent),
            ("self::", Axis::Itself),
            ("following-sibling::", Axis::After),
            ("preceding-sibling::", Axis::Before),
        ] {
            if self.take(name) {
                axis = a;
            }
        }
        let deep = deep || self.take("descendant::");
        let test = if self.take("@") || self.take("attribute::") {
            Test::Attr(self.name()?)
        } else if self.take("text()") {
            Test::Text
        } else if self.take("*") || self.take("node()") {
            Test::Any
        } else {
            Test::Name(self.name()?.to_ascii_lowercase())
        };
        let mut wants = vec![];
        while self.take("[") {
            wants.push(self.or()?);
            if !self.take("]") {
                return None;
            }
        }
        Some(Step { deep, axis, test, wants })
    }

    fn or(&mut self) -> Option<Expr> {
        if self.depth == DEEPEST {
            return None;
        }
        self.depth += 1;
        let mut any = vec![self.and()?];
        while self.word("or") {
            any.push(self.and()?);
        }
        self.depth -= 1;
        Some(if any.len() > 1 { Expr::Or(any) } else { any.remove(0) })
    }
    fn and(&mut self) -> Option<Expr> {
        let mut all = vec![self.compare()?];
        while self.word("and") {
            all.push(self.compare()?);
        }
        Some(if all.len() > 1 { Expr::And(all) } else { all.remove(0) })
    }
    fn compare(&mut self) -> Option<Expr> {
        let left = self.one()?;
        for by in ["!=", "<=", ">=", "=", "<", ">"] {
            if self.take(by) {
                return Some(Expr::Compare(by, Box::new(left), Box::new(self.one()?)));
            }
        }
        Some(left)
    }
    fn one(&mut self) -> Option<Expr> {
        self.space();
        let first = self.rest.chars().next()?;
        if first == '"' || first == '\'' {
            let (text, rest) = self.rest[1..].split_once(first)?;
            self.rest = rest;
            return Some(Expr::Str(text.to_string()));
        }
        if first == '(' {
            self.take("(");
            let inner = self.or()?;
            return self.take(")").then_some(inner);
        }
        if first.is_ascii_digit() {
            let end = self.rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(self.rest.len());
            let n = self.rest[..end].parse().ok()?;
            self.rest = &self.rest[end..];
            return Some(Expr::Num(n));
        }
        for call in ["contains", "starts-with", "not", "last", "position", "normalize-space", "string", "count"] {
            let Some(rest) = self.rest.strip_prefix(call).map(str::trim_start).and_then(|r| r.strip_prefix('(')) else { continue };
            self.rest = rest;
            let mut args = vec![];
            while !self.take(")") {
                args.push(self.or()?);
                self.take(",");
            }
            return Some(Expr::Call(call.to_string(), args));
        }
        self.path().map(Expr::Path)
    }
}

/// An expression ready to be asked of many elements.
#[derive(Debug, Clone)]
pub struct XPath(Vec<Vec<Step>>);

impl XPath {
    pub fn new(text: &str) -> FluxResult<Self> {
        let bad = || FluxError::ParseError(format!("规则里的 XPath 不支持：{text}"));
        let mut reader = Reader { rest: text, depth: 0 };
        let mut any = vec![];
        loop {
            any.push(reader.path().ok_or_else(bad)?);
            if !reader.take("|") {
                break;
            }
        }
        reader.space();
        if reader.rest.is_empty() { Ok(Self(any)) } else { Err(bad()) }
    }

    /// The elements it leads to from `from`; for a text or an attribute, the element that has it.
    pub fn all<'a>(&self, from: ElementRef<'a>) -> Vec<ElementRef<'a>> {
        self.0.iter().flat_map(|steps| walk(from, steps).0).collect()
    }
    pub fn first<'a>(&self, from: ElementRef<'a>) -> Option<ElementRef<'a>> {
        self.all(from).into_iter().next()
    }
}

/// Where `steps` lead, and what of those elements is meant when it is not they themselves.
fn walk<'a, 's>(from: ElementRef<'a>, steps: &'s [Step]) -> (Vec<ElementRef<'a>>, Option<&'s Test>) {
    let mut now = vec![from];
    for (i, step) in steps.iter().enumerate() {
        // A path from the document's root, asked of its first element.
        if i == 0 && !step.deep && step.test == Test::Name("html".into()) && from.value().name() == "html" {
            continue;
        }
        let mut next = vec![];
        let mut seen = HashSet::new();
        let starts: Vec<ElementRef> = if step.deep { now.iter().flat_map(|e| e.descendent_elements()).collect() } else { now };
        if let Test::Attr(name) = &step.test {
            next = starts.into_iter().filter(|e| e.attr(name).is_some() && seen.insert(e.id())).collect();
            return (next, Some(&step.test));
        }
        if step.test == Test::Text {
            next = starts.into_iter().filter(|e| !own_text(*e).is_empty() && seen.insert(e.id())).collect();
            return (next, Some(&step.test));
        }
        for start in starts {
            let mut found: Vec<ElementRef> = match step.axis {
                Axis::Child => start.child_elements().collect(),
                Axis::Parent => start.parent().and_then(ElementRef::wrap).into_iter().collect(),
                Axis::Itself => vec![start],
                Axis::After => start.next_siblings().filter_map(ElementRef::wrap).collect(),
                Axis::Before => start.prev_siblings().filter_map(ElementRef::wrap).collect(),
            };
            if let Test::Name(name) = &step.test {
                found.retain(|e| e.value().name() == name);
            }
            for want in &step.wants {
                let last = found.len();
                let mut at = 0;
                found.retain(|e| {
                    at += 1;
                    match ask(want, *e, at, last) {
                        Value::Num(n) => n == at as f64,
                        other => other.holds(),
                    }
                });
            }
            next.extend(found.into_iter().filter(|e| seen.insert(e.id())));
        }
        now = next;
    }
    (now, None)
}

fn own_text(e: ElementRef) -> String {
    e.children().filter_map(|c| c.value().as_text().map(|t| t.to_string())).collect::<String>().trim().to_string()
}

fn ask(expr: &Expr, of: ElementRef, at: usize, last: usize) -> Value {
    let get = |e: &Expr| ask(e, of, at, last);
    match expr {
        Expr::Num(n) => Value::Num(*n),
        Expr::Str(s) => Value::Str(s.clone()),
        Expr::Or(any) => Value::Bool(any.iter().any(|e| get(e).holds())),
        Expr::And(all) => Value::Bool(all.iter().all(|e| get(e).holds())),
        Expr::Path(steps) => {
            let (found, what) = walk(of, steps);
            Value::Each(
                found
                    .into_iter()
                    .map(|e| match what {
                        Some(Test::Attr(name)) => e.attr(name).unwrap_or_default().to_string(),
                        Some(_) => own_text(e),
                        None => e.text().collect(),
                    })
                    .collect(),
            )
        }
        Expr::Compare(by, a, b) => {
            let (a, b) = (get(a), get(b));
            let numbers = matches!(a, Value::Num(_)) || matches!(b, Value::Num(_)) || by.contains(['<', '>']);
            Value::Bool(a.all().iter().any(|a| {
                b.all().iter().any(|b| {
                    if !numbers {
                        return (a == b) == (*by == "=");
                    }
                    let (Ok(a), Ok(b)) = (a.trim().parse::<f64>(), b.trim().parse::<f64>()) else { return false };
                    match *by {
                        "=" => a == b,
                        "!=" => a != b,
                        "<" => a < b,
                        "<=" => a <= b,
                        ">" => a > b,
                        _ => a >= b,
                    }
                })
            }))
        }
        Expr::Call(name, args) => {
            let arg = |i: usize| args.get(i).map(get);
            let text = |i: usize| arg(i).map_or_else(|| of.text().collect(), |v| v.text());
            match name.as_str() {
                "last" => Value::Num(last as f64),
                "position" => Value::Num(at as f64),
                "not" => Value::Bool(!arg(0).is_some_and(|v| v.holds())),
                "count" => Value::Num(arg(0).map_or(0, |v| v.all().len()) as f64),
                // Of several texts, any: `contains(text(), "x")` is meant so.
                "contains" => Value::Bool(arg(0).is_some_and(|v| v.all().iter().any(|t| t.contains(&text(1))))),
                "starts-with" => Value::Bool(arg(0).is_some_and(|v| v.all().iter().any(|t| t.starts_with(&text(1))))),
                "normalize-space" => Value::Str(text(0).split_whitespace().collect::<Vec<_>>().join(" ")),
                _ => Value::Str(text(0)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scraper::Html;

    #[test]
    fn reads_what_rules_are_written_in() {
        let page = Html::parse_document(
            r#"<body><div class="a"><ul><li><a href="/1">一</a></li><li class="on b"><a href="/2">二</a></li><li><a href="/3">三</a></li></ul></div>
               <div class="a two"><p>x</p><a href="/4" title="t">四</a></div></body>"#,
        );
        let ask = |path: &str| -> Vec<String> {
            XPath::new(path).unwrap().all(page.root_element()).iter().map(|e| e.text().collect::<String>().trim().to_string()).collect()
        };
        assert_eq!(ask("//div[1]/ul/li/a"), ["一", "二", "三"]);
        assert_eq!(ask("/html/body/div[2]/a"), ["四"]);
        assert_eq!(ask("//li[last()]/a"), ["三"]);
        assert_eq!(ask("//li[position()>1]/a/@href"), ["二", "三"]);
        assert_eq!(ask("//li[contains(@class, 'on')]//a"), ["二"]);
        assert_eq!(ask("//div[@class='a two' and a]/a/text()"), ["四"]);
        assert_eq!(ask("//a[contains(text(), '三') or @title=\"t\"]"), ["三", "四"]);
        assert_eq!(ask("//li[not(@class)][2]/a"), ["三"]);
        assert_eq!(ask("//p/following-sibling::a | //li[1]/a"), ["四", "一"]);
        assert_eq!(ask("//a[@title]/.."), ["x四"]);
        let item = XPath::new("//li[2]").unwrap().first(page.root_element()).unwrap();
        for path in ["//a", ".//a", "./a", "a", "/a"] {
            assert_eq!(XPath::new(path).unwrap().first(item).and_then(|e| e.attr("href")), Some("/2"), "{path}");
        }
        assert!(XPath::new("//div[").is_err());
        assert!(XPath::new("//div[last()-1]").is_err());
    }

    #[test]
    fn too_many_brackets_are_refused_and_do_not_end_the_app() {
        for open in ["(", "a[", "not("] {
            assert!(XPath::new(&format!("//a[{}", open.repeat(60_000))).is_err());
        }
        let nested = |n: usize| format!("//a[{}1{}]", "(".repeat(n), ")".repeat(n));
        assert!(XPath::new(&nested(60)).is_ok());
        assert!(XPath::new(&nested(64)).is_err());
        let page = Html::parse_document("<a>x</a>");
        let long = XPath::new(&format!("//a[@b{}]", " or @b".repeat(60_000))).unwrap();
        assert!(long.all(page.root_element()).is_empty());
    }
}
