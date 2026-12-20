use crate::graph::compute_unlinked;
use crate::graph_types::{
    string_property, validate_graph_against_ontology, EngineeringGraph, GraphEdge, GraphNode,
    GraphProperties, GraphScalar, UnlinkedReport,
};
use ontographia_core::com::CanonicalOntology;
use relate::{Connection, Database, Node, PropertyMap, Value};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RelatedEntity {
    pub label: String,
    pub id: String,
    pub properties: GraphProperties,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RequirementRelations {
    pub requirement_id: String,
    pub parts: Vec<RelatedEntity>,
    pub analyses: Vec<RelatedEntity>,
}

fn quote_identifier(identifier: &str) -> Result<String, String> {
    if identifier.is_empty() {
        return Err("cannot quote an empty Cypher identifier".to_string());
    }
    if identifier.contains('`') || identifier.contains('\0') {
        return Err(format!(
            "Cypher identifier {identifier:?} contains an unsupported character"
        ));
    }
    Ok(format!("`{identifier}`"))
}

fn scalar_to_relate(scalar: &GraphScalar) -> Value {
    match scalar {
        GraphScalar::String(value) => Value::String(Arc::from(value.as_str())),
        GraphScalar::Integer(value) => Value::Int(*value),
        GraphScalar::Float(value) => Value::Float(*value),
        GraphScalar::Boolean(value) => Value::Bool(*value),
    }
}

fn properties_to_relate(properties: &GraphProperties) -> Value {
    let map = properties
        .iter()
        .map(|(key, scalar)| (key.clone(), scalar_to_relate(scalar)))
        .collect::<BTreeMap<_, _>>();
    Value::Map(Arc::new(map))
}

fn relate_value_to_scalar(value: &Value) -> Result<GraphScalar, String> {
    match value {
        Value::String(text) => Ok(GraphScalar::String(text.as_ref().to_string())),
        Value::Int(value) => Ok(GraphScalar::Integer(*value)),
        Value::Float(value) => Ok(GraphScalar::Float(*value)),
        Value::Bool(value) => Ok(GraphScalar::Boolean(*value)),
        other => Err(format!("Relate property is not a scalar value: {other:?}")),
    }
}

fn relate_properties_to_graph(properties: &PropertyMap) -> Result<GraphProperties, String> {
    let mut result = BTreeMap::new();
    for (key, value) in properties.iter() {
        result.insert(key.clone(), relate_value_to_scalar(value)?);
    }
    Ok(result)
}

fn graph_node_from_relate(node: &Node) -> Result<GraphNode, String> {
    let labels = node.labels.as_ref();
    if labels.len() != 1 {
        return Err(format!(
            "Relate node {} has {} labels, expected 1",
            node.id,
            labels.len()
        ));
    }
    let label = labels[0].clone();
    let properties = relate_properties_to_graph(node.properties.as_ref())?;
    let id = string_property(&properties, "id")
        .ok_or_else(|| format!("Relate {label} node {} misses string property id", node.id))?
        .to_string();
    Ok(GraphNode {
        label,
        id,
        properties,
    })
}

fn related_entity_from_value(value: &Value) -> Result<RelatedEntity, String> {
    match value {
        Value::Node(node) => {
            let node = graph_node_from_relate(node.as_ref())?;
            Ok(RelatedEntity {
                label: node.label,
                id: node.id,
                properties: node.properties,
            })
        }
        other => Err(format!("Relate result column is not a node: {other:?}")),
    }
}

fn related_entities_from_rows(rows: Vec<Vec<Value>>) -> Result<Vec<RelatedEntity>, String> {
    let mut entities = Vec::with_capacity(rows.len());
    for row in rows {
        let [value] = row.as_slice() else {
            return Err("Relate query returned an unexpected row shape".to_string());
        };
        entities.push(related_entity_from_value(value)?);
    }
    entities.sort_by(|left, right| (&left.label, &left.id).cmp(&(&right.label, &right.id)));
    Ok(entities)
}

fn validate_graph_for_relate(
    graph: &EngineeringGraph,
    ontology: &CanonicalOntology,
) -> Result<(), String> {
    ontology
        .validate_structure()
        .map_err(|error| format!("ontology is structurally invalid: {error}"))?;
    validate_graph_against_ontology(graph, ontology)?;
    let mut seen = BTreeSet::new();
    let mut errors = Vec::new();
    for node in &graph.nodes {
        if !seen.insert((node.label.as_str(), node.id.as_str())) {
            errors.push(format!("duplicate graph node {}:{}", node.label, node.id));
        }
        for required in ["id", "source_file", "source_identifier", "source_sha256"] {
            match node.properties.get(required) {
                Some(GraphScalar::String(value)) if !value.is_empty() => {}
                _ => errors.push(format!(
                    "node {}:{} misses non-empty scalar property {required}",
                    node.label, node.id
                )),
            }
        }
    }
    for edge in &graph.edges {
        for required in ["source_file", "source_identifier", "source_sha256"] {
            match edge.properties.get(required) {
                Some(GraphScalar::String(value)) if !value.is_empty() => {}
                _ => errors.push(format!(
                    "edge {}:{}->{} misses non-empty scalar property {required}",
                    edge.rel_type, edge.from_id, edge.to_id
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

fn load_nodes(conn: &mut Connection, nodes: &[GraphNode]) -> Result<(), String> {
    for node in nodes {
        let label = quote_identifier(&node.label)?;
        let cypher = format!("CREATE (n:{label}) SET n = $properties");
        let mut params = BTreeMap::new();
        params.insert(
            "properties".to_string(),
            properties_to_relate(&node.properties),
        );
        conn.query_with_params(&cypher, params).map_err(|error| {
            format!(
                "cannot create Relate node {}:{}: {error}",
                node.label, node.id
            )
        })?;
    }
    Ok(())
}

fn load_edges(conn: &mut Connection, edges: &[GraphEdge]) -> Result<(), String> {
    for edge in edges {
        let from_label = quote_identifier(&edge.from_label)?;
        let to_label = quote_identifier(&edge.to_label)?;
        let rel_type = quote_identifier(&edge.rel_type)?;
        let cypher = format!(
            "MATCH (a:{from_label} {{id: $from_id}}), (b:{to_label} {{id: $to_id}}) CREATE (a)-[r:{rel_type}]->(b) SET r = $properties"
        );
        let mut params = BTreeMap::new();
        params.insert(
            "from_id".to_string(),
            Value::String(Arc::from(edge.from_id.as_str())),
        );
        params.insert(
            "to_id".to_string(),
            Value::String(Arc::from(edge.to_id.as_str())),
        );
        params.insert(
            "properties".to_string(),
            properties_to_relate(&edge.properties),
        );
        conn.query_with_params(&cypher, params).map_err(|error| {
            format!(
                "cannot create Relate edge {}:{}->{}: {error}",
                edge.rel_type, edge.from_id, edge.to_id
            )
        })?;
    }
    Ok(())
}

pub fn load_graph_into_relate(
    graph: &EngineeringGraph,
    ontology: &CanonicalOntology,
) -> Result<Database, String> {
    load_mapped_graph_into_relate(graph, ontology)
}

pub fn load_mapped_graph_into_relate(
    graph: &EngineeringGraph,
    ontology: &CanonicalOntology,
) -> Result<Database, String> {
    validate_graph_for_relate(graph, ontology)?;
    let database = Database::open(":memory:")
        .map_err(|error| format!("cannot open in-memory Relate database: {error}"))?;
    let mut conn = database
        .connect()
        .map_err(|error| format!("cannot connect to Relate database: {error}"))?;
    conn.begin()
        .map_err(|error| format!("cannot begin Relate transaction: {error}"))?;
    let outcome =
        load_nodes(&mut conn, &graph.nodes).and_then(|()| load_edges(&mut conn, &graph.edges));
    match outcome {
        Ok(()) => {
            conn.commit()
                .map_err(|error| format!("cannot commit Relate transaction: {error}"))?;
            drop(conn);
            Ok(database)
        }
        Err(error) => {
            let _ = conn.rollback();
            Err(error)
        }
    }
}

pub fn export_relate_graph(database: &Database) -> Result<EngineeringGraph, String> {
    let mut conn = database
        .connect()
        .map_err(|error| format!("cannot connect to Relate database: {error}"))?;
    let node_result = conn
        .query("MATCH (n) RETURN n")
        .map_err(|error| format!("cannot export Relate nodes: {error}"))?;
    let mut nodes = Vec::with_capacity(node_result.rows.len());
    for row in node_result.rows {
        let [Value::Node(node)] = row.as_slice() else {
            return Err("Cypher node export returned an unexpected row shape".to_string());
        };
        nodes.push(graph_node_from_relate(node.as_ref())?);
    }
    nodes.sort_by(|left, right| (&left.label, &left.id).cmp(&(&right.label, &right.id)));

    let edge_result = conn
        .query("MATCH (a)-[r]->(b) RETURN a, r, b")
        .map_err(|error| format!("cannot export Relate edges: {error}"))?;
    let mut edges = Vec::with_capacity(edge_result.rows.len());
    for row in edge_result.rows {
        let [Value::Node(from), Value::Relationship(relationship), Value::Node(to)] =
            row.as_slice()
        else {
            return Err("Cypher edge export returned an unexpected row shape".to_string());
        };
        let from_node = graph_node_from_relate(from.as_ref())?;
        let to_node = graph_node_from_relate(to.as_ref())?;
        let properties = relate_properties_to_graph(relationship.properties.as_ref())?;
        edges.push(GraphEdge {
            rel_type: relationship.rel_type.clone(),
            from_label: from_node.label,
            from_id: from_node.id,
            to_label: to_node.label,
            to_id: to_node.id,
            properties,
        });
    }
    edges.sort_by(|left, right| {
        (
            &left.from_id,
            &left.rel_type,
            &left.to_id,
            string_property(&left.properties, "source_identifier"),
        )
            .cmp(&(
                &right.from_id,
                &right.rel_type,
                &right.to_id,
                string_property(&right.properties, "source_identifier"),
            ))
    });

    let mut graph = EngineeringGraph {
        nodes,
        edges,
        unlinked: UnlinkedReport::default(),
    };
    compute_unlinked(&mut graph);
    Ok(graph)
}

pub fn canonical_graph_json_bytes(graph: &EngineeringGraph) -> Result<Vec<u8>, String> {
    serde_json::to_vec(graph).map_err(|error| format!("cannot serialize graph: {error}"))
}

pub fn canonical_graph_json(graph: &EngineeringGraph) -> Result<String, String> {
    serde_json::to_string(graph).map_err(|error| format!("cannot serialize graph: {error}"))
}

pub fn export_relate_graph_json_bytes(database: &Database) -> Result<Vec<u8>, String> {
    let graph = export_relate_graph(database)?;
    canonical_graph_json_bytes(&graph)
}

pub fn export_relate_graph_json(database: &Database) -> Result<String, String> {
    let graph = export_relate_graph(database)?;
    canonical_graph_json(&graph)
}

pub fn query_requirement_relations(
    database: &Database,
    requirement_id: &str,
) -> Result<RequirementRelations, String> {
    let mut conn = database
        .connect()
        .map_err(|error| format!("cannot connect to Relate database: {error}"))?;
    let mut params = BTreeMap::new();
    params.insert(
        "requirement_id".to_string(),
        Value::String(Arc::from(requirement_id)),
    );

    let part_result = conn
        .query_with_params(
            "MATCH (r:`Requirement` {id: $requirement_id})-[:`applies_to`]->(p:`Part`) RETURN p",
            params.clone(),
        )
        .map_err(|error| format!("cannot query parts for {requirement_id}: {error}"))?;
    let parts = related_entities_from_rows(part_result.rows)?;

    let analysis_result = conn
        .query_with_params(
            "MATCH (a:`Analysis`)-[:`verifies`]->(r:`Requirement` {id: $requirement_id}) RETURN a",
            params,
        )
        .map_err(|error| format!("cannot query analyses for {requirement_id}: {error}"))?;
    let analyses = related_entities_from_rows(analysis_result.rows)?;

    Ok(RequirementRelations {
        requirement_id: requirement_id.to_string(),
        parts,
        analyses,
    })
}
