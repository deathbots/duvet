# Rehydrating a `ReportResult` from a JSON v2 Report

## Goal

Reconstruct a `ReportResult` (the internal model used by all report writers) from a serialized `ReportV2` JSON file, without access to the original source files or specification documents.

## Why This Is Interesting

If we can round-trip through JSON v2, we unlock:
- Re-rendering reports in different formats (e.g., read JSON v2, emit snapshot or HTML) without re-scanning sources
- Diffing two reports at the semantic level
- Tooling that consumes reports without needing the Duvet pipeline
- CI checks that operate on a previously-generated report artifact

## The Core Challenge: `Slice`

Almost every type in the internal model depends on `Slice<SourceFile>`:

```
ReportResult
  └─ TargetReport
       ├─ references: Vec<Reference>
       │    └─ text: Slice          ← points into a SourceFile (the spec document)
       ├─ specification: Arc<Specification>
       │    └─ sections[].lines: Vec<Line>
       │         └─ Line::Str(Slice)  ← points into the spec SourceFile
       │    └─ sections[].full_title: Slice
       └─ statuses: StatusMap       ← computed from Reference byte offsets
```

A `Slice<SourceFile>` is:
```rust
struct Slice<File = SourceFile> {
    file: File,       // Arc-wrapped file with path + contents
    start: usize,     // byte offset into file contents
    end: usize,       // byte offset into file contents
}
```

It derefs to `&str` (the substring), and provides:
- `.range()` → `Range<usize>` (byte offsets in the file)
- `.line()` → line number (via `SourceFile::mapping()`)
- `.line_range()` → `Range<usize>` (line number range)
- `.file()` → the backing `SourceFile`
- `.path()` → the file path

The report writers use all of these. The snapshot and JSON v1 writers iterate spec lines, call `line.line_range()` to get line numbers, index into a `HashMap<line_number, Vec<&Reference>>`, then use `reference.start()` / `reference.end()` (byte offsets) to segment text within a line.

## What the JSON v2 Report Contains

```
ReportV2
  ├─ specifications: Map<path, SpecificationV2>
  │    └─ sections[]: { id, title, lines: [Plain(text) | Segmented([{text, annotation_ids, status_id}])] }
  ├─ annotations[]: { id, source, target_path, target_section, quote, type, level, line, ... }
  ├─ coverage: Map<stable_id, CoverageStatus>  (spec/incomplete/citation/test/... counts)
  └─ refs[]: RefStatus[]  (the status lookup table)
```

Key observations:
1. **All spec text is present** — every line of every section is serialized as either `Plain(text)` or `Segmented([{text, ...}])`.
2. **Segment boundaries encode the byte-offset splits** — but only implicitly via text length, not as absolute offsets.
3. **Annotations carry their quote, source path, target, type, and level** — enough to reconstruct `Annotation` structs.
4. **Coverage stats are pre-computed** — `CoverageStatus` maps directly to `status::Spec`.
5. **Line numbers are NOT stored for spec lines** — the JSON v2 format does not record which line number each `LineV2` corresponds to in the original spec file.
6. **Byte offsets are NOT stored** — `SegmentRef.start`/`.end` are used during construction but not serialized.

## Approach: Synthetic `SourceFile` Backed by Report Content

### The Key Idea

Instead of needing the original spec files, we can **synthesize a `SourceFile`** from the text content in the JSON v2 report. Each specification's section lines can be concatenated to produce a synthetic file. `Slice`s created against this synthetic file will have valid byte offsets and line numbers — they just won't match the original file's offsets. That's fine, because the report writers only need *internal consistency* (offsets that correctly index into the backing content).

### Step-by-Step Reconstruction

#### Step 1: Rebuild `SourceFile` per specification

For each `SpecificationV2`, concatenate all section text to produce a synthetic file:

```rust
fn synthesize_spec_file(path: &str, spec: &SpecificationV2) -> SourceFile {
    let mut content = String::new();
    for section in &spec.sections {
        // Emit a synthetic section header (needed for Section.full_title)
        let title_line = format!("# {} {}\n", section.id, section.title);
        content.push_str(&title_line);

        for line in &section.lines {
            let text = match line {
                LineV2::Plain(t) => t.as_str(),
                LineV2::Segmented(segs) => {
                    // We need the full line text; segments concatenate to form it
                    // (handled below with a buffer)
                    ""
                }
            };
            content.push_str(text);
            content.push('\n');
        }
    }
    SourceFile::new(Path::from(path), content.into_bytes()).unwrap()
}
```

For `Segmented` lines, concatenate all segment `.text` fields to get the full line text.

This gives us a `SourceFile` where:
- Each line of spec text is at a known byte offset
- `Slice`s can be created via `file.substr_range(start..end)`
- `slice.line()` and `slice.line_range()` work correctly

#### Step 2: Rebuild `Specification` and `Section`s

Walk the synthetic file line by line, tracking byte offsets:

```rust
fn rebuild_specification(spec_v2: &SpecificationV2, file: &SourceFile) -> Specification {
    let mut sections = HashMap::new();
    let mut offset = 0;

    for section_v2 in &spec_v2.sections {
        // The title line we synthesized
        let title_end = offset + format!("# {} {}", section_v2.id, section_v2.title).len();
        let full_title: Slice = file.substr_range(offset..title_end).unwrap();
        offset = title_end + 1; // +1 for newline

        let mut lines = Vec::new();
        for line_v2 in &section_v2.lines {
            let line_text = line_v2_full_text(line_v2);
            let line_end = offset + line_text.len();
            let slice = file.substr_range(offset..line_end).unwrap();
            lines.push(Line::Str(slice));
            offset = line_end + 1; // +1 for newline
        }

        sections.insert(section_v2.id.clone(), Section {
            id: section_v2.id.clone(),
            title: section_v2.title.clone(),
            full_title,
            lines,
        });
    }

    Specification {
        title: spec_v2.title.clone(),
        sections,
        format: spec_v2.format.parse().unwrap_or_default(),
    }
}
```

#### Step 3: Rebuild `Annotation`s

Each `AnnotationV2` maps to an `Annotation`. Most fields transfer directly. The `Slice` fields (`original_target`, `original_text`, `original_quote`) are trickier — they originally pointed into the *source code* files, not the spec files.

Options:
1. **Synthesize a source file per annotation** — wasteful but correct.
2. **Synthesize one source file per unique source path** — concatenate all annotations from the same source into a synthetic file.
3. **Create a single "annotations" synthetic file** — all annotation text goes into one file.

Option 2 is the most natural. For each unique `annotation.source` path, build a synthetic file containing the annotation metadata as text, then create slices into it:

```rust
fn synthesize_annotation_file(source_path: &str, annos: &[&AnnotationV2]) -> SourceFile {
    let mut content = String::new();
    for anno in annos {
        // Emit synthetic annotation comment block
        writeln!(content, "//= {}", anno.target_path_with_section()).unwrap();
        if !anno.quote.is_empty() {
            for line in anno.quote.lines() {
                writeln!(content, "//# {line}").unwrap();
            }
        }
    }
    SourceFile::new(Path::from(source_path), content.into_bytes()).unwrap()
}
```

Then create `Annotation` structs with `original_target`, `original_text`, and `original_quote` slices pointing into this synthetic file.

#### Step 4: Rebuild `Reference`s from Segmented Lines

This is the most involved step. We need to reconstruct `Reference` objects with `text: Slice` pointing into the synthetic spec `SourceFile`, with byte offsets that match the segment boundaries.

For each specification section, walk the lines and segments:

```rust
fn rebuild_references(
    section_v2: &SectionV2,
    spec_file: &SourceFile,
    line_offsets: &[usize],       // byte offset of each line in the synthetic file
    target: &Arc<Target>,
    anno_map: &HashMap<String, AnnotationWithId>,  // stable_id → AnnotationWithId
) -> Vec<Reference> {
    let mut references = Vec::new();

    for (line_idx, line_v2) in section_v2.lines.iter().enumerate() {
        let line_offset = line_offsets[line_idx];

        if let LineV2::Segmented(segments) = line_v2 {
            let mut seg_offset = line_offset;
            for segment in segments {
                let seg_start = seg_offset;
                let seg_end = seg_offset + segment.text.len();

                for anno_id in &segment.annotation_ids {
                    if let Some(annotation) = anno_map.get(anno_id) {
                        let text = spec_file.substr_range(seg_start..seg_end).unwrap();
                        references.push(Reference {
                            target: target.clone(),
                            text,
                            annotation: annotation.clone(),
                        });
                    }
                }

                seg_offset = seg_end;
            }
        }
    }

    references
}
```

**Critical subtlety**: In the original pipeline, a single annotation can produce multiple `Reference`s (one per `Slice` from `View::ranges()`), and those references may share the same annotation but cover different byte ranges. The JSON v2 segments preserve this — the same `annotation_id` can appear in multiple segments across multiple lines. Each such segment becomes a separate `Reference`.

However, there's a deduplication concern: in the original model, if an annotation covers a contiguous range that spans a single line, it's one `Reference`. In the JSON v2 output, that same range might be one segment. But if the annotation covers a range that spans multiple lines, the original produces one `Reference` per line (from `View::ranges()`), and the JSON v2 also produces separate segments per line. So the mapping is naturally 1:1 at the segment level.

**Problem**: Multiple segments on the same line covered by the same annotation should be merged into a single `Reference` with a contiguous range. In the original model, `build_references` produces references from `View::ranges()` which yields one `Slice` per contiguous run of original-file bytes. Adjacent segments in JSON v2 with the same annotation ID on the same line should be coalesced.

#### Step 5: Rebuild `StatusMap`

Two options:

**Option A: Recompute from references.** Call `StatusMap::populate()` on the rebuilt references. This is the cleanest approach and validates that the reconstruction is correct. The `populate()` method only needs `Reference.start()`, `Reference.end()`, `Reference.annotation.id`, and `Reference.annotation.anno` — all of which we have.

**Option B: Directly map from `CoverageStatus`.** The JSON v2 `coverage` map contains pre-computed `CoverageStatus` per stable annotation ID, which maps almost directly to `status::Spec`. This avoids recomputation but requires mapping stable IDs back to internal integer IDs.

Option A is preferable — it validates the reconstruction and avoids introducing a second path for status computation.

#### Step 6: Assemble `ReportResult`

```rust
fn rehydrate(report_v2: &ReportV2) -> ReportResult<'static> {
    // 1. Synthesize spec SourceFiles
    // 2. Rebuild Specifications
    // 3. Synthesize annotation SourceFiles
    // 4. Rebuild Annotations → AnnotationSet
    // 5. Build AnnotationWithId map (stable_id → AnnotationWithId)
    // 6. For each spec, rebuild References from segments
    // 7. Group into TargetReports, call statuses.populate()
    // 8. Assemble ReportResult
}
```

## Data Gaps in JSON v2

| Data needed by consumers | Present in JSON v2? | Workaround |
|---|---|---|
| Spec section text | ✅ Full text in lines | — |
| Section id, title | ✅ | — |
| Spec format (ietf/markdown) | ✅ | — |
| Spec title | ✅ | — |
| Annotation type, level, quote | ✅ | — |
| Annotation source path | ✅ | — |
| Annotation line number | ✅ (optional field) | — |
| Annotation target + section | ✅ | — |
| Annotation comment/feature/tracking_issue/tags | ✅ | — |
| Byte offsets of references in spec | ❌ Not serialized | Reconstruct from synthetic file + segment text lengths |
| Line numbers of spec lines | ❌ Not serialized | Non-issue: synthetic `SourceFile` gives internally consistent line numbers via `Slice::line_range()`. Consumers only use these as join keys between spec lines and references within the same report — they never compare against the original file. |
| `original_target` / `original_text` / `original_quote` Slices | ❌ Only string values | Synthesize from annotation content |
| `blob_link` per annotation | ✅ | — |
| `blob_link` / `issue_link` on report | ✅ | — |
| `download_path` | ❌ Not serialized | Not needed for re-rendering; use a placeholder |
| `require_citations` / `require_tests` | ❌ Not serialized | **Must be added to JSON v2 or passed separately** |
| `manifest_dir` on Annotation | ❌ Not serialized | Use source path's parent as approximation |

### Critical Gap: `require_citations` and `require_tests`

These booleans on `TargetReport` control CI enforcement behavior. They're set from CLI flags / config and are not in the JSON v2 output. If rehydration is meant to support CI checks, these need to either:
- Be added to the JSON v2 format (per-specification or globally)
- Be passed as parameters to the rehydration function

### Minor Gap: `download_path`

`ReportResult` holds a `download_path: &Path` used for resolving local spec file paths. For rehydration, this is irrelevant (we're not loading specs from disk), but the lifetime on `ReportResult<'a>` means we need to provide *something*. This suggests either:
- Changing `ReportResult` to own its `download_path` (or use `Cow`)
- Using a static placeholder

## Alternative: A Parallel `ReportResult`-like Type

Instead of reconstructing the exact `ReportResult` type (which is tightly coupled to `Slice<SourceFile>`), we could introduce a parallel type hierarchy:

```rust
/// A report result that doesn't require original files
struct RehydratedReport {
    targets: BTreeMap<Arc<Target>, RehydratedTargetReport>,
    annotations: Vec<RehydratedAnnotation>,
    blob_link: Option<String>,
    issue_link: Option<String>,
}
```

Then make the report writers generic over a trait:

```rust
trait ReportSource {
    type LineRef: AsRef<str>;
    fn targets(&self) -> impl Iterator<Item = (&Target, &dyn TargetSource)>;
    // ...
}
```

This is a larger refactor but avoids the synthetic `SourceFile` gymnastics entirely. The report writers would operate on trait objects rather than concrete `Slice` types.

**Tradeoff**: The synthetic `SourceFile` approach requires zero changes to existing report writers. The trait approach is cleaner but touches every consumer.

## Recommended Approach

The synthetic `SourceFile` approach is the most pragmatic path:

1. **No changes to existing report writers** — they continue to operate on `Slice<SourceFile>` as before.
2. **The `SourceFile` abstraction already supports arbitrary content** — `SourceFile::new(path, bytes)` doesn't require the file to exist on disk.
3. **Byte offsets and line numbers are automatically correct** — because `Slice` computes them from the backing `SourceFile`'s content.
4. **The main complexity is in the reconstruction logic**, which is isolated to a single `rehydrate` module.

### Implementation Sketch

```
duvet/src/report/
  json_v2.rs          ← existing: ReportV2 serialization
  json_v2/
    rehydrate.rs      ← new: ReportV2 → ReportResult reconstruction
```

Add to `ReportV2`:
```rust
impl ReportV2 {
    pub fn to_report_result(&self) -> ReportResult<'static> { ... }
}
```

### Validation Strategy

Round-trip test: generate a `ReportResult` from the normal pipeline, serialize to `ReportV2`, rehydrate back, then re-serialize to `ReportV2` and assert equality. The intermediate `ReportResult` won't be byte-identical (different synthetic `SourceFile` backing), but the re-serialized JSON v2 should be identical.

```rust
#[test]
fn round_trip() {
    let original_report: ReportResult = /* from normal pipeline */;
    let json_v2 = ReportV2::from_report_result(&original_report);
    let rehydrated = json_v2.to_report_result();
    let re_serialized = ReportV2::from_report_result(&rehydrated);
    assert_eq!(json_v2, re_serialized);
}
```

## Open Questions

1. **Should `require_citations`/`require_tests` be added to the JSON v2 schema?** This is needed for CI enforcement from a rehydrated report.

2. **Should the synthetic file approach use one file per spec, or one giant file?** Per-spec is simpler and keeps byte offsets smaller. One giant file would more closely mirror the original model where each spec is a separate `SourceFile`.

3. **How should annotations that failed matching be handled?** The JSON v2 report only contains annotations that successfully matched (they appear in segments). Annotations that had no match (e.g., quote not found in spec) are still in the `annotations` array but won't appear in any segment. These should still be included in the rehydrated `AnnotationSet` but won't produce `Reference`s — which is correct behavior.

4. **Is the `ReportResult<'a>` lifetime a blocker?** The `'a` comes from `blob_link: Option<&'a str>`, `issue_link: Option<&'a str>`, and `download_path: &'a Path`. For rehydration, these need to be owned. This either requires changing `ReportResult` to use owned types (or `Cow`), or leaking the strings (acceptable for a CLI tool). The cleanest fix is changing these three fields to owned types.
