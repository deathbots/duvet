# Design: Refs Bitmask Encoding

## Overview

This design replaces the `refs` array indirection in the json-v2 report format with a direct bitmask encoding on each `LineSegmentV2`. The current implementation uses a `RefsTableBuilder` to deduplicate `RefStatus` structs and stores indices (`status_id`) on segments. The new design encodes the same information directly as a `u8` bitmask, eliminating the refs table entirely.

### Key Changes

1. **LineSegmentV2**: Replace `status_id: usize` with `status: u8`
2. **ReportV2**: Remove the `refs: Vec<RefStatus>` field
3. **RefsTableBuilder**: Remove entirely
4. **RefStatus**: Remove from serialization (may keep internally for convenience)
5. **New functions**: `encode_status`, `decode_status`, `merge_status`, `format_status`

### Design Rationale

- **Simplicity**: Direct encoding eliminates indirection and the refs table
- **Performance**: Bitwise OR enables O(1) merge operations
- **Size**: Smaller JSON output (no refs array, integer instead of object reference)
- **Correctness**: Well-defined bit layout ensures consistent encoding/decoding

## Architecture

```mermaid
graph TD
    subgraph "Current Architecture"
        A1[SegmentRef] --> B1[RefStatus::apply]
        B1 --> C1[RefsTableBuilder]
        C1 --> D1[status_id: usize]
        C1 --> E1[refs: Vec<RefStatus>]
    end
    
    subgraph "New Architecture"
        A2[SegmentRef] --> B2[encode_status]
        B2 --> C2[merge_status via OR]
        C2 --> D2[status: u8]
    end
```

### Data Flow

1. **Encoding**: During report generation, each annotation's type and level are encoded into a `u8` bitmask
2. **Merging**: When multiple annotations cover a segment, their bitmasks are merged using bitwise OR for flags and max for level
3. **Serialization**: The `u8` value is written directly to JSON as an integer
4. **Deserialization**: The integer is parsed back into a `u8`
5. **Decoding**: For display/debugging, the bitmask can be decoded into individual flags

## Components and Interfaces

### StatusBitmask Module

The bitmask operations will be implemented as free functions in `json_v2.rs`:

```rust
/// Bit positions for coverage flags
pub const BIT_SPEC: u8 = 0;
pub const BIT_CITATION: u8 = 1;
pub const BIT_IMPLICATION: u8 = 2;
pub const BIT_TEST: u8 = 3;
pub const BIT_EXCEPTION: u8 = 4;
pub const BIT_TODO: u8 = 5;

/// Bit mask for level (bits 6-7)
pub const LEVEL_MASK: u8 = 0b11000000;
pub const LEVEL_SHIFT: u8 = 6;

/// Encode coverage flags and level into a u8 bitmask.
///
/// # Arguments
/// * `spec` - Has SPEC annotation coverage
/// * `citation` - Has citation coverage
/// * `implication` - Has implication coverage
/// * `test` - Has test coverage
/// * `exception` - Has exception coverage
/// * `todo` - Has TODO marker
/// * `level` - Annotation level (Auto=0, May=1, Should=2, Must=3)
///
/// # Returns
/// A u8 with bits 0-5 for flags and bits 6-7 for level
pub fn encode_status(
    spec: bool,
    citation: bool,
    implication: bool,
    test: bool,
    exception: bool,
    todo: bool,
    level: AnnotationLevel,
) -> u8;

/// Encode a single annotation type and level into a bitmask.
///
/// This is the primary encoding function used during segment building.
pub fn encode_annotation(anno_type: AnnotationType, level: AnnotationLevel) -> u8;

/// Decode a u8 bitmask into individual coverage flags and level.
///
/// # Returns
/// Tuple of (spec, citation, implication, test, exception, todo, level)
pub fn decode_status(status: u8) -> (bool, bool, bool, bool, bool, bool, AnnotationLevel);

/// Merge two status bitmasks.
///
/// Coverage flags (bits 0-5) are combined with bitwise OR.
/// Level (bits 6-7) takes the maximum value.
///
/// # Properties
/// - Associative: merge(merge(a, b), c) == merge(a, merge(b, c))
/// - Commutative: merge(a, b) == merge(b, a)
/// - Identity: merge(a, 0) == a
pub fn merge_status(a: u8, b: u8) -> u8;

/// Format a status bitmask as a human-readable string.
///
/// Only lists flags that are set. Example output for 0b11000001:
/// "spec, level=Must"
pub fn format_status(status: u8) -> String;
```

### Updated LineSegmentV2

```rust
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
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
```

### Updated ReportV2

```rust
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReportV2 {
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blob_link: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue_link: Option<String>,
    pub specifications: BTreeMap<String, SpecificationV2>,
    pub annotations: Vec<AnnotationV2>,
    pub coverage: BTreeMap<String, CoverageStatus>,
    // NOTE: refs field removed
}
```

### Updated segment_line Function

```rust
/// Segment a line based on annotation coverage boundaries.
///
/// # Arguments
/// * `line_text` - The text content of the line
/// * `line_offset` - The byte offset where this line starts
/// * `refs` - References that overlap with this line
///
/// # Returns
/// * `LineV2::Plain` if no references overlap the line
/// * `LineV2::Segmented` with segments containing status bitmasks
pub fn segment_line(
    line_text: &str,
    line_offset: usize,
    refs: &[SegmentRef],
) -> LineV2;
```

Note: The `refs_builder` parameter is removed since we no longer need the RefsTableBuilder.

## Data Models

### Bitmask Bit Layout

```
Bit:    7   6   5   4   3   2   1   0
      +---+---+---+---+---+---+---+---+
      | level |todo|exc|tst|imp|cit|spc|
      +---+---+---+---+---+---+---+---+

Bits 0-5: Coverage flags (1 = present, 0 = absent)
  - Bit 0: spec
  - Bit 1: citation
  - Bit 2: implication
  - Bit 3: test
  - Bit 4: exception
  - Bit 5: todo

Bits 6-7: Annotation level (2-bit unsigned integer)
  - 0b00 (0): Auto
  - 0b01 (1): May
  - 0b10 (2): Should
  - 0b11 (3): Must
```

### Example Encodings

| Scenario | Flags | Level | Binary | Decimal |
|----------|-------|-------|--------|---------|
| Empty (no coverage) | none | Auto | `0b00000000` | 0 |
| spec only, Auto | spec | Auto | `0b00000001` | 1 |
| spec only, Must | spec | Must | `0b11000001` | 193 |
| test only, Should | test | Should | `0b10001000` | 136 |
| spec + test, Must | spec, test | Must | `0b11001001` | 201 |
| all flags, Must | all | Must | `0b11111111` | 255 |

### Level Encoding

The `AnnotationLevel` enum maps to 2-bit values:

```rust
impl AnnotationLevel {
    pub fn to_bits(self) -> u8 {
        match self {
            AnnotationLevel::Auto => 0,
            AnnotationLevel::May => 1,
            AnnotationLevel::Should => 2,
            AnnotationLevel::Must => 3,
        }
    }
    
    pub fn from_bits(bits: u8) -> Self {
        match bits & 0b11 {
            0 => AnnotationLevel::Auto,
            1 => AnnotationLevel::May,
            2 => AnnotationLevel::Should,
            _ => AnnotationLevel::Must, // 2 or 3
        }
    }
}
```

### JSON Schema Change

Before (v2 with refs):
```json
{
  "version": "2.0",
  "specifications": { ... },
  "annotations": [ ... ],
  "coverage": { ... },
  "refs": [
    { "spec": true, "level": "MUST" },
    { "test": true }
  ]
}
```

After (v2 without refs):
```json
{
  "version": "2.0",
  "specifications": { ... },
  "annotations": [ ... ],
  "coverage": { ... }
}
```

LineSegmentV2 before:
```json
{ "annotation_ids": ["abc123"], "status_id": 1, "text": "requirement text" }
```

LineSegmentV2 after:
```json
{ "annotation_ids": ["abc123"], "status": 193, "text": "requirement text" }
```



## Correctness Properties

*A property is a characteristic or behavior that should hold true across all valid executions of a system—essentially, a formal statement about what the system should do. Properties serve as the bridge between human-readable specifications and machine-verifiable correctness guarantees.*

### Property 1: Encode/Decode Round-Trip

*For any* combination of coverage flags (spec, citation, implication, test, exception, todo) and annotation level, encoding the values into a bitmask and then decoding the bitmask should return the original flag values and level.

```
∀ flags ∈ {true, false}^6, ∀ level ∈ {Auto, May, Should, Must}:
  decode(encode(flags, level)) == (flags, level)
```

**Validates: Requirements 1.1, 1.2, 4.3, 4.4**

### Property 2: ReportV2 Serialization Round-Trip

*For any* valid `ReportV2` instance, serializing to JSON and deserializing back should produce an equivalent `ReportV2`.

```
∀ report ∈ ValidReportV2:
  deserialize(serialize(report)) == report
```

This property ensures that the new schema (without `refs`, with `status: u8`) correctly preserves all information through the JSON format.

**Validates: Requirements 2.2, 2.3, 3.3, 8.1, 8.2, 8.3**

### Property 3: Merge Correctness

*For any* two status bitmasks, the merged result should have:
- Each coverage flag set if and only if at least one input has that flag set (bitwise OR for bits 0-5)
- The level equal to the maximum of the two input levels

```
∀ a, b ∈ u8:
  let merged = merge(a, b)
  // For each flag bit i ∈ {0..5}:
  bit(merged, i) == bit(a, i) OR bit(b, i)
  // For level:
  level(merged) == max(level(a), level(b))
```

**Validates: Requirements 5.1, 5.2**

### Property 4: Merge Associativity

*For any* three status bitmasks a, b, and c, merging (a with b) then with c should equal merging a with (b merged with c).

```
∀ a, b, c ∈ u8:
  merge(merge(a, b), c) == merge(a, merge(b, c))
```

This property is essential for multi-package report merging where the order of merging should not affect the result.

**Validates: Requirements 5.3**

### Property 5: Merge Commutativity

*For any* two status bitmasks a and b, merging a with b should equal merging b with a.

```
∀ a, b ∈ u8:
  merge(a, b) == merge(b, a)
```

**Validates: Requirements 5.4**

### Property 6: Pretty Printer Completeness

*For any* status bitmask, the formatted output string should contain the name of each flag that is set, and should not contain the name of any flag that is not set.

```
∀ status ∈ u8:
  let output = format_status(status)
  ∀ flag ∈ {spec, citation, implication, test, exception, todo}:
    (flag_name ∈ output) ⟺ (flag is set in status)
```

**Validates: Requirements 10.3**

## Error Handling

### Encoding Errors

The encoding functions cannot fail—all combinations of boolean flags and `AnnotationLevel` values produce valid `u8` bitmasks.

### Decoding Errors

The decoding function cannot fail—all 256 possible `u8` values decode to valid flag combinations and levels. Bits 6-7 always map to a valid `AnnotationLevel` (values 0-3 cover all enum variants).

### Serialization Errors

- **Write errors**: `write_report_v2` propagates I/O errors from the underlying writer
- **Serialization errors**: `serde_json::to_writer` errors are propagated (unlikely for valid `ReportV2`)

### Deserialization Errors

- **Read errors**: `read_report_v2` propagates I/O errors from the underlying reader
- **Parse errors**: Invalid JSON syntax returns a serde error
- **Schema errors**: Missing required fields or wrong types return serde errors
- **Legacy format**: JSON with `status_id` instead of `status` in `LineSegmentV2` returns a deserialization error (Requirement 9.4)

### Backward Compatibility

Per Requirement 9.3, if a JSON file contains a `refs` field, it should be ignored during deserialization. This is achieved by not including `refs` in the `ReportV2` struct—serde's default behavior ignores unknown fields.

```rust
// serde ignores unknown fields by default, so this handles legacy refs gracefully
#[derive(Deserialize)]
pub struct ReportV2 {
    // refs field not present - any refs in JSON will be ignored
}
```

## Testing Strategy

### Property-Based Testing

This feature is well-suited for property-based testing using the `bolero` crate (already used in the codebase). Each correctness property maps to a property-based test.

**Configuration**:
- Minimum 100 iterations per property test
- Use `bolero::TypeGenerator` derive for generating random inputs

**Test Implementation**:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use bolero::check;

    // Feature: refs-bitmask-encoding, Property 1: Encode/Decode Round-Trip
    #[test]
    fn encode_decode_roundtrip() {
        check!()
            .with_type::<(bool, bool, bool, bool, bool, bool, AnnotationLevel)>()
            .for_each(|(spec, citation, implication, test, exception, todo, level)| {
                let encoded = encode_status(*spec, *citation, *implication, *test, *exception, *todo, *level);
                let decoded = decode_status(encoded);
                assert_eq!(decoded, (*spec, *citation, *implication, *test, *exception, *todo, *level));
            });
    }

    // Feature: refs-bitmask-encoding, Property 2: ReportV2 Serialization Round-Trip
    #[test]
    fn report_v2_roundtrip() {
        check!()
            .with_type::<ReportV2>()
            .for_each(|report| {
                let json = serde_json::to_string(&report).unwrap();
                let parsed: ReportV2 = serde_json::from_str(&json).unwrap();
                assert_eq!(&parsed, report);
            });
    }

    // Feature: refs-bitmask-encoding, Property 3: Merge Correctness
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

    // Feature: refs-bitmask-encoding, Property 4: Merge Associativity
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
    #[test]
    fn merge_commutativity() {
        check!()
            .with_type::<(u8, u8)>()
            .for_each(|(a, b)| {
                assert_eq!(merge_status(*a, *b), merge_status(*b, *a));
            });
    }

    // Feature: refs-bitmask-encoding, Property 6: Pretty Printer Completeness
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
}
```

### Unit Tests (Examples and Edge Cases)

Unit tests complement property tests by covering specific examples and edge cases:

```rust
#[test]
fn encode_empty_status() {
    // Requirement 1.4: all false + Auto = 0
    assert_eq!(encode_status(false, false, false, false, false, false, AnnotationLevel::Auto), 0);
}

#[test]
fn encode_spec_must() {
    // Requirement 4.3: spec=true, level=Must = 193
    assert_eq!(encode_status(true, false, false, false, false, false, AnnotationLevel::Must), 193);
}

#[test]
fn decode_193() {
    // Requirement 4.4
    let (spec, citation, implication, test, exception, todo, level) = decode_status(193);
    assert!(spec);
    assert!(!citation);
    assert!(!implication);
    assert!(!test);
    assert!(!exception);
    assert!(!todo);
    assert_eq!(level, AnnotationLevel::Must);
}

#[test]
fn format_193() {
    // Requirement 10.2
    let output = format_status(193);
    assert!(output.contains("spec"));
    assert!(output.contains("Must"));
    assert!(!output.contains("citation"));
}

#[test]
fn deserialize_ignores_refs() {
    // Requirement 9.3: refs field should be ignored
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
```

### Integration Tests

Update existing integration tests in `integration/` to verify that generated reports use the new format:
- Verify JSON output contains `status` (not `status_id`) in segments
- Verify JSON output does not contain `refs` array
- Verify snapshot tests are updated with new format
