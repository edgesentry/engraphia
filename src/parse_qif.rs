use crate::qif::parse_qif_document;
use crate::records::{
    read_text_with_provenance, QifCharacteristicRecord, QifPlanRecord, QifRecords, QifResultRecord,
};
use std::path::Path;

pub fn parse_qif_records(base_dir: &Path, relative_path: &str) -> Result<QifRecords, String> {
    let (text, source) = read_text_with_provenance(base_dir, relative_path)?;
    let doc = parse_qif_document(&text).map_err(|error| format!("{relative_path}: {error}"))?;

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
        document_qpid: doc.qpid,
        characteristics,
        plans,
        results,
        source,
    })
}
