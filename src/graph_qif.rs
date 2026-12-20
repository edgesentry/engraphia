use crate::graph::{add_edge, add_node};
use crate::graph_types::{
    edge, insert_float, insert_optional_bool, insert_optional_float, insert_optional_string,
    insert_provenance, insert_string, node, require_node, GraphEdge, GraphNode, GraphProperties,
};
use crate::model::Mapping;
use crate::parse_qif::parse_qif_records;
use crate::records::SourceFileProvenance;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(crate) fn append_qif_graph(
    base_dir: &Path,
    mapping: &Mapping,
    mapping_source: &SourceFileProvenance,
    nodes: &mut Vec<GraphNode>,
    edges: &mut Vec<GraphEdge>,
    seen_nodes: &mut BTreeSet<(String, String)>,
) -> Result<(), String> {
    let Some(qif_path) = mapping.files.qif.as_deref() else {
        if !mapping.inspection_links.is_empty() {
            return Err("mapping defines inspection_links but has no files.qif entry".to_string());
        }
        if !mapping.pmi_definition_links.is_empty() {
            return Err(
                "mapping defines pmi_definition_links but has no files.qif entry".to_string(),
            );
        }
        return Ok(());
    };

    let qif = parse_qif_records(base_dir, qif_path)?;
    let mut pmi_by_def_id = BTreeMap::new();
    for pmi in &qif.pmi_definitions {
        let mut properties = GraphProperties::new();
        insert_string(&mut properties, "definition_id", pmi.definition_id.clone());
        insert_optional_string(&mut properties, "nominal_id", pmi.nominal_id.clone());
        insert_string(&mut properties, "document_qpid", pmi.document_qpid.clone());
        insert_string(&mut properties, "kind", pmi.kind.clone());
        insert_string(&mut properties, "name", pmi.name.clone());
        insert_optional_string(&mut properties, "designator", pmi.designator.clone());
        insert_optional_float(&mut properties, "target_value", pmi.target_value);
        insert_optional_string(&mut properties, "target_unit", pmi.target_unit.clone());
        insert_optional_float(&mut properties, "tolerance_value", pmi.tolerance_value);
        insert_optional_float(&mut properties, "tolerance_min", pmi.tolerance_min);
        insert_optional_float(&mut properties, "tolerance_max", pmi.tolerance_max);
        insert_optional_string(
            &mut properties,
            "tolerance_unit",
            pmi.tolerance_unit.clone(),
        );
        insert_optional_bool(&mut properties, "defined_as_limit", pmi.defined_as_limit);
        insert_provenance(&mut properties, &pmi.source, &pmi.id);
        add_node(
            nodes,
            seen_nodes,
            node("PmiCharacteristicDefinition", pmi.id.clone(), properties),
        )?;
        pmi_by_def_id.insert(pmi.definition_id.as_str(), pmi);
    }

    for link in &mapping.pmi_definition_links {
        if link.qif_document_qpid != qif.document_qpid {
            return Err(format!(
                "pmi_definition_links document QPId {} does not match QIF {}",
                link.qif_document_qpid, qif.document_qpid
            ));
        }
        let pmi = pmi_by_def_id
            .get(link.qif_characteristic_definition_id.as_str())
            .ok_or_else(|| {
                format!(
                    "pmi_definition_links references unknown QIF definition id {}",
                    link.qif_characteristic_definition_id
                )
            })?;
        if let Some(expected_nom) = link.qif_characteristic_nominal_id.as_deref() {
            if pmi.nominal_id.as_deref() != Some(expected_nom) {
                return Err(format!(
                    "pmi_definition_links nominal id mismatch for definition {}: expected {expected_nom}, found {:?}",
                    pmi.definition_id, pmi.nominal_id
                ));
            }
        }
        require_node(nodes, "Part", &link.step_product_id)?;
        require_node(nodes, "Requirement", &link.reqif_spec_object_identifier)?;
        add_edge(
            edges,
            edge(
                "defines_pmi_for_part",
                "PmiCharacteristicDefinition",
                &pmi.id,
                "Part",
                &link.step_product_id,
                mapping_source,
                format!(
                    "pmi_definition_links[{}->part:{}]",
                    pmi.id, link.step_product_id
                ),
            ),
        )?;
        add_edge(
            edges,
            edge(
                "specifies_pmi_for_requirement",
                "PmiCharacteristicDefinition",
                &pmi.id,
                "Requirement",
                &link.reqif_spec_object_identifier,
                mapping_source,
                format!(
                    "pmi_definition_links[{}->req:{}]",
                    pmi.id, link.reqif_spec_object_identifier
                ),
            ),
        )?;
    }
    let mut char_by_id = BTreeMap::new();
    let mut char_by_qpid = BTreeMap::new();
    for ch in &qif.characteristics {
        let mut properties = GraphProperties::new();
        insert_string(&mut properties, "qpid", ch.qpid.clone());
        insert_string(&mut properties, "name", ch.name.clone());
        insert_float(&mut properties, "nominal_value", ch.nominal_value);
        insert_string(&mut properties, "nominal_unit", ch.nominal_unit.clone());
        insert_optional_float(&mut properties, "lower_tolerance", ch.lower_tolerance);
        insert_optional_float(&mut properties, "upper_tolerance", ch.upper_tolerance);
        insert_provenance(&mut properties, &ch.source, &ch.qpid);
        add_node(
            nodes,
            seen_nodes,
            node("InspectionCharacteristic", ch.id.clone(), properties),
        )?;
        char_by_id.insert(ch.id.as_str(), ch);
        char_by_qpid.insert(ch.qpid.as_str(), ch);
    }

    let mut plan_by_qpid = BTreeMap::new();
    for plan in &qif.plans {
        let mut properties = GraphProperties::new();
        insert_string(&mut properties, "qpid", plan.qpid.clone());
        insert_string(&mut properties, "name", plan.name.clone());
        insert_string(
            &mut properties,
            "characteristic_item_ids",
            plan.characteristic_item_ids.join(","),
        );
        insert_provenance(&mut properties, &plan.source, &plan.qpid);
        add_node(
            nodes,
            seen_nodes,
            node("InspectionPlan", plan.id.clone(), properties),
        )?;
        for item_id in &plan.characteristic_item_ids {
            require_node(nodes, "InspectionCharacteristic", item_id)?;
            add_edge(
                edges,
                edge(
                    "plans_characteristic",
                    "InspectionPlan",
                    &plan.id,
                    "InspectionCharacteristic",
                    item_id,
                    &plan.source,
                    format!("{}:{item_id}", plan.qpid),
                ),
            )?;
        }
        plan_by_qpid.insert(plan.qpid.as_str(), plan);
    }

    let mut result_by_qpid = BTreeMap::new();
    for res in &qif.results {
        let mut properties = GraphProperties::new();
        insert_string(&mut properties, "qpid", res.qpid.clone());
        insert_string(
            &mut properties,
            "characteristic_item_id",
            res.characteristic_item_id.clone(),
        );
        insert_float(&mut properties, "measured_value", res.measured_value);
        insert_string(&mut properties, "measured_unit", res.measured_unit.clone());
        insert_optional_string(
            &mut properties,
            "reported_status",
            res.reported_status.clone(),
        );
        insert_provenance(&mut properties, &res.source, &res.qpid);
        add_node(
            nodes,
            seen_nodes,
            node("InspectionResult", res.id.clone(), properties),
        )?;
        let ch = char_by_id
            .get(res.characteristic_item_id.as_str())
            .ok_or_else(|| {
                format!(
                    "QIF result {} references unknown characteristic {}",
                    res.id, res.characteristic_item_id
                )
            })?;
        add_edge(
            edges,
            edge(
                "verifies_characteristic",
                "InspectionResult",
                &res.id,
                "InspectionCharacteristic",
                &ch.id,
                &res.source,
                format!("{}:{}", res.qpid, ch.qpid),
            ),
        )?;
        result_by_qpid.insert(res.qpid.as_str(), res);
    }

    for link in &mapping.inspection_links {
        let res = result_by_qpid
            .get(link.qif_result_qpid.as_str())
            .ok_or_else(|| {
                format!(
                    "inspection_links references unknown QIF result QPId {}",
                    link.qif_result_qpid
                )
            })?;
        let plan = plan_by_qpid
            .get(link.qif_plan_qpid.as_str())
            .ok_or_else(|| {
                format!(
                    "inspection_links references unknown QIF plan QPId {}",
                    link.qif_plan_qpid
                )
            })?;
        let ch = char_by_qpid
            .get(link.qif_characteristic_qpid.as_str())
            .ok_or_else(|| {
                format!(
                    "inspection_links references unknown QIF characteristic QPId {}",
                    link.qif_characteristic_qpid
                )
            })?;
        if res.characteristic_item_id != ch.id {
            return Err(format!(
                "QIF QPId mismatch: result {} measures characteristic {}, not {} ({})",
                res.qpid, res.characteristic_item_id, ch.id, ch.qpid
            ));
        }
        if !plan.characteristic_item_ids.contains(&ch.id) {
            return Err(format!(
                "QIF QPId mismatch: plan {} does not include characteristic {} ({})",
                plan.qpid, ch.id, ch.qpid
            ));
        }
        require_node(nodes, "Part", &link.step_product_id)?;
        require_node(nodes, "Requirement", &link.reqif_spec_object_identifier)?;
        if !matches!(link.expected_verdict.as_str(), "pass" | "fail") {
            return Err(format!(
                "inspection_links for {} has invalid expected verdict {}",
                link.qif_result_qpid, link.expected_verdict
            ));
        }

        add_edge(
            edges,
            edge(
                "measures_part",
                "InspectionResult",
                &res.id,
                "Part",
                &link.step_product_id,
                mapping_source,
                format!(
                    "inspection_links[{}->part:{}]",
                    res.qpid, link.step_product_id
                ),
            ),
        )?;
        add_edge(
            edges,
            edge(
                "executes_plan",
                "InspectionResult",
                &res.id,
                "InspectionPlan",
                &plan.id,
                mapping_source,
                format!("inspection_links[{}->plan:{}]", res.qpid, plan.qpid),
            ),
        )?;
        let mut verifies_req = edge(
            "verifies_requirement",
            "InspectionResult",
            &res.id,
            "Requirement",
            &link.reqif_spec_object_identifier,
            mapping_source,
            format!(
                "inspection_links[{}->req:{}]",
                res.qpid, link.reqif_spec_object_identifier
            ),
        );
        insert_string(
            &mut verifies_req.properties,
            "expected_verdict",
            link.expected_verdict.clone(),
        );
        add_edge(edges, verifies_req)?;
    }

    Ok(())
}
