use crate::qif::parse_qif_document;
use crate::records::{
    read_text_with_provenance, QifCharacteristicRecord, QifPlanRecord, QifPmiDefinitionRecord,
    QifRecords, QifResultRecord,
};
use std::path::Path;

pub fn parse_qif_records(base_dir: &Path, relative_path: &str) -> Result<QifRecords, String> {
    let (text, source) = read_text_with_provenance(base_dir, relative_path)?;
    let doc = parse_qif_document(&text).map_err(|error| format!("{relative_path}: {error}"))?;
    let document_qpid = doc.qpid.clone();

    let pmi_definitions = doc
        .pmi_definitions
        .into_iter()
        .map(|pmi| {
            let id = pmi.nominal_id.clone().map_or_else(
                || format!("pmi-def-{}", pmi.definition_id),
                |nid| format!("pmi-nom-{nid}"),
            );
            QifPmiDefinitionRecord {
                id,
                definition_id: pmi.definition_id,
                nominal_id: pmi.nominal_id,
                document_qpid: document_qpid.clone(),
                kind: pmi.kind,
                name: pmi.name,
                designator: pmi.designator,
                target_value: pmi.target_value,
                target_unit: pmi.target_unit,
                tolerance_value: pmi.tolerance_value,
                tolerance_min: pmi.tolerance_min,
                tolerance_max: pmi.tolerance_max,
                tolerance_unit: pmi.tolerance_unit,
                defined_as_limit: pmi.defined_as_limit,
                source: source.clone(),
            }
        })
        .collect();

    let characteristics = doc
        .characteristic_items
        .into_iter()
        .map(|item| QifCharacteristicRecord {
            id: item.id,
            qpid: item.qpid,
            name: item.name,
            nominal_value: item.nominal_value,
            nominal_unit: item.nominal_unit,
            lower_tolerance: item.lower_tolerance,
            upper_tolerance: item.upper_tolerance,
            source: source.clone(),
        })
        .collect();

    let plans = doc
        .plans
        .into_iter()
        .map(|plan| QifPlanRecord {
            id: plan.id,
            qpid: plan.qpid,
            name: plan.name,
            characteristic_item_ids: plan.characteristic_item_ids,
            source: source.clone(),
        })
        .collect();

    let results = doc
        .measurements
        .into_iter()
        .map(|meas| QifResultRecord {
            id: meas.id,
            qpid: meas.qpid,
            characteristic_item_id: meas.characteristic_item_id,
            measured_value: meas.measured_value,
            measured_unit: meas.measured_unit,
            reported_status: meas.status,
            source: source.clone(),
        })
        .collect();

    Ok(QifRecords {
        document_qpid,
        document_kind: doc.document_kind,
        pmi_definitions,
        characteristics,
        plans,
        results,
        source,
    })
}
