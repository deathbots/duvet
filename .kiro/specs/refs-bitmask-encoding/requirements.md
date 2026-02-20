# Requirements: Refs Bitmask Encoding

## Introduction

This feature optimizes the json-v2 report format by replacing the `refs` array with a bitmask encoding. Currently, each `LineSegmentV2` has a `status_id` that indexes into a `refs` array containing `RefStatus` objects with boolean fields and a level enum. The bitmask encoding eliminates this indirection by encoding the status directly as a `u8` value on each segment.

Benefits:
- Eliminates the refs table entirely (no more `refs` array in JSON)
- Smaller JSON output
- Fast bitwise merge operations (`a | b`) for multi-package report merging
- No indirection - status is directly on the segment

## Glossary

- **Bitmask**: An 8-bit unsigned integer (`u8`) encoding coverage flags and annotation level
- **RefStatus**: The current struct with boolean fields (spec, citation, implication, test, exception, todo) and level enum
- **StatusBitmask**: The new `u8` encoding replacing RefStatus
- **RefsTableBuilder**: The current builder that tracks unique RefStatus combinations (to be removed)
- **LineSegmentV2**: A segment of a specification line with annotation coverage information
- **AnnotationLevel**: Enum with values Auto, May, Should, Must (encoded in bits 6-7)
- **Coverage Flags**: Boolean indicators for annotation types: spec, citation, implication, test, exception, todo (encoded in bits 0-5)

---

## Requirement 1: Bitmask Encoding Format

**User Story:** As a developer, I want a well-defined bitmask encoding format, so that coverage status can be represented compactly and consistently.

### Acceptance Criteria

1. THE StatusBitmask SHALL encode coverage flags in bits 0-5: bit 0 = spec, bit 1 = citation, bit 2 = implication, bit 3 = test, bit 4 = exception, bit 5 = todo
2. THE StatusBitmask SHALL encode annotation level in bits 6-7: 0 = Auto, 1 = May, 2 = Should, 3 = Must
3. THE StatusBitmask SHALL fit within a single `u8` (8 bits total)
4. WHEN all coverage flags are false and level is Auto, THE StatusBitmask SHALL equal 0

---

## Requirement 2: LineSegmentV2 Schema Change

**User Story:** As a developer, I want LineSegmentV2 to contain the status directly, so that there is no indirection through a refs table.

### Acceptance Criteria

1. THE LineSegmentV2 struct SHALL replace the `status_id: usize` field with a `status: u8` field
2. THE LineSegmentV2 JSON serialization SHALL output `status` as an integer value
3. WHEN deserializing LineSegmentV2 JSON, THE System SHALL parse `status` as an integer into a `u8`

---

## Requirement 3: ReportV2 Schema Change

**User Story:** As a developer, I want ReportV2 to no longer include a refs array, so that the JSON output is smaller and simpler.

### Acceptance Criteria

1. THE ReportV2 struct SHALL NOT contain a `refs` field
2. THE ReportV2 JSON serialization SHALL NOT output a `refs` array
3. WHEN deserializing ReportV2 JSON, THE System SHALL NOT expect a `refs` field

---

## Requirement 4: Bitmask Encoding Functions

**User Story:** As a developer, I want functions to encode and decode bitmask values, so that I can convert between RefStatus-like data and the compact representation.

### Acceptance Criteria

1. THE System SHALL provide a function to encode coverage flags and level into a `u8` bitmask
2. THE System SHALL provide a function to decode a `u8` bitmask into individual coverage flags and level
3. WHEN encoding a status with spec=true and level=Must, THE System SHALL produce the value 0b11000001 (193)
4. WHEN decoding the value 0b11000001 (193), THE System SHALL return spec=true, citation=false, implication=false, test=false, exception=false, todo=false, level=Must

---

## Requirement 5: Bitmask Merge Operations

**User Story:** As a developer merging reports, I want to combine status bitmasks efficiently, so that multi-package merging is fast.

### Acceptance Criteria

1. WHEN merging two status bitmasks, THE System SHALL use bitwise OR for coverage flags (bits 0-5)
2. WHEN merging two status bitmasks, THE System SHALL use the maximum level value for bits 6-7
3. THE merge operation SHALL be associative: merge(merge(a, b), c) equals merge(a, merge(b, c))
4. THE merge operation SHALL be commutative: merge(a, b) equals merge(b, a)

---

## Requirement 6: Remove RefsTableBuilder

**User Story:** As a developer, I want the RefsTableBuilder removed, so that the codebase is simplified.

### Acceptance Criteria

1. THE RefsTableBuilder struct SHALL be removed from json_v2.rs
2. THE segment_line function SHALL compute status bitmasks directly instead of using RefsTableBuilder
3. THE from_report_result function SHALL NOT build a refs table

---

## Requirement 7: RefStatus Struct Removal

**User Story:** As a developer, I want the RefStatus struct removed from the v2 format, so that the schema is simplified.

### Acceptance Criteria

1. THE RefStatus struct SHALL be removed from json_v2.rs
2. THE RefStatus::apply method logic SHALL be replaced with bitmask operations
3. IF RefStatus is needed for internal computation, THEN THE System SHALL convert to bitmask before serialization

---

## Requirement 8: JSON Serialization Round-Trip

**User Story:** As a developer, I want bitmask values to serialize and deserialize correctly, so that reports can be saved and loaded reliably.

### Acceptance Criteria

1. WHEN serializing a LineSegmentV2, THE System SHALL output status as a JSON integer
2. WHEN deserializing a LineSegmentV2, THE System SHALL parse the status integer into a `u8`
3. FOR ALL valid ReportV2 instances, serializing to JSON and deserializing back SHALL produce an equivalent ReportV2 (round-trip property)

---

## Requirement 9: Backward Compatibility Considerations

**User Story:** As a maintainer, I want to understand the breaking changes, so that consumers can migrate appropriately.

### Acceptance Criteria

1. THE version field SHALL remain "2.0" (this is a schema refinement, not a new major version)
2. THE System SHALL document that existing v2 JSON files with `refs` arrays are incompatible with the new format
3. IF a JSON file contains a `refs` field, THEN THE System SHALL ignore it during deserialization (graceful handling)
4. IF a JSON file contains `status_id` instead of `status` in LineSegmentV2, THEN THE System SHALL return a deserialization error

---

## Requirement 10: Pretty Printer for Bitmask

**User Story:** As a developer debugging reports, I want to display bitmask values in human-readable form, so that I can understand coverage status.

### Acceptance Criteria

1. THE System SHALL provide a function to format a status bitmask as a human-readable string
2. WHEN formatting bitmask 0b11000001 (193), THE System SHALL produce output indicating spec=true and level=Must
3. THE pretty printer SHALL list only the flags that are set (omit false flags)
