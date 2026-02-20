# Implementation Plan: Refs Bitmask Encoding

## Overview

This plan implements bitmask encoding for the json-v2 report format, replacing the `refs` array indirection with direct `u8` status values on `LineSegmentV2`. Implementation proceeds incrementally: constants and encoding functions first, then data structure updates, then integration, with property tests validating correctness at each step.

## Tasks

- [ ] 1. Implement bitmask encoding/decoding functions
  - [ ] 1.1 Add bitmask constants and encode_status function
    - Add bit position constants (BIT_SPEC, BIT_CITATION, etc.) and LEVEL_MASK/LEVEL_SHIFT
    - Implement `encode_status(spec, citation, implication, test, exception, todo, level) -> u8`
    - _Requirements: 1.1, 1.2, 1.3, 1.4, 4.1, 4.3_

  - [ ]* 1.2 Write property test for encode/decode round-trip
    - **Property 1: Encode/Decode Round-Trip**
    - **Validates: Requirements 1.1, 1.2, 4.3, 4.4**

  - [ ] 1.3 Implement decode_status function
    - Implement `decode_status(status: u8) -> (bool, bool, bool, bool, bool, bool, AnnotationLevel)`
    - Extract individual flags from bits 0-5 and level from bits 6-7
    - _Requirements: 4.2, 4.4_

  - [ ] 1.4 Implement encode_annotation helper function
    - Implement `encode_annotation(anno_type: AnnotationType, level: AnnotationLevel) -> u8`
    - Map annotation type to corresponding bit flag
    - _Requirements: 4.1_

  - [ ]* 1.5 Write unit tests for encoding edge cases
    - Test encode_status with all false flags and Auto level returns 0
    - Test encode_status with spec=true and Must returns 193
    - Test decode_status(193) returns expected values
    - _Requirements: 1.4, 4.3, 4.4_

- [ ] 2. Implement merge and format functions
  - [ ] 2.1 Implement merge_status function
    - Implement `merge_status(a: u8, b: u8) -> u8`
    - Use bitwise OR for flags (bits 0-5), max for level (bits 6-7)
    - _Requirements: 5.1, 5.2_

  - [ ]* 2.2 Write property test for merge correctness
    - **Property 3: Merge Correctness**
    - **Validates: Requirements 5.1, 5.2**

  - [ ]* 2.3 Write property test for merge associativity
    - **Property 4: Merge Associativity**
    - **Validates: Requirements 5.3**

  - [ ]* 2.4 Write property test for merge commutativity
    - **Property 5: Merge Commutativity**
    - **Validates: Requirements 5.4**

  - [ ] 2.5 Implement format_status function
    - Implement `format_status(status: u8) -> String`
    - List only flags that are set, include level if non-Auto
    - _Requirements: 10.1, 10.2, 10.3_

  - [ ]* 2.6 Write property test for format_status completeness
    - **Property 6: Pretty Printer Completeness**
    - **Validates: Requirements 10.3**

- [ ] 3. Checkpoint - Verify bitmask functions
  - Ensure all tests pass, ask the user if questions arise.

- [ ] 4. Update data structures
  - [ ] 4.1 Update LineSegmentV2 struct
    - Replace `status_id: usize` with `status: u8`
    - Update serde attributes for JSON serialization
    - _Requirements: 2.1, 2.2, 2.3_

  - [ ] 4.2 Update ReportV2 struct
    - Remove `refs: Vec<RefStatus>` field
    - Ensure serde ignores unknown fields for backward compatibility
    - _Requirements: 3.1, 3.2, 3.3, 9.3_

  - [ ] 4.3 Remove RefsTableBuilder struct
    - Delete the RefsTableBuilder struct and its impl block
    - _Requirements: 6.1_

  - [ ] 4.4 Remove RefStatus struct
    - Delete the RefStatus struct and its impl block
    - Replace RefStatus::apply logic with bitmask operations where used
    - _Requirements: 7.1, 7.2, 7.3_

  - [ ]* 4.5 Write property test for ReportV2 serialization round-trip
    - **Property 2: ReportV2 Serialization Round-Trip**
    - **Validates: Requirements 2.2, 2.3, 3.3, 8.1, 8.2, 8.3**

- [ ] 5. Update segment_line function
  - [ ] 5.1 Remove refs_builder parameter from segment_line
    - Update function signature to remove RefsTableBuilder parameter
    - _Requirements: 6.2_

  - [ ] 5.2 Compute status bitmasks directly in segment_line
    - Use encode_annotation and merge_status to compute segment status
    - Build LineSegmentV2 with status field instead of status_id
    - _Requirements: 6.2_

- [ ] 6. Update from_report_result function
  - [ ] 6.1 Remove refs table building from from_report_result
    - Remove RefsTableBuilder instantiation and usage
    - Update calls to segment_line to not pass refs_builder
    - _Requirements: 6.3_

  - [ ] 6.2 Update ReportV2 construction
    - Remove refs field from ReportV2 instantiation
    - _Requirements: 3.1, 3.2_

- [ ] 7. Checkpoint - Verify compilation and existing tests
  - Ensure all tests pass, ask the user if questions arise.

- [ ] 8. Add backward compatibility handling
  - [ ] 8.1 Add unit test for ignoring refs field during deserialization
    - Test that JSON with `refs` field deserializes successfully (field ignored)
    - _Requirements: 9.3_

  - [ ] 8.2 Add unit test for rejecting status_id field
    - Test that JSON with `status_id` instead of `status` returns deserialization error
    - _Requirements: 9.4_

- [ ] 9. Update integration tests
  - [ ] 9.1 Update integration test snapshots
    - Run integration tests and update snapshots to reflect new format
    - Verify JSON output contains `status` (not `status_id`) in segments
    - Verify JSON output does not contain `refs` array
    - _Requirements: 2.2, 3.2, 9.1_

- [ ] 10. Final checkpoint - Ensure all tests pass
  - Ensure all tests pass, ask the user if questions arise.

## Notes

- Tasks marked with `*` are optional and can be skipped for faster MVP
- Implementation is in Rust, targeting `duvet/src/report/json_v2.rs`
- Property tests use the `bolero` crate already present in the codebase
- The version field remains "2.0" per Requirement 9.1
- Checkpoints ensure incremental validation of changes
