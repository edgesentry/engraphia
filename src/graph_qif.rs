use crate::graph::{add_edge, add_node};
use crate::graph_types::{
    edge, insert_float, insert_optional_float, insert_optional_string, insert_provenance,
    insert_string, node, require_node, GraphEdge, GraphNode, GraphProperties,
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
        return Ok(());
    };

    let qif = parse_qif_records(base_dir, qif_path)?;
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
