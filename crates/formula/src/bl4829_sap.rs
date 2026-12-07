//! BL4829 (platform coverage rows 344 and 347, SAP layer):
//!
//! * Row 344 — an ABAP report runtime: a small, deterministic subset of ABAP
//!   statements (DATA, MOVE / `=`, ADD, CONDENSE-free string literals, IF /
//!   ELSE / ENDIF, WRITE) compiled to an internal instruction list and executed
//!   in a sandboxed interpreter with a hard step limit (the formula layer is the
//!   foundation, per docs/specs/formula-engine.md §6). No I/O, no loops without
//!   bound checks — anything past the limit aborts with `AbapError::StepLimit`.
//! * Row 347 — a SAP Fiori / UI5 view loader: an XML view
//!   (`<mvc:View>` with `sap.m` controls) is parsed into a UI-kit component
//!   tree (the platform's React-facing component descriptors), validating the
//!   control names and aggregations the kit supports.

use serde_json::{json, Value as Json};
use std::collections::BTreeMap;

// ---------------------------------------------------------------------
// Row 344: ABAP subset runtime
// ---------------------------------------------------------------------

/// Errors of the ABAP runtime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AbapError {
    /// The statement could not be parsed.
    Parse(String),
    /// The program exceeded its step budget (sandbox guard).
    StepLimit,
    /// A variable was read before DATA declared it.
    UnknownVariable(String),
}

/// One sandboxed ABAP instruction (compiled output).
#[derive(Debug, Clone, PartialEq)]
pub enum AbapIns {
    /// DATA lv_x TYPE i / string — declares a variable (default 0 or "").
    Declare(String),
    /// MOVE source TO target — numeric or literal source.
    Move { target: String, source: AbapValue },
    /// ADD n TO target (numeric add, in place).
    Add { target: String, amount: f64 },
    /// CONDENSE-free string concat: CONCATENATE a b INTO target.
    Concat { target: String, parts: Vec<AbapValue> },
    /// IF cond — jump target when false (index of the next instruction after ELSE/ENDIF body).
    JumpIfFalse { cond: AbapCond, to: usize },
    /// Unconditional jump (compiled control flow: skip the ELSE body).
    Jump(usize),
    /// WRITE — appends to the report output.
    Write(AbapValue),
}

/// A compile-time value: a number, a quoted literal, or a variable read.
#[derive(Debug, Clone, PartialEq)]
pub enum AbapValue {
    Num(f64),
    Lit(String),
    Var(String),
}

/// A simple condition: `var op value` with =, <>, <, >, <=, >=.
#[derive(Debug, Clone, PartialEq)]
pub struct AbapCond {
    pub left: AbapValue,
    pub op: AbapOp,
    pub right: AbapValue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbapOp {
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
}

impl AbapOp {
    fn parse(s: &str) -> Result<AbapOp, AbapError> {
        Ok(match s {
            "=" | "EQ" => AbapOp::Eq,
            "<>" | "NE" => AbapOp::Ne,
            "<" | "LT" => AbapOp::Lt,
            ">" | "GT" => AbapOp::Gt,
            "<=" | "LE" => AbapOp::Le,
            ">=" | "GE" => AbapOp::Ge,
            other => return Err(AbapError::Parse(format!("unknown operator {other}"))),
        })
    }
    fn holds(&self, l: f64, r: f64) -> bool {
        match self {
            AbapOp::Eq => l == r,
            AbapOp::Ne => l != r,
            AbapOp::Lt => l < r,
            AbapOp::Gt => l > r,
            AbapOp::Le => l <= r,
            AbapOp::Ge => l >= r,
        }
    }
}

impl AbapValue {
    fn parse(s: &str) -> AbapValue {
        let s = s.trim();
        if (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
            || (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
        {
            return AbapValue::Lit(s[1..s.len() - 1].to_string());
        }
        s.parse::<f64>().map(AbapValue::Num).unwrap_or_else(|_| {
            AbapValue::Var(s.trim_start_matches("lv_").to_string())
        })
    }

    fn read(&self, vars: &BTreeMap<String, AbapRuntime>) -> Result<f64, AbapError> {
        Ok(match self {
            AbapValue::Num(n) => *n,
            AbapValue::Var(name) => vars
                .get(name)
                .ok_or_else(|| AbapError::UnknownVariable(name.clone()))?
                .numeric(),
            AbapValue::Lit(_) => {
                return Err(AbapError::Parse("string literal in numeric context".into()))
            }
        })
    }

    fn text(&self, vars: &BTreeMap<String, AbapRuntime>) -> Result<String, AbapError> {
        Ok(match self {
            AbapValue::Num(n) => format_num(*n),
            AbapValue::Lit(s) => s.clone(),
            AbapValue::Var(name) => vars
                .get(name)
                .ok_or_else(|| AbapError::UnknownVariable(name.clone()))?
                .to_text(),
        })
    }
}

/// The runtime value of a variable: numeric or string.
#[derive(Debug, Clone, PartialEq)]
pub enum AbapRuntime {
    Num(f64),
    Str(String),
}

impl AbapRuntime {
    fn numeric(&self) -> f64 {
        match self {
            AbapRuntime::Num(n) => *n,
            AbapRuntime::Str(s) => s.trim().parse().unwrap_or(0.0),
        }
    }
    fn to_text(&self) -> String {
        match self {
            AbapRuntime::Num(n) => format_num(*n),
            AbapRuntime::Str(s) => s.clone(),
        }
    }
}

fn format_num(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// The hard instruction budget of one execution (sandbox guard).
pub const ABAP_STEP_LIMIT: usize = 10_000;

/// The output of one report run.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AbapOutput {
    pub lines: Vec<String>,
    pub vars: BTreeMap<String, AbapRuntime>,
}

/// Compile an ABAP source subset to instructions. Supports DATA, MOVE / `=`,
/// ADD, CONCATENATE, WRITE and IF / ELSE / ENDIF with one nesting level per IF
/// (nested IFs are supported recursively by compile_lines).
pub fn compile_abap(source: &str) -> Result<Vec<AbapIns>, AbapError> {
    let lines: Vec<&str> = source
        .lines()
        .map(|l| l.trim().trim_end_matches('.'))
        .filter(|l| !l.is_empty() && !l.starts_with('*') && !l.starts_with("\""))
        .collect();
    let mut out = Vec::new();
    compile_lines(&lines, &mut out)?;
    Ok(out)
}

fn compile_lines(lines: &[&str], out: &mut Vec<AbapIns>) -> Result<(), AbapError> {
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i];
        let up = l.to_uppercase();
        if up.starts_with("DATA ") {
            let name = l[5..]
                .split_whitespace()
                .next()
                .ok_or_else(|| AbapError::Parse("DATA without a name".into()))?
                .trim_start_matches("lv_")
                .to_lowercase()
                .to_string();
            out.push(AbapIns::Declare(name));
        } else if up.starts_with("WRITE ") {
            out.push(AbapIns::Write(AbapValue::parse(&l[6..])));
        } else if up.starts_with("ADD ") {
            // ADD <n> TO <target>
            let mut it = l[4..].split_whitespace();
            let n = it
                .next()
                .and_then(|s| s.parse::<f64>().ok())
                .ok_or_else(|| AbapError::Parse("ADD needs a numeric amount".into()))?;
            let target = it
                .nth(1)
                .ok_or_else(|| AbapError::Parse("ADD .. TO ..".into()))?
                .trim_start_matches("lv_")
                .to_string();
            out.push(AbapIns::Add { target, amount: n });
        } else if up.starts_with("CONCATENATE ") {
            // CONCATENATE a b c INTO target
            let rest = &l[12..];
            let mut it = rest.split_whitespace().rev();
            let target = it
                .next()
                .and_then(|t| t.strip_prefix("TO_").map(|t| t.to_string()))
                .or_else(|| it.next().map(|t| t.trim_start_matches("lv_").to_string()))
                .ok_or_else(|| AbapError::Parse("CONCATENATE .. INTO ..".into()))?;
            let parts: Vec<AbapValue> = rest
                .split_whitespace()
                .collect::<Vec<_>>()
                .split(|w| w.eq_ignore_ascii_case("INTO"))
                .next()
                .unwrap_or(&[])
                .iter()
                .map(|w| AbapValue::parse(w))
                .collect();
            out.push(AbapIns::Concat { target, parts });
        } else if up.starts_with("IF ") {
            // IF cond — find matching ELSE/ENDIF, patch the jump.
            let cond = parse_cond(l[3..].trim())?;
            let mut depth = 0usize;
            let mut j = i + 1;
            let (mut else_at, mut end_at) = (None, None);
            while j < lines.len() {
                let u = lines[j].to_uppercase();
                if u.starts_with("IF ") {
                    depth += 1;
                } else if u == "ENDIF" {
                    if depth == 0 {
                        end_at = Some(j);
                        break;
                    }
                    depth -= 1;
                } else if u == "ELSE" && depth == 0 && else_at.is_none() {
                    else_at = Some(j);
                }
                j += 1;
            }
            let end_at = end_at.ok_or_else(|| AbapError::Parse("IF without ENDIF".into()))?;
            let jump_to = else_at.map(|e| e + 1).unwrap_or(end_at + 1);
            out.push(AbapIns::JumpIfFalse { cond, to: jump_to });
            let then_end = else_at.unwrap_or(end_at);
            compile_lines(&lines[i + 1..then_end], out)?;
            if let Some(e) = else_at {
                // then-branch jumped here: skip over the ELSE body. The jump
                // instruction itself is patched below (its index is known now).
                let skip_idx = out.len();
                out.push(AbapIns::Jump(0)); // placeholder, patched next
                compile_lines(&lines[e + 1..end_at], out)?;
                let after_else = out.len();
                out[skip_idx] = AbapIns::Jump(after_else);
            }
            i = end_at;
        } else if up == "ELSE" || up == "ENDIF" {
            // consumed by the IF handler above
        } else if up.starts_with("MOVE ") {
            // MOVE src TO target
            let mut it = l[5..].split_whitespace();
            let src = it.next().unwrap_or("");
            let target = it
                .nth(1)
                .ok_or_else(|| AbapError::Parse("MOVE .. TO ..".into()))?
                .trim_start_matches("lv_")
                .to_lowercase()
                .to_string();
            out.push(AbapIns::Move { target, source: AbapValue::parse(src) });
        } else if let Some((target, src)) = l.split_once("=") {
            let target = target
                .trim()
                .trim_start_matches("lv_")
                .to_lowercase()
                .to_string();
            out.push(AbapIns::Move { target, source: AbapValue::parse(src) });
        } else {
            return Err(AbapError::Parse(format!("unsupported statement: {l}")));
        }
        i += 1;
    }
    Ok(())
}

fn parse_cond(s: &str) -> Result<AbapCond, AbapError> {
    // find the operator token (longest first)
    for op in ["<>", "<=", ">=", "=", "<", ">"] {
        if let Some(idx) = s.find(op) {
            return Ok(AbapCond {
                left: AbapValue::parse(&s[..idx]),
                op: AbapOp::parse(op)?,
                right: AbapValue::parse(&s[idx + op.len()..]),
            });
        }
    }
    Err(AbapError::Parse(format!("condition without an operator: {s}")))
}

/// Execute compiled instructions in the sandbox. Returns the WRITE lines and
/// the final variable state; aborts past [`ABAP_STEP_LIMIT`] instructions.
pub fn run_abap(ins: &[AbapIns]) -> Result<AbapOutput, AbapError> {
    let mut vars: BTreeMap<String, AbapRuntime> = BTreeMap::new();
    let mut lines = Vec::new();
    let mut steps = 0usize;
    let mut pc = 0usize;
    while pc < ins.len() {
        steps += 1;
        if steps > ABAP_STEP_LIMIT {
            return Err(AbapError::StepLimit);
        }
        match &ins[pc] {
            AbapIns::Declare(name) => {
                vars.entry(name.clone()).or_insert(AbapRuntime::Num(0.0));
            }
            AbapIns::Move { target, source } => {
                let v = match source {
                    AbapValue::Lit(s) => AbapRuntime::Str(s.clone()),
                    other => AbapRuntime::Num(other.read(&vars)?),
                };
                vars.insert(target.clone(), v);
            }
            AbapIns::Add { target, amount } => {
                let cur = vars
                    .get(target)
                    .ok_or_else(|| AbapError::UnknownVariable(target.clone()))?
                    .numeric();
                vars.insert(target.clone(), AbapRuntime::Num(cur + amount));
            }
            AbapIns::Concat { target, parts } => {
                let mut s = String::new();
                for p in parts {
                    s.push_str(&p.text(&vars)?);
                }
                vars.insert(target.clone(), AbapRuntime::Str(s));
            }
            AbapIns::JumpIfFalse { cond, to } => {
                let l = cond.left.read(&vars)?;
                let r = cond.right.read(&vars)?;
                if !cond.op.holds(l, r) {
                    pc = *to;
                    continue;
                }
            }
            AbapIns::Jump(to) => {
                pc = *to;
                continue;
            }
            AbapIns::Write(v) => lines.push(v.text(&vars)?),
        }
        pc += 1;
    }
    Ok(AbapOutput { lines, vars })
}

/// Convenience: compile + run in one call.
pub fn run_abap_source(source: &str) -> Result<AbapOutput, AbapError> {
    run_abap(&compile_abap(source)?)
}

// ---------------------------------------------------------------------
// Row 347: SAP Fiori / UI5 XML view → UI-kit component tree
// ---------------------------------------------------------------------

/// The sap.m controls the kit supports, with their aggregation slots.
pub const UI5_KIT_CONTROLS: &[(&str, &[&str])] = &[
    ("sap.m.Page", &["header", "content", "footer"]),
    ("sap.m.Panel", &["headerToolbar", "content"]),
    ("sap.m.VBox", &["items"]),
    ("sap.m.HBox", &["items"]),
    ("sap.m.Button", &[]),
    ("sap.m.Input", &[]),
    ("sap.m.Label", &[]),
    ("sap.m.Text", &[]),
    ("sap.m.List", &["items"]),
    ("sap.m.StandardListItem", &[]),
    ("sap.m.Table", &["headerToolbar", "columns", "items"]),
];

/// Errors of the view loader.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ui5Error {
    /// No `<mvc:View>` root.
    NotAView,
    /// A control the kit does not support.
    UnsupportedControl(String),
    /// A control nested in an aggregation its parent does not declare.
    BadAggregation {
        parent: String,
        slot: String,
        child: String,
    },
}

/// One kit component: the React-side descriptor a view compiles to.
#[derive(Debug, Clone, PartialEq)]
pub struct KitComponent {
    pub control: String,
    pub properties: BTreeMap<String, String>,
    pub children: Vec<(String, Vec<KitComponent>)>,
}

impl KitComponent {
    /// The JSON a React UI kit consumes (`{"control", "props", "children"}`).
    pub fn to_json(&self) -> Json {
        let props: Json = self
            .properties
            .iter()
            .map(|(k, v)| (k.clone(), json!(v)))
            .collect();
        json!({
            "control": self.control,
            "props": props,
            "children": self.children.iter().map(|(slot, kids)| json!({
                "slot": slot,
                "components": kids.iter().map(|c| c.to_json()).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        })
    }
}

/// Parse one well-formed `<mvc:View …>…</mvc:View>` document (the simple
/// element/attribute subset the views use: no processing instructions, no
/// CDATA, entities `&lt; &gt; &amp; &quot; &apos;`) into kit components.
pub fn load_ui5_view(xml: &str) -> Result<KitComponent, Ui5Error> {
    let mut p = XmlParser { s: xml, i: 0 };
    p.skip_ws();
    let root = p.open_tag()?;
    if root.name != "mvc:View" {
        return Err(Ui5Error::NotAView);
    }
    let kids = p.content_of(&root)?;
    p.skip_ws();
    if p.i < p.s.len() {
        return Err(Ui5Error::NotAView);
    }
    kids.into_iter().next().ok_or(Ui5Error::NotAView)
}

struct XmlElem {
    name: String,
    attrs: BTreeMap<String, String>,
    self_closed: bool,
}

struct XmlParser<'x> {
    s: &'x str,
    i: usize,
}

impl<'x> XmlParser<'x> {
    fn skip_ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i..].starts_with(char::is_whitespace) {
            self.i += 1;
        }
    }

    fn open_tag(&mut self) -> Result<XmlElem, Ui5Error> {
        if !self.s[self.i..].starts_with('<') {
            return Err(Ui5Error::NotAView);
        }
        self.i += 1;
        let end = self.s[self.i..]
            .find(['>', ' '])
            .ok_or(Ui5Error::NotAView)?
            + self.i;
        let name = self.s[self.i..end].to_string();
        self.i = end;
        let mut attrs = BTreeMap::new();
        let mut self_closed = false;
        loop {
            self.skip_ws();
            if self.s[self.i..].starts_with("/>") {
                self.i += 2;
                self_closed = true;
                break;
            }
            if self.s[self.i..].starts_with('>') {
                self.i += 1;
                break;
            }
            let (k, v) = self.attr()?;
            attrs.insert(k, v);
        }
        Ok(XmlElem { name, attrs, self_closed })
    }

    fn attr(&mut self) -> Result<(String, String), Ui5Error> {
        let end = self.s[self.i..]
            .find('=')
            .ok_or(Ui5Error::NotAView)?
            + self.i;
        let key = self.s[self.i..end].trim().to_string();
        self.i = end + 1;
        let quote = self.s[self.i..].chars().next().ok_or(Ui5Error::NotAView)?;
        self.i += 1;
        let v_end = self.s[self.i..].find(quote).ok_or(Ui5Error::NotAView)? + self.i;
        let val = unescape(&self.s[self.i..v_end]);
        self.i = v_end + 1;
        Ok((key, val))
    }

    /// Parse the children of `el` (whose open tag has been consumed) up to and
    /// including its close tag.
    fn content_of(&mut self, el: &XmlElem) -> Result<Vec<KitComponent>, Ui5Error> {
        if el.self_closed {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        loop {
            self.skip_ws();
            if self.s[self.i..].starts_with("</") {
                let close_end = self.s[self.i..].find('>').ok_or(Ui5Error::NotAView)? + self.i;
                let close_name = self.s[self.i + 2..close_end].trim().to_string();
                if close_name != el.name {
                    return Err(Ui5Error::NotAView);
                }
                self.i = close_end + 1;
                return Ok(out);
            }
            let child = self.open_tag()?;
            let control = child.name.clone();
            if !UI5_KIT_CONTROLS.iter().any(|(c, _)| *c == control) {
                return Err(Ui5Error::UnsupportedControl(control));
            }
            let grand = self.content_of(&child)?;
            let comp = KitComponent {
                control,
                properties: child.attrs.clone(),
                children: Vec::new(),
            };
            // a leaf control (no aggregation slots) must not carry children
            let tagged: Vec<(String, KitComponent)> = if grand.is_empty() {
                Vec::new()
            } else {
                let slot = default_slot(&comp.control).ok_or_else(|| Ui5Error::BadAggregation {
                    parent: comp.control.clone(),
                    slot: "(default)".into(),
                    child: "(children)".into(),
                })?;
                grand.into_iter().map(|c| (slot.to_string(), c)).collect()
            };
            let comp = place_child(comp, tagged)?;
            out.push(comp);
        }
    }
}

/// Attach parsed children to the parent's declared aggregation slots (a bare
/// list under a content slot keeps the slot name when the parent declares it).
fn place_child(mut parent: KitComponent, kids: Vec<(String, KitComponent)>) -> Result<KitComponent, Ui5Error> {
    let slots = UI5_KIT_CONTROLS
        .iter()
        .find(|(c, _)| *c == parent.control)
        .map(|(_, s)| *s)
        .unwrap_or(&[]);
    for (slot, comp) in kids {
        if !slots.contains(&slot.as_str()) {
            return Err(Ui5Error::BadAggregation {
                parent: parent.control.clone(),
                slot,
                child: comp.control,
            });
        }
        if let Some(entry) = parent.children.iter_mut().find(|(s, _)| s == &slot) {
            entry.1.push(comp);
        } else {
            parent.children.push((slot, vec![comp]));
        }
    }
    Ok(parent)
}

/// The slot a control nests under when written bare inside its parent's
/// default aggregation: `sap.m.Page` content, `sap.m.VBox/HBox` items, etc.
pub fn default_slot(parent_control: &str) -> Option<&'static str> {
    match parent_control {
        "sap.m.Page" => Some("content"),
        "sap.m.Panel" => Some("content"),
        "sap.m.VBox" | "sap.m.HBox" | "sap.m.List" => Some("items"),
        "sap.m.Table" => Some("items"),
        _ => None,
    }
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod bl4829_tests {
    use super::*;

    // -- row 344: ABAP runtime ------------------------------------------

    /// Row 344: a straight-line report computes and writes its result.
    #[test]
    fn bl4829_abap_report_computes_and_writes() {
        let src = "\
DATA lv_total TYPE i.\n\
lv_total = 120.\n\
ADD 30 TO lv_total.\n\
WRITE lv_total.\n\
WRITE 'done'.\n";
        let out = run_abap_source(src).expect("report runs");
        assert_eq!(out.lines, vec!["150", "done"]);
        assert_eq!(out.vars.get("total"), Some(&AbapRuntime::Num(150.0)));
    }

    /// Row 344: IF/ELSE branches on the runtime value; MOVE copies variables.
    #[test]
    fn bl4829_abap_if_else_takes_the_right_branch() {
        let src = "\
DATA lv_qty TYPE i.\n\
DATA lv_label TYPE string.\n\
lv_qty = 5.\n\
IF lv_qty > 3\n\
  MOVE 'many' TO lv_label.\n\
ELSE\n\
  MOVE 'few' TO lv_label.\n\
ENDIF\n\
WRITE lv_label.\n";
        let out = run_abap_source(src).expect("report runs");
        assert_eq!(out.lines, vec!["many"]);
        let src2 = src.replace("lv_qty = 5.", "lv_qty = 1.");
        let out2 = run_abap_source(&src2).expect("report runs");
        assert_eq!(out2.lines, vec!["few"]);
    }

    /// Row 344: the sandbox stops a runaway program at the step limit.
    #[test]
    fn bl4829_abap_sandbox_enforces_the_step_limit() {
        // 20_000 WRITEs would need 20_000 steps > ABAP_STEP_LIMIT
        let mut src = String::new();
        for _ in 0..(ABAP_STEP_LIMIT + 10) {
            src.push_str("WRITE 'x'.\n");
        }
        assert_eq!(run_abap_source(&src), Err(AbapError::StepLimit));
    }

    /// Row 344: reading an undeclared variable is rejected, not defaulted.
    #[test]
    fn bl4829_abap_unknown_variable_rejected() {
        let src = "WRITE lv_ghost.\n";
        assert_eq!(
            run_abap_source(src),
            Err(AbapError::UnknownVariable("ghost".into()))
        );
    }

    // -- row 347: Fiori/UI5 view loader ---------------------------------

    const VIEW: &str = r##"<mvc:View xmlns:mvc="sap.ui.core.mvc">
  <sap.m.Page title="Orders">
    <sap.m.VBox>
      <sap.m.Text text="&lt;b&gt;Hello&lt;/b&gt;" />
      <sap.m.Button text="Submit" />
    </sap.m.VBox>
    <sap.m.List>
      <sap.m.StandardListItem title="Order 42" />
    </sap.m.List>
  </sap.m.Page>
</mvc:View>"##;

    /// Row 347: a valid view compiles to a kit tree with the right slots.
    #[test]
    fn bl4829_ui5_view_compiles_to_kit_components() {
        let root = load_ui5_view(VIEW).expect("view loads");
        assert_eq!(root.control, "sap.m.Page");
        assert_eq!(root.properties.get("title").map(String::as_str), Some("Orders"));
        let slots: Vec<&str> = root.children.iter().map(|(s, _)| s.as_str()).collect();
        assert!(slots.contains(&"content"), "page content slot: {slots:?}");
        let content = &root.children.iter().find(|(s, _)| s == "content").unwrap().1;
        assert_eq!(content.len(), 2, "VBox and List in content");
        let vbox_json = content[0].to_json();
        assert_eq!(vbox_json["control"], "sap.m.VBox");
        // the escaped text entity reached the property decoded
        let items = &content[0].children[0].1;
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].properties.get("text").map(String::as_str), Some("<b>Hello</b>"));
    }

    /// Row 347: a control the kit does not support is rejected by name.
    #[test]
    fn bl4829_ui5_view_rejects_unsupported_controls() {
        let bad = VIEW.replace("sap.m.Button", "sap.f.FancyTile");
        assert_eq!(
            load_ui5_view(&bad),
            Err(Ui5Error::UnsupportedControl("sap.f.FancyTile".into()))
        );
    }

    /// Row 347: a control outside its parent's declared slots is rejected —
    /// a Button has no aggregations, so nesting a Text inside it is invalid.
    #[test]
    fn bl4829_ui5_view_rejects_bad_aggregation() {
        let bad = "<mvc:View xmlns:mvc=\"sap.ui.core.mvc\">
  <sap.m.Button>
    <sap.m.Text text=\"nope\" />
  </sap.m.Button>
</mvc:View>";
        assert_eq!(
            load_ui5_view(bad),
            Err(Ui5Error::BadAggregation {
                parent: "sap.m.Button".into(),
                slot: "(default)".into(),
                child: "(children)".into(),
            })
        );
        let _ = default_slot("sap.m.VBox");
    }

    /// Row 347: a non-view document is rejected.
    #[test]
    fn bl4829_ui5_non_view_rejected() {
        assert_eq!(load_ui5_view("<root/>"), Err(Ui5Error::NotAView));
    }
}
