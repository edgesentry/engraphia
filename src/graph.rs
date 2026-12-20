use crate::graph_types::{
    edge, insert_float, insert_integer, insert_optional_float, insert_optional_string,
    insert_provenance, insert_string, node, require_node, string_property, EngineeringGraph,
    GraphEdge, GraphNode, GraphProperties, UnlinkedReport,
};
use crate::model::{AnalysisMapping, Mapping};
use crate::records::{
    read_text_with_provenance, CalculixBoundaryCondition, SourceFileProvenance,
    StepPartAttributeValue,
};
use crate::{parse_calculix_analysis, parse_reqif_records, parse_step_records};
use std::collections::BTreeSet;
use std::path::Path;

fn result_file_for(analysis: &AnalysisMapping, fallback: &str, extension: &str) -> String {
    analysis
        .result_files
        .iter()
        .find(|path| path.to_ascii_lowercase().ends_with(extension))
        .cloned()
        .unwrap_or_else(|| fallback.to_string())
}

fn boundary_condition_identifier(analysis_case_id: &str, index: usize) -> String {
    format!("{analysis_case_id}:boundary_condition[{index}]")
}

fn comma_joined_nodes(nodes: &[u64]) -> String {
    nodes
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

pub(crate) fn add_node(
    nodes: &mut Vec<GraphNode>,
    seen: &mut BTreeSet<(String, String)>,
    node: GraphNode,
) -> Result<(), String> {
    if !seen.insert((node.label.clone(), node.id.clone())) {
        return Err(format!("duplicate graph node {}:{}", node.label, node.id));
    }
    nodes.push(node);
    Ok(())
}

pub(crate) fn add_edge(edges: &mut Vec<GraphEdge>, edge: GraphEdge) -> Result<(), String> {
    let source_identifier = string_property(&edge.properties, "source_identifier");
    if edges.iter().any(|existing| {
        existing.rel_type == edge.rel_type
            && existing.from_label == edge.from_label
            && existing.from_id == edge.from_id
            && existing.to_label == edge.to_label
            && existing.to_id == edge.to_id
            && string_property(&existing.properties, "source_identifier") == source_identifier
    }) {
        return Err(format!(
            "duplicate graph edge {}:{}:{}->{}:{} ({})",
            edge.rel_type,
            edge.from_label,
            edge.from_id,
            edge.to_label,
            edge.to_id,
            source_identifier.unwrap_or("<missing>")
        ));
    }
    edges.push(edge);
    Ok(())
}

pub(crate) fn sort_edges(edges: &mut [GraphEdge]) {
    edges.sort_by(|left, right| {
        let left_props = serde_json::to_string(&left.properties).unwrap_or_default();
        let right_props = serde_json::to_string(&right.properties).unwrap_or_default();
        (
            &left.from_label,
            &left.from_id,
            &left.rel_type,
            &left.to_label,
            &left.to_id,
            string_property(&left.properties, "source_file"),
            string_property(&left.properties, "source_identifier"),
            string_property(&left.properties, "source_sha256"),
            left_props,
        )
            .cmp(&(
                &right.from_label,
                &right.from_id,
                &right.rel_type,
                &right.to_label,
                &right.to_id,
                string_property(&right.properties, "source_file"),
                string_property(&right.properties, "source_identifier"),
                string_property(&right.properties, "source_sha256"),
                right_props,
            ))
    });
}

fn sort_graph(graph: &mut EngineeringGraph) {
    graph
        .nodes
        .sort_by(|left, right| (&left.label, &left.id).cmp(&(&right.label, &right.id)));
    sort_edges(&mut graph.edges);
    for values in [
        &mut graph.unlinked.requirements_without_part,
        &mut graph.unlinked.requirements_without_verifying_analysis,
        &mut graph.unlinked.parts_without_analysis,
        &mut graph.unlinked.analyses_without_analyzed_part,
        &mut graph.unlinked.analyses_without_verified_requirement,
    ] {
        values.sort();
        values.dedup();
    }
}

pub(crate) fn compute_unlinked(graph: &mut EngineeringGraph) {
    let requirements: BTreeSet<String> = graph
        .nodes
        .iter()
        .filter(|node| node.label == "Requirement")
        .map(|node| node.id.clone())
        .collect();
    let parts: BTreeSet<String> = graph
        .nodes
        .iter()
        .filter(|node| node.label == "Part")
        .map(|node| node.id.clone())
        .collect();
    let analyses: BTreeSet<String> = graph
        .nodes
        .iter()
        .filter(|node| node.label == "Analysis")
        .map(|node| node.id.clone())
        .collect();
    for requirement in requirements {
        if !graph
            .edges
            .iter()
            .any(|edge| edge.rel_type == "applies_to" && edge.from_id == requirement)
        {
            graph
                .unlinked
                .requirements_without_part
                .push(requirement.clone());
        }
        if !graph
            .edges
            .iter()
            .any(|edge| edge.rel_type == "verifies" && edge.to_id == requirement)
        {
            graph
                .unlinked
                .requirements_without_verifying_analysis
                .push(requirement);
        }
    }
    for part in parts {
        if !graph
            .edges
            .iter()
            .any(|edge| edge.rel_type == "analyzes" && edge.to_id == part)
        {
            graph.unlinked.parts_without_analysis.push(part);
        }
    }
    for analysis in analyses {
        if !graph
            .edges
            .iter()
            .any(|edge| edge.rel_type == "analyzes" && edge.from_id == analysis)
        {
            graph
                .unlinked
                .analyses_without_analyzed_part
                .push(analysis.clone());
        }
        if !graph
            .edges
            .iter()
            .any(|edge| edge.rel_type == "verifies" && edge.from_id == analysis)
        {
            graph
                .unlinked
                .analyses_without_verified_requirement
                .push(analysis);
        }
    }
}

pub fn build_engineering_graph(
    base_dir: &Path,
    mapping_path: &str,
) -> Result<EngineeringGraph, String> {
    build_engineering_graph_with_priora_bundle(base_dir, mapping_path, None)
}

pub fn build_engineering_graph_with_priora_bundle(
    base_dir: &Path,
    mapping_path: &str,
    priora_bundle_dir: Option<&Path>,
) -> Result<EngineeringGraph, String> {
    let (mapping_text, mapping_source) = read_text_with_provenance(base_dir, mapping_path)?;
    let mapping: Mapping = serde_json::from_str(&mapping_text)
        .map_err(|error| format!("cannot parse mapping {mapping_path}: {error}"))?;
    build_engineering_graph_from_mapping_with_priora_bundle(
        base_dir,
        mapping_path,
        &mapping,
        &mapping_source,
        priora_bundle_dir,
    )
}

pub fn build_engineering_graph_from_mapping(
    base_dir: &Path,
    mapping_path: &str,
    mapping: &Mapping,
    mapping_source: &SourceFileProvenance,
) -> Result<EngineeringGraph, String> {
    build_engineering_graph_from_mapping_with_priora_bundle(
        base_dir,
        mapping_path,
        mapping,
        mapping_source,
        None,
    )
}

pub fn build_engineering_graph_from_mapping_with_priora_bundle(
    base_dir: &Path,
    mapping_path: &str,
    mapping: &Mapping,
    mapping_source: &SourceFileProvenance,
    priora_bundle_dir: Option<&Path>,
) -> Result<EngineeringGraph, String> {
    let step = parse_step_records(base_dir, &mapping.files.step)?;
    let requirements = parse_reqif_records(base_dir, &mapping.files.reqif)?;
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    let mut seen_nodes = BTreeSet::new();

    let assembly = &step.assembly;
    if assembly.product_id != mapping.assembly.step_product_id
        || assembly.entity_name != mapping.assembly.step_product_entity
    {
        return Err(format!(
            "mapping assembly {} ({}) does not match STEP {} ({})",
            mapping.assembly.step_product_id,
            mapping.assembly.step_product_entity,
            assembly.product_id,
            assembly.entity_name
        ));
    }
    let mut properties = GraphProperties::new();
    insert_string(&mut properties, "product_id", assembly.product_id.clone());
    insert_string(&mut properties, "entity_name", assembly.entity_name.clone());
    insert_string(
        &mut properties,
        "formation_entity_name",
        assembly.formation_entity_name.clone(),
    );
    insert_string(
        &mut properties,
        "definition_entity_name",
        assembly.definition_entity_name.clone(),
    );
    insert_string(&mut properties, "name", assembly.name.clone());
    insert_string(&mut properties, "description", assembly.description.clone());
    insert_provenance(&mut properties, &assembly.source, &assembly.entity_name);
    add_node(
        &mut nodes,
        &mut seen_nodes,
        node("Assembly", assembly.product_id.clone(), properties),
    )?;

    let mapped_part_ids: BTreeSet<&str> = mapping
        .parts
        .iter()
        .map(|part| part.step_product_id.as_str())
        .collect();
    for part_mapping in &mapping.parts {
        let part = step
            .parts
            .iter()
            .find(|part| part.product_id == part_mapping.step_product_id)
            .ok_or_else(|| {
                format!(
                    "STEP file has no mapped part {}",
                    part_mapping.step_product_id
                )
            })?;
        if part.entity_name != part_mapping.step_product_entity {
            return Err(format!(
                "part {} entity {} does not match mapping entity {}",
                part.product_id, part.entity_name, part_mapping.step_product_entity
            ));
        }
        let mut properties = GraphProperties::new();
        insert_string(&mut properties, "product_id", part.product_id.clone());
        insert_string(&mut properties, "entity_name", part.entity_name.clone());
        insert_string(
            &mut properties,
            "formation_entity_name",
            part.formation_entity_name.clone(),
        );
        insert_string(
            &mut properties,
            "definition_entity_name",
            part.definition_entity_name.clone(),
        );
        insert_string(&mut properties, "name", part.name.clone());
        insert_string(&mut properties, "description", part.description.clone());
        insert_provenance(&mut properties, &part.source, &part.entity_name);
        add_node(
            &mut nodes,
            &mut seen_nodes,
            node("Part", part.product_id.clone(), properties),
        )?;
    }

    for link in &assembly.part_links {
        if !mapped_part_ids.contains(link.part_product_id.as_str()) {
            continue;
        }
        add_edge(
            &mut edges,
            edge(
                "has_part",
                "Assembly",
                &assembly.product_id,
                "Part",
                &link.part_product_id,
                &link.source,
                link.usage_entity_name.clone(),
            ),
        )?;
    }
    for part_mapping in &mapping.parts {
        if assembly.part_links.is_empty() && part_mapping.step_assembly_usage_entity.is_empty() {
            continue;
        }
        let linked = assembly.part_links.iter().any(|link| {
            link.part_product_id == part_mapping.step_product_id
                && link.usage_entity_name == part_mapping.step_assembly_usage_entity
        });
        if !linked {
            return Err(format!(
                "STEP file has no assembly usage {} for part {}",
                part_mapping.step_assembly_usage_entity, part_mapping.step_product_id
            ));
        }
    }

    for attribute in &step.part_attributes {
        if !mapped_part_ids.contains(attribute.part_product_id.as_str()) {
            continue;
        }
        let id = format!(
            "{}:{}",
            attribute.part_product_id, attribute.representation_item_entity_name
        );
        let mut properties = GraphProperties::new();
        insert_string(
            &mut properties,
            "part_product_id",
            attribute.part_product_id.clone(),
        );
        insert_string(
            &mut properties,
            "property_name",
            attribute.property_name.clone(),
        );
        insert_string(
            &mut properties,
            "attribute_name",
            attribute.attribute_name.clone(),
        );
        match &attribute.value {
            StepPartAttributeValue::Descriptive { value } => {
                insert_string(&mut properties, "value_kind", "descriptive");
                insert_string(&mut properties, "text_value", value.clone());
            }
            StepPartAttributeValue::LengthMeasure {
                measure,
                unit_entity_name,
                unit_name,
            } => {
                insert_string(&mut properties, "value_kind", "length_measure");
                insert_float(&mut properties, "numeric_value", *measure);
                insert_string(
                    &mut properties,
                    "unit_entity_name",
                    unit_entity_name.clone(),
                );
                insert_string(&mut properties, "unit_name", unit_name.clone());
            }
        }
        insert_provenance(
            &mut properties,
            &attribute.source,
            &attribute.representation_item_entity_name,
        );
        add_node(
            &mut nodes,
            &mut seen_nodes,
            node("PartAttribute", id.clone(), properties),
        )?;
        add_edge(
            &mut edges,
            edge(
                "has_attribute",
                "Part",
                &attribute.part_product_id,
                "PartAttribute",
                &id,
                &attribute.source,
                attribute.property_definition_entity_name.clone(),
            ),
        )?;
    }

    let mut requirement_ids = Vec::new();
    for requirement_mapping in &mapping.requirements {
        let requirement = requirements
            .iter()
            .find(|record| record.identifier == requirement_mapping.reqif_spec_object_identifier)
            .ok_or_else(|| {
                format!(
                    "ReqIF file has no mapped requirement {}",
                    requirement_mapping.reqif_spec_object_identifier
                )
            })?;
        requirement_ids.push(requirement.identifier.clone());
        let mut properties = GraphProperties::new();
        insert_string(
            &mut properties,
            "reqif_identifier",
            requirement.identifier.clone(),
        );
        insert_string(&mut properties, "text", requirement.text.clone());
        insert_optional_float(
            &mut properties,
            "threshold_value",
            requirement_mapping
                .threshold_value
                .or(requirement.threshold_value),
        );
        insert_optional_string(
            &mut properties,
            "threshold_unit",
            requirement_mapping
                .threshold_unit
                .clone()
                .or_else(|| requirement.threshold_unit.clone()),
        );
        insert_optional_string(
            &mut properties,
            "threshold_operator",
            requirement_mapping
                .threshold_operator
                .clone()
                .or_else(|| requirement.threshold_operator.clone()),
        );
        insert_optional_float(
            &mut properties,
            "threshold_min",
            requirement_mapping
                .threshold_min
                .or(requirement.threshold_min),
        );
        insert_optional_float(
            &mut properties,
            "threshold_max",
            requirement_mapping
                .threshold_max
                .or(requirement.threshold_max),
        );
        insert_provenance(
            &mut properties,
            &requirement.source,
            &requirement.identifier,
        );
        add_node(
            &mut nodes,
            &mut seen_nodes,
            node("Requirement", requirement.identifier.clone(), properties),
        )?;
    }

    let mut analysis_ids = Vec::new();
    for analysis_mapping in &mapping.analyses {
        let dat_path = result_file_for(
            analysis_mapping,
            mapping.files.calculix_result_dat.as_deref().unwrap_or(""),
            ".dat",
        );
        let frd_path = result_file_for(
            analysis_mapping,
            mapping.files.calculix_result_frd.as_deref().unwrap_or(""),
            ".frd",
        );
        let analysis = parse_calculix_analysis(
            base_dir,
            &analysis_mapping.input_file,
            &dat_path,
            &frd_path,
            Some(mapping_path),
        )?;
        if analysis.analysis_case_id != analysis_mapping.analysis_case_id {
            return Err(format!(
                "analysis input {} has case id {}, expected {}",
                analysis_mapping.input_file,
                analysis.analysis_case_id,
                analysis_mapping.analysis_case_id
            ));
        }
        analysis_ids.push(analysis.analysis_case_id.clone());
        let mut properties = GraphProperties::new();
        insert_string(
            &mut properties,
            "analysis_case_id",
            analysis.analysis_case_id.clone(),
        );
        insert_float(
            &mut properties,
            "maximum_displacement",
            analysis.maximum_displacement,
        );
        insert_string(
            &mut properties,
            "displacement_unit",
            analysis.displacement_unit.clone(),
        );
        insert_float(
            &mut properties,
            "maximum_stress_component",
            analysis.maximum_stress_component,
        );
        insert_string(&mut properties, "stress_unit", analysis.stress_unit.clone());
        insert_string(
            &mut properties,
            "input_file",
            analysis.input_file.file_name.clone(),
        );
        insert_string(
            &mut properties,
            "dat_file",
            analysis.dat_file.file_name.clone(),
        );
        insert_string(
            &mut properties,
            "frd_file",
            analysis.frd_file.file_name.clone(),
        );
        insert_string(
            &mut properties,
            "input_sha256",
            analysis.input_file.sha256.clone(),
        );
        insert_string(
            &mut properties,
            "dat_sha256",
            analysis.dat_file.sha256.clone(),
        );
        insert_string(
            &mut properties,
            "frd_sha256",
            analysis.frd_file.sha256.clone(),
        );
        insert_provenance(
            &mut properties,
            &analysis.input_file,
            &analysis.analysis_case_id,
        );
        add_node(
            &mut nodes,
            &mut seen_nodes,
            node("Analysis", analysis.analysis_case_id.clone(), properties),
        )?;

        for (zero_based, condition) in analysis.boundary_conditions.iter().enumerate() {
            let boundary_id =
                boundary_condition_identifier(&analysis.analysis_case_id, zero_based + 1);
            let mut properties = GraphProperties::new();
            insert_string(
                &mut properties,
                "analysis_case_id",
                analysis.analysis_case_id.clone(),
            );
            match condition {
                CalculixBoundaryCondition::DisplacementRestraint {
                    node_set_name,
                    nodes: condition_nodes,
                    first_degree_of_freedom,
                    last_degree_of_freedom,
                } => {
                    insert_string(&mut properties, "condition_type", "displacement_restraint");
                    insert_optional_string(&mut properties, "node_set_name", node_set_name.clone());
                    insert_string(
                        &mut properties,
                        "nodes",
                        comma_joined_nodes(condition_nodes),
                    );
                    insert_integer(
                        &mut properties,
                        "first_degree_of_freedom",
                        *first_degree_of_freedom,
                    );
                    insert_integer(
                        &mut properties,
                        "last_degree_of_freedom",
                        *last_degree_of_freedom,
                    );
                }
                CalculixBoundaryCondition::ConcentratedLoad {
                    node_set_name,
                    nodes: condition_nodes,
                    degree_of_freedom,
                    value,
                } => {
                    insert_string(&mut properties, "condition_type", "concentrated_load");
                    insert_optional_string(&mut properties, "node_set_name", node_set_name.clone());
                    insert_string(
                        &mut properties,
                        "nodes",
                        comma_joined_nodes(condition_nodes),
                    );
                    insert_integer(&mut properties, "degree_of_freedom", *degree_of_freedom);
                    insert_float(&mut properties, "load_value", *value);
                }
            }
            insert_provenance(&mut properties, &analysis.input_file, &boundary_id);
            add_node(
                &mut nodes,
                &mut seen_nodes,
                node("BoundaryCondition", boundary_id.clone(), properties),
            )?;
            add_edge(
                &mut edges,
                edge(
                    "has_boundary_condition",
                    "Analysis",
                    &analysis.analysis_case_id,
                    "BoundaryCondition",
                    &boundary_id,
                    &analysis.input_file,
                    boundary_id.clone(),
                ),
            )?;
        }
    }

    for link in &mapping.requirement_applies_to_part {
        require_node(&nodes, "Requirement", &link.reqif_spec_object_identifier)?;
        require_node(&nodes, "Part", &link.step_product_id)?;
        let source_identifier = format!(
            "requirement_applies_to_part[{}->{}]",
            link.reqif_spec_object_identifier, link.step_product_id
        );
        add_edge(
            &mut edges,
            edge(
                "applies_to",
                "Requirement",
                &link.reqif_spec_object_identifier,
                "Part",
                &link.step_product_id,
                mapping_source,
                source_identifier,
            ),
        )?;
    }

    for analysis_mapping in &mapping.analyses {
        let analyzed_part = analysis_mapping.analyzed_part_step_product_id.trim();
        if analyzed_part.is_empty() {
            continue;
        }
        require_node(&nodes, "Analysis", &analysis_mapping.analysis_case_id)?;
        require_node(&nodes, "Part", analyzed_part)?;
        let source_identifier = format!(
            "analyses[{}].analyzed_part_step_product_id",
            analysis_mapping.analysis_case_id
        );
        add_edge(
            &mut edges,
            edge(
                "analyzes",
                "Analysis",
                &analysis_mapping.analysis_case_id,
                "Part",
                analyzed_part,
                mapping_source,
                source_identifier,
            ),
        )?;
    }

    for link in &mapping.analysis_verifies_requirement {
        require_node(&nodes, "Analysis", &link.analysis_case_id)?;
        require_node(&nodes, "Requirement", &link.reqif_spec_object_identifier)?;
        let source_identifier = format!(
            "analysis_verifies_requirement[{}->{}]",
            link.analysis_case_id, link.reqif_spec_object_identifier
        );
        let mut verification = edge(
            "verifies",
            "Analysis",
            &link.analysis_case_id,
            "Requirement",
            &link.reqif_spec_object_identifier,
            mapping_source,
            source_identifier,
        );
        if !link.expected_verdict.is_empty() {
            insert_string(
                &mut verification.properties,
                "expected_verdict",
                link.expected_verdict.clone(),
            );
        }
        add_edge(&mut edges, verification)?;
    }

    crate::graph_qif::append_qif_graph(
        base_dir,
        mapping,
        mapping_source,
        &mut nodes,
        &mut edges,
        &mut seen_nodes,
    )?;

    crate::graph_priora::append_priora_graph(
        base_dir,
        mapping,
        mapping_source,
        priora_bundle_dir,
        &mut nodes,
        &mut edges,
        &mut seen_nodes,
    )?;

    let mut graph = EngineeringGraph {
        nodes,
        edges,
        unlinked: UnlinkedReport::default(),
    };
    compute_unlinked(&mut graph);
    sort_graph(&mut graph);
    Ok(graph)
}
