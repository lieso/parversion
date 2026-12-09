use serde_json::{Map, Value};

use crate::data_node::{DataNodeFields, FieldValue};
use crate::prelude::*;

#[derive(Clone, Debug)]
pub struct Json {
    pub network_name: Option<String>,
    pub key: Option<String>,
    pub value: Option<Value>,
    pub children: Vec<Json>,
}

impl Json {
    pub fn get_element_name(&self) -> String {
        self.network_name
            .clone()
            .or_else(|| self.key.clone())
            .unwrap_or_default()
    }

    pub fn from_serde_map(map: Map<String, Value>) -> Self {
        if map.len() == 1 {
            let (key, val) = map.into_iter().next().unwrap();

            match val {
                Value::Object(obj) => {
                    let children = obj
                        .iter()
                        .map(|(inner_key, inner_val)| {
                            let mut map = Map::new();
                            map.insert(inner_key.clone(), inner_val.clone());

                            Self::from_serde_map(map)
                        })
                        .collect();

                    Self {
                        network_name: Some(key.clone()),
                        key: None,
                        value: None,
                        children,
                    }
                }
                Value::Array(arr) => {
                    let mut objects = Vec::new();
                    let mut scalars = Vec::new();

                    for element in arr {
                        match element {
                            Value::Object(map) => objects.push(map),
                            other => scalars.push(other),
                        }
                    }

                    let children = objects
                        .into_iter()
                        .map(|obj| {
                            let mut map = Map::new();
                            map.insert(key.clone(), serde_json::Value::Object(obj));

                            Self::from_serde_map(map)
                        })
                        .collect();

                    if scalars.is_empty() {
                        Self {
                            network_name: None,
                            key: None,
                            value: None,
                            children,
                        }
                    } else {
                        Self {
                            network_name: None,
                            key: Some(key.clone()),
                            value: Some(Value::Array(scalars)),
                            children,
                        }
                    }
                }
                scalar => Self {
                    network_name: None,
                    key: Some(key.clone()),
                    value: Some(scalar.clone()),
                    children: Vec::new(),
                },
            }
        } else {
            let children = map
                .iter()
                .map(|(key, value)| {
                    let mut map = Map::new();
                    map.insert(key.clone(), value.clone());

                    Self::from_serde_map(map)
                })
                .collect();

            Self {
                network_name: None,
                key: None,
                value: None,
                children,
            }
        }
    }

    pub fn get_network_name(&self) -> String {
        self.network_name.clone().unwrap_or(String::new())
    }

    pub fn to_string(&self) -> String {
        if let Some(network_name) = self.network_name.clone() {
            if let Some(key) = &self.key {
                format!(
                    "{{ {}: {{ {}: {} }} }}",
                    network_name,
                    key,
                    self.value
                        .clone()
                        .unwrap_or(Value::String("null".to_string()))
                )
            } else {
                format!("{{ {}: {{}} }}", network_name)
            }
        } else {
            if let Some(key) = &self.key {
                format!(
                    "{{ {}: {} }}",
                    key,
                    self.value
                        .clone()
                        .unwrap_or(Value::String("null".to_string()))
                )
            } else {
                String::from("null")
            }
        }
    }

    pub fn get_description(&self) -> String {
        self.to_string()
    }

    pub fn get_fields(&self) -> DataNodeFields {
        let mut fields = DataNodeFields::new();

        if let Some(key) = &self.key {
            let field_value = Self::serde_value_to_field_value(&self.value.clone().unwrap());

            fields.insert(key.clone(), field_value);
        }

        fields
    }

    fn serde_value_to_field_value(value: &Value) -> FieldValue {
        match value {
            Value::String(s) => FieldValue::Text(s.clone()),
            Value::Number(n) => match n.as_f64() {
                Some(f) => FieldValue::Float(f),
                None => FieldValue::Text(n.to_string()),
            },
            Value::Bool(b) => FieldValue::Bool(*b),
            Value::Null => FieldValue::Text("null".to_string()),
            other => FieldValue::Text(other.to_string()),
        }
    }

    pub fn get_hash(&self) -> Hash {
        let item = match (&self.network_name, &self.key) {
            (Some(name), _) => format!("named:{}", name),
            (None, Some(key)) => format!("leaf:{}", key),
            (None, None) => "container".to_string(),
        };

        let mut hash = Hash::from_items(vec![item]);
        hash.finalize();

        hash
    }

    pub fn get_attribute_value(&self, attribute: &str) -> Option<String> {
        self.children
            .iter()
            .find(|c| c.network_name.is_none() && c.key.as_deref() == Some(attribute))
            .and_then(|c| c.value.as_ref())
            .map(|v| match v {
                Value::String(s) => s.clone(),
                Value::Null => "null".to_string(),
                other => other.to_string(),
            })
    }
}
