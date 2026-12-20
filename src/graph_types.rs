use crate::records::SourceFileProvenance;
use ontographia_core::com::{CanonicalOntology, Datatype};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphScalar {
    String(String),
    Integer(i64),
    Float(f64),
    Boolean(bool),
}

impl GraphScalar {
    pub fn string(value: impl Into<String>) -> Self {
        Self::String(value.into())
    }

    pub(crate) fn datatype(&self) -> &'static str {
        match self {
            Self::String(_) => "string",
            Self::Integer(_) => "integer",
            Self::Float(_) => "float",
            Self::Boolean(_) => "boolean",
        }
    }
}

pub type GraphProperties = BTreeMap<String, GraphScalar>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphNode {
    pub label: String,
    pub id: String,
    pub properties: GraphProperties,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphEdge {
    pub rel_type: String,
    pub from_label: String,
    pub from_id: String,
    pub to_label: String,
    pub to_id: String,
    pub properties: GraphProperties,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnlinkedReport {
    pub requirements_without_part: Vec<String>,
    pub requirements_without_verifying_analysis: Vec<String>,
    pub parts_without_analysis: Vec<String>,
    pub analyses_without_analyzed_part: Vec<String>,
    pub analyses_without_verified_requirement: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineeringGraph {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub unlinked: UnlinkedReport,
}

pub type MappedGraph = EngineeringGraph;

pub(crate) fn insert_string(properties: &mut GraphProperties, key: &str, value: impl Into<String>) {
    properties.insert(key.to_string(), GraphScalar::String(value.into()));
}

pub(crate) fn insert_optional_string(
    properties: &mut GraphProperties,
    key: &str,
    value: Option<impl Into<String>>,
) {
    if let Some(value) = value {
        insert_string(properties, key, value);
    }
}

pub(crate) fn insert_float(properties: &mut GraphProperties, key: &str, value: f64) {
    properties.insert(key.to_string(), GraphScalar::Float(value));
}

pub(crate) fn insert_optional_float(
    properties: &mut GraphProperties,
    key: &str,
    value: Option<f64>,
) {
    if let Some(value) = value {
        insert_float(properties, key, value);
    }
}

pub(crate) fn insert_integer(properties: &mut GraphProperties, key: &str, value: u64) {
    properties.insert(key.to_string(), GraphScalar::Integer(value as i64));
}

pub(crate) fn insert_optional_bool(
    properties: &mut GraphProperties,
    key: &str,
    value: Option<bool>,
) {
    if let Some(value) = value {
        properties.insert(key.to_string(), GraphScalar::Boolean(value));
    }
}

pub(crate) fn insert_provenance(
    properties: &mut GraphProperties,
    source: &SourceFileProvenance,
    source_identifier: &str,
) {
    insert_string(properties, "source_file", source.file_name.clone());
    insert_string(properties, "source_identifier", source_identifier);
    insert_string(properties, "source_sha256", source.sha256.clone());
}

pub(crate) fn node(label: &str, id: String, mut properties: GraphProperties) -> GraphNode {
    insert_string(&mut properties, "id", id.clone());
    GraphNode {
        label: label.to_string(),
        id,
        properties,
    }
}

pub(crate) fn edge(
    rel_type: &str,
    from_label: &str,
    from_id: &str,
    to_label: &str,
    to_id: &str,
    source: &SourceFileProvenance,
    source_identifier: String,
) -> GraphEdge {
    let mut properties = GraphProperties::new();
    insert_provenance(&mut properties, source, &source_identifier);
    GraphEdge {
        rel_type: rel_type.to_string(),
        from_label: from_label.to_string(),
        from_id: from_id.to_string(),
        to_label: to_label.to_string(),
        to_id: to_id.to_string(),
        properties,
    }
}

pub(crate) fn string_property<'a>(properties: &'a GraphProperties, key: &str) -> Option<&'a str> {
    match properties.get(key) {
        Some(GraphScalar::String(value)) => Some(value.as_str()),
        _ => None,
    }
}

fn node_exists(nodes: &[GraphNode], label: &str, id: &str) -> bool {
    nodes
        .iter()
        .any(|node| node.label == label && node.id == id)
}

pub(crate) fn require_node(nodes: &[GraphNode], label: &str, id: &str) -> Result<(), String> {
    if node_exists(nodes, label, id) {
        Ok(())
    } else {
        Err(format!("mapping references missing {label} node {id}"))
    }
}

fn scalar_matches_datatype(scalar: &GraphScalar, datatype: &Datatype) -> bool {
    matches!(
        (scalar, datatype),
        (GraphScalar::String(_), Datatype::String | Datatype::Iri)
            | (GraphScalar::Integer(_), Datatype::Integer)
            | (GraphScalar::Float(_), Datatype::Float)
            | (GraphScalar::Boolean(_), Datatype::Boolean)
    )
}

pub fn validate_graph_against_ontology(
    graph: &EngineeringGraph,
    ontology: &CanonicalOntology,
) -> Result<(), String> {
    let mut errors = Vec::new();
    for graph_node in &graph.nodes {
        let Some(class) = ontology.resolve_class(&graph_node.label) else {
            errors.push(format!(
                "node label {} is not a LinkML class",
                graph_node.label
            ));
            continue;
        };
        if class.name != graph_node.label {
            errors.push(format!(
                "node label {} does not resolve exactly",
                graph_node.label
            ));
        }
        for property in ontology.properties_for_class(&graph_node.label) {
            match graph_node.properties.get(&property.name) {
                Some(scalar) if scalar_matches_datatype(scalar, &property.datatype) => {}
                Some(scalar) => errors.push(format!(
                    "node {}:{} property {} has datatype {}, expected {:?}",
                    graph_node.label,
                    graph_node.id,
                    property.name,
                    scalar.datatype(),
                    property.datatype
                )),
                None if property.required => errors.push(format!(
                    "node {}:{} misses required property {}",
                    graph_node.label, graph_node.id, property.name
                )),
                None => {}
            }
        }
        for required in ["id", "source_file", "source_identifier", "source_sha256"] {
            match graph_node.properties.get(required) {
                Some(GraphScalar::String(value)) if !value.is_empty() => {}
                _ => errors.push(format!(
                    "node {}:{} misses non-empty provenance property {required}",
                    graph_node.label, graph_node.id
                )),
            }
        }
        if let Some(GraphScalar::String(value)) = graph_node.properties.get("id") {
            if value != &graph_node.id {
                errors.push(format!(
                    "node {}:{} property id is {value}",
                    graph_node.label, graph_node.id
                ));
            }
        }
    }
    for graph_edge in &graph.edges {
        let Some(relationship) = ontology.resolve_relationship(&graph_edge.rel_type) else {
            errors.push(format!(
                "edge type {} is not a LinkML relationship",
                graph_edge.rel_type
            ));
            continue;
        };
        if relationship.from_class.as_deref() != Some(graph_edge.from_label.as_str())
            || relationship.to_class.as_deref() != Some(graph_edge.to_label.as_str())
        {
            errors.push(format!(
                "edge {} joins {}->{}, not {:?}->{:?}",
                graph_edge.rel_type,
                graph_edge.from_label,
                graph_edge.to_label,
                relationship.from_class,
                relationship.to_class
            ));
        }
        if !node_exists(&graph.nodes, &graph_edge.from_label, &graph_edge.from_id)
            || !node_exists(&graph.nodes, &graph_edge.to_label, &graph_edge.to_id)
        {
            errors.push(format!(
                "edge {}:{}->{} has a missing endpoint",
                graph_edge.rel_type, graph_edge.from_id, graph_edge.to_id
            ));
        }
        for property in &relationship.properties {
            match graph_edge.properties.get(&property.name) {
                Some(scalar) if scalar_matches_datatype(scalar, &property.datatype) => {}
                Some(scalar) => errors.push(format!(
                    "edge {} property {} has datatype {}, expected {:?}",
                    graph_edge.rel_type,
                    property.name,
                    scalar.datatype(),
                    property.datatype
                )),
                None if property.required => errors.push(format!(
                    "edge {} misses required property {}",
                    graph_edge.rel_type, property.name
                )),
                None => {}
            }
        }
        for required in ["source_file", "source_identifier", "source_sha256"] {
            match graph_edge.properties.get(required) {
                Some(GraphScalar::String(value)) if !value.is_empty() => {}
                _ => errors.push(format!(
                    "edge {} misses non-empty provenance property {required}",
                    graph_edge.rel_type
                )),
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}
