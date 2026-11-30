//! Reads an OpenAPI 3.0 or 3.1 document and writes a client module (P5.2).
//!
//! The output depends only on the document: operations are in order of path and method, types in
//! order of name, and fields in the document's order. Only types that an operation uses are
//! written. What cannot be expressed is reported with its place in the document and becomes
//! `json.Value`, or the operation is left out.

mod names;

use names::{literal, pascal, snake};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write;

/// The generated module.
pub struct Client {
    pub source: String,
    pub functions: usize,
    /// Structs and enums.
    pub types: usize,
    pub warnings: Vec<String>,
}

/// How a value is written in a path, query or header.
#[derive(Clone, PartialEq)]
enum Text {
    Str,
    Number,
    Bool,
    /// A type with a string form (`JsonString`).
    Form,
    List(Box<Text>),
    /// Not possible.
    No,
}

#[derive(Clone)]
struct Type {
    name: String,
    optional: bool,
    text: Text,
}

impl Type {
    fn new(name: impl Into<String>, text: Text) -> Type {
        Type { name: name.into(), optional: false, text }
    }

    fn any() -> Type {
        Type::new("json.Value", Text::No)
    }

    fn shown(&self) -> String {
        // `json.Value` has a null of its own.
        if self.optional && self.name != "json.Value" { format!("{}?", self.name) } else { self.name.clone() }
    }
}

struct Generator<'a> {
    doc: &'a Value,
    /// Names of types, and of variants, which are in scope everywhere.
    taken: HashSet<String>,
    components: HashMap<String, String>,
    /// Component schemas that have been turned into types, or are being turned into one.
    done: HashMap<String, Type>,
    types: BTreeMap<String, String>,
    /// For each struct, the members that may be missing but not null.
    omit: HashMap<String, Vec<String>>,
    warnings: Vec<String>,
    warned: BTreeSet<String>,
}

/// Generate a client. `source` is where the document came from, for the comment at the top, and
/// `command` writes the module again.
pub fn generate(document: &str, command: &str) -> Result<Client, String> {
    let doc: Value = serde_json::from_str(document).map_err(|e| format!("the document is not JSON: {e}"))?;
    match doc["openapi"].as_str() {
        Some(v) if v.starts_with("3.0") || v.starts_with("3.1") => {}
        Some(v) => return Err(format!("OpenAPI {v} is not supported; 3.0 and 3.1 are")),
        None if doc["swagger"].is_string() => {
            return Err("this is a Swagger 2.0 document; OpenAPI 3.0 and 3.1 are supported".into());
        }
        None => return Err("this is not an OpenAPI document: it has no `openapi` version".into()),
    }
    let mut g = Generator {
        doc: &doc,
        taken: HashSet::new(),
        components: HashMap::new(),
        done: HashMap::new(),
        types: BTreeMap::new(),
        omit: HashMap::new(),
        warnings: Vec::new(),
        warned: BTreeSet::new(),
    };
    if let Some(schemas) = doc["components"]["schemas"].as_object() {
        let mut keys: Vec<&String> = schemas.keys().collect();
        keys.sort();
        for key in keys {
            // Fastify calls its schemas `def-0`, `def-1` and so on, and titles them with their names.
            let numbered = key.strip_prefix("def-").is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()));
            let title = schemas[key]["title"].as_str().filter(|_| numbered);
            let name = g.fresh(pascal(title.unwrap_or(key)));
            g.components.insert(key.clone(), name);
        }
    }
    let functions = g.functions();
    let mut body = String::new();
    for text in g.types.values().chain(&functions) {
        body.push('\n');
        body.push_str(text);
    }
    let title = doc["info"]["title"].as_str().unwrap_or("an API").replace(['\n', '\r'], " ");
    let mut source = format!("# A client for {title}. Generated: change the API, then run\n#   {command}\n\n");
    for (module, import) in [
        ("datetime.", "import datetime"),
        ("client.", "import fang.api as client"),
        ("http.", "import http"),
        ("json.", "import json"),
        ("uuid.", "import uuid"),
    ] {
        if uses(&body, module) {
            let _ = writeln!(source, "{import}");
        }
    }
    source.push_str(&body);
    Ok(Client { source, functions: functions.len(), types: g.types.len(), warnings: g.warnings })
}

/// Whether code (not docstrings or strings, which are on lines of their own) names a module.
fn uses(body: &str, module: &str) -> bool {
    body.lines().filter(|l| !l.trim_start().starts_with("\"\"\"")).any(|line| {
        line.match_indices(module).any(|(at, _)| {
            !line[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '.')
                && line[..at].matches('"').count() % 2 == 0
        })
    })
}

/// A part of a path in the document, as a JSON pointer has it.
fn pointer(part: &str) -> String {
    part.replace('~', "~0").replace('/', "~1")
}

fn docstring(text: &str, indent: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    if line.is_empty() {
        return String::new();
    }
    let line = line.replace('\\', "\\\\").replace('"', "\\\"");
    format!("{indent}\"\"\"{line}\"\"\"\n")
}

fn is_null(schema: &Value) -> bool {
    // The last is how apispec writes a null.
    schema["type"] == "null"
        || schema["nullable"] == true
            && schema["type"] == "object"
            && schema["properties"].is_null()
            && schema["allOf"].is_null()
        || schema["enum"].as_array().is_some_and(|e| e.len() == 1 && e[0].is_null())
}

impl<'a> Generator<'a> {
    fn fresh(&mut self, name: String) -> String {
        let mut unique = name.clone();
        let mut n = 2;
        while !self.taken.insert(unique.clone()) {
            unique = format!("{name}{n}");
            n += 1;
        }
        unique
    }

    fn warn(&mut self, path: &str, message: &str) {
        let text = format!("{path}: {message}");
        if self.warned.insert(text.clone()) {
            self.warnings.push(text);
        }
    }

    /// What a `$ref` names, following references to references.
    fn resolve(&mut self, value: &'a Value, path: &str) -> &'a Value {
        let mut value = value;
        for _ in 0..32 {
            let Some(reference) = value["$ref"].as_str() else { return value };
            match reference.strip_prefix('#').and_then(|p| self.doc.pointer(p)) {
                Some(found) => value = found,
                None => {
                    self.warn(path, &format!("`{reference}` is not in this document"));
                    return &Value::Null;
                }
            }
        }
        self.warn(path, "the reference refers to itself");
        &Value::Null
    }

    // ---- types ------------------------------------------------------------------------------

    /// The type of a schema. `hint` names the type if it has no name of its own.
    fn schema(&mut self, schema: &'a Value, path: &str, hint: &str) -> Type {
        let nullable = schema["nullable"] == true;
        let mut ty = self.schema_inner(schema, path, hint);
        ty.optional |= nullable;
        ty
    }

    fn schema_inner(&mut self, schema: &'a Value, path: &str, hint: &str) -> Type {
        if let Some(reference) = schema["$ref"].as_str() {
            return self.reference(schema, reference, path, hint);
        }
        if let Some(all) = schema["allOf"].as_array() {
            if let ([one], None) = (all.as_slice(), schema["properties"].as_object()) {
                return self.schema(one, &format!("{path}/allOf/0"), hint);
            }
            if let Some(object) = self.object(schema, path, 0) {
                return self.structure(&object, schema, path, hint, false);
            }
            self.warn(path, "`allOf` is supported for objects only; using `json.Value`");
            return Type::any();
        }
        for key in ["oneOf", "anyOf"] {
            if let Some(branches) = schema[key].as_array() {
                return self.union(schema, key, branches, path, hint);
            }
        }
        if schema["const"].is_string() {
            return self.string_enum(&[schema["const"].as_str().unwrap_or("")], schema, path, hint);
        }
        if let Some(values) = schema["enum"].as_array() {
            return self.enumeration(values, schema, path, hint);
        }
        let mut optional = false;
        let kind = match &schema["type"] {
            Value::String(t) => t.as_str(),
            Value::Array(types) => {
                let names: Vec<&str> = types.iter().filter_map(Value::as_str).filter(|t| *t != "null").collect();
                optional = names.len() < types.len();
                match *names.as_slice() {
                    [one] => one,
                    _ => {
                        self.warn(path, "several types are not supported; using `json.Value`");
                        return Type::any();
                    }
                }
            }
            _ if schema["properties"].is_object() => "object",
            _ if schema["items"].is_object() => "array",
            _ => return Type::any(),
        };
        let mut ty = self.plain(kind, schema, path, hint);
        ty.optional |= optional;
        ty
    }

    fn plain(&mut self, kind: &str, schema: &'a Value, path: &str, hint: &str) -> Type {
        match kind {
            "string" => match schema["format"].as_str() {
                Some("date-time") => Type::new("datetime.DateTime", Text::Form),
                Some("date") => Type::new("datetime.Date", Text::Form),
                Some("uuid") => Type::new("uuid.Uuid", Text::Form),
                Some("binary") => {
                    self.warn(path, "binary strings are not supported; using `str`");
                    Type::new("str", Text::Str)
                }
                _ => Type::new("str", Text::Str),
            },
            "integer" => Type::new("int", Text::Number),
            "number" => Type::new("float", Text::Number),
            "boolean" => Type::new("bool", Text::Bool),
            "array" => {
                if let Some(items) = schema["prefixItems"].as_array().filter(|i| i.len() > 1) {
                    let types: Vec<String> = items
                        .iter()
                        .enumerate()
                        .map(|(i, s)| {
                            self.schema(s, &format!("{path}/prefixItems/{i}"), &format!("{hint}{}", i + 1)).shown()
                        })
                        .collect();
                    return Type::new(format!("tuple[{}]", types.join(", ")), Text::No);
                }
                let item = match &schema["items"] {
                    Value::Object(_) => self.schema(&schema["items"], &format!("{path}/items"), &format!("{hint}Item")),
                    _ => Type::any(),
                };
                let text = match &item.text {
                    Text::List(_) | Text::No => Text::No,
                    _ if item.optional => Text::No,
                    text => Text::List(Box::new(text.clone())),
                };
                Type::new(format!("list[{}]", item.shown()), text)
            }
            "object" => {
                if let Some(object) = self.object(schema, path, 0).filter(|o| !o.properties.is_empty()) {
                    if schema["additionalProperties"].is_object() {
                        self.warn(path, "members beyond `properties` are dropped");
                    }
                    return self.structure(&object, schema, path, hint, false);
                }
                if schema["additionalProperties"].as_object().is_some_and(|o| !o.is_empty()) {
                    let values = &schema["additionalProperties"];
                    let item = self.schema(values, &format!("{path}/additionalProperties"), &format!("{hint}Value"));
                    return Type::new(format!("dict[str, {}]", item.shown()), Text::No);
                }
                Type::any()
            }
            "null" => Type::any(),
            other => {
                self.warn(path, &format!("the type `{other}` is not known; using `json.Value`"));
                Type::any()
            }
        }
    }

    fn reference(&mut self, schema: &'a Value, reference: &str, path: &str, hint: &str) -> Type {
        let Some(key) = reference.strip_prefix("#/components/schemas/").filter(|k| !k.contains('/')) else {
            let found = self.resolve(schema, path);
            return if found["$ref"].is_null() { self.schema(found, path, hint) } else { Type::any() };
        };
        let key = key.replace("~1", "/").replace("~0", "~");
        if let Some(ty) = self.done.get(&key) {
            return ty.clone();
        }
        let Some(name) = self.components.get(&key).cloned() else {
            self.warn(path, &format!("`{reference}` is not in this document; using `json.Value`"));
            return Type::any();
        };
        let found = &self.doc["components"]["schemas"][key.as_str()];
        // A type that contains itself finds this entry. It is right for a struct; for anything
        // else, the type has no name to refer to itself by.
        self.done.insert(key.clone(), if is_object(found) { Type::new(&name, Text::No) } else { Type::any() });
        let ty = self.schema(found, &format!("#/components/schemas/{}", pointer(&key)), &name);
        self.done.insert(key, ty.clone());
        ty
    }

    fn enumeration(&mut self, values: &'a [Value], schema: &'a Value, path: &str, hint: &str) -> Type {
        let optional = values.iter().any(Value::is_null);
        let rest: Vec<&Value> = values.iter().filter(|v| !v.is_null()).collect();
        let strings: Vec<&str> = rest.iter().filter_map(|v| v.as_str()).collect();
        let mut ty = if strings.len() == rest.len() && !rest.is_empty() {
            self.string_enum(&strings, schema, path, hint)
        } else if !rest.is_empty() && rest.iter().all(|v| v.is_i64()) {
            Type::new("int", Text::Number)
        } else if !rest.is_empty() && rest.iter().all(|v| v.is_boolean()) {
            Type::new("bool", Text::Bool)
        } else {
            self.warn(path, "this `enum` is not of strings or whole numbers; using `json.Value`");
            Type::any()
        };
        ty.optional = optional;
        ty
    }

    /// The name of a type made from a schema: its component's, or one made from where it is.
    fn type_name(&mut self, hint: &str, path: &str) -> String {
        let component = path.strip_prefix("#/components/schemas/").and_then(|p| p.split('/').next());
        let component = component.and_then(|c| self.components.get(&c.replace("~1", "/").replace("~0", "~")));
        if component.is_some_and(|c| c == hint) && !self.types.contains_key(hint) {
            return hint.to_string();
        }
        self.fresh(pascal(hint))
    }

    fn string_enum(&mut self, values: &[&str], schema: &'a Value, path: &str, hint: &str) -> Type {
        let at = format!("at {path}");
        if let Some(done) = self.done.get(&at) {
            return done.clone();
        }
        let name = self.type_name(hint, path);
        let mut variants: Vec<(String, &str)> = Vec::new();
        for value in values {
            if variants.iter().any(|(_, v)| v == value) {
                continue;
            }
            let base = if value.is_empty() { "Empty".to_string() } else { pascal(value) };
            let mut variant = base.clone();
            let mut n = 2;
            while variants.iter().any(|(v, _)| *v == variant) {
                variant = format!("{base}{n}");
                n += 1;
            }
            variants.push((variant, value));
        }
        let mut out = format!("@derive(Eq, Hash)\npub enum {name}:\n");
        out.push_str(&docstring(schema["description"].as_str().unwrap_or(""), "    "));
        for (variant, _) in &variants {
            let _ = writeln!(out, "    {variant}");
        }
        let _ =
            write!(out, "\nimpl JsonString for {name}:\n    def to_json_string(self) -> str:\n        match self:\n");
        for (variant, value) in &variants {
            let _ = writeln!(out, "            case {variant}: return {}", literal(value));
        }
        let _ = write!(out, "\n    def from_json_string(text: str) -> Result[{name}, str]:\n        match text:\n");
        for (variant, value) in &variants {
            let _ = writeln!(out, "            case {}: return Ok({name}.{variant})", literal(value));
        }
        let expected = variants.iter().map(|(_, v)| format!("\"{v}\"")).collect::<Vec<_>>().join(", ");
        let _ = writeln!(out, "            case _: return Err({})", literal(&format!("expected one of {expected}")));
        self.types.insert(name.clone(), out);
        self.done.insert(at, Type::new(&name, Text::Form));
        Type::new(name, Text::Form)
    }

    fn union(&mut self, schema: &'a Value, key: &str, branches: &'a [Value], path: &str, hint: &str) -> Type {
        let rest: Vec<(usize, &'a Value)> = branches.iter().enumerate().filter(|(_, b)| !is_null(b)).collect();
        let optional = rest.len() < branches.len();
        if let [(index, one)] = rest.as_slice() {
            let mut ty = self.schema(one, &format!("{path}/{key}/{index}"), hint);
            ty.optional |= optional;
            return ty;
        }
        let mut ty = match schema["discriminator"]["propertyName"].as_str() {
            Some(property) => self.tagged(schema, property, &rest, key, path, hint),
            None => {
                // drf-spectacular: an enum, or `""` (a blank choice).
                let values = self.string_values(&rest, path);
                if let Some(values) = values {
                    self.string_enum(&values, schema, path, hint)
                } else {
                    self.warn(path, &format!("`{key}` without a discriminator is not supported; using `json.Value`"));
                    Type::any()
                }
            }
        };
        ty.optional |= optional;
        ty
    }

    /// The strings of a union of string enums.
    fn string_values(&mut self, branches: &[(usize, &'a Value)], path: &str) -> Option<Vec<&'a str>> {
        let mut out = Vec::new();
        for (_, branch) in branches {
            let branch = self.resolve(branch, path);
            match (&branch["enum"], &branch["const"]) {
                (Value::Array(values), _) => {
                    for value in values.iter().filter(|v| !v.is_null()) {
                        out.push(value.as_str()?);
                    }
                }
                (_, Value::String(value)) => out.push(value),
                _ => return None,
            }
        }
        (!out.is_empty()).then_some(out)
    }

    /// `oneOf` with a discriminator.
    ///
    /// When the JSON is what `@derive(Json)` gives an enum (`type`, with the variant's name), that.
    /// Otherwise the value is `json.Value` where it is used, with an enum, a function from the
    /// value to it, and a method back.
    fn tagged(
        &mut self,
        schema: &'a Value,
        property: &str,
        branches: &[(usize, &'a Value)],
        key: &str,
        path: &str,
        hint: &str,
    ) -> Type {
        let mut cases: Vec<(String, &'a Value, String)> = Vec::new();
        for (index, branch) in branches {
            let place = format!("{path}/{key}/{index}");
            let found = self.resolve(branch, &place);
            let reference = branch["$ref"].as_str();
            let mapped: Vec<String> = schema["discriminator"]["mapping"]
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(_, to)| to.as_str().is_some() && to.as_str() == reference)
                .map(|(tag, _)| tag.clone())
                .collect();
            let tag = self.object(found, &place, 0).and_then(|o| o.properties.get(property).map(|p| p.0)).cloned();
            let fixed: Vec<String> = match &tag {
                Some(tag) if tag["const"].is_string() => vec![tag["const"].as_str().unwrap_or("").into()],
                Some(tag) => {
                    tag["enum"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
                }
                None => Vec::new(),
            };
            let implied = reference.and_then(|r| r.rsplit('/').next()).map(str::to_string);
            let tags = if !mapped.is_empty() {
                mapped
            } else if !fixed.is_empty() {
                fixed
            } else {
                implied.into_iter().collect()
            };
            if tags.is_empty() {
                self.warn(&place, &format!("no value of `{property}` says that it is this one; using `json.Value`"));
                return Type::any();
            }
            cases.extend(tags.into_iter().map(|tag| (tag, *branch, place.clone())));
        }
        let name = self.type_name(hint, path);
        if property == "type"
            && let Some(variants) = self.native_variants(&cases, &name)
        {
            let mut out = format!("@derive(Json)\npub enum {name}:\n");
            for (variant, fields) in variants {
                let fields = if fields.is_empty() { String::new() } else { format!("({})", fields.join(", ")) };
                let _ = writeln!(out, "    {variant}{fields}");
            }
            self.types.insert(name.clone(), out);
            return Type::new(name, Text::No);
        }
        let mut out = format!("pub enum {name}:\n");
        let function = snake(&format!("as_{name}"));
        let mut read = String::new();
        let mut write = String::new();
        let mut used = HashSet::new();
        for (case, (tag, branch, place)) in cases.iter().enumerate() {
            let ty = self.schema(branch, place, &format!("{name}{}", pascal(tag)));
            let base = format!("Is{}", pascal(tag));
            let mut variant = base.clone();
            let mut n = 2;
            while !used.insert(variant.clone()) {
                variant = format!("{base}{n}");
                n += 1;
            }
            let _ = writeln!(out, "    {variant}(value: {})", ty.shown());
            let _ = writeln!(
                read,
                "        case Some({}): return Ok({name}.{variant}(json.decode[{}](json.encode(value))?))",
                literal(tag),
                ty.shown()
            );
            let _ = writeln!(
                write,
                "            case {variant}(value{case}): return client.value(json.encode(value{case}))"
            );
        }
        let _ = write!(
            out,
            "\npub def {function}(value: json.Value) -> Result[{name}, json.JsonError]:\n    \"\"\"Which one a value is.\"\"\"\n    match value[{}].as_str():\n{read}        case _: return Err(json.JsonError({}, {}))\n",
            literal(property),
            literal(property),
            literal("not one of the values it can have")
        );
        let _ = write!(out, "\nimpl {name}:\n    def to_value(self) -> json.Value:\n        match self:\n{write}");
        self.types.insert(name.clone(), out);
        self.warn(path, &format!("a value here is `json.Value`; `{function}` tells which `{name}` it is"));
        Type::any()
    }

    /// The variants of an enum whose derived JSON is what the document says.
    fn native_variants(
        &mut self,
        cases: &[(String, &'a Value, String)],
        name: &str,
    ) -> Option<Vec<(String, Vec<String>)>> {
        let mut objects = Vec::new();
        for (tag, branch, place) in cases {
            let found = self.resolve(branch, place);
            let object = self.object(found, place, 0)?;
            if pascal(tag) != *tag || cases.iter().filter(|(t, ..)| t == tag).count() > 1 {
                return None;
            }
            for (property, _) in object.properties.iter().filter(|(p, _)| *p != "type") {
                if snake(property) != *property {
                    return None;
                }
            }
            objects.push((tag, place, object));
        }
        let mut variants = Vec::new();
        for (tag, place, object) in objects {
            let mut fields = Vec::new();
            for (property, (schema, _)) in object.properties.iter().filter(|(p, _)| *p != "type") {
                let place = format!("{place}/properties/{}", pointer(property));
                let mut ty = self.schema(schema, &place, &format!("{name}{}", pascal(property)));
                ty.optional |= !object.required.contains(property);
                fields.push(format!("{property}: {}", ty.shown()));
            }
            variants.push((tag.clone(), fields));
        }
        Some(variants)
    }

    /// The members of an object schema, with those of everything in its `allOf`.
    fn object(&mut self, schema: &'a Value, path: &str, depth: usize) -> Option<Object<'a>> {
        if depth > 16 {
            self.warn(path, "`allOf` includes itself");
            return None;
        }
        let schema = self.resolve(schema, path);
        let mut out = Object::default();
        for (i, part) in schema["allOf"].as_array().into_iter().flatten().enumerate() {
            let place = format!("{path}/allOf/{i}");
            let part = self.object(part, &place, depth + 1)?;
            out.properties.extend(part.properties);
            out.required.extend(part.required);
        }
        for (name, property) in schema["properties"].as_object().into_iter().flatten() {
            out.properties.insert(name.clone(), (property, format!("{path}/properties/{}", pointer(name))));
        }
        out.required
            .extend(schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string));
        is_object(schema).then_some(out)
    }

    /// A struct for an object. `input` is whether it is for a request only.
    fn structure(&mut self, object: &Object<'a>, schema: &'a Value, path: &str, hint: &str, input: bool) -> Type {
        // A schema met twice is one type: a request's and an answer's share their members' types.
        let at = format!("at {path}");
        if let Some(done) = self.done.get(&at).filter(|_| !input) {
            return done.clone();
        }
        let name = if input { self.fresh(format!("{hint}Input")) } else { self.type_name(hint, path) };
        let mut required = Vec::new();
        let mut rest = Vec::new();
        let mut used = HashSet::new();
        let mut omit = Vec::new();
        for (property, (schema, place)) in &object.properties {
            if self.resolve(schema, place)[if input { "readOnly" } else { "writeOnly" }] == true {
                continue;
            }
            let ty = self.schema(schema, place, &format!("{hint}{}", pascal(property)));
            let mut field = snake(property);
            while !used.insert(field.clone()) {
                field.push('2');
            }
            let mut line = String::new();
            if field != *property {
                let _ = writeln!(line, "    @json(name={})", literal(property));
            }
            let needed = object.required.contains(property);
            let default = match constant(schema) {
                // A tag with one possible value.
                Some(value) if ty.text == Text::Form => Some(format!("{}.{}", ty.name, pascal(value))),
                _ if needed => None,
                _ => default(&schema["default"], &ty),
            };
            match default {
                Some(default) => {
                    let _ = writeln!(line, "    {field}: {} = {default}", ty.shown());
                    rest.push(line);
                }
                None if needed => {
                    let _ = writeln!(line, "    {field}: {}", ty.shown());
                    required.push(line);
                }
                None if ty.name == "json.Value" => {
                    omit.push(property.clone());
                    let _ = writeln!(line, "    {field}: json.Value = json.Value.Null");
                    rest.push(line);
                }
                None => {
                    if !ty.optional {
                        omit.push(property.clone());
                    }
                    let _ = writeln!(line, "    {field}: {}? = None", ty.name);
                    rest.push(line);
                }
            }
        }
        let mut out = format!("@derive(Json)\npub struct {name}:\n");
        let about = schema["description"].as_str().unwrap_or("");
        out.push_str(&docstring(about, "    "));
        for line in required.iter().chain(&rest) {
            out.push_str(line);
        }
        if required.is_empty() && rest.is_empty() {
            out.push_str("    pass\n");
        }
        self.types.insert(name.clone(), out);
        if !omit.is_empty() {
            self.omit.insert(name.clone(), omit);
        }
        let ty = Type::new(name, Text::No);
        if !input {
            self.done.insert(at, ty.clone());
        }
        ty
    }

    /// The type of a request's body. A struct with members that only answers have, or only
    /// requests have, becomes two.
    fn body(&mut self, schema: &'a Value, path: &str, hint: &str) -> Type {
        let target = self.resolve(schema, path);
        if let Some(object) = self.object(target, path, 0) {
            let differs = object.properties.iter().any(|(_, (s, place))| {
                let s = self.resolve(s, place);
                s["readOnly"] == true || s["writeOnly"] == true
            });
            if differs {
                let key = schema["$ref"].as_str().and_then(|r| r.strip_prefix("#/components/schemas/"));
                let component = key.and_then(|k| self.components.get(k).cloned());
                let path = key.map_or(path.to_string(), |k| format!("#/components/schemas/{k}"));
                let hint = component.unwrap_or_else(|| hint.to_string());
                let key = format!("input {path}");
                if let Some(done) = self.done.get(&key) {
                    return done.clone();
                }
                let object = self.object(target, &path, 0).unwrap_or(object);
                let ty = self.structure(&object, target, &path, &hint, true);
                self.done.insert(key, ty.clone());
                return ty;
            }
        }
        self.schema(schema, path, hint)
    }

    // ---- functions ----------------------------------------------------------------------------

    fn functions(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        let mut used = HashSet::new();
        let doc = self.doc;
        let mut paths: Vec<(&String, &Value)> = doc["paths"].as_object().into_iter().flatten().collect();
        paths.sort_by_key(|(p, _)| *p);
        for (path, item) in paths {
            let item = self.resolve(item, &format!("#/paths/{}", pointer(path)));
            for method in ["get", "post", "put", "patch", "delete", "head", "options"] {
                if item[method].is_object() {
                    out.extend(self.function(path, method, &item[method], &item["parameters"], &mut used));
                }
            }
        }
        out
    }

    /// What every address starts with: the path of the first server.
    fn base(&mut self) -> String {
        let url = self.doc["servers"][0]["url"].as_str().unwrap_or("");
        if url.contains('{') {
            self.warn("#/servers/0/url", "variables are not supported; the address of the page is used");
            return String::new();
        }
        let path = match url.split_once("://") {
            Some((_, rest)) => rest.find('/').map_or("", |at| &rest[at..]),
            None => url,
        };
        path.trim_end_matches('/').to_string()
    }

    fn function(
        &mut self,
        path: &str,
        method: &str,
        operation: &'a Value,
        shared: &'a Value,
        used: &mut HashSet<String>,
    ) -> Option<String> {
        let place = format!("#/paths/{}/{method}", pointer(path));
        let id = match operation["operationId"].as_str() {
            // FastAPI puts the path and the method at the end of every name.
            Some(id) => {
                let tail: String = path.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
                let short = id.strip_suffix(&format!("{tail}_{method}")).filter(|s| !s.is_empty());
                snake(short.unwrap_or(id))
            }
            None => snake(&format!("{method} {}", path.replace(['{', '}'], " "))),
        };
        let mut name = id.clone();
        let mut n = 2;
        while !used.insert(name.clone()) {
            name = format!("{}_{n}", id.trim_end_matches('_'));
            n += 1;
        }
        let hint = pascal(&name);

        let mut taken: HashSet<String> = ["call".to_string(), "item".to_string()].into();
        let mut own = |name: &str| {
            let mut field = snake(name);
            while !taken.insert(field.clone()) {
                field.push('2');
            }
            field
        };
        let (mut needed, mut rest, mut code) = (Vec::new(), Vec::new(), String::new());

        // The operation's own parameters replace those of the path with the same name and place.
        let mut parameters: Vec<(&'a Value, String)> = Vec::new();
        for (list, place) in
            [(shared, place.rsplit_once('/').map_or("", |p| p.0)), (&operation["parameters"], place.as_str())]
        {
            for (i, parameter) in list.as_array().into_iter().flatten().enumerate() {
                let place = format!("{place}/parameters/{i}");
                let parameter = self.resolve(parameter, &place);
                let same = |p: &&Value| p["name"] == parameter["name"] && p["in"] == parameter["in"];
                parameters.retain(|(p, _)| !same(p));
                parameters.push((parameter, place));
            }
        }
        let mut segments: HashMap<String, (String, Text)> = HashMap::new();
        for (parameter, place) in &parameters {
            let Some(wire) = parameter["name"].as_str() else { continue };
            let kind = parameter["in"].as_str().unwrap_or("");
            let required = kind == "path" || parameter["required"] == true;
            if kind == "header" && ["accept", "content-type", "authorization"].contains(&wire.to_lowercase().as_str()) {
                continue;
            }
            if !["path", "query", "header"].contains(&kind) {
                self.warn(place, &format!("the {kind} parameter `{wire}` is left to the browser"));
                continue;
            }
            let schema = &parameter["schema"];
            let ty = self.schema(schema, &format!("{place}/schema"), &format!("{hint}{}", pascal(wire)));
            let list = matches!(ty.text, Text::List(_));
            if ty.text == Text::No || kind != "query" && list {
                self.warn(place, &format!("a {kind} parameter cannot be `{}`", ty.name));
                if required {
                    self.warn(&place_of(place), "left out: it needs a parameter that is not supported");
                    return None;
                }
                continue;
            }
            if list && (parameter["explode"] == false || parameter["style"].as_str().is_some_and(|s| s != "form")) {
                self.warn(place, "a list is sent as a repeated parameter, whatever `style` and `explode` say");
            }
            let field = own(wire);
            match kind {
                "path" => {
                    needed.push(format!("{field}: {}", ty.name));
                    segments.insert(wire.to_string(), (field, ty.text));
                    continue;
                }
                _ if required => needed.push(format!("{field}: {}", ty.name)),
                _ => {
                    let given = default(&schema["default"], &Type { optional: false, ..ty.clone() });
                    match given {
                        // The server's default is the same; sending it changes nothing.
                        Some(value) if list => rest.push(format!("{field}: {} = {value}", ty.name)),
                        _ if list => rest.push(format!("{field}: {} = []", ty.name)),
                        _ => rest.push(format!("{field}: {}? = None", ty.name)),
                    }
                }
            }
            let call = if kind == "query" { "param" } else { "header" };
            let wire = literal(wire);
            match &ty.text {
                Text::List(item) => {
                    let _ = write!(
                        code,
                        "    for item in {field}:\n        call.param({wire}, {})\n",
                        written("item", item)
                    );
                }
                text if required => {
                    let _ = writeln!(code, "    call.{call}({wire}, {})", written(&field, text));
                }
                text => {
                    let _ = write!(
                        code,
                        "    if {field} is not None:\n        call.{call}({wire}, {})\n",
                        written(&field, text)
                    );
                }
            }
        }

        let body_place = format!("{place}/requestBody");
        let body = self.resolve(&operation["requestBody"], &body_place);
        if let Some(content) = body["content"].as_object().filter(|c| !c.is_empty()) {
            let Some((media, found)) = json_content(content) else {
                let kinds = content.keys().cloned().collect::<Vec<_>>().join(", ");
                self.warn(&body_place, &format!("left out: the body is {kinds}, and only JSON is supported"));
                return None;
            };
            let at = format!("{body_place}/content/{}/schema", pointer(media));
            let ty = self.body(&found["schema"], &at, &format!("{hint}Body"));
            let field = own("body");
            let omit = self.omit.get(&ty.name).cloned().unwrap_or_default();
            let omit: Vec<String> = omit.iter().map(|o| literal(o)).collect();
            let omit = if omit.is_empty() { String::new() } else { format!(", omit=[{}]", omit.join(", ")) };
            let required = body["required"] == true || method != "get" && body["required"].is_null() && !ty.optional;
            if required {
                needed.push(format!("{field}: {}", ty.shown()));
                let _ = writeln!(code, "    call.json(json.encode({field}){omit})");
            } else {
                rest.push(format!("{field}: {}? = None", ty.name));
                let _ = write!(code, "    if {field} is not None:\n        call.json(json.encode({field}){omit})\n");
            }
        }

        let (result, read) = self.response(operation, &place, &hint);
        let base = self.base();
        let (start, parts) = self.path(&format!("{base}{path}"), &segments, &place)?;
        needed.extend(rest);
        let mut out = format!("pub def {name}({}) -> Result[{result}, http.Error]:\n", needed.join(", "));
        let about = operation["summary"].as_str().or(operation["description"].as_str()).unwrap_or("");
        out.push_str(&docstring(about, "    "));
        let _ = writeln!(out, "    call = client.request({}, {})", literal(&method.to_uppercase()), literal(&start));
        out.push_str(&parts);
        out.push_str(&code);
        out.push_str(&read);
        Some(out)
    }

    /// The text before a path's first parameter, and the code that adds the rest.
    fn path(
        &mut self,
        path: &str,
        segments: &HashMap<String, (String, Text)>,
        place: &str,
    ) -> Option<(String, String)> {
        let mut pieces = path.split('{');
        let start = pieces.next().unwrap_or("").to_string();
        let mut code = String::new();
        for piece in pieces {
            let (name, then) = piece.split_once('}')?;
            let Some((field, text)) = segments.get(name) else {
                self.warn(place, &format!("left out: the path has `{{{name}}}`, which is not among its parameters"));
                return None;
            };
            let then = if then.is_empty() { String::new() } else { format!(", {}", literal(then)) };
            let _ = writeln!(code, "    call.segment({}{then})", written(field, text));
        }
        Some((start, code))
    }

    /// What an operation gives, and the code that sends the request and reads the answer.
    fn response(&mut self, operation: &'a Value, place: &str, hint: &str) -> (String, String) {
        let mut found: Vec<(String, &'a Value, String)> = Vec::new();
        let mut empty = false;
        let responses = operation["responses"].as_object();
        let mut codes: Vec<&String> = responses.into_iter().flatten().map(|(c, _)| c).collect();
        codes.sort();
        for code in codes.into_iter().filter(|c| c.starts_with('2')) {
            let at = format!("{place}/responses/{code}");
            let response = self.resolve(&operation["responses"][code.as_str()], &at);
            match response["content"].as_object().filter(|c| !c.is_empty()) {
                None => empty = true,
                Some(content) => match json_content(content) {
                    Some((media, value)) => {
                        let at = format!("{at}/content/{}/schema", pointer(media));
                        found.push(("json".into(), &value["schema"], at));
                    }
                    None if content.keys().any(|k| k.starts_with("text/")) => {
                        found.push(("text".into(), &Value::Null, at));
                    }
                    None => {
                        let kinds = content.keys().cloned().collect::<Vec<_>>().join(", ");
                        self.warn(&at, &format!("the answer is {kinds}; it is given as `bytes`"));
                        found.push(("bytes".into(), &Value::Null, at));
                    }
                },
            }
        }
        if found.len() > 1 && found.iter().any(|f| f.0 != found[0].0 || f.1 != found[0].1) {
            self.warn(&format!("{place}/responses"), "the successful answers differ; the first one's type is used");
        }
        let Some((kind, schema, at)) = found.into_iter().next() else {
            return ("None".into(), "    _ = call.send()?\n    return Ok(None)\n".into());
        };
        if empty {
            self.warn(
                &format!("{place}/responses"),
                "one of the successful answers is empty, which is read as an error",
            );
        }
        match kind.as_str() {
            "text" => ("str".into(), "    return client.text(call.send()?)\n".into()),
            "bytes" => ("bytes".into(), "    return Ok(call.send()?.body)\n".into()),
            _ => {
                let ty = self.schema(schema, &at, &format!("{hint}Response")).shown();
                let read = match ty.strip_suffix('?') {
                    Some(inner) => format!("decode_optional[{inner}]"),
                    None => format!("decode[{ty}]"),
                };
                (ty, format!("    return client.{read}(call.send()?)\n"))
            }
        }
    }
}

/// The operation that a parameter's place is in.
fn place_of(place: &str) -> String {
    place.rsplit_once("/parameters/").map_or(place, |p| p.0).to_string()
}

#[derive(Default)]
struct Object<'a> {
    /// Each property's schema and where it is.
    properties: ordered::Ordered<(&'a Value, String)>,
    required: HashSet<String>,
}

/// The one value a string schema allows.
fn constant(schema: &Value) -> Option<&str> {
    match (&schema["const"], schema["enum"].as_array().map(Vec::as_slice)) {
        (Value::String(value), _) | (_, Some([Value::String(value)])) => Some(value),
        _ => None,
    }
}

fn is_object(schema: &Value) -> bool {
    schema["type"] == "object"
        || schema["properties"].is_object()
        || schema["allOf"].is_array()
        || schema["type"].as_array().is_some_and(|t| t.contains(&Value::from("object")))
}

fn json_content(content: &Map<String, Value>) -> Option<(&String, &Value)> {
    let base = |k: &str| k.split(';').next().unwrap_or("").trim().to_string();
    content
        .iter()
        .find(|(k, _)| base(k) == "application/json")
        .or_else(|| content.iter().find(|(k, _)| base(k).ends_with("+json")))
        .or_else(|| content.iter().find(|(k, _)| base(k) == "*/*"))
}

/// The expression that writes a value as text.
fn written(value: &str, text: &Text) -> String {
    match text {
        Text::Number => format!("str({value})"),
        Text::Bool => format!("client.flag({value})"),
        Text::Form => format!("{value}.to_json_string()"),
        _ => value.to_string(),
    }
}

/// A schema's `default` as an expression, if it is one that can be written.
fn default(value: &Value, ty: &Type) -> Option<String> {
    Some(match (value, ty.name.as_str()) {
        (Value::Null, _) => return None,
        (Value::Bool(true), "bool") => "True".into(),
        (Value::Bool(false), "bool") => "False".into(),
        (Value::Number(n), "int") if n.is_i64() => n.to_string(),
        (Value::Number(n), "float") => {
            let text = format!("{:?}", n.as_f64()?);
            if text.contains(['e', 'E']) {
                return None;
            }
            text
        }
        (Value::String(s), "str") => literal(s),
        (Value::Array(items), name) if items.is_empty() && name.starts_with("list[") => "[]".into(),
        (Value::Object(items), name) if items.is_empty() && name.starts_with("dict[") => "{}".into(),
        _ => return None,
    })
}

mod ordered {
    /// A map that keeps the order in which its keys were first inserted.
    pub struct Ordered<T>(Vec<(String, T)>);

    impl<T> Default for Ordered<T> {
        fn default() -> Self {
            Ordered(Vec::new())
        }
    }

    impl<T> Ordered<T> {
        pub fn insert(&mut self, key: String, value: T) {
            match self.0.iter_mut().find(|(k, _)| *k == key) {
                Some(slot) => slot.1 = value,
                None => self.0.push((key, value)),
            }
        }

        pub fn get(&self, key: &str) -> Option<&T> {
            self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
        }

        pub fn iter(&self) -> impl Iterator<Item = (&String, &T)> {
            self.0.iter().map(|(k, v)| (k, v))
        }

        pub fn is_empty(&self) -> bool {
            self.0.is_empty()
        }

        pub fn extend(&mut self, other: Ordered<T>) {
            for (key, value) in other.0 {
                self.insert(key, value);
            }
        }
    }

    impl<'m, T> IntoIterator for &'m Ordered<T> {
        type Item = (&'m String, &'m T);
        type IntoIter = std::vec::IntoIter<Self::Item>;

        fn into_iter(self) -> Self::IntoIter {
            self.iter().collect::<Vec<_>>().into_iter()
        }
    }
}
