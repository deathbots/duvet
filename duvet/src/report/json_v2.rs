// Copyright Amazon.com, Inc. or its affiliates. All Rights Reserved.
// SPDX-License-Identifier: Apache-2.0

//! JSON v2 format for duvet reports.
//!
//! This module provides a roundtrip-friendly JSON format that can be serialized
//! and deserialized, enabling multi-package report merging and tooling integration.
//!
//! # Schema
//!
//! ```json
//! {
//!   "version": "2.0",
//!   "blob_link": "<optional string>",
//!   "issue_link": "<optional string>",
//!   "specifications": {
//!     "<spec_path>": {
//!       "title": "<optional string>",
//!       "format": "<string>",
//!       "sections": [
//!         {
//!           "id": "<string>",
//!           "title": "<string>",
//!           "lines": [
//!             { "type": "plain", "content": "<string>" },
//!             { "type": "segmented", "content": [
//!               {
//!                 "annotation_ids": ["<stable_id>", ...],
//!                 "status": "<u8 bitmask>",
//!                 "text": "<string>"
//!               }
//!             ]}
//!           ],
//!           "requirements": ["<stable_id>", ...]
//!         }
//!       ]
//!     }
//!   },
//!   "annotations": [
//!     {
//!       "id": "<16-char hex stable ID>",
//!       "source": "<file path>",
//!       "blob_link": "<optional string>",
//!       "target_path": "<resolved spec path or URL>",
//!       "target_section": "<optional string>",
//!       "quote": "<string>",
//!       "type": "SPEC | TEST | CITATION | EXCEPTION | TODO | IMPLICATION",
//!       "level": "AUTO | MAY | SHOULD | MUST",
//!       "line": "<optional usize>",
//!       "comment": "<optional string>",
//!       "feature": "<optional string>",
//!       "tracking_issue": "<optional string>",
//!       "tags": ["<string>", ...]
//!     }
//!   ],
//!   "coverage": {
//!     "<stable_id>": {
//!       "spec": "<usize, omitted if 0>",
//!       "incomplete": "<usize, omitted if 0>",
//!       "citation": "<usize, omitted if 0>",
//!       "implication": "<usize, omitted if 0>",
//!       "test": "<usize, omitted if 0>",
//!       "exception": "<usize, omitted if 0>",
//!       "todo": "<usize, omitted if 0>",
//!       "related": ["<stable_id>", ...]
//!     }
//!   },
//!   "refs": [
//!     {
//!       "spec": "<bool, omitted if false>",
//!       "citation": "<bool, omitted if false>",
//!       "implication": "<bool, omitted if false>",
//!       "test": "<bool, omitted if false>",
//!       "exception": "<bool, omitted if false>",
//!       "todo": "<bool, omitted if false>",
//!       "level": "AUTO | MAY | SHOULD | MUST  (omitted if AUTO)"
//!     }
//!   ]
//! }
//! ```

use crate::{
    annotation::{stable_annotation_id, AnnotationLevel},
    reference::Reference,
    report::{ReportResult, TargetReport},
    specification::Line,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// Returns true if the value is zero. Used with `skip_serializing_if`.
#[inline]
fn is_zero(v: &usize) -> bool {
    *v == 0
}

// ── StatusBitmask constants ──────────────────────────────────────────────────

/// Bit position for the `spec` coverage flag.
pub const BIT_SPEC: u8 = 0;
/// Bit position for the `citation` coverage flag.
pub const BIT_CITATION: u8 = 1;
/// Bit position for the `implication` coverage flag.
pub const BIT_IMPLICATION: u8 = 2;
/// Bit position for the `test` coverage flag.
pub const BIT_TEST: u8 = 3;
/// Bit position for the `exception` coverage flag.
pub const BIT_EXCEPTION: u8 = 4;
/// Bit position for the `todo` coverage flag.
pub const BIT_TODO: u8 = 5;

/// Mask that isolates the annotation-level bits (bits 6-7).
pub const LEVEL_MASK: u8 = 0b1100_0000;
/// Number of bits to shift when encoding/decoding the annotation level.
pub const LEVEL_SHIFT: u8 = 6;

/// Encode coverage flags and an annotation level into a single `u8` bitmask.
///
/// # Bit layout
///
/// ```text
/// Bit:    7   6   5   4   3   2   1   0
///       +---+---+---+---+---+---+---+---+
///       | level |todo|exc|tst|imp|cit|spc|
///       +---+---+---+---+---+---+---+---+
/// ```
///
/// Level encoding: Auto = 0, May = 1, Should = 2, Must = 3.
#[allow(dead_code)]
pub fn encode_status(
    spec: bool,
    citation: bool,
    implication: bool,
    test: bool,
    exception: bool,
    todo: bool,
    level: AnnotationLevel,
) -> u8 {
    let level_bits = match level {
        AnnotationLevel::Auto => 0u8,
        AnnotationLevel::May => 1,
        AnnotationLevel::Should => 2,
        AnnotationLevel::Must => 3,
    };

    (u8::from(spec) << BIT_SPEC)
        | (u8::from(citation) << BIT_CITATION)
        | (u8::from(implication) << BIT_IMPLICATION)
        | (u8::from(test) << BIT_TEST)
        | (u8::from(exception) << BIT_EXCEPTION)
        | (u8::from(todo) << BIT_TODO)
        | (level_bits << LEVEL_SHIFT)
}

/// Decode a `u8` bitmask into individual coverage flags and annotation level.
///
/// This is the inverse of [`encode_status`]. Every `u8` value produced by
/// `encode_status` will round-trip back to the original inputs.
///
/// # Returns
///
/// A tuple of `(spec, citation, implication, test, exception, todo, level)`.
#[allow(dead_code)]
pub fn decode_status(status: u8) -> (bool, bool, bool, bool, bool, bool, AnnotationLevel) {
    let spec = (status >> BIT_SPEC) & 1 != 0;
    let citation = (status >> BIT_CITATION) & 1 != 0;
    let implication = (status >> BIT_IMPLICATION) & 1 != 0;
    let test = (status >> BIT_TEST) & 1 != 0;
    let exception = (status >> BIT_EXCEPTION) & 1 != 0;
    let todo = (status >> BIT_TODO) & 1 != 0;

    let level_bits = (status & LEVEL_MASK) >> LEVEL_SHIFT;
    let level = match level_bits {
        0 => AnnotationLevel::Auto,
        1 => AnnotationLevel::May,
        2 => AnnotationLevel::Should,
        _ => AnnotationLevel::Must,
    };

    (spec, citation, implication, test, exception, todo, level)
}

/// Encode a single annotation type and level into a bitmask.
///
/// This is the primary encoding function used during segment building.
/// It sets the single bit corresponding to `anno_type` and encodes `level`
/// in bits 6-7.
pub fn encode_annotation(anno_type: crate::annotation::AnnotationType, level: AnnotationLevel) -> u8 {
    use crate::annotation::AnnotationType;

    let bit = match anno_type {
        AnnotationType::Spec => BIT_SPEC,
        AnnotationType::Citation => BIT_CITATION,
        AnnotationType::Implication => BIT_IMPLICATION,
        AnnotationType::Test => BIT_TEST,
        AnnotationType::Exception => BIT_EXCEPTION,
        AnnotationType::Todo => BIT_TODO,
    };

    let level_bits = match level {
        AnnotationLevel::Auto => 0u8,
        AnnotationLevel::May => 1,
        AnnotationLevel::Should => 2,
        AnnotationLevel::Must => 3,
    };

    (1u8 << bit) | (level_bits << LEVEL_SHIFT)
}

/// Merge two status bitmasks.
///
/// Coverage flags (bits 0-5) are combined with bitwise OR.
/// Level (bits 6-7) takes the maximum value.
///
/// # Properties
/// - Associative: `merge(merge(a, b), c) == merge(a, merge(b, c))`
/// - Commutative: `merge(a, b) == merge(b, a)`
/// - Identity: `merge(a, 0) == a`
pub fn merge_status(a: u8, b: u8) -> u8 {
    let flags_a = a & !LEVEL_MASK;
    let flags_b = b & !LEVEL_MASK;
    let merged_flags = flags_a | flags_b;

    let level_a = (a & LEVEL_MASK) >> LEVEL_SHIFT;
    let level_b = (b & LEVEL_MASK) >> LEVEL_SHIFT;
    let merged_level = level_a.max(level_b) << LEVEL_SHIFT;

    merged_flags | merged_level
}

/// Format a status bitmask as a human-readable string.
///
/// Only lists flags that are set. Includes "level=X" if the level is not Auto.
///
/// # Examples
///
/// ```ignore
/// assert_eq!(format_status(0), "");
/// assert_eq!(format_status(193), "spec, level=Must");
/// assert_eq!(format_status(201), "spec, test, level=Must");
/// ```
/// Format a status bitmask as a human-readable string.
///
/// Only lists flags that are set. Includes "level=X" if the level is not Auto.
///
/// # Examples
///
/// ```ignore
/// assert_eq!(format_status(0), "");
/// assert_eq!(format_status(193), "spec, level=Must");
/// assert_eq!(format_status(201), "spec, test, level=Must");
/// ```
#[allow(dead_code)]
pub fn format_status(status: u8) -> String {
    let mut parts: Vec<&str> = Vec::new();

    let flags: [(u8, &str); 6] = [
        (BIT_SPEC, "spec"),
        (BIT_CITATION, "citation"),
        (BIT_IMPLICATION, "implication"),
        (BIT_TEST, "test"),
        (BIT_EXCEPTION, "exception"),
        (BIT_TODO, "todo"),
    ];

    for (bit, name) in &flags {
        if status & (1 << bit) != 0 {
            parts.push(name);
        }
    }

    let level_bits = (status & LEVEL_MASK) >> LEVEL_SHIFT;
    let level_str;
    if level_bits != 0 {
        let level_name = match level_bits {
            1 => "May",
            2 => "Should",
            _ => "Must",
        };
        level_str = format!("level={level_name}");
        parts.push(&level_str);
    }

    parts.join(", ")
}




/// The top-level v2 report structure.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(test, derive(bolero::TypeGenerator))]
pub struct ReportV2 {
    /// Format version, always "2.0"
    pub version: String,

    /// Optional link template for source blob URLs
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blob_link: Option<String>,

    /// Optional link template for issue tracking
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue_link: Option<String>,

    /// Map of specification path to specification data
    pub specifications: BTreeMap<String, SpecificationV2>,

    /// All annotations in the report
    pub annotations: Vec<AnnotationV2>,

    /// Coverage statistics keyed by stable annotation ID
    pub coverage: BTreeMap<String, CoverageStatus>,
}

/// A specification document in v2 format.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(test, derive(bolero::TypeGenerator))]
pub struct SpecificationV2 {
    /// Optional title of the specification
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,

    /// Format of the specification (e.g., "ietf", "markdown")
    pub format: String,

    /// Sections within the specification
    pub sections: Vec<SectionV2>,
}

/// A section within a specification.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(test, derive(bolero::TypeGenerator))]
pub struct SectionV2 {
    /// Section identifier
    pub id: String,

    /// Section title
    pub title: String,

    /// Lines in the section, either plain or segmented
    pub lines: Vec<LineV2>,

    /// Requirement identifiers in this section
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requirements: Vec<String>,
}

/// A line in a specification section.
///
/// Lines can be either plain text (no annotation coverage) or segmented
/// (split at annotation coverage boundaries).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(test, derive(bolero::TypeGenerator))]
#[serde(untagged)]
pub enum LineV2 {
    /// A plain text line with no annotation coverage
    Plain(String),
    /// A line segmented by annotation coverage boundaries
    Segmented(Vec<LineSegmentV2>),
}

/// A segment of a line with annotation coverage information.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(test, derive(bolero::TypeGenerator))]
#[serde(deny_unknown_fields)]
pub struct LineSegmentV2 {
    /// Stable IDs of annotations covering this segment
    pub annotation_ids: Vec<String>,

    /// Status bitmask encoding coverage flags and level
    /// Bits 0-5: spec, citation, implication, test, exception, todo
    /// Bits 6-7: level (0=Auto, 1=May, 2=Should, 3=Must)
    pub status: u8,

    /// The text content of this segment
    pub text: String,
}

/// An annotation in v2 format.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(test, derive(bolero::TypeGenerator))]
pub struct AnnotationV2 {
    /// Stable content-derived ID (16-char hex)
    pub id: String,

    /// Source file path where the annotation is defined
    pub source: String,

    /// Optional link to the source blob
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blob_link: Option<String>,

    /// Target specification path
    pub target_path: String,

    /// Optional target section within the specification
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_section: Option<String>,

    /// Quoted text from the specification
    pub quote: String,

    /// Annotation type
    #[serde(rename = "type")]
    pub anno_type: AnnotationType,

    /// Annotation level (Auto, May, Should, Must)
    pub level: AnnotationLevel,

    /// Line number in the source file
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,

    /// Optional comment
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,

    /// Optional feature flag
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feature: Option<String>,

    /// Optional tracking issue reference
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tracking_issue: Option<String>,

    /// Tags associated with the annotation
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

/// Annotation type for v2 format.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[cfg_attr(test, derive(bolero::TypeGenerator))]
pub enum AnnotationType {
    #[serde(rename = "SPEC")]
    Spec,
    #[serde(rename = "TEST")]
    Test,
    #[default]
    #[serde(rename = "CITATION")]
    Citation,
    #[serde(rename = "EXCEPTION")]
    Exception,
    #[serde(rename = "TODO")]
    Todo,
    #[serde(rename = "IMPLICATION")]
    Implication,
}

impl From<crate::annotation::AnnotationType> for AnnotationType {
    fn from(anno_type: crate::annotation::AnnotationType) -> Self {
        match anno_type {
            crate::annotation::AnnotationType::Spec => AnnotationType::Spec,
            crate::annotation::AnnotationType::Test => AnnotationType::Test,
            crate::annotation::AnnotationType::Citation => AnnotationType::Citation,
            crate::annotation::AnnotationType::Exception => AnnotationType::Exception,
            crate::annotation::AnnotationType::Todo => AnnotationType::Todo,
            crate::annotation::AnnotationType::Implication => AnnotationType::Implication,
        }
    }
}

/// Coverage statistics for a SPEC annotation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[cfg_attr(test, derive(bolero::TypeGenerator))]
pub struct CoverageStatus {
    /// Total bytes in the spec annotation
    #[serde(default, skip_serializing_if = "is_zero")]
    pub spec: usize,

    /// Incomplete (uncovered) bytes
    #[serde(default, skip_serializing_if = "is_zero")]
    pub incomplete: usize,

    /// Bytes covered by citations
    #[serde(default, skip_serializing_if = "is_zero")]
    pub citation: usize,

    /// Bytes covered by implications
    #[serde(default, skip_serializing_if = "is_zero")]
    pub implication: usize,

    /// Bytes covered by tests
    #[serde(default, skip_serializing_if = "is_zero")]
    pub test: usize,

    /// Bytes covered by exceptions
    #[serde(default, skip_serializing_if = "is_zero")]
    pub exception: usize,

    /// Bytes marked as TODO
    #[serde(default, skip_serializing_if = "is_zero")]
    pub todo: usize,

    /// Stable IDs of related (non-SPEC) annotations providing coverage
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related: Vec<String>,
}

impl AnnotationLevel {
    /// Returns true if the level is Auto (default)
    #[allow(dead_code)]
    pub fn is_auto(&self) -> bool {
        matches!(self, AnnotationLevel::Auto)
    }
}

/// Input reference for line segmentation.
///
/// This struct captures the information needed from a Reference to segment a line.
#[derive(Debug, Clone)]
pub struct SegmentRef {
    /// Start byte offset (absolute, in the specification)
    pub start: usize,
    /// End byte offset (absolute, in the specification)
    pub end: usize,
    /// Stable annotation ID
    pub stable_id: String,
    /// Annotation type
    pub anno_type: crate::annotation::AnnotationType,
    /// Annotation level
    pub level: AnnotationLevel,
}

/// Segment a line based on annotation coverage boundaries.
///
/// Takes a line (as text and its byte offset) and references that overlap with it,
/// and returns either a Plain line (if no references) or a Segmented line with
/// segments split at annotation boundaries.
///
/// # Arguments
/// * `line_text` - The text content of the line
/// * `line_offset` - The byte offset where this line starts in the specification
/// * `refs` - References that overlap with this line
///
/// # Returns
/// * `LineV2::Plain` if no references overlap the line
/// * `LineV2::Segmented` with segments split at annotation boundaries
pub fn segment_line(
    line_text: &str,
    line_offset: usize,
    refs: &[SegmentRef],
) -> LineV2 {
    // If no references, return plain line
    if refs.is_empty() {
        return LineV2::Plain(line_text.to_string());
    }

    let line_len = line_text.len();

    // Collect all boundary points within the line
    let mut boundaries = std::collections::BTreeSet::new();
    boundaries.insert(0usize); // Start of line (relative)
    boundaries.insert(line_len); // End of line (relative)

    for r in refs {
        // Clamp reference bounds to line bounds and convert to relative offsets
        let ref_start_rel = r.start.saturating_sub(line_offset).min(line_len);
        let ref_end_rel = r.end.saturating_sub(line_offset).min(line_len);

        if ref_start_rel < line_len {
            boundaries.insert(ref_start_rel);
        }
        if ref_end_rel > 0 && ref_end_rel <= line_len {
            boundaries.insert(ref_end_rel);
        }
    }

    // Convert to sorted vec for iteration
    let boundary_list: Vec<usize> = boundaries.into_iter().collect();

    // Build segments between consecutive boundaries
    let mut segments = Vec::new();

    for window in boundary_list.windows(2) {
        let seg_start = window[0];
        let seg_end = window[1];

        // Skip zero-length segments
        if seg_start >= seg_end {
            continue;
        }

        // Find annotations covering this segment (in absolute coordinates)
        let seg_start_abs = line_offset + seg_start;
        let seg_end_abs = line_offset + seg_end;

        let mut covering_ids = Vec::new();
        let mut status: u8 = 0;

        for r in refs {
            // A reference covers this segment if the segment is fully within the reference range
            if r.start <= seg_start_abs && seg_end_abs <= r.end {
                covering_ids.push(r.stable_id.clone());
                status = merge_status(status, encode_annotation(r.anno_type, r.level));
            }
        }

        let text = line_text[seg_start..seg_end].to_string();

        segments.push(LineSegmentV2 {
            annotation_ids: covering_ids,
            status,
            text,
        });
    }

    // Refs were non-empty, so always return Segmented even if no ref fully covers the line.
    // Segments with no covering annotations get status 0 (the default empty status).
    LineV2::Segmented(segments)
}

impl ReportV2 {
    /// Build a v2 report from the internal report result.
    ///
    /// This converts the internal ReportResult structure into the roundtrip-friendly
    /// v2 JSON format with stable annotation IDs, segmented lines, and coverage statistics.
    pub fn from_report_result(report: &ReportResult) -> Self {
        // Step 1: Build stable ID mapping for all annotations
        // Maps internal annotation ID (usize) to stable string ID
        let mut stable_id_map: HashMap<usize, String> = HashMap::new();
        let mut annotations_v2: Vec<AnnotationV2> = Vec::new();

        // Build annotation ID mapping and convert annotations
        for (idx, annotation) in report.annotations.iter().enumerate() {
            let stable_id = stable_annotation_id(annotation);
            stable_id_map.insert(idx, stable_id.clone());

            // Step 2: Convert annotations to AnnotationV2 with stable IDs and quotes
            let anno_v2 = AnnotationV2 {
                id: stable_id,
                source: annotation.source.to_string_lossy().to_string(),
                blob_link: annotation.blob_link.as_ref().map(|s| s.to_string()),
                target_path: annotation.resolve_target_path(),
                target_section: annotation.target_section().map(|s| s.to_string()),
                quote: annotation.quote.clone(),
                anno_type: annotation.anno.into(),
                level: annotation.level,
                line: if annotation.anno_line > 0 {
                    Some(annotation.anno_line)
                } else {
                    None
                },
                comment: if annotation.comment.is_empty() {
                    None
                } else {
                    Some(annotation.comment.clone())
                },
                feature: if annotation.feature.is_empty() {
                    None
                } else {
                    Some(annotation.feature.clone())
                },
                tracking_issue: if annotation.tracking_issue.is_empty() {
                    None
                } else {
                    Some(annotation.tracking_issue.clone())
                },
                tags: annotation.tags.iter().cloned().collect(),
            };
            annotations_v2.push(anno_v2);
        }

        // Step 3: Convert specifications with segmented lines
        let mut specifications_v2: BTreeMap<String, SpecificationV2> = BTreeMap::new();

        for (target, target_report) in report.targets.iter() {
            let spec_v2 = build_specification_v2(target_report, &stable_id_map);
            specifications_v2.insert(target.path.to_string(), spec_v2);
        }

        // Step 4: Build coverage map with stable ID keys
        let mut coverage: BTreeMap<String, CoverageStatus> = BTreeMap::new();

        for (_, target_report) in report.targets.iter() {
            for (anno_id, status) in target_report.statuses.iter() {
                // Get the stable ID for this annotation
                if let Some(stable_id) = stable_id_map.get(anno_id) {
                    let coverage_status = CoverageStatus {
                        spec: status.spec,
                        incomplete: status.incomplete,
                        citation: status.citation,
                        implication: status.implication,
                        test: status.test,
                        exception: status.exception,
                        todo: status.todo,
                        related: status
                            .related
                            .iter()
                            .filter_map(|id| stable_id_map.get(id).cloned())
                            .collect(),
                    };
                    coverage.insert(stable_id.clone(), coverage_status);
                }
            }
        }

        // Return the complete ReportV2 with version "2.0"
        ReportV2 {
            version: "2.0".to_string(),
            blob_link: report.blob_link.map(|s| s.to_string()),
            issue_link: report.issue_link.map(|s| s.to_string()),
            specifications: specifications_v2,
            annotations: annotations_v2,
            coverage,
        }
    }
}

/// Build a SpecificationV2 from a TargetReport.
///
/// A TargetReport contains a specification (the parsed document) and a flat list
/// of references (annotations matched to byte ranges in the spec text). This
/// function restructures that data into the v2 section-oriented format where each
/// line of spec text carries its annotation coverage information inline.
fn build_specification_v2(
    target_report: &TargetReport,
    stable_id_map: &HashMap<usize, String>,
) -> SpecificationV2 {
    // Step 1: Index references by line number and collect per-section requirements.
    //
    // We need two indexes built from the flat reference list:
    //   - line_refs: which references overlap each line (for segmentation in step 2)
    //   - section_requirements: which SPEC annotations define requirements in each
    //     section (surfaced in the output so consumers know what needs coverage)
    let mut line_refs: HashMap<usize, Vec<&Reference>> = HashMap::new();
    let mut section_requirements: HashMap<String, Vec<String>> = HashMap::new();

    for reference in &target_report.references {
        // SPEC annotations represent the requirement itself. Track them per section
        // so we can list which requirements belong to each section in the output.
        //
        // Section IDs are the URL fragment from annotation targets (the part after
        // `#`). For IETF RFCs: `section-N.N` or `appendix-A`. For Markdown specs:
        // the slugified heading text (e.g., `## Feature A` → `feature-a`).
        if reference.annotation.anno == crate::annotation::AnnotationType::Spec {
            if let Some(section_id) = reference.annotation.target_section() {
                let stable_id = stable_id_map
                    .get(&reference.annotation.id)
                    .cloned()
                    .unwrap_or_default();
                section_requirements
                    .entry(section_id.to_string())
                    .or_default()
                    .push(stable_id);
            }
        }

        // Index every reference by the spec line numbers it spans, so we can
        // quickly look up which references apply when segmenting each line.
        for line in reference.text.line_range() {
            line_refs.entry(line).or_default().push(reference);
        }
    }

    // Step 2: Walk each section's lines and segment them by annotation coverage.
    //
    // For each line of spec text, we find all overlapping references and call
    // segment_line() to split the text at annotation boundaries. This produces
    // either a Plain line (no coverage) or a Segmented line where each segment
    // carries the IDs of annotations covering it and a status bitmask.
    let mut sections_v2: Vec<SectionV2> = Vec::new();

    for section in target_report.specification.sorted_sections() {
        let mut lines_v2: Vec<LineV2> = Vec::new();

        for line in &section.lines {
            if let Line::Str(slice) = line {
                for lineno in slice.line_range() {
                    let line_text = slice.to_string();
                    let line_offset = slice.range().start;

                    let refs_for_line: Vec<SegmentRef> = line_refs
                        .get(&lineno)
                        .map(|refs| {
                            refs.iter()
                                .map(|r| SegmentRef {
                                    start: r.start(),
                                    end: r.end(),
                                    stable_id: stable_id_map
                                        .get(&r.annotation.id)
                                        .cloned()
                                        .unwrap_or_default(),
                                    anno_type: r.annotation.anno,
                                    level: r.annotation.level,
                                })
                                .collect()
                        })
                        .unwrap_or_default();

                    let line_v2 =
                        segment_line(&line_text, line_offset, &refs_for_line);
                    lines_v2.push(line_v2);
                }
            }
        }

        // Attach the requirement IDs collected in step 1 to this section.
        let requirements = section_requirements
            .get(&section.id)
            .cloned()
            .unwrap_or_default();

        sections_v2.push(SectionV2 {
            id: section.id.clone(),
            title: section.title.clone(),
            lines: lines_v2,
            requirements,
        });
    }

    SpecificationV2 {
        title: target_report.specification.title.clone(),
        format: target_report.specification.format.to_string(),
        sections: sections_v2,
    }
}

/// Generate a v2 JSON report from a ReportResult.
///
/// This is the main entry point for CLI integration, matching the signature
/// of other report functions like `json::report`.
pub fn report(
    report: &crate::report::ReportResult,
    path: &duvet_core::path::Path,
) -> crate::Result {
    let report_v2 = ReportV2::from_report_result(report);
    write_report_v2(&report_v2, path.as_ref())
}

// ============================================================================
// JSON I/O Functions
// ============================================================================

/// Write a v2 report to a file.
///
/// Uses buffered I/O and formats JSON with indentation for readability.
pub fn write_report_v2(report: &ReportV2, path: &std::path::Path) -> crate::Result {
    use std::{fs::File, io::BufWriter};

    // Create parent directories if needed
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let file = File::create(path)
        .map_err(|e| duvet_core::error!("failed to create file '{}': {}", path.display(), e))?;
    let writer = BufWriter::new(file);
    write_report_v2_to_writer(report, writer)
}

/// Write a v2 report to a writer.
///
/// Formats JSON with indentation for readability.
pub fn write_report_v2_to_writer<W: std::io::Write>(report: &ReportV2, writer: W) -> crate::Result {
    serde_json::to_writer_pretty(writer, report)
        .map_err(|e| duvet_core::error!("failed to serialize report: {}", e))?;
    Ok(())
}

/// Read a v2 report from a file.
///
/// Uses buffered I/O and validates the version field.
#[allow(dead_code)] // Public API for future merge functionality
pub fn read_report_v2(path: &std::path::Path) -> crate::Result<ReportV2> {
    use std::{fs::File, io::BufReader};

    let file = File::open(path)
        .map_err(|e| duvet_core::error!("failed to open file '{}': {}", path.display(), e))?;
    let reader = BufReader::new(file);
    read_report_v2_from_reader(reader)
        .map_err(|e| duvet_core::error!("failed to read report from '{}': {}", path.display(), e))
}

/// Read a v2 report from a reader.
///
/// Validates the version field after deserialization.
#[allow(dead_code)] // Public API for future merge functionality
pub fn read_report_v2_from_reader<R: std::io::Read>(reader: R) -> crate::Result<ReportV2> {
    let report: ReportV2 = serde_json::from_reader(reader)
        .map_err(|e| duvet_core::error!("failed to parse JSON: {}", e))?;

    // Validate version field
    if report.version != "2.0" {
        return Err(duvet_core::error!(
            "unsupported report version '{}', expected '2.0'",
            report.version
        ));
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bolero::check;

    /// **Validates: Requirements 1.1, 1.2, 4.3, 4.4**
    ///
    /// For any combination of coverage flags and annotation level, encoding
    /// the values into a bitmask and then decoding the bitmask returns the
    /// original flag values and level.
    #[test]
    fn encode_decode_roundtrip() {
        check!()
            .with_type::<(bool, bool, bool, bool, bool, bool, AnnotationLevel)>()
            .for_each(|(spec, citation, implication, test, exception, todo, level)| {
                let encoded = encode_status(
                    *spec,
                    *citation,
                    *implication,
                    *test,
                    *exception,
                    *todo,
                    *level,
                );
                let decoded = decode_status(encoded);
                assert_eq!(
                    decoded,
                    (*spec, *citation, *implication, *test, *exception, *todo, *level)
                );
            });
    }

    /// For any valid ReportV2 instance, serializing to JSON and deserializing
    /// back produces an equivalent ReportV2.
    #[test]
    fn serialization_round_trip() {
        check!().with_type::<ReportV2>().for_each(|report| {
            let json = serde_json::to_string(report).expect("serialization should succeed");
            let deserialized: ReportV2 =
                serde_json::from_str(&json).expect("deserialization should succeed");
            assert_eq!(report, &deserialized, "round-trip should preserve all data");
        });
    }

    /// For any line and set of references, the concatenation of all segment texts
    /// equals the original line text.
    #[test]
    fn line_segmentation_completeness() {
        // Test input: line text and a list of reference ranges
        // We use ASCII bytes since specification text (RFCs, markdown) is typically ASCII
        #[derive(Debug, Clone, bolero::TypeGenerator)]
        struct TestInput {
            // Line text as ASCII bytes (will be converted to string)
            #[generator(bolero::produce::<Vec<u8>>().with().len(1usize..100))]
            line_bytes: Vec<u8>,
            // Reference ranges as (start_offset, length, stable_id suffix)
            #[generator(bolero::produce::<Vec<(u8, u8, u8)>>().with().len(0usize..5))]
            ref_specs: Vec<(u8, u8, u8)>,
        }

        check!().with_type::<TestInput>().for_each(|input| {
            // Convert bytes to ASCII string (printable chars only)
            let line_text: String = input
                .line_bytes
                .iter()
                .map(|&b| (b % 95 + 32) as char)
                .collect();

            let line_offset = 100usize; // Arbitrary offset for the line
            let line_len = line_text.len();

            // Build refs from the spec, ensuring they overlap with the line
            let refs: Vec<SegmentRef> = input
                .ref_specs
                .iter()
                .enumerate()
                .filter_map(|(i, &(start_delta, len, id_suffix))| {
                    // Create refs that overlap with the line
                    let ref_start = line_offset.saturating_sub(start_delta as usize);
                    let ref_len = (len as usize).max(1);
                    let ref_end = ref_start + ref_len;

                    // Only include refs that actually overlap with the line
                    if ref_end > line_offset && ref_start < line_offset + line_len {
                        Some(SegmentRef {
                            start: ref_start,
                            end: ref_end,
                            stable_id: format!("id_{i}_{id_suffix:02x}"),
                            anno_type: crate::annotation::AnnotationType::Citation,
                            level: AnnotationLevel::Auto,
                        })
                    } else {
                        None
                    }
                })
                .collect();

            let result = segment_line(&line_text, line_offset, &refs);

            // Property: concatenation of segments equals original line
            let concatenated: String = match &result {
                LineV2::Plain(text) => text.clone(),
                LineV2::Segmented(segments) => segments.iter().map(|s| s.text.as_str()).collect(),
            };

            assert_eq!(
                concatenated, line_text,
                "concatenation of segments must equal original line"
            );
        });
    }

    /// For any line segment, the annotation_ids field contains exactly the stable IDs
    /// of annotations whose coverage range includes that segment's byte range.
    #[test]
    fn line_segmentation_coverage_accuracy() {
        #[derive(Debug, Clone, bolero::TypeGenerator)]
        struct TestInput {
            // ASCII bytes for predictable byte boundaries
            #[generator(bolero::produce::<Vec<u8>>().with().len(1usize..50))]
            line_bytes: Vec<u8>,
            #[generator(bolero::produce::<Vec<(u8, u8, u8)>>().with().len(1usize..4))]
            ref_specs: Vec<(u8, u8, u8)>,
        }

        check!().with_type::<TestInput>().for_each(|input| {
            // Convert bytes to ASCII string
            let line_text: String = input
                .line_bytes
                .iter()
                .map(|&b| (b % 95 + 32) as char)
                .collect();

            let line_offset = 50usize;
            let line_len = line_text.len();

            // Build refs that definitely overlap with the line
            let refs: Vec<SegmentRef> = input
                .ref_specs
                .iter()
                .enumerate()
                .map(|(i, &(start_pct, end_pct, id_suffix))| {
                    // Use percentages to ensure refs are within/around the line
                    let start_pct = (start_pct as usize) % 150; // 0-149%
                    let end_pct = (end_pct as usize) % 150;
                    let (start_pct, end_pct) = if start_pct <= end_pct {
                        (start_pct, end_pct.max(start_pct + 1))
                    } else {
                        (end_pct, start_pct.max(end_pct + 1))
                    };

                    let ref_start =
                        line_offset.saturating_sub(line_len / 2) + (start_pct * line_len / 100);
                    let ref_end = line_offset.saturating_sub(line_len / 2)
                        + (end_pct * line_len / 100).max(ref_start + 1);

                    SegmentRef {
                        start: ref_start,
                        end: ref_end,
                        stable_id: format!("ref_{i}_{id_suffix:02x}"),
                        anno_type: crate::annotation::AnnotationType::Test,
                        level: AnnotationLevel::Must,
                    }
                })
                .collect();

            let result = segment_line(&line_text, line_offset, &refs);

            // For segmented lines, verify each segment's annotation_ids
            if let LineV2::Segmented(segments) = result {
                let mut current_offset = line_offset;

                for segment in &segments {
                    let seg_start = current_offset;
                    let seg_end = current_offset + segment.text.len();

                    // Compute expected annotation IDs for this segment
                    let expected_ids: std::collections::BTreeSet<&str> = refs
                        .iter()
                        .filter(|r| r.start <= seg_start && seg_end <= r.end)
                        .map(|r| r.stable_id.as_str())
                        .collect();

                    let actual_ids: std::collections::BTreeSet<&str> =
                        segment.annotation_ids.iter().map(|s| s.as_str()).collect();

                    assert_eq!(
                        expected_ids, actual_ids,
                        "segment [{seg_start}..{seg_end}] should have correct annotation_ids"
                    );

                    current_offset = seg_end;
                }
            }
        });
    }

    // ========================================================================
    // Error Handling Unit Tests
    // ========================================================================

    /// Test that invalid JSON input returns a descriptive parse error.
    #[test]
    fn read_invalid_json_returns_error() {
        let invalid_json = "{ this is not valid json }";
        let result = read_report_v2_from_reader(invalid_json.as_bytes());

        assert!(result.is_err(), "invalid JSON should return an error");
        let err = result.unwrap_err();
        let err_msg = format!("{err}");
        assert!(
            err_msg.contains("failed to parse JSON"),
            "error message should mention parse failure: {err_msg}",
        );
    }

    /// Test that wrong version field returns an error.
    #[test]
    fn read_wrong_version_returns_error() {
        let wrong_version_json = r#"{
            "version": "1.0",
            "specifications": {},
            "annotations": [],
            "coverage": {},
            "refs": []
        }"#;
        let result = read_report_v2_from_reader(wrong_version_json.as_bytes());

        assert!(result.is_err(), "wrong version should return an error");
        let err = result.unwrap_err();
        let err_msg = format!("{err}");
        assert!(
            err_msg.contains("unsupported report version"),
            "error message should mention unsupported version: {err_msg}",
        );
        assert!(
            err_msg.contains("1.0"),
            "error message should include the actual version: {err_msg}",
        );
    }

    // ========================================================================
    // Encoding Edge Case Unit Tests
    // ========================================================================

    /// Requirement 1.4: all false flags + Auto level = 0
    #[test]
    fn encode_empty_status() {
        assert_eq!(
            encode_status(false, false, false, false, false, false, AnnotationLevel::Auto),
            0
        );
    }

    /// Requirement 4.3: spec=true, level=Must = 193 (0b11000001)
    #[test]
    fn encode_spec_must() {
        assert_eq!(
            encode_status(true, false, false, false, false, false, AnnotationLevel::Must),
            193
        );
    }

    /// Requirement 4.4: decoding 193 returns spec=true, all others false, level=Must
    #[test]
    fn decode_193() {
        let (spec, citation, implication, test, exception, todo, level) = decode_status(193);
        assert!(spec);
        assert!(!citation);
        assert!(!implication);
        assert!(!test);
        assert!(!exception);
        assert!(!todo);
        assert_eq!(level, AnnotationLevel::Must);
    }

    /// **Validates: Requirements 5.1, 5.2**
    ///
    /// For any two status bitmasks, the merged result has each coverage flag
    /// set iff at least one input has that flag set (bitwise OR for bits 0-5),
    /// and the level equals the maximum of the two input levels.
    #[test]
    fn merge_correctness() {
        check!()
            .with_type::<(u8, u8)>()
            .for_each(|(a, b)| {
                let merged = merge_status(*a, *b);
                // Check flags (bits 0-5)
                for bit in 0..6 {
                    let mask = 1u8 << bit;
                    let expected = (a & mask) | (b & mask);
                    assert_eq!(merged & mask, expected);
                }
                // Check level (bits 6-7)
                let level_a = (a >> 6) & 0b11;
                let level_b = (b >> 6) & 0b11;
                let level_merged = (merged >> 6) & 0b11;
                assert_eq!(level_merged, level_a.max(level_b));
            });
    }

    /// **Validates: Requirements 5.3**
    ///
    /// For any three status bitmasks a, b, and c, merging (a with b) then
    /// with c equals merging a with (b merged with c).
    #[test]
    fn merge_associativity() {
        check!()
            .with_type::<(u8, u8, u8)>()
            .for_each(|(a, b, c)| {
                let left = merge_status(merge_status(*a, *b), *c);
                let right = merge_status(*a, merge_status(*b, *c));
                assert_eq!(left, right);
            });
    }

    // Feature: refs-bitmask-encoding, Property 5: Merge Commutativity
    // **Validates: Requirements 5.4**
    #[test]
    fn merge_commutativity() {
        check!()
            .with_type::<(u8, u8)>()
            .for_each(|(a, b)| {
                assert_eq!(merge_status(*a, *b), merge_status(*b, *a));
            });
    }

    // Feature: refs-bitmask-encoding, Property 6: Pretty Printer Completeness
    // **Validates: Requirements 10.3**
    #[test]
    fn format_status_completeness() {
        check!()
            .with_type::<u8>()
            .for_each(|status| {
                let output = format_status(*status);
                let flags = [
                    (0, "spec"),
                    (1, "citation"),
                    (2, "implication"),
                    (3, "test"),
                    (4, "exception"),
                    (5, "todo"),
                ];
                for (bit, name) in flags {
                    let is_set = (*status & (1 << bit)) != 0;
                    assert_eq!(output.contains(name), is_set);
                }
            });
    }

    /// Requirement 9.3: refs field should be ignored during deserialization
    #[test]
    fn deserialize_ignores_refs() {
        let json = r#"{"version":"2.0","specifications":{},"annotations":[],"coverage":{},"refs":[{"spec":true}]}"#;
        let result: Result<ReportV2, _> = serde_json::from_str(json);
        assert!(result.is_ok());
    }

    #[test]
    fn deserialize_rejects_status_id() {
        // Requirement 9.4: status_id should cause error
        let json = r#"{"annotation_ids":[],"status_id":1,"text":"test"}"#;
        let result: Result<LineSegmentV2, _> = serde_json::from_str(json);
        assert!(result.is_err());
    }



}
