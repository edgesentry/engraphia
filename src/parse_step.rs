use crate::records::{
    read_text_with_provenance, SourceFileProvenance, StepAssemblyPartLink, StepAssemblyRecord,
    StepPartAttributeRecord, StepPartAttributeValue, StepPartRecord, StepRecords,
};
use ruststep::ast::{EntityInstance, Exchange, Name, Parameter, Record, SubSuperRecord};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

enum EntityRef<'a> {
    Simple(&'a Record),
    Complex(&'a SubSuperRecord),
}

fn entity_name(id: u64) -> String {
    format!("#{id}")
}

fn arguments(record: &Record) -> &[Parameter] {
    match &record.parameter {
        Parameter::List(items) => items,
        other => std::slice::from_ref(other),
    }
}

fn string_argument(record: &Record, index: usize, context: &str) -> Result<String, String> {
    match arguments(record).get(index) {
        Some(Parameter::String(value)) => Ok(value.clone()),
        _ => Err(format!("{context} argument {} is not a string", index + 1)),
    }
}

fn entity_argument(record: &Record, index: usize, context: &str) -> Result<u64, String> {
    match arguments(record).get(index) {
        Some(Parameter::Ref(Name::Entity(id))) => Ok(*id),
        _ => Err(format!(
            "{context} argument {} is not an entity reference",
            index + 1
        )),
    }
}

fn collect_entities(exchange: &Exchange) -> Result<BTreeMap<u64, EntityRef<'_>>, String> {
    let mut entities = BTreeMap::new();
    for data_section in &exchange.data {
        for entity in &data_section.entities {
            let (id, value) = match entity {
                EntityInstance::Simple { id, record } => (*id, EntityRef::Simple(record)),
                EntityInstance::Complex { id, subsuper } => (*id, EntityRef::Complex(subsuper)),
            };
            if entities.insert(id, value).is_some() {
                return Err(format!("duplicate entity instance {}", entity_name(id)));
            }
        }
    }
    if entities.is_empty() {
        return Err("STEP DATA section contains no entity instances".to_string());
    }
    Ok(entities)
}

fn simple_record<'a>(
    entities: &BTreeMap<u64, EntityRef<'a>>,
    id: u64,
    kind: &str,
) -> Result<&'a Record, String> {
    match entities.get(&id) {
        Some(EntityRef::Simple(record)) if record.name == kind => Ok(record),
        Some(_) => Err(format!(
            "entity {} is not a simple {kind} record",
            entity_name(id)
        )),
        None => Err(format!("entity instance {} is missing", entity_name(id))),
    }
}

fn simple_record_any<'a>(
    entities: &BTreeMap<u64, EntityRef<'a>>,
    id: u64,
    kinds: &[&str],
) -> Result<&'a Record, String> {
    match entities.get(&id) {
        Some(EntityRef::Simple(record)) if kinds.contains(&record.name.as_str()) => Ok(record),
        Some(_) => Err(format!(
            "entity {} is not a simple {} record",
            entity_name(id),
            kinds.join(" or ")
        )),
        None => Err(format!("entity instance {} is missing", entity_name(id))),
    }
}

fn resolve_definition_product(
    entities: &BTreeMap<u64, EntityRef<'_>>,
    definition_id: u64,
) -> Result<(u64, u64, u64), String> {
    let definition = simple_record(entities, definition_id, "PRODUCT_DEFINITION")?;
    let formation_id = entity_argument(definition, 2, "PRODUCT_DEFINITION")?;
    let formation = simple_record_any(
        entities,
        formation_id,
        &[
            "PRODUCT_DEFINITION_FORMATION",
            "PRODUCT_DEFINITION_FORMATION_WITH_SPECIFIED_SOURCE",
        ],
    )?;
    let product_id = entity_argument(formation, 2, formation.name.as_str())?;
    simple_record(entities, product_id, "PRODUCT")?;
    Ok((definition_id, formation_id, product_id))
}

fn product_fields(record: &Record) -> Result<(String, String, String), String> {
    Ok((
        string_argument(record, 0, "PRODUCT")?,
        string_argument(record, 1, "PRODUCT")?,
        string_argument(record, 2, "PRODUCT")?,
    ))
}

fn reference_list(parameter: Option<&Parameter>, context: &str) -> Result<Vec<u64>, String> {
    let mut references = Vec::new();
    match parameter {
        Some(Parameter::List(items)) => {
            for item in items {
                if let Parameter::Ref(Name::Entity(id)) = item {
                    references.push(*id);
                } else {
                    return Err(format!("{context} contains a non-entity item"));
                }
            }
        }
        Some(Parameter::Ref(Name::Entity(id))) => references.push(*id),
        _ => return Err(format!("{context} is not an entity reference list")),
    }
    Ok(references)
}

fn number_parameter(parameter: &Parameter, context: &str) -> Result<f64, String> {
    match parameter {
        Parameter::Real(value) => Ok(*value),
        Parameter::Integer(value) => Ok(*value as f64),
        _ => Err(format!("{context} is not numeric")),
    }
}

fn unit_name(entities: &BTreeMap<u64, EntityRef<'_>>, unit_id: u64) -> Result<String, String> {
    let Some(EntityRef::Complex(subsuper)) = entities.get(&unit_id) else {
        return Err(format!(
            "unit entity {} is missing or is not complex",
            entity_name(unit_id)
        ));
    };
    let si_unit = subsuper
        .0
        .iter()
        .find(|record| record.name == "SI_UNIT")
        .ok_or_else(|| {
            format!(
                "unit entity {} has no SI_UNIT component",
                entity_name(unit_id)
            )
        })?;
    let mut words = Vec::new();
    for parameter in arguments(si_unit) {
        match parameter {
            Parameter::Enumeration(value) => words.push(value.to_ascii_lowercase()),
            Parameter::Omitted | Parameter::NotProvided => {}
            _ => {
                return Err(format!(
                    "SI_UNIT in {} has an unexpected parameter",
                    entity_name(unit_id)
                ))
            }
        }
    }
    if words.is_empty() || words.len() > 2 {
        Err(format!(
            "SI_UNIT in {} does not carry a unit name",
            entity_name(unit_id)
        ))
    } else {
        Ok(words.concat())
    }
}

fn length_measure_attribute(
    entities: &BTreeMap<u64, EntityRef<'_>>,
    item_id: u64,
    subsuper: &SubSuperRecord,
) -> Result<(String, StepPartAttributeValue), String> {
    let item_record = subsuper
        .0
        .iter()
        .find(|record| record.name == "REPRESENTATION_ITEM")
        .ok_or_else(|| {
            format!(
                "complex representation item {} has no REPRESENTATION_ITEM component",
                entity_name(item_id)
            )
        })?;
    let attribute_name = string_argument(item_record, 0, "REPRESENTATION_ITEM")?;
    let measure_record = subsuper
        .0
        .iter()
        .find(|record| record.name == "LENGTH_MEASURE_WITH_UNIT")
        .ok_or_else(|| {
            format!(
                "complex representation item {} has no LENGTH_MEASURE_WITH_UNIT component",
                entity_name(item_id)
            )
        })?;
    let measure_parameter = arguments(measure_record).first().ok_or_else(|| {
        format!(
            "LENGTH_MEASURE_WITH_UNIT {} has no measure argument",
            entity_name(item_id)
        )
    })?;
    let measure = match measure_parameter {
        Parameter::Typed { keyword, parameter } if keyword == "LENGTH_MEASURE" => {
            number_parameter(parameter, "LENGTH_MEASURE")?
        }
        _ => {
            return Err(format!(
                "LENGTH_MEASURE_WITH_UNIT {} does not wrap LENGTH_MEASURE",
                entity_name(item_id)
            ))
        }
    };
    let unit_id = entity_argument(measure_record, 1, "LENGTH_MEASURE_WITH_UNIT")?;
    Ok((
        attribute_name,
        StepPartAttributeValue::LengthMeasure {
            measure,
            unit_entity_name: entity_name(unit_id),
            unit_name: unit_name(entities, unit_id)?,
        },
    ))
}

fn representation_item_attribute(
    entities: &BTreeMap<u64, EntityRef<'_>>,
    item_id: u64,
) -> Result<(String, StepPartAttributeValue), String> {
    match entities.get(&item_id) {
        Some(EntityRef::Simple(record)) if record.name == "DESCRIPTIVE_REPRESENTATION_ITEM" => {
            let attribute_name = string_argument(record, 0, "DESCRIPTIVE_REPRESENTATION_ITEM")?;
            let value = string_argument(record, 1, "DESCRIPTIVE_REPRESENTATION_ITEM")?;
            Ok((
                attribute_name,
                StepPartAttributeValue::Descriptive { value },
            ))
        }
        Some(EntityRef::Complex(subsuper)) => length_measure_attribute(entities, item_id, subsuper),
        Some(_) => Err(format!(
            "representation item {} has an unsupported entity kind",
            entity_name(item_id)
        )),
        None => Err(format!(
            "representation item {} is missing",
            entity_name(item_id)
        )),
    }
}

fn collect_attributes(
    entities: &BTreeMap<u64, EntityRef<'_>>,
    part_definitions: &BTreeSet<u64>,
    source: &SourceFileProvenance,
    skip_unsupported_items: bool,
) -> Result<Vec<StepPartAttributeRecord>, String> {
    let mut indexed = Vec::new();
    for entity in entities.values() {
        let EntityRef::Simple(pdr) = entity else {
            continue;
        };
        if pdr.name != "PROPERTY_DEFINITION_REPRESENTATION" {
            continue;
        }
        let property_id = entity_argument(pdr, 0, "PROPERTY_DEFINITION_REPRESENTATION")?;
        let representation_id = entity_argument(pdr, 1, "PROPERTY_DEFINITION_REPRESENTATION")?;
        let property = simple_record(entities, property_id, "PROPERTY_DEFINITION")?;
        let representation = simple_record(entities, representation_id, "REPRESENTATION")?;
        let property_name = string_argument(property, 0, "PROPERTY_DEFINITION")?;
        let part_definition_id = entity_argument(property, 2, "PROPERTY_DEFINITION")?;
        if !part_definitions.contains(&part_definition_id) {
            continue;
        }
        let (_, _, part_product_entity) = resolve_definition_product(entities, part_definition_id)?;
        let part_product = simple_record(entities, part_product_entity, "PRODUCT")?;
        let (part_product_id, _, _) = product_fields(part_product)?;
        let item_ids = reference_list(arguments(representation).get(1), "REPRESENTATION items")?;
        for item_id in item_ids {
            let (attribute_name, value) = match representation_item_attribute(entities, item_id) {
                Ok(pair) => pair,
                Err(_) if skip_unsupported_items => continue,
                Err(error) => return Err(error),
            };
            indexed.push((
                item_id,
                StepPartAttributeRecord {
                    property_definition_entity_name: entity_name(property_id),
                    representation_item_entity_name: entity_name(item_id),
                    part_definition_entity_name: entity_name(part_definition_id),
                    part_product_entity_name: entity_name(part_product_entity),
                    part_product_id: part_product_id.clone(),
                    property_name: property_name.clone(),
                    attribute_name,
                    value,
                    source: source.clone(),
                },
            ));
        }
    }
    indexed.sort_by_key(|(item_id, _)| *item_id);
    Ok(indexed.into_iter().map(|(_, record)| record).collect())
}

fn parse_single_part_records(
    entities: &BTreeMap<u64, EntityRef<'_>>,
    source: SourceFileProvenance,
) -> Result<StepRecords, String> {
    let mut definitions = Vec::new();
    for (id, entity) in entities {
        if let EntityRef::Simple(record) = entity {
            if record.name == "PRODUCT_DEFINITION" {
                definitions.push(*id);
            }
        }
    }
    if definitions.is_empty() {
        return Err(
            "no NEXT_ASSEMBLY_USAGE_OCCURRENCE or PRODUCT_DEFINITION entities found".to_string(),
        );
    }
    let mut resolved = BTreeMap::new();
    for def_id in definitions {
        let (_, formation_id, product_id) = resolve_definition_product(entities, def_id)?;
        resolved.entry(product_id).or_insert((def_id, formation_id));
    }
    if resolved.len() != 1 {
        return Err(format!(
            "no NEXT_ASSEMBLY_USAGE_OCCURRENCE entities found and expected 1 single-part PRODUCT, found {}",
            resolved.len()
        ));
    }
    let (&product_entity, &(definition_entity, formation_entity)) = resolved
        .iter()
        .next()
        .ok_or_else(|| "single-part PRODUCT set is empty".to_string())?;
    let product_record = simple_record(entities, product_entity, "PRODUCT")?;
    let (product_id, name, description) = product_fields(product_record)?;
    let mut part_definitions = BTreeSet::new();
    part_definitions.insert(definition_entity);
    let part_attributes = collect_attributes(entities, &part_definitions, &source, true)?;
    let part = StepPartRecord {
        entity_name: entity_name(product_entity),
        formation_entity_name: entity_name(formation_entity),
        definition_entity_name: entity_name(definition_entity),
        product_id: product_id.clone(),
        name: name.clone(),
        description: description.clone(),
        source: source.clone(),
    };
    Ok(StepRecords {
        assembly: StepAssemblyRecord {
            entity_name: entity_name(product_entity),
            formation_entity_name: entity_name(formation_entity),
            definition_entity_name: entity_name(definition_entity),
            product_id,
            name,
            description,
            part_links: Vec::new(),
            source,
        },
        parts: vec![part],
        part_attributes,
    })
}

fn parse_exchange_records(
    exchange: &Exchange,
    source: SourceFileProvenance,
) -> Result<StepRecords, String> {
    let entities = collect_entities(exchange)?;
    let mut usages = Vec::new();
    for (id, entity) in &entities {
        if let EntityRef::Simple(record) = entity {
            if record.name == "NEXT_ASSEMBLY_USAGE_OCCURRENCE" {
                usages.push((*id, *record));
            }
        }
    }
    if usages.is_empty() {
        return parse_single_part_records(&entities, source);
    }
    let mut parent_definitions = BTreeSet::new();
    for (_, usage) in &usages {
        parent_definitions.insert(entity_argument(
            usage,
            3,
            "NEXT_ASSEMBLY_USAGE_OCCURRENCE relating definition",
        )?);
    }
    if parent_definitions.len() != 1 {
        return Err(format!(
            "expected exactly one assembly definition, found {}",
            parent_definitions.len()
        ));
    }
    let assembly_definition = *parent_definitions
        .iter()
        .next()
        .ok_or_else(|| "assembly definition set is empty".to_string())?;
    let (_, assembly_formation, assembly_product) =
        resolve_definition_product(&entities, assembly_definition)?;
    let assembly_product_record = simple_record(&entities, assembly_product, "PRODUCT")?;
    let (assembly_product_id, assembly_name, assembly_description) =
        product_fields(assembly_product_record)?;

    let mut part_links = Vec::new();
    let mut parts = Vec::new();
    let mut seen_part_definitions = BTreeSet::new();
    for (usage_id, usage) in usages {
        let relating = entity_argument(
            usage,
            3,
            "NEXT_ASSEMBLY_USAGE_OCCURRENCE relating definition",
        )?;
        if relating != assembly_definition {
            continue;
        }
        let part_definition = entity_argument(
            usage,
            4,
            "NEXT_ASSEMBLY_USAGE_OCCURRENCE related definition",
        )?;
        let (_, part_formation, part_product) =
            resolve_definition_product(&entities, part_definition)?;
        let part_product_record = simple_record(&entities, part_product, "PRODUCT")?;
        let (part_product_id, part_name, part_description) = product_fields(part_product_record)?;
        part_links.push(StepAssemblyPartLink {
            usage_entity_name: entity_name(usage_id),
            assembly_definition_entity_name: entity_name(assembly_definition),
            part_definition_entity_name: entity_name(part_definition),
            part_product_entity_name: entity_name(part_product),
            part_product_id: part_product_id.clone(),
            source: source.clone(),
        });
        if seen_part_definitions.insert(part_definition) {
            parts.push(StepPartRecord {
                entity_name: entity_name(part_product),
                formation_entity_name: entity_name(part_formation),
                definition_entity_name: entity_name(part_definition),
                product_id: part_product_id,
                name: part_name,
                description: part_description,
                source: source.clone(),
            });
        }
    }
    if part_links.len() < 2 {
        return Err(format!(
            "assembly has {} part links; at least 2 are required",
            part_links.len()
        ));
    }
    let part_attributes = collect_attributes(&entities, &seen_part_definitions, &source, false)?;
    if part_attributes.is_empty() {
        return Err("no part attribute records found".to_string());
    }
    Ok(StepRecords {
        assembly: StepAssemblyRecord {
            entity_name: entity_name(assembly_product),
            formation_entity_name: entity_name(assembly_formation),
            definition_entity_name: entity_name(assembly_definition),
            product_id: assembly_product_id,
            name: assembly_name,
            description: assembly_description,
            part_links,
            source: source.clone(),
        },
        parts,
        part_attributes,
    })
}

/// Replace empty list literal parameters `()` with STEP omitted marker `$`
/// outside single-quoted string literals so `ruststep` 0.4.0 can tokenize
/// AP242 PMI presentation entities such as `COMPLEX_TRIANGULATED_SURFACE_SET`.
/// Complex entity component calls such as `CHARACTERIZED_REPRESENTATION()` are
/// left untouched because they are not preceded by `,` or `(`.
pub(crate) fn normalize_empty_step_lists(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let mut in_string = false;
    let mut prev_non_ws: Option<char> = None;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '\'' {
            out.push(ch);
            if in_string && i + 1 < chars.len() && chars[i + 1] == '\'' {
                out.push('\'');
                i += 2;
                continue;
            }
            in_string = !in_string;
            if !in_string {
                prev_non_ws = Some('\'');
            }
            i += 1;
            continue;
        }
        if !in_string && ch == '(' && matches!(prev_non_ws, Some(',') | Some('(')) {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < chars.len() && chars[j] == ')' {
                out.push('$');
                prev_non_ws = Some('$');
                i = j + 1;
                continue;
            }
        }
        out.push(ch);
        if !in_string && !ch.is_ascii_whitespace() {
            prev_non_ws = Some(ch);
        }
        i += 1;
    }
    out
}

pub fn parse_step_records(base_dir: &Path, relative_path: &str) -> Result<StepRecords, String> {
    let (text, source) = read_text_with_provenance(base_dir, relative_path)?;
    let normalized = normalize_empty_step_lists(&text);
    let exchange = ruststep::parser::parse(&normalized)
        .map_err(|error| format!("{relative_path}: cannot parse STEP Part 21 exchange: {error}"))?;
    parse_exchange_records(&exchange, source).map_err(|error| format!("{relative_path}: {error}"))
}
