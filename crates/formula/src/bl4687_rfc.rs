//! BL4687: COVERAGE row 346 - RFC / BAPI compatibility layer.
//!
//! SAP exposes remote functions (RFC) whose stable, documented surfaces are
//! BAPIs: an import/export parameter contract plus structured tables. This
//! module maps that contract onto the formula engine's expression
//! evaluation: an `RfcFunction` declares its parameters, a `BapiCall` is
//! validated against the registered contract, executed through the engine
//! (`eval_str`) and returned as an `RfcResponse` with the BAPI RETURN
//! structure (S success / E error).

use crate::{eval_str, FormulaError, RecordAccess, Type, Value};
use std::collections::HashMap;

// ---------------------------------------------------------------------------
// Function contract (the BAPI metadata)
// ---------------------------------------------------------------------------

/// The direction of an RFC parameter (row 346).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamDirection {
    Import,
    Export,
    Table,
}

/// One parameter of an RFC function contract (row 346).
#[derive(Debug, Clone)]
pub struct RfcParam {
    pub name: String,
    pub direction: ParamDirection,
    /// The engine type of the parameter.
    pub ty: RfcParamType,
    /// Whether the caller must supply it (imports only).
    pub required: bool,
}

/// The engine-level type of an RFC parameter (row 346).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RfcParamType {
    Int,
    Float,
    Text,
    Bool,
}

impl RfcParamType {
    fn check(&self, v: &Value) -> Result<(), FormulaError> {
        let ok = matches!(
            (self, v),
            (RfcParamType::Int, Value::Int(_))
                | (RfcParamType::Float, Value::Float(_) | Value::Int(_))
                | (RfcParamType::Text, Value::Text(_))
                | (RfcParamType::Bool, Value::Bool(_))
                | (_, Value::Null)
        );
        if ok {
            Ok(())
        } else {
            Err(FormulaError::EvalError(format!(
                "RFC parameter type mismatch: expected {self:?}, got {v}"
            )))
        }
    }
}

/// A registered RFC/BAPI function: its name and parameter contract (row 346).
#[derive(Debug, Clone)]
pub struct RfcFunction {
    /// BAPI-style name, e.g. "BAPI_MATERIAL_GET_DETAIL".
    pub name: String,
    /// The formula expression executed per record; `{PARAM}` placeholders
    /// are substituted from the call's import parameters, field refs resolve
    /// against the caller's record.
    pub body: String,
    pub params: Vec<RfcParam>,
}

impl RfcFunction {
    /// Validate the contract: non-empty name, unique parameter names.
    pub fn validate(&self) -> Result<(), FormulaError> {
        if self.name.trim().is_empty() {
            return Err(FormulaError::EvalError(
                "RFC function name is required".into(),
            ));
        }
        let mut seen = std::collections::HashSet::new();
        for p in &self.params {
            if p.name.trim().is_empty() {
                return Err(FormulaError::EvalError(
                    "RFC parameter name is required".into(),
                ));
            }
            if !seen.insert(p.name.to_uppercase()) {
                return Err(FormulaError::EvalError(format!(
                    "duplicate RFC parameter {}",
                    p.name
                )));
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Calls and responses
// ---------------------------------------------------------------------------

/// A parsed RFC/BAPI call: the function name and its import parameters
/// (row 346). Table rows arrive as name -> rows of field values.
#[derive(Debug, Clone)]
pub struct BapiCall {
    pub function: String,
    pub imports: HashMap<String, Value>,
    pub tables: HashMap<String, Vec<HashMap<String, Value>>>,
}

/// The BAPI RETURN structure (row 346): the standard fields every BAPI
/// responds with, mapped to the platform's error model.
#[derive(Debug, Clone)]
pub struct BapiReturn {
    /// S = success, E = error, W = warning, I = information.
    pub type_code: String,
    pub message: String,
}

impl BapiReturn {
    pub fn success(message: &str) -> Self {
        Self {
            type_code: "S".into(),
            message: message.into(),
        }
    }
    pub fn error(message: &str) -> Self {
        Self {
            type_code: "E".into(),
            message: message.into(),
        }
    }
    pub fn is_error(&self) -> bool {
        self.type_code == "E"
    }
}

/// The response of an RFC call (row 346): the export values the body
/// produced plus the RETURN structure.
#[derive(Debug, Clone)]
pub struct RfcResponse {
    pub exports: HashMap<String, Value>,
    pub tables: HashMap<String, Vec<HashMap<String, Value>>>,
    pub return_structure: BapiReturn,
}

fn err_response(msg: &str) -> RfcResponse {
    RfcResponse {
        exports: HashMap::new(),
        tables: HashMap::new(),
        return_structure: BapiReturn::error(msg),
    }
}

/// A registry of RFC functions available to callers (row 346).
#[derive(Debug, Default, Clone)]
pub struct RfcRegistry {
    functions: HashMap<String, RfcFunction>,
}

impl RfcRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a function contract; its contract is validated first.
    pub fn register(&mut self, f: RfcFunction) -> Result<(), FormulaError> {
        f.validate()?;
        self.functions.insert(f.name.to_uppercase(), f);
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&RfcFunction> {
        self.functions.get(&name.to_uppercase())
    }

    /// Execute a BAPI call against the registry (row 346): validate the
    /// imports against the contract, substitute `{PARAM}` placeholders in
    /// the body, evaluate through the real engine and package the value as
    /// the contract's exports.
    pub fn invoke(&self, call: &BapiCall, record: &dyn RecordAccess) -> RfcResponse {
        let Some(f) = self.get(&call.function) else {
            return err_response(&format!("function {} not found", call.function));
        };
        // contract check on imports
        for p in &f.params {
            if p.direction == ParamDirection::Import {
                match call.imports.get(&p.name.to_uppercase()) {
                    None if p.required => {
                        return err_response(&format!(
                            "missing required import parameter {}",
                            p.name
                        ));
                    }
                    Some(v) => {
                        if let Err(e) = p.ty.check(v) {
                            return err_response(&e.to_string());
                        }
                    }
                    None => {}
                }
            }
        }
        // substitute {PARAM} placeholders with literal values
        let mut body = f.body.clone();
        for (k, v) in &call.imports {
            let placeholder = format!("{{{}}}", k.to_uppercase());
            let literal = match v {
                Value::Text(s) => format!("'{}'", s.replace('\'', "''")),
                Value::Int(n) => n.to_string(),
                Value::Float(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                Value::Null => "NULL".to_string(),
                other => other.to_string(),
            };
            body = body.replace(&placeholder, &literal);
        }
        // evaluate through the real engine
        match eval_str(&body, record) {
            Ok(v) => {
                let mut exports = HashMap::new();
                for p in &f.params {
                    if p.direction == ParamDirection::Export {
                        exports.insert(p.name.clone(), v.clone());
                    }
                }
                RfcResponse {
                    exports,
                    tables: call.tables.clone(),
                    return_structure: BapiReturn::success("processed"),
                }
            }
            Err(e) => err_response(&e.to_string()),
        }
    }

    /// Type-check a call against the contract without executing it, the way
    /// a BAPI explorer validates a test call (row 346).
    pub fn check_call_types(&self, call: &BapiCall) -> Result<(), FormulaError> {
        let f = self.get(&call.function).ok_or_else(|| {
            FormulaError::EvalError(format!("function {} not found", call.function))
        })?;
        for p in &f.params {
            if p.direction == ParamDirection::Import {
                if let Some(v) = call.imports.get(&p.name.to_uppercase()) {
                    p.ty.check(v)?;
                } else if p.required {
                    return Err(FormulaError::EvalError(format!(
                        "missing required import parameter {}",
                        p.name
                    )));
                }
            }
        }
        Ok(())
    }
}

/// Build a text import value (helpers for callers bridging into the layer).
pub fn text_value(s: &str) -> Value {
    Value::Text(s.to_string())
}

pub fn int_value(n: i64) -> Value {
    Value::Int(n)
}

/// The engine type a contract type maps to, for callers that bridge into
/// the type checker (row 346).
pub fn engine_type(t: RfcParamType) -> Type {
    match t {
        RfcParamType::Int => Type::Int,
        RfcParamType::Float => Type::Float,
        RfcParamType::Text => Type::Text,
        RfcParamType::Bool => Type::Bool,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record exposing the material number and its stock level.
    struct Rec {
        material: String,
        stock: i64,
    }

    impl RecordAccess for Rec {
        fn get(&self, path: &[&str]) -> Result<Value, FormulaError> {
            match path {
                ["material"] => Ok(Value::Text(self.material.clone())),
                ["stock"] => Ok(Value::Int(self.stock)),
                _ => Err(FormulaError::EvalError(format!("no field {path:?}"))),
            }
        }
    }

    fn registry() -> RfcRegistry {
        let mut r = RfcRegistry::new();
        r.register(RfcFunction {
            name: "BAPI_MATERIAL_GET_DETAIL".into(),
            // {MATERIAL} comes from the call's imports; `stock` resolves
            // against the caller's record through the engine.
            body: "IF(stock > 0, CONCAT({MATERIAL}, ' available'), CONCAT({MATERIAL}, ' out of stock'))".into(),
            params: vec![
                RfcParam {
                    name: "MATERIAL".into(),
                    direction: ParamDirection::Import,
                    ty: RfcParamType::Text,
                    required: true,
                },
                RfcParam {
                    name: "AVAILABILITY".into(),
                    direction: ParamDirection::Export,
                    ty: RfcParamType::Text,
                    required: false,
                },
            ],
        })
        .unwrap();
        r
    }

    // Row 346: a valid BAPI call computes through the engine and returns
    // the export plus a success RETURN.
    #[test]
    fn bl4687_bapi_call_executes_through_the_engine() {
        let reg = registry();
        let mut imports = HashMap::new();
        imports.insert("MATERIAL".to_string(), text_value("FG-100"));
        let call = BapiCall {
            function: "bapi_material_get_detail".into(),
            imports,
            tables: HashMap::new(),
        };
        reg.check_call_types(&call).expect("explorer check");
        let rec = Rec {
            material: "FG-100".into(),
            stock: 5,
        };
        let resp = reg.invoke(&call, &rec);
        assert!(
            !resp.return_structure.is_error(),
            "{:?}",
            resp.return_structure
        );
        let out = resp.exports.get("AVAILABILITY").expect("export");
        match out {
            Value::Text(t) => assert_eq!(t, "FG-100 available"),
            other => panic!("expected text, got {other:?}"),
        }
        // the out-of-stock branch exercises the record-driven evaluation too
        let rec = Rec {
            material: "FG-100".into(),
            stock: 0,
        };
        let resp = reg.invoke(&call, &rec);
        match resp.exports.get("AVAILABILITY").unwrap() {
            Value::Text(t) => assert_eq!(t, "FG-100 out of stock"),
            other => panic!("expected text, got {other:?}"),
        }
    }

    // Row 346: unknown function and bad parameter type map to RETURN-E,
    // the BAPI error convention, instead of panicking.
    #[test]
    fn bl4687_unknown_function_and_type_errors_return_e() {
        let reg = registry();
        let call = BapiCall {
            function: "BAPI_NOPE".into(),
            imports: HashMap::new(),
            tables: HashMap::new(),
        };
        let rec = Rec {
            material: "m".into(),
            stock: 0,
        };
        let resp = reg.invoke(&call, &rec);
        assert!(resp.return_structure.is_error());
        assert!(resp.return_structure.message.contains("not found"));

        let mut imports = HashMap::new();
        imports.insert("MATERIAL".to_string(), int_value(42));
        let call = BapiCall {
            function: "BAPI_MATERIAL_GET_DETAIL".into(),
            imports,
            tables: HashMap::new(),
        };
        let resp = reg.invoke(&call, &rec);
        assert!(
            resp.return_structure.is_error(),
            "type mismatch must be RETURN-E"
        );
        assert!(resp.return_structure.message.contains("type mismatch"));
        assert!(
            reg.check_call_types(&call).is_err(),
            "explorer must reject it too"
        );

        // a missing required import is also RETURN-E
        let call = BapiCall {
            function: "BAPI_MATERIAL_GET_DETAIL".into(),
            imports: HashMap::new(),
            tables: HashMap::new(),
        };
        let resp = reg.invoke(&call, &rec);
        assert!(resp.return_structure.message.contains("missing required"));
    }

    // Row 346: contract validation rejects duplicate parameters and the
    // registry normalises name case.
    #[test]
    fn bl4687_contract_validation_and_case_insensitive_lookup() {
        let bad = RfcFunction {
            name: "BAPI_X".into(),
            body: "1".into(),
            params: vec![
                RfcParam {
                    name: "A".into(),
                    direction: ParamDirection::Import,
                    ty: RfcParamType::Int,
                    required: true,
                },
                RfcParam {
                    name: "a".into(),
                    direction: ParamDirection::Export,
                    ty: RfcParamType::Int,
                    required: false,
                },
            ],
        };
        assert!(
            bad.validate().is_err(),
            "duplicate param (case-insensitive)"
        );

        let mut reg = RfcRegistry::new();
        reg.register(RfcFunction {
            name: "bapi_lower".into(),
            body: "'ok'".into(),
            params: vec![],
        })
        .unwrap();
        assert!(
            reg.get("BAPI_LOWER").is_some(),
            "lookup is case-insensitive"
        );
        assert_eq!(engine_type(RfcParamType::Bool), Type::Bool);
        assert!(
            RfcFunction {
                name: "".into(),
                body: "1".into(),
                params: vec![]
            }
            .validate()
            .is_err(),
            "empty name"
        );
    }
}
