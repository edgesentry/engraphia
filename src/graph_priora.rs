use crate::graph::{add_edge, add_node};
use crate::graph_types::{
    edge, insert_provenance, insert_string, node, require_node, GraphEdge, GraphNode,
    GraphProperties,
};
use crate::mapping::load_and_validate_priora_bundle;
use crate::model::Mapping;
use crate::records::SourceFileProvenance;
use std::collections::BTreeSet;
use std::path::Path;

pub(crate) fn append_priora_graph(
    base_dir: &Path,
    mapping: &Mapping,
    mapping_source: &SourceFileProvenance,
    priora_bundle_dir: Option<&Path>,
    nodes: &mut Vec<GraphNode>,
    edges: &mut Vec<GraphEdge>,
    seen_nodes: &mut BTreeSet<(String, String)>,
) -> Result<(), String> {
    let Some(bundle) = load_and_validate_priora_bundle(mapping, base_dir, priora_bundle_dir)?
    else {
        return Ok(());
    };

    let mut inserted_priora_nodes = BTreeSet::new();
    for link in &mapping.part_references_priora {
        require_node(nodes, "Part", &link.step_product_id)?;
        let source_record = bundle
            .sources_by_id
            .get(&link.priora_node_id)
            .ok_or_else(|| {
                format!(
                    "part_references_priora references unknown Priora node_id {} in snapshot {}",
                    link.priora_node_id, bundle.manifest.snapshot_id
                )
            })?;

        if inserted_priora_nodes.insert(source_record.id.clone()) {
            let mut properties = GraphProperties::new();
            insert_string(&mut properties, "snapshot_id", &bundle.manifest.snapshot_id);
            insert_string(&mut properties, "node_id", &source_record.id);
            insert_string(&mut properties, "node_kind", &source_record.kind);
            insert_string(&mut properties, "source_url", &source_record.source_url);
            insert_string(&mut properties, "license", &source_record.license);
            insert_provenance(
                &mut properties,
                &bundle.attribution_source,
                &source_record.id,
            );
            add_node(
                nodes,
                seen_nodes,
                node("PrioraNode", source_record.id.clone(), properties),
            )?;
        }

        add_edge(
            edges,
            edge(
                "references_priora",
                "Part",
                &link.step_product_id,
                "PrioraNode",
                &source_record.id,
                mapping_source,
                format!(
                    "part_references_priora[{}->{}@{}]",
                    link.step_product_id, source_record.id, bundle.manifest.snapshot_id
                ),
            ),
        )?;
    }

    Ok(())
}
