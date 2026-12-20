use crate::verdict::{RequirementAnswer, SourceReference, Verdict};
use ontographia_core::prov::{percent_encode, priora_node_iri, priora_snapshot_iri};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

pub const DEFAULT_SNAPSHOT_ID: &str = "engraphia-samples";
pub const ENGRAPHIA_TOOL_BASE_IRI: &str = "https://edgesentry.io/engraphia/tools/engraphia";
pub const ENGRAPHIA_PROV_BASE_IRI: &str = "https://edgesentry.io/engraphia/provenance";

const PROV_ENTITY: &str = "prov:Entity";
const PROV_ACTIVITY: &str = "prov:Activity";
const PROV_SOFTWARE_AGENT: &str = "prov:SoftwareAgent";
const PROV_USED: &str = "prov:used";
const PROV_WAS_GENERATED_BY: &str = "prov:wasGeneratedBy";
const PROV_WAS_DERIVED_FROM: &str = "prov:wasDerivedFrom";
const PROV_WAS_ASSOCIATED_WITH: &str = "prov:wasAssociatedWith";
const PROV_GENERATED_AT_TIME: &str = "prov:generatedAtTime";
const DCTERMS_IDENTIFIER: &str = "dcterms:identifier";
const DCTERMS_IS_PART_OF: &str = "dcterms:isPartOf";
const RDFS_LABEL: &str = "rdfs:label";
const SC_SOFTWARE_VERSION: &str = "sc:softwareVersion";
const XSD_DATE_TIME: &str = "xsd:dateTime";
const OTG_SNAPSHOT_ID: &str = "otg:snapshotId";
const ENGRAPHIA_FILE_PATH: &str = "engraphia:filePath";
const ENGRAPHIA_SHA256: &str = "engraphia:sha256";
const ENGRAPHIA_ITEM_KIND: &str = "engraphia:itemKind";
const ENGRAPHIA_SOURCE_FILE: &str = "engraphia:sourceFile";
const ENGRAPHIA_SOURCE_IDENTIFIER: &str = "engraphia:sourceIdentifier";
const ENGRAPHIA_SOURCE_SHA256: &str = "engraphia:sourceSha256";
const ENGRAPHIA_PRIORA_NODE_KIND: &str = "engraphia:prioraNodeKind";
const ENGRAPHIA_SOURCE_URL: &str = "engraphia:sourceUrl";
const ENGRAPHIA_LICENSE: &str = "engraphia:license";
const ENGRAPHIA_VERDICT: &str = "engraphia:verdict";
const ENGRAPHIA_VERDICT_REASON: &str = "engraphia:verdictReason";

#[derive(Debug, Clone, Copy)]
pub struct ProvenanceOptions<'a> {
    pub snapshot_id: &'a str,
    pub generated_at: Option<&'a str>,
}

impl<'a> Default for ProvenanceOptions<'a> {
    fn default() -> Self {
        Self {
            snapshot_id: DEFAULT_SNAPSHOT_ID,
            generated_at: None,
        }
    }
}

pub fn snapshot_iri(snapshot_id: &str) -> String {
    priora_snapshot_iri(snapshot_id)
}

pub fn node_entity_iri(snapshot_id: &str, node_id: &str) -> String {
    priora_node_iri(snapshot_id, node_id)
}

pub fn source_file_entity_iri(snapshot_id: &str, source_file: &str) -> String {
    format!(
        "{}/files/{}",
        priora_snapshot_iri(snapshot_id),
        percent_encode(source_file)
    )
}

pub fn evaluation_activity_iri(snapshot_id: &str, requirement_id: &str) -> String {
    format!(
        "{ENGRAPHIA_PROV_BASE_IRI}/snapshots/{}/requirements/{}#evaluation",
        percent_encode(snapshot_id),
        percent_encode(requirement_id)
    )
}

pub fn verdict_entity_iri(snapshot_id: &str, requirement_id: &str) -> String {
    format!(
        "{ENGRAPHIA_PROV_BASE_IRI}/snapshots/{}/requirements/{}#verdict",
        percent_encode(snapshot_id),
        percent_encode(requirement_id)
    )
}

pub fn engraphia_tool_iri() -> String {
    format!("{ENGRAPHIA_TOOL_BASE_IRI}/{}", env!("CARGO_PKG_VERSION"))
}

struct Item<'a> {
    id: &'a str,
    kind: &'static str,
    source: &'a SourceReference,
}

fn answer_items(answer: &RequirementAnswer) -> Vec<Item<'_>> {
    let mut items = Vec::with_capacity(1 + answer.parts.len() + answer.analyses.len());
    items.push(Item {
        id: &answer.requirement.id,
        kind: "requirement",
        source: &answer.requirement.source,
    });
    items.extend(answer.parts.iter().map(|part| Item {
        id: &part.part_id,
        kind: "part",
        source: &part.source,
    }));
    items.extend(answer.analyses.iter().map(|analysis| Item {
        id: &analysis.analysis_id,
        kind: "analysis",
        source: &analysis.source,
    }));
    items
}

fn verdict_name(verdict: &Verdict) -> &'static str {
    match verdict {
        Verdict::Pass => "pass",
        Verdict::Fail => "fail",
        Verdict::NotEvaluated { .. } => "not_evaluated",
    }
}

pub fn emit_answer_provenance(
    answer: &RequirementAnswer,
    options: &ProvenanceOptions<'_>,
) -> String {
    let snapshot_id = options.snapshot_id;
    let snapshot_iri = snapshot_iri(snapshot_id);
    let tool_iri = engraphia_tool_iri();
    let items = answer_items(answer);
    let requirement_node_iri = node_entity_iri(snapshot_id, &answer.requirement.id);
    let evaluation_iri = evaluation_activity_iri(snapshot_id, &answer.requirement.id);
    let verdict_iri = verdict_entity_iri(snapshot_id, &answer.requirement.id);

    let mut graph = TurtleGraph::default();
    graph.add_type(&snapshot_iri, PROV_ENTITY);
    graph.add_literal(&snapshot_iri, DCTERMS_IDENTIFIER, snapshot_id);

    graph.add_type(&tool_iri, PROV_SOFTWARE_AGENT);
    graph.add_literal(&tool_iri, DCTERMS_IDENTIFIER, "engraphia");
    graph.add_literal(
        &tool_iri,
        RDFS_LABEL,
        &format!("engraphia {}", env!("CARGO_PKG_VERSION")),
    );
    graph.add_literal(&tool_iri, SC_SOFTWARE_VERSION, env!("CARGO_PKG_VERSION"));

    let mut source_files = BTreeMap::new();
    for item in &items {
        source_files
            .entry(item.source.source_file.as_str())
            .or_insert(item.source);
    }
    for (source_file, source) in source_files {
        let file_iri = source_file_entity_iri(snapshot_id, source_file);
        graph.add_type(&file_iri, PROV_ENTITY);
        graph.add_literal(&file_iri, DCTERMS_IDENTIFIER, source_file);
        graph.add_iri(&file_iri, DCTERMS_IS_PART_OF, &snapshot_iri);
        graph.add_literal(&file_iri, ENGRAPHIA_FILE_PATH, source_file);
        graph.add_literal(&file_iri, ENGRAPHIA_SHA256, &source.source_sha256);
    }

    for item in &items {
        let node_iri = node_entity_iri(snapshot_id, item.id);
        let source = item.source;
        let file_iri = source_file_entity_iri(snapshot_id, &source.source_file);
        graph.add_type(&node_iri, PROV_ENTITY);
        graph.add_literal(&node_iri, DCTERMS_IDENTIFIER, item.id);
        graph.add_iri(&node_iri, DCTERMS_IS_PART_OF, &snapshot_iri);
        graph.add_literal(&node_iri, OTG_SNAPSHOT_ID, snapshot_id);
        graph.add_literal(&node_iri, ENGRAPHIA_ITEM_KIND, item.kind);
        graph.add_literal(&node_iri, ENGRAPHIA_SOURCE_FILE, &source.source_file);
        graph.add_literal(
            &node_iri,
            ENGRAPHIA_SOURCE_IDENTIFIER,
            &source.source_identifier,
        );
        graph.add_literal(&node_iri, ENGRAPHIA_SOURCE_SHA256, &source.source_sha256);
        graph.add_iri(&node_iri, PROV_WAS_DERIVED_FROM, &file_iri);
    }

    graph.add_type(&evaluation_iri, PROV_ACTIVITY);
    graph.add_iri(&evaluation_iri, PROV_WAS_ASSOCIATED_WITH, &tool_iri);
    graph.add_iri(&evaluation_iri, PROV_USED, &snapshot_iri);
    graph.add_iri(&evaluation_iri, PROV_USED, &requirement_node_iri);
    for part in &answer.parts {
        graph.add_iri(
            &evaluation_iri,
            PROV_USED,
            &node_entity_iri(snapshot_id, &part.part_id),
        );
    }
    for analysis in &answer.analyses {
        graph.add_iri(
            &evaluation_iri,
            PROV_USED,
            &node_entity_iri(snapshot_id, &analysis.analysis_id),
        );
    }

    let mut priora_source_files = BTreeMap::new();
    for node in &answer.priora_nodes {
        let p_snapshot_iri = priora_snapshot_iri(&node.snapshot_id);
        graph.add_type(&p_snapshot_iri, PROV_ENTITY);
        graph.add_literal(&p_snapshot_iri, DCTERMS_IDENTIFIER, &node.snapshot_id);

        let p_file_iri = source_file_entity_iri(&node.snapshot_id, &node.source.source_file);
        priora_source_files
            .entry(p_file_iri.clone())
            .or_insert_with(|| (node.snapshot_id.as_str(), &node.source));

        let p_node_iri = priora_node_iri(&node.snapshot_id, &node.node_id);
        graph.add_type(&p_node_iri, PROV_ENTITY);
        graph.add_literal(&p_node_iri, DCTERMS_IDENTIFIER, &node.node_id);
        graph.add_iri(&p_node_iri, DCTERMS_IS_PART_OF, &p_snapshot_iri);
        graph.add_literal(&p_node_iri, OTG_SNAPSHOT_ID, &node.snapshot_id);
        graph.add_literal(&p_node_iri, ENGRAPHIA_ITEM_KIND, "priora_node");
        graph.add_literal(&p_node_iri, ENGRAPHIA_PRIORA_NODE_KIND, &node.node_kind);
        graph.add_iri(&p_node_iri, ENGRAPHIA_SOURCE_URL, &node.source_url);
        graph.add_literal(&p_node_iri, ENGRAPHIA_LICENSE, &node.license);
        graph.add_literal(&p_node_iri, ENGRAPHIA_SOURCE_FILE, &node.source.source_file);
        graph.add_literal(
            &p_node_iri,
            ENGRAPHIA_SOURCE_IDENTIFIER,
            &node.source.source_identifier,
        );
        graph.add_literal(
            &p_node_iri,
            ENGRAPHIA_SOURCE_SHA256,
            &node.source.source_sha256,
        );
        graph.add_iri(&p_node_iri, PROV_WAS_DERIVED_FROM, &p_file_iri);

        graph.add_iri(&evaluation_iri, PROV_USED, &p_snapshot_iri);
        graph.add_iri(&evaluation_iri, PROV_USED, &p_node_iri);
    }
    for (p_file_iri, (p_snapshot_id, source)) in priora_source_files {
        let p_snapshot_iri = priora_snapshot_iri(p_snapshot_id);
        graph.add_type(&p_file_iri, PROV_ENTITY);
        graph.add_literal(&p_file_iri, DCTERMS_IDENTIFIER, &source.source_file);
        graph.add_iri(&p_file_iri, DCTERMS_IS_PART_OF, &p_snapshot_iri);
        graph.add_literal(&p_file_iri, ENGRAPHIA_FILE_PATH, &source.source_file);
        graph.add_literal(&p_file_iri, ENGRAPHIA_SHA256, &source.source_sha256);
    }

    graph.add_type(&verdict_iri, PROV_ENTITY);
    graph.add_literal(
        &verdict_iri,
        DCTERMS_IDENTIFIER,
        &format!("{}:verdict", answer.requirement.id),
    );
    graph.add_literal(
        &verdict_iri,
        ENGRAPHIA_VERDICT,
        verdict_name(&answer.overall_verdict),
    );
    if let Verdict::NotEvaluated { reason } = &answer.overall_verdict {
        graph.add_literal(&verdict_iri, ENGRAPHIA_VERDICT_REASON, reason);
    }
    graph.add_iri(&verdict_iri, PROV_WAS_GENERATED_BY, &evaluation_iri);
    graph.add_iri(&verdict_iri, PROV_WAS_DERIVED_FROM, &requirement_node_iri);
    for analysis in &answer.analyses {
        graph.add_iri(
            &verdict_iri,
            PROV_WAS_DERIVED_FROM,
            &node_entity_iri(snapshot_id, &analysis.analysis_id),
        );
    }
    if let Some(generated_at) = options.generated_at {
        graph.add_typed_literal(
            &verdict_iri,
            PROV_GENERATED_AT_TIME,
            generated_at,
            XSD_DATE_TIME,
        );
    }

    graph.render()
}

fn escape_turtle_literal(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || (0x7f..=0x9f).contains(&(c as u32)) => {
                write!(out, "\\u{:04X}", c as u32).expect("writing to String cannot fail");
            }
            other => out.push(other),
        }
    }
    out
}

#[derive(Default)]
pub(crate) struct TurtleGraph {
    triples: BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
}

impl TurtleGraph {
    pub(crate) fn add_type(&mut self, subject: &str, rdf_type: &str) {
        self.add_object(subject, "a", rdf_type.to_owned());
    }

    pub(crate) fn add_iri(&mut self, subject: &str, predicate: &str, object_iri: &str) {
        self.add_object(subject, predicate, format!("<{object_iri}>"));
    }

    pub(crate) fn add_literal(&mut self, subject: &str, predicate: &str, value: &str) {
        self.add_object(
            subject,
            predicate,
            format!("\"{}\"", escape_turtle_literal(value)),
        );
    }

    pub(crate) fn add_typed_literal(
        &mut self,
        subject: &str,
        predicate: &str,
        value: &str,
        datatype: &str,
    ) {
        self.add_object(
            subject,
            predicate,
            format!("\"{}\"^^{datatype}", escape_turtle_literal(value)),
        );
    }

    pub(crate) fn add_object(&mut self, subject: &str, predicate: &str, object: String) {
        self.triples
            .entry(subject.to_owned())
            .or_default()
            .entry(predicate.to_owned())
            .or_default()
            .insert(object);
    }

    pub(crate) fn render(&self) -> String {
        let mut out = String::new();
        out.push_str("@prefix prov: <http://www.w3.org/ns/prov#> .\n");
        out.push_str("@prefix priora: <https://edgesentry.io/priora/ontology/lineage#> .\n");
        out.push_str("@prefix dcterms: <http://purl.org/dc/terms/> .\n");
        out.push_str("@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n");
        out.push_str("@prefix sc: <https://schema.org/> .\n");
        out.push_str("@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .\n");
        out.push_str("@prefix otg: <https://edgesentry.io/ontographia/ontology/provenance#> .\n");
        out.push_str(
            "@prefix engraphia: <https://edgesentry.io/engraphia/ontology/provenance#> .\n\n",
        );

        for (subject_index, (subject, predicates)) in self.triples.iter().enumerate() {
            if subject_index > 0 {
                out.push('\n');
            }
            write!(out, "<{subject}>").expect("writing to String cannot fail");
            for (index, (predicate, objects)) in predicates.iter().enumerate() {
                if index == 0 {
                    write!(out, " {predicate} ").expect("writing to String cannot fail");
                } else {
                    write!(out, " ;\n    {predicate} ").expect("writing to String cannot fail");
                }
                for (object_index, object) in objects.iter().enumerate() {
                    if object_index > 0 {
                        out.push_str(",\n        ");
                    }
                    out.push_str(object);
                }
            }
            out.push_str(" .\n");
        }
        out
    }
}
