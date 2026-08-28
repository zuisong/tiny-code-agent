use thiserror::Error;

#[derive(Debug, Error)]
pub enum AgentError {
    #[error("{0}")]
    Message(String),
}

pub fn json_schema_for<T: schemars::JsonSchema>() -> serde_json::Value {
    let mut schema = serde_json::to_value(schemars::schema_for!(T)).expect("json schema should serialize");
    sanitize_schema(&mut schema);
    schema
}

fn sanitize_schema(value: &mut serde_json::Value) {
    let defs = value.get("$defs").cloned().unwrap_or(serde_json::Value::Object(Default::default()));
    let defs_map = match defs {
        serde_json::Value::Object(m) => m,
        _ => Default::default(),
    };
    if let serde_json::Value::Object(map) = value {
        map.remove("$schema");
        map.remove("$defs");
        map.remove("definitions");
        map.remove("$id");
        map.remove("title");
        map.remove("$comment");
    }
    sanitize_value(value, &defs_map);
}

fn sanitize_value(v: &mut serde_json::Value, defs: &serde_json::Map<String, serde_json::Value>) {
    match v {
        serde_json::Value::Object(map) => {
            if let Some(ref_str) = map.get("$ref").and_then(|r| r.as_str()).map(|s| s.to_string()) {
                if let Some(target) = ref_str.strip_prefix("#/$defs/").and_then(|name| defs.get(name)) {
                    let replacement = target.clone();
                    *v = replacement;
                    sanitize_value(v, defs);
                    return;
                }
            }
            map.remove("$schema");
            map.remove("title");
            map.remove("$id");
            map.remove("$comment");
            map.remove("$defs");
            map.remove("definitions");
            if let Some(ty) = map.get("type").cloned() {
                if let serde_json::Value::Array(arr) = ty {
                    let non_null: Vec<serde_json::Value> = arr
                        .into_iter()
                        .filter(|t| t != &serde_json::Value::String("null".into()))
                        .collect();
                    if non_null.len() == 1 {
                        map.insert("type".to_string(), non_null.into_iter().next().unwrap());
                    } else if non_null.is_empty() {
                        map.insert("type".to_string(), serde_json::Value::String("null".into()));
                    } else {
                        map.insert("type".to_string(), serde_json::Value::Array(non_null));
                    }
                }
            }
            map.remove("format");
            map.remove("default");
            if let Some(any_of) = map.get("anyOf").cloned() {
                if let serde_json::Value::Array(arr) = any_of {
                    let mut filtered = Vec::new();
                    for item in arr {
                        if item.get("type") == Some(&serde_json::Value::String("null".into())) {
                            continue;
                        }
                        filtered.push(item);
                    }
                    if filtered.len() == 1 {
                        map.remove("anyOf");
                        if let serde_json::Value::Object(inner) = &filtered[0] {
                            for (k, v2) in inner {
                                map.entry(k.clone()).or_insert_with(|| v2.clone());
                            }
                        }
                    } else if filtered.is_empty() {
                        map.remove("anyOf");
                    } else {
                        map.insert("anyOf".to_string(), serde_json::Value::Array(filtered));
                    }
                }
            }
            // Recurse into known schema containers
            if let Some(serde_json::Value::Object(props)) = map.get_mut("properties") {
                let names: Vec<String> = props.keys().cloned().collect();
                for n in names {
                    if let Some(prop) = props.get_mut(&n) {
                        sanitize_value(prop, defs);
                    }
                }
            }
            if let Some(items) = map.get_mut("items") {
                if items.is_object() {
                    sanitize_value(items, defs);
                } else if let serde_json::Value::Array(arr) = items {
                    for it in arr.iter_mut() {
                        sanitize_value(it, defs);
                    }
                }
            }
            if let Some(prefix) = map.get_mut("prefixItems") {
                if let serde_json::Value::Array(arr) = prefix {
                    for it in arr.iter_mut() {
                        sanitize_value(it, defs);
                    }
                }
            }
            for key in ["anyOf", "oneOf", "allOf"] {
                if let Some(serde_json::Value::Array(arr)) = map.get_mut(key) {
                    for it in arr.iter_mut() {
                        sanitize_value(it, defs);
                    }
                }
            }
            if let Some(add) = map.get_mut("additionalProperties") {
                if add.is_object() {
                    sanitize_value(add, defs);
                }
            }
            if map.get("type") == Some(&serde_json::Value::String("object".into()))
                && map.contains_key("properties")
                && !map.contains_key("additionalProperties")
            {
                map.insert("additionalProperties".to_string(), serde_json::Value::Bool(false));
            }
        }
        serde_json::Value::Array(arr) => {
            for item in arr.iter_mut() {
                sanitize_value(item, defs);
            }
        }
        _ => {}
    }
}
