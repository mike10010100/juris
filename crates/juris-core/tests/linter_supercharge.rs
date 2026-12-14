#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use juris_core::{
    ActCrosswalk, CfrUscEdgeKind, GlobalStatusIndex, LintKind, LintSeverity, WatchReport,
    XmlSchemaKind, baseline_finding_keys, build_usc_and_ecfr_index, build_usc_index,
    extract_usc_cites_from_prose, lint_bill_against_corpus, lint_bill_against_corpus_full,
    lint_bill_against_corpus_with_backrefs, lint_corpus, lint_corpus_with_global_index,
    lint_ecfr_against_usc_index, load_backrefs_from_index, load_corpus_from_index,
    load_ecfr_backrefs_from_index, parse_docx_bytes, parse_xml_str, referenced_usc_titles,
};
use std::collections::BTreeSet;
use std::path::PathBuf;

fn make_temp_dir(label: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "juris_lint_super_{label}_{}_{}",
        std::process::id(),
        nanos
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Build a real Deflate-compressed ZIP archive containing one entry (for testing `.docx` parsing).
fn build_minimal_zip(entry_name: &str, payload: &[u8]) -> Vec<u8> {
    let compressed = miniz_oxide::deflate::compress_to_vec(payload, 6);
    let name_bytes = entry_name.as_bytes();
    let mut zip = Vec::new();

    // Local file header (30 bytes + name + compressed data)
    let local_offset = 0u32;
    zip.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]); // signature
    zip.extend_from_slice(&20u16.to_le_bytes()); // version needed
    zip.extend_from_slice(&0u16.to_le_bytes()); // flags
    zip.extend_from_slice(&8u16.to_le_bytes()); // compression method: Deflate
    zip.extend_from_slice(&0u16.to_le_bytes()); // mod time
    zip.extend_from_slice(&0u16.to_le_bytes()); // mod date
    zip.extend_from_slice(&0u32.to_le_bytes()); // crc32 (unused by reader)
    zip.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
    zip.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    zip.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes()); // extra len
    zip.extend_from_slice(name_bytes);
    zip.extend_from_slice(&compressed);

    // Central directory header
    let cd_offset = zip.len() as u32;
    zip.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]); // signature
    zip.extend_from_slice(&20u16.to_le_bytes()); // version made by
    zip.extend_from_slice(&20u16.to_le_bytes()); // version needed
    zip.extend_from_slice(&0u16.to_le_bytes()); // flags
    zip.extend_from_slice(&8u16.to_le_bytes()); // method: Deflate
    zip.extend_from_slice(&0u16.to_le_bytes()); // mod time
    zip.extend_from_slice(&0u16.to_le_bytes()); // mod date
    zip.extend_from_slice(&0u32.to_le_bytes()); // crc32
    zip.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
    zip.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    zip.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes()); // extra len
    zip.extend_from_slice(&0u16.to_le_bytes()); // comment len
    zip.extend_from_slice(&0u16.to_le_bytes()); // disk start
    zip.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
    zip.extend_from_slice(&0u32.to_le_bytes()); // external attrs
    zip.extend_from_slice(&local_offset.to_le_bytes());
    zip.extend_from_slice(name_bytes);
    let cd_size = (zip.len() as u32) - cd_offset;

    // End of central directory record
    zip.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]); // signature
    zip.extend_from_slice(&0u16.to_le_bytes()); // disk num
    zip.extend_from_slice(&0u16.to_le_bytes()); // disk start
    zip.extend_from_slice(&1u16.to_le_bytes()); // entries on disk
    zip.extend_from_slice(&1u16.to_le_bytes()); // total entries
    zip.extend_from_slice(&cd_size.to_le_bytes());
    zip.extend_from_slice(&cd_offset.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes()); // comment len
    zip
}

#[test]
fn resolves_non_parenthetical_act_citations_and_emits_ramseyer_context() {
    let cw = ActCrosswalk::builtin_federal();
    assert_eq!(
        cw.resolve_in_text("Section 223(c)(2) of the Social Security Act is amended—"),
        Some("/us/usc/t42/s423/c/2".to_string())
    );
    assert_eq!(
        cw.resolve_in_text("Section 32(i) of the Internal Revenue Code of 1986 is amended—"),
        Some("/us/usc/t26/s32/i".to_string())
    );
    assert_eq!(
        cw.resolve_in_text("Section 102 of the Foreign Service Act of 1980 is amended—"),
        Some("/us/usc/t22/s3902".to_string())
    );

    // Base Title 22 extract with chief of mission at § 3902(3), cited by § 4341(4)
    let base_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0">
  <main>
    <title identifier="/us/usc/t22">
      <section identifier="/us/usc/t22/s3902">
        <num value="3902">§ 3902.</num><heading>Definitions</heading>
        <paragraph identifier="/us/usc/t22/s3902/3">
          <num value="3">(3)</num>
          <content>"chief of mission" means the principal officer in charge of a diplomatic mission;</content>
        </paragraph>
        <paragraph identifier="/us/usc/t22/s3902/4">
          <num value="4">(4)</num>
          <content>"Department" means the Department of State;</content>
        </paragraph>
      </section>
      <section identifier="/us/usc/t22/s4341">
        <num value="4341">§ 4341.</num><heading>Foreign Missions Definitions</heading>
        <paragraph identifier="/us/usc/t22/s4341/4">
          <num value="4">(4)</num>
          <content>The term "chief of mission" has the meaning given such term by <ref href="/us/usc/t22/s3902/3">section 3902(3) of this title</ref>.</content>
        </paragraph>
      </section>
    </title>
  </main>
</uscDoc>"#;

    // Bill amends Foreign Service Act WITHOUT any `(22 U.S.C. 3902)` <external-xref>!
    let bill_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<bill>
  <form><legis-num>H.R. 9999</legis-num></form>
  <legis-body>
    <section>
      <enum>101.</enum>
      <text>Section 102 of the Foreign Service Act of 1980 is amended by redesignating paragraphs (3) and (4) as paragraphs (4) and (5), respectively, and by inserting after paragraph (2) the following:
        <quoted-block>
          <paragraph><enum>(3)</enum><text>"appropriate congressional committees" means the Committee on Foreign Affairs;</text></paragraph>
        </quoted-block>
      </text>
    </section>
  </legis-body>
</bill>"#;

    let base = parse_xml_str(base_xml, "usc22.xml", &[]).unwrap();
    let bill = parse_xml_str(bill_xml, "hr9999.xml", &[]).unwrap();

    // referenced_usc_titles must discover Title 22 solely from the Act name!
    let titles = referenced_usc_titles(&bill);
    assert!(titles.contains("22"), "expected title 22, got {titles:?}");

    // Bill linting must catch L010 with populated Ramseyer Before/After context!
    let rep = lint_bill_against_corpus(&base, &bill);
    let l010 = rep
        .findings
        .iter()
        .find(|f| f.kind == LintKind::SilentCrossReferenceRedirect)
        .expect("expected L010 silent redirect via Act crosswalk");
    let ram = l010
        .ramseyer
        .as_ref()
        .expect("expected Ramseyer context on L010");
    assert!(
        ram.before.contains("chief of mission"),
        "before={}",
        ram.before
    );
    assert!(
        ram.after.contains("appropriate congressional committees"),
        "after={}",
        ram.after
    );
    assert!(rep.render_text().contains("BEFORE:"));
    assert!(
        rep.render_markdown()
            .contains("Ramseyer Before / After Context")
    );

    // Verify compact sharded index round-trips and produces identical L010 + Ramseyer context!
    let tmp = make_temp_dir("sharded_idx");
    let usc_dir = tmp.join("usc");
    let idx_dir = tmp.join("idx");
    std::fs::create_dir_all(&usc_dir).unwrap();
    std::fs::write(usc_dir.join("usc22.xml"), base_xml).unwrap();
    let manifest = build_usc_index(&usc_dir, &idx_dir, true).unwrap();
    assert_eq!(manifest.title_count, 1);
    let wanted: BTreeSet<String> = ["22".to_string()].into_iter().collect();
    let (loaded, reloaded) = load_corpus_from_index(&idx_dir, Some(&wanted)).unwrap();
    assert_eq!(loaded, vec!["22"]);
    let rep_idx = lint_bill_against_corpus(&reloaded, &bill);
    assert!(
        rep_idx
            .findings
            .iter()
            .any(|f| f.kind == LintKind::SilentCrossReferenceRedirect && f.ramseyer.is_some())
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn detects_cross_title_defects_and_triages_context_carried_relative_shorthands() {
    let t18_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0">
  <main>
    <title identifier="/us/usc/t18">
      <section identifier="/us/usc/t18/s100">
        <num value="100">§ 100.</num>
        <subsection identifier="/us/usc/t18/s100/a">
          <num value="a">(a)</num>
          <content>See <ref href="/us/usc/t42/s999">42 U.S.C. 999</ref> and <ref href="/us/usc/t42/s888">42 U.S.C. 888</ref>.</content>
        </subsection>
      </section>
    </title>
  </main>
</uscDoc>"#;
    let t42_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0">
  <main>
    <title identifier="/us/usc/t42">
      <section identifier="/us/usc/t42/s999" status="repealed">
        <num value="999">§ 999.</num><heading>[Repealed]</heading>
      </section>
    </title>
  </main>
</uscDoc>"#;
    let t18 = parse_xml_str(t18_xml, "usc18.xml", &[]).unwrap();
    let t42 = parse_xml_str(t42_xml, "usc42.xml", &[]).unwrap();

    let mut gidx = GlobalStatusIndex::default();
    gidx.add_corpus(&t18);
    gidx.add_corpus(&t42);

    let rep = lint_corpus_with_global_index(&t18, Some(&gidx));
    assert!(
        rep.findings.iter().any(|f| {
            f.kind == LintKind::RepealedOrReservedReference
                && f.target.as_deref() == Some("/us/usc/t42/s999")
                && f.severity == LintSeverity::Error
        }),
        "expected cross-title L002 repealed error: {:?}",
        rep.findings
    );
    assert!(
        rep.findings.iter().any(|f| {
            f.kind == LintKind::DanglingReference
                && f.target.as_deref() == Some("/us/usc/t42/s888")
                && f.severity == LintSeverity::Error
        }),
        "expected cross-title L001 dangling error: {:?}",
        rep.findings
    );

    // Surgical L001 triage: explicit context-carried shorthand -> Warning, genuine missing ref -> Error
    let triage_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0">
  <main>
    <title identifier="/us/usc/t26">
      <section identifier="/us/usc/t26/s108">
        <num value="108">§ 108.</num>
        <subsection identifier="/us/usc/t26/s108/b">
          <num value="b">(b)</num>
          <paragraph identifier="/us/usc/t26/s108/b/2">
            <num value="2">(2)</num>
            <subparagraph identifier="/us/usc/t26/s108/b/2/A"><num value="A">(A)</num><content>First attribute.</content></subparagraph>
          </paragraph>
          <paragraph identifier="/us/usc/t26/s108/b/3">
            <num value="3">(3)</num>
            <content>The reductions described in paragraph (2) shall be made on a dollar for dollar basis, except that the reduction described in subparagraph (A) shall be 33 cents.</content>
          </paragraph>
          <paragraph identifier="/us/usc/t26/s108/b/4">
            <num value="4">(4)</num>
            <content>Amounts not credited under subparagraph (A) go to Treasury.</content>
          </paragraph>
        </subsection>
      </section>
    </title>
  </main>
</uscDoc>"#;
    let t26 = parse_xml_str(triage_xml, "usc26.xml", &[]).unwrap();
    let trep = lint_corpus(&t26);
    let f3 = trep
        .findings
        .iter()
        .find(|f| f.site == "/us/usc/t26/s108/b/3")
        .expect("expected warning on paragraph (3)");
    assert_eq!(f3.severity, LintSeverity::Warning);
    let f4 = trep
        .findings
        .iter()
        .find(|f| f.site == "/us/usc/t26/s108/b/4")
        .expect("expected error on paragraph (4)");
    assert_eq!(f4.severity, LintSeverity::Error);
}

#[test]
fn ingests_and_lints_akoma_ntoso_xml_and_word_docx_drafts() {
    // 1. Akoma Ntoso XML (EU/UK/state legislature standard)
    let akn_xml = r##"<?xml version="1.0" encoding="UTF-8"?>
<akomaNtoso xmlns="http://docs.oasis-open.org/legaldocml/ns/akn/3.0">
  <act name="demo">
    <meta><identification source="#demo"/></meta>
    <body>
      <article eId="art_1">
        <num>Article 1</num>
        <heading>Scope</heading>
        <p>Applies subject to <ref href="#art_2">Article 2</ref> and <ref href="#art_99">Article 99</ref>.</p>
      </article>
      <article eId="art_2">
        <num>Article 2</num>
        <heading>Definitions</heading>
        <p>Standard definitions apply.</p>
      </article>
    </body>
  </act>
</akomaNtoso>"##;
    let akn = parse_xml_str(akn_xml, "eu_act.xml", &[]).unwrap();
    assert_eq!(akn.schema, XmlSchemaKind::AkomaNtoso);
    assert_eq!(akn.section_count(), 2);
    let akn_rep = lint_corpus(&akn);
    assert_eq!(akn_rep.findings.len(), 1, "got: {:?}", akn_rep.findings);
    assert_eq!(akn_rep.findings[0].kind, LintKind::DanglingReference);
    assert_eq!(akn_rep.findings[0].target.as_deref(), Some("/akn/art_99"));

    // 2. Deflate-compressed Word `.docx` draft
    let word_doc_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>SEC. 101. Fee Disposition.</w:t></w:r></w:p>
    <w:p><w:r><w:t>(a) General rule.</w:t></w:r></w:p>
    <w:p><w:r><w:t>(1) Twenty-five percent shall be credited to the Fund.</w:t></w:r></w:p>
    <w:p><w:r><w:t>(2) Any amount not credited under subparagraph (A) or section 226 the Social Security Act goes to Treasury.</w:t></w:r></w:p>
  </w:body>
</w:document>"#;
    let docx_bytes = build_minimal_zip("word/document.xml", word_doc_xml.as_bytes());
    let docx = parse_docx_bytes(&docx_bytes, "draft_bill.docx").unwrap();
    assert_eq!(docx.schema, XmlSchemaKind::Docx);
    let docx_rep = lint_corpus(&docx);
    assert!(
        docx_rep
            .findings
            .iter()
            .any(|f| f.kind == LintKind::DanglingReference),
        "expected L001 dangling subparagraph (A) in docx: {:?}",
        docx_rep.findings
    );
    assert!(
        docx_rep
            .findings
            .iter()
            .any(|f| f.kind == LintKind::DraftingTypo),
        "expected L008 typo in docx: {:?}",
        docx_rep.findings
    );
}

#[test]
fn precision_fixes_handle_olrc_ref_artifacts_deep_redesignations_deferred_l005_and_cross_title_backrefs()
 {
    // 1. OLRC split italic suffix (`78</ref><i>o</i>`), trailing `note`, D.C. Code, and truncated dash range
    let t7_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0"><main><title identifier="/us/usc/t7">
  <section identifier="/us/usc/t7/s1">
    <num value="1">§ 1.</num>
    <content>
      Broker under <ref href="/us/usc/t15/s78">15 U.S.C. 78</ref><i>o</i>(b);
      range <ref href="/us/usc/t42/s12112–121">42 U.S.C. 12112–121</ref>14;
      note <ref href="/us/usc/t10/s2304">10 U.S.C. 2304</ref> note;
      local <ref href="/us/usc/t47/s1551c/z">section 1551c(z) of title 47</ref>, District of Columbia Code;
      historical <ref href="/us/usc/t10/s2304">10 U.S.C. 2304</ref>, as it existed before enactment.
    </content>
  </section>
</title></main></uscDoc>"#;
    let t15_xml = r#"<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0"><main><title identifier="/us/usc/t15">
      <section identifier="/us/usc/t15/s78o"><num value="78o">§ 78o.</num><content>Brokers.</content></section>
    </title></main></uscDoc>"#;
    let t42_xml = r#"<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0"><main><title identifier="/us/usc/t42">
      <section identifier="/us/usc/t42/s12112"><num value="12112">§ 12112.</num><content>ADA.</content></section>
    </title></main></uscDoc>"#;
    let t10_xml = r#"<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0"><main><title identifier="/us/usc/t10">
      <section identifier="/us/usc/t10/s2304" status="repealed"><num value="2304">§ 2304.</num><heading>Repealed.</heading></section>
    </title></main></uscDoc>"#;
    let t47_xml = r#"<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0"><main><title identifier="/us/usc/t47">
      <section identifier="/us/usc/t47/s151"><num value="151">§ 151.</num><content>FCC.</content></section>
    </title></main></uscDoc>"#;

    let t7 = parse_xml_str(t7_xml, "usc07.xml", &[]).unwrap();
    let mut gidx = GlobalStatusIndex::default();
    for (xml, name) in [
        (t7_xml, "usc07.xml"),
        (t15_xml, "usc15.xml"),
        (t42_xml, "usc42.xml"),
        (t10_xml, "usc10.xml"),
        (t47_xml, "usc47.xml"),
    ] {
        gidx.add_corpus(&parse_xml_str(xml, name, &[]).unwrap());
    }
    let rep = lint_corpus_with_global_index(&t7, Some(&gidx));
    assert!(
        rep.findings.is_empty(),
        "expected 0 false positives on OLRC ref artifacts, got: {:?}",
        rep.findings
    );

    // 2. Combined `"by striking subsection (e) and redesignating subsections (f) and (g) as subsections (e) and (f)"`
    //    + deferred L005 (adding (9) before (8) in same bill) + recursive grandchild rekey before child strike
    let base_xml = r#"<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0"><main><title identifier="/us/usc/t10">
      <section identifier="/us/usc/t10/s4701"><num value="4701">§ 4701.</num>
        <subsection identifier="/us/usc/t10/s4701/e"><num value="e">(e)</num><content>Old e.</content></subsection>
        <subsection identifier="/us/usc/t10/s4701/f"><num value="f">(f)</num><content>Old f.</content></subsection>
        <subsection identifier="/us/usc/t10/s4701/g"><num value="g">(g)</num>
          <paragraph identifier="/us/usc/t10/s4701/g/1"><num value="1">(1)</num><content>P1.</content></paragraph>
          <paragraph identifier="/us/usc/t10/s4701/g/2"><num value="2">(2)</num><content>P2.</content></paragraph>
        </subsection>
      </section>
      <section identifier="/us/usc/t10/s902"><num value="902">§ 902.</num>
        <subsection identifier="/us/usc/t10/s902/a"><num value="a">(a)</num>
          <paragraph identifier="/us/usc/t10/s902/a/5"><num value="5">(5)</num>
            <subparagraph identifier="/us/usc/t10/s902/a/5/A"><num value="A">(A)</num>
              <clause identifier="/us/usc/t10/s902/a/5/A/i"><num value="i">(i)</num>
                <content>See <ref href="/us/usc/t10/s3512/a/3">section 3512(a)(3) of this title</ref>.</content>
              </clause>
            </subparagraph>
          </paragraph>
        </subsection>
      </section>
      <section identifier="/us/usc/t10/s3512"><num value="3512">§ 3512.</num>
        <subsection identifier="/us/usc/t10/s3512/a"><num value="a">(a)</num>
          <paragraph identifier="/us/usc/t10/s3512/a/2"><num value="2">(2)</num><content>Old 2.</content></paragraph>
          <paragraph identifier="/us/usc/t10/s3512/a/3"><num value="3">(3)</num><content>Old 3.</content></paragraph>
        </subsection>
      </section>
    </title></main></uscDoc>"#;
    let bill_xml = r#"<bill><form><legis-num>S. 9999</legis-num></form><legis-body>
      <section><enum>1.</enum><text>Section 4701 of title 10, United States Code, is amended—</text>
        <paragraph><enum>(1)</enum><text>by striking subsection (e) and redesignating subsections (f) and (g) as subsections (e) and (f), respectively;</text></paragraph>
        <paragraph><enum>(2)</enum><text>in subsection (f), as so redesignated, by adding at the end the following:
          <quoted-block><paragraph><enum>(4)</enum><text>P4.</text></paragraph></quoted-block></text></paragraph>
        <paragraph><enum>(3)</enum><text>in subsection (f), as so redesignated, by inserting after paragraph (2) the following:
          <quoted-block><paragraph><enum>(3)</enum><text>P3.</text></paragraph></quoted-block></text></paragraph>
      </section>
      <section><enum>2.</enum><text>Section 902(a) of title 10, United States Code, is amended—</text>
        <paragraph><enum>(1)</enum><text>by redesignating paragraph (5) as paragraph (7);</text></paragraph>
        <paragraph><enum>(2)</enum><text>in paragraph (7), as so redesignated, by striking subparagraph (A);</text></paragraph>
      </section>
      <section><enum>3.</enum><text>Section 3512(a) of title 10, United States Code, is amended—</text>
        <paragraph><enum>(1)</enum><text>by striking paragraph (2);</text></paragraph>
        <paragraph><enum>(2)</enum><text>by redesignating paragraph (3) as paragraph (2); and</text></paragraph>
        <paragraph><enum>(3)</enum><text>by inserting after paragraph (2) the following:
          <quoted-block><paragraph><enum>(3)</enum><text>New status report.</text></paragraph></quoted-block></text></paragraph>
      </section>
    </legis-body></bill>"#;
    let base = parse_xml_str(base_xml, "usc10.xml", &[]).unwrap();
    let bill = parse_xml_str(bill_xml, "s9999.xml", &[]).unwrap();
    let bill_rep = lint_bill_against_corpus(&base, &bill);
    assert!(
        bill_rep.findings.is_empty(),
        "expected 0 findings after combined strike+redesignate, deferred L005, and deep recursive rekey, got: {:?}",
        bill_rep.findings
    );

    // 3. Cross-title reverse backrefs (`backrefs.jidx.json`) catch L010 in an UNTOUCHED foreign title!
    let t5_xml = r#"<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0"><main><title identifier="/us/usc/t5">
      <section identifier="/us/usc/t5/s401"><num value="401">§ 401.</num>
        <paragraph identifier="/us/usc/t5/s401/1"><num value="1">(1)</num><heading>Establishment.—</heading><content>Executive agencies.</content></paragraph>
      </section>
    </title></main></uscDoc>"#;
    let t39_xml = r#"<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0"><main><title identifier="/us/usc/t39">
      <section identifier="/us/usc/t39/s1003"><num value="1003">§ 1003.</num>
        <subsection identifier="/us/usc/t39/s1003/b"><num value="b">(b)</num>
          <content>Inspector General of establishments named in <ref href="/us/usc/t5/s401/1">section 401(1) of title 5</ref>.</content>
        </subsection>
      </section>
    </title></main></uscDoc>"#;
    let hr4465_mini = r#"<bill><form><legis-num>H.R. 4465</legis-num></form><legis-body>
      <section><enum>3.</enum><text>Section 401 of title 5, United States Code, is amended—</text>
        <paragraph><enum>(1)</enum><text>by redesignating paragraph (1) as paragraph (2); and</text></paragraph>
        <paragraph><enum>(2)</enum><text>by inserting before paragraph (2), as redesignated, the following:
          <quoted-block><paragraph><enum>(1)</enum><header>Appropriate congressional committees</header><text>Senate HSGAC and House Oversight.</text></paragraph></quoted-block>
        </text></paragraph>
      </section>
    </legis-body></bill>"#;
    let tmp = make_temp_dir("backrefs_idx");
    let usc_dir = tmp.join("usc");
    let idx_dir = tmp.join("idx");
    std::fs::create_dir_all(&usc_dir).unwrap();
    std::fs::write(usc_dir.join("usc05.xml"), t5_xml).unwrap();
    std::fs::write(usc_dir.join("usc39.xml"), t39_xml).unwrap();
    let manifest = build_usc_index(&usc_dir, &idx_dir, true).unwrap();
    assert_eq!(
        manifest.backrefs_file.as_deref(),
        Some("backrefs.jidx.json")
    );

    let only_t5: BTreeSet<String> = ["5".to_string()].into_iter().collect();
    let (_loaded, t5_only) = load_corpus_from_index(&idx_dir, Some(&only_t5)).unwrap();
    let backrefs = load_backrefs_from_index(&idx_dir).unwrap();
    let bill_4465 = parse_xml_str(hr4465_mini, "hr4465.xml", &[]).unwrap();
    let cw = ActCrosswalk::builtin_federal();
    let base_keys = baseline_finding_keys(&lint_corpus(&t5_only));
    let rep_backrefs = lint_bill_against_corpus_with_backrefs(
        &t5_only,
        &bill_4465,
        &base_keys,
        &cw,
        Some(&backrefs),
    );
    assert!(
        rep_backrefs.findings.iter().any(|f| {
            f.kind == LintKind::SilentCrossReferenceRedirect
                && f.site == "/us/usc/t39/s1003/b"
                && f.target.as_deref() == Some("/us/usc/t5/s401/1")
                && f.ramseyer.as_ref().is_some_and(|r| {
                    r.before.contains("Establishment")
                        && r.after.contains("Appropriate congressional committees")
                })
        }),
        "expected cross-title backref L010 on untouched Title 39 § 1003(b), got: {:?}",
        rep_backrefs.findings
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn links_three_layer_bills_to_usc_to_ecfr_and_renders_watch_feeds() {
    let cites = extract_usc_cites_from_prose(
        "Authority: 15 U.S.C. 46, 57a; 5 U.S.C. 601 note; 5 U.S.C. appendix; 18 U.S.C. 207 (1988); 41 U.S.C. 38 and 39; 29 U.S.C. 201-203; 31 U.S.C. 3711(a)(2) and 29 CFR 100.604.",
    );
    let uris: BTreeSet<String> = cites.into_iter().map(|(u, _)| u).collect();
    assert!(uris.contains("/us/usc/t15/s46"));
    assert!(uris.contains("/us/usc/t15/s57a"));
    assert!(uris.contains("/us/usc/t18/s207"));
    assert!(uris.contains("/us/usc/t41/s38"));
    assert!(uris.contains("/us/usc/t41/s39"));
    assert!(uris.contains("/us/usc/t29/s201"));
    assert!(uris.contains("/us/usc/t29/s202"));
    assert!(uris.contains("/us/usc/t29/s203"));
    assert!(uris.contains("/us/usc/t31/s3711/a/2"));
    assert!(
        !uris.contains("/us/usc/t31/s29"),
        "must not read `29 CFR` as `31 U.S.C. 29`"
    );
    assert!(
        !uris.contains("/us/usc/t5/s601"),
        "must skip statutory notes"
    );
    assert!(!uris.contains("/us/usc/t18/s207/1988"), "must skip years");

    let usc29_xml = r#"<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0"><main><title identifier="/us/usc/t29">
      <section identifier="/us/usc/t29/s207"><num value="207">§ 207.</num><heading>Maximum hours</heading>
        <subsection identifier="/us/usc/t29/s207/a"><num value="a">(a)</num><content>Overtime compensation.</content></subsection>
      </section>
      <section identifier="/us/usc/t29/s999" status="repealed"><num value="999">§ 999.</num><heading>Repealed.</heading></section>
    </title></main></uscDoc>"#;

    let ecfr29_xml = r#"<ECFRBRWS><DIV1 N="29" NODE="29:1" TYPE="TITLE">
      <DIV5 N="541" NODE="29:1.1.1" TYPE="PART">
        <HEAD>PART 541—DEFINING AND DELIMITING EXEMPTIONS</HEAD>
        <AUTH><HED>Authority:</HED><PSPACE>29 U.S.C. 207; 29 U.S.C. 999.</PSPACE></AUTH>
        <DIV8 N="§ 541.600" TYPE="SECTION">
          <HEAD>§ 541.600 Amount of salary required.</HEAD>
          <P>Implements overtime exemptions under 29 U.S.C. 207(a).</P>
        </DIV8>
      </DIV5>
    </DIV1></ECFRBRWS>"#;

    let bill_xml = r#"<bill><form><legis-num>H.R. 7777</legis-num></form><legis-body>
      <section><enum>1.</enum><text>Section 207 of title 29, United States Code, is amended—</text>
        <paragraph><enum>(1)</enum><text>by redesignating subsection (a) as subsection (b); and</text></paragraph>
        <paragraph><enum>(2)</enum><text>by inserting before subsection (b), as redesignated, the following:
          <quoted-block><subsection><enum>(a)</enum><header>Definitions</header><text>Defines covered employer.</text></subsection></quoted-block>
        </text></paragraph>
      </section>
    </legis-body></bill>"#;

    // 1. Cross-layer eCFR audit catches repealed `<AUTH>` authority `29 U.S.C. 999`
    let usc29 = parse_xml_str(usc29_xml, "usc29.xml", &[]).unwrap();
    let ecfr29 = parse_xml_str(ecfr29_xml, "ECFR-title29.xml", &[]).unwrap();
    let mut gidx = GlobalStatusIndex::default();
    gidx.add_corpus(&usc29);
    let ecfr_rep = lint_ecfr_against_usc_index(&ecfr29, &gidx);
    assert!(
        ecfr_rep.findings.iter().any(|f| {
            f.kind == LintKind::RepealedOrReservedReference
                && f.site == "/us/cfr/t29/pt541"
                && f.target.as_deref() == Some("/us/usc/t29/s999")
        }),
        "expected repealed <AUTH> finding: {:?}",
        ecfr_rep.findings
    );

    // 2. 3-layer sharded index (`usc` + `ecfr`) catches BOTH regulatory L010 redirect AND `<AUTH>` CfrImpact
    let tmp = make_temp_dir("three_layer");
    let udir = tmp.join("usc");
    let edir = tmp.join("ecfr");
    let idx_dir = tmp.join("idx");
    std::fs::create_dir_all(&udir).unwrap();
    std::fs::create_dir_all(&edir).unwrap();
    std::fs::write(udir.join("usc29.xml"), usc29_xml).unwrap();
    std::fs::write(edir.join("ECFR-title29.xml"), ecfr29_xml).unwrap();

    let manifest = build_usc_and_ecfr_index(&udir, Some(&edir), &idx_dir, true).unwrap();
    assert_eq!(
        manifest.ecfr_backrefs_file.as_deref(),
        Some("ecfr_backrefs.jidx.json")
    );
    assert!(manifest.ecfr_edges_count >= 3);

    let only_29: BTreeSet<String> = ["29".to_string()].into_iter().collect();
    let (_loaded, base) = load_corpus_from_index(&idx_dir, Some(&only_29)).unwrap();
    let backrefs = load_backrefs_from_index(&idx_dir).unwrap();
    let ecfr_backrefs = load_ecfr_backrefs_from_index(&idx_dir).unwrap();
    let bill = parse_xml_str(bill_xml, "hr7777.xml", &[]).unwrap();
    let cw = ActCrosswalk::builtin_federal();
    let base_keys = baseline_finding_keys(&lint_corpus(&base));

    let rep = lint_bill_against_corpus_full(
        &base,
        &bill,
        &base_keys,
        &cw,
        Some(&backrefs),
        Some(&ecfr_backrefs),
    );
    assert!(
        rep.findings.iter().any(|f| {
            f.kind == LintKind::SilentCrossReferenceRedirect
                && f.site == "/us/cfr/t29/s541.600"
                && f.target.as_deref() == Some("/us/usc/t29/s207/a")
                && f.ramseyer.is_some()
        }),
        "expected regulatory L010 on 29 CFR § 541.600: {:?}",
        rep.findings
    );
    assert!(
        rep.downstream_cfr_impacts.iter().any(|i| {
            i.cfr_node == "/us/cfr/t29/pt541" && i.edge_kind == CfrUscEdgeKind::AuthorityGrant
        }),
        "expected <AUTH> CfrImpact on 29 CFR Part 541: {:?}",
        rep.downstream_cfr_impacts
    );

    // 3. WatchReport HTML & RSS rendering
    let mut watch = WatchReport::new("2026-12-13", "Test Congress");
    watch.push_bill(
        "hr7777.xml".to_string(),
        Some("https://example.org/hr7777.xml".to_string()),
        vec!["29".to_string()],
        rep,
    );
    watch.sort_by_severity();
    let html = watch.render_html();
    let rss = watch.render_rss("https://mike10010100.github.io/juris/");
    assert!(html.contains("29 CFR") || html.contains("/us/cfr/t29/pt541"));
    assert!(html.contains("Ramseyer"));
    assert!(rss.contains("<rss version=\"2.0\">"));
    assert!(rss.contains("hr7777.xml"));

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn detects_semantic_xml_and_docx_lints_l013_through_l017_without_false_positives() {
    let xml = r#"<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0"><main>
      <section identifier="/us/usc/t10/s4863"><num value="4863">§ 4863.</num>
        <subsection identifier="/us/usc/t10/s4863/m"><num value="m">(m)</num><heading>Specialty Metal Defined</heading>
          <content>In this section, the term “specialty metal” means steel with alloy content exceeding limits.</content>
        </subsection>
        <subsection identifier="/us/usc/t10/s4863/n"><num value="n">(n)</num><heading>Security Vulnerability</heading>
          <content>The term “security vulnerability” means any attribute of hardware or software that could be exploited.</content>
        </subsection>
      </section>
      <section identifier="/us/usc/t10/s4872"><num value="4872">§ 4872.</num>
        <subsection identifier="/us/usc/t10/s4872/f"><num value="f">(f)</num><heading>Definitions</heading>
          <paragraph identifier="/us/usc/t10/s4872/f/1"><num value="1">(1)</num>
            <content>The term “end item” has the meaning given in <ref href="/us/usc/t10/s4863/m">section 4863(m) of this title</ref>.</content>
          </paragraph>
          <paragraph identifier="/us/usc/t10/s4872/f/2"><num value="2">(2)</num>
            <content>The term “cybersecurity vulnerability” has the meaning given the term “security vulnerability” in <ref href="/us/usc/t10/s4863/n">section 4863(n) of this title</ref>.</content>
          </paragraph>
        </subsection>
      </section>
      <section identifier="/us/usc/t15/s100"><num value="100">§ 100.</num><heading>Definitions and Eligibility</heading>
        <subsection identifier="/us/usc/t15/s100/a"><num value="a">(a)</num><heading>Definitions</heading>
          <content>In this section:</content>
          <paragraph identifier="/us/usc/t15/s100/a/1"><num value="1">(1)</num>
            <content>The term “covered widget” means any mechanical device sold in interstate commerce.</content>
          </paragraph>
          <paragraph identifier="/us/usc/t15/s100/a/2"><num value="2">(2)</num>
            <content>The term “covered widget” means exclusively software distributed electronically.</content>
          </paragraph>
          <paragraph identifier="/us/usc/t15/s100/a/3"><num value="3">(3)</num>
            <content>The term “alpha token” means any instrument issued by a beta custodian.</content>
          </paragraph>
          <paragraph identifier="/us/usc/t15/s100/a/4"><num value="4">(4)</num>
            <content>The term “beta custodian” means any firm holding an alpha token.</content>
          </paragraph>
          <paragraph identifier="/us/usc/t15/s100/a/5"><num value="5">(5)</num>
            <content>The term “unused phantom phrase” means an entity never referenced in this section.</content>
          </paragraph>
        </subsection>
        <subsection identifier="/us/usc/t15/s100/b"><num value="b">(b)</num><heading>Ambiguous List</heading>
          <content>A covered widget qualifies if—</content>
          <paragraph identifier="/us/usc/t15/s100/b/1"><num value="1">(1)</num><content>it uses an alpha token; and</content></paragraph>
          <paragraph identifier="/us/usc/t15/s100/b/2"><num value="2">(2)</num><content>it is registered with a beta custodian; or</content></paragraph>
          <paragraph identifier="/us/usc/t15/s100/b/3"><num value="3">(3)</num><content>it is exempt by regulation.</content></paragraph>
        </subsection>
        <subsection identifier="/us/usc/t15/s100/c"><num value="c">(c)</num><heading>Effective and Sunset Dates</heading>
          <content>This section shall take effect on January 1, 2030, and shall terminate on December 31, 2027.</content>
        </subsection>
        <subsection identifier="/us/usc/t15/s100/d"><num value="d">(d)</num><heading>Threshold Gap</heading>
          <paragraph identifier="/us/usc/t15/s100/d/1"><num value="1">(1)</num><content>If revenue is less than $50,000, the fee is $100.</content></paragraph>
          <paragraph identifier="/us/usc/t15/s100/d/2"><num value="2">(2)</num><content>If revenue is more than $50,000, the fee is $500.</content></paragraph>
        </subsection>
        <subsection identifier="/us/usc/t15/s100/e"><num value="e">(e)</num><heading>Clean JOBS-Style Threshold</heading>
          <paragraph identifier="/us/usc/t15/s100/e/1"><num value="1">(1)</num><content>If income is less than $100,000, cap at 5 percent.</content></paragraph>
          <paragraph identifier="/us/usc/t15/s100/e/2"><num value="2">(2)</num><content>If income is equal to or more than $100,000, cap at 10 percent.</content></paragraph>
        </subsection>
      </section>
    </main></uscDoc>"#;

    let corpus = parse_xml_str(xml, "semantic_test.xml", &[]).expect("parse semantic test xml");
    let rep = lint_corpus(&corpus);

    // L013 catches broken "end item" -> s4863/m, but does NOT flag aliased "cybersecurity vulnerability" -> s4863/n
    assert!(
        rep.findings
            .iter()
            .any(|f| f.kind == LintKind::BrokenDefinedTermRef && f.site == "/us/usc/t10/s4872/f/1"),
        "expected L013 on /us/usc/t10/s4872/f/1: {:?}",
        rep.findings
    );
    assert!(
        !rep.findings
            .iter()
            .any(|f| f.kind == LintKind::BrokenDefinedTermRef && f.site == "/us/usc/t10/s4872/f/2"),
        "aliased incorporation should not false-positive L013: {:?}",
        rep.findings
    );

    // L014 catches BOTH conflicting duplicate "covered widget" AND circular "alpha token" <-> "beta custodian"
    assert!(
        rep.findings.iter().any(|f| {
            f.kind == LintKind::ConflictingOrCircularDefinition
                && f.message.contains("conflicting duplicate")
                && f.message.contains("covered widget")
        }),
        "expected L014 conflicting duplicate: {:?}",
        rep.findings
    );
    assert!(
        rep.findings.iter().any(|f| {
            f.kind == LintKind::ConflictingOrCircularDefinition
                && f.message.contains("circular definition cycle")
                && f.message.contains("alpha token")
        }),
        "expected L014 circular cycle: {:?}",
        rep.findings
    );

    // L015 catches locally scoped orphan "unused phantom phrase"
    assert!(
        rep.findings.iter().any(|f| {
            f.kind == LintKind::OrphanDefinedTerm
                && f.target.as_deref() == Some("unused phantom phrase")
        }),
        "expected L015 orphan term: {:?}",
        rep.findings
    );

    // L016 catches mixed "; and" + "; or" under s100/b
    assert!(
        rep.findings.iter().any(|f| {
            f.kind == LintKind::MixedConjunctiveDisjunctiveList && f.site == "/us/usc/t15/s100/b"
        }),
        "expected L016 mixed list on s100/b: {:?}",
        rep.findings
    );

    // L017 catches date inversion on s100/c AND boundary hole at $50,000 on s100/d,
    // while NOT flagging clean JOBS-style s100/e ("less than $100,000" vs "equal to or more than $100,000")
    assert!(
        rep.findings.iter().any(|f| {
            f.kind == LintKind::NumericBoundaryGapOrDateInversion
                && f.site == "/us/usc/t15/s100/c"
                && f.severity == LintSeverity::Error
        }),
        "expected L017 date inversion Error on s100/c: {:?}",
        rep.findings
    );
    assert!(
        rep.findings.iter().any(|f| {
            f.kind == LintKind::NumericBoundaryGapOrDateInversion
                && f.site == "/us/usc/t15/s100/d"
                && f.message.contains("$50,000")
        }),
        "expected L017 boundary gap on s100/d: {:?}",
        rep.findings
    );
    assert!(
        !rep.findings.iter().any(|f| {
            f.kind == LintKind::NumericBoundaryGapOrDateInversion && f.site == "/us/usc/t15/s100/e"
        }),
        "clean JOBS-style threshold should not false-positive L017: {:?}",
        rep.findings
    );

    // Lean 4 structural certificate includes all 5 new FaultKind constructors
    let lean_cert = rep.to_lean4_certificate("SemanticLintCert");
    assert!(lean_cert.contains("FaultKind.brokenDefinedTermRef"));
    assert!(lean_cert.contains("FaultKind.conflictingOrCircularDefinition"));
    assert!(lean_cert.contains("FaultKind.orphanDefinedTerm"));
    assert!(lean_cert.contains("FaultKind.mixedConjunctiveDisjunctiveList"));
    assert!(lean_cert.contains("FaultKind.numericBoundaryGapOrDateInversion"));
}

#[test]
fn annotates_docx_archive_with_valid_word_margin_comments_preserving_styles_and_existing_comments()
{
    use juris_core::annotate_docx_bytes;

    // Build a realistic multi-file .docx archive with styles.xml, <w:pPr>, [Content_Types].xml,
    // word/_rels/document.xml.rels, and a pre-existing human comment w:id="7".
    let doc_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
  <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>SEC. 101. Service Agreement.</w:t></w:r></w:p>
  <w:p><w:pPr><w:pStyle w:val="Normal"/></w:pPr><w:r><w:t>(a) Definitions. In this section:</w:t></w:r></w:p>
  <w:p><w:r><w:t>(1) "Ghost Clause" means an unused definition.</w:t></w:r></w:p>
  <w:p><w:pPr><w:ind w:left="720"/></w:pPr><w:r><w:t>(2) Pursuant to subparagraph (Z), fees apply.</w:t></w:r></w:p>
  <w:p><w:r><w:t>(b) Effective and Sunset. This section shall take effect on January 1, 2031, and shall terminate on December 31, 2028.</w:t></w:r></w:p>
</w:body></w:document>"#;
    let existing_comments = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:comments xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:comment w:id="7" w:author="Partner" w:date="2026-12-01T00:00:00Z" w:initials="P">
    <w:p><w:r><w:t>Existing human review note.</w:t></w:r></w:p>
  </w:comment>
</w:comments>"#;
    let styles_xml = br#"<?xml version="1.0" encoding="UTF-8"?><w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"/>"#;
    let content_types = br#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/></Types>"#;
    let rels_xml = br#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#;

    let input_docx = build_multi_entry_stored_zip(&[
        ("[Content_Types].xml", content_types.as_slice()),
        ("word/_rels/document.xml.rels", rels_xml.as_slice()),
        ("word/styles.xml", styles_xml.as_slice()),
        ("word/comments.xml", existing_comments.as_slice()),
        ("word/document.xml", doc_xml.as_slice()),
    ]);

    let corpus = parse_docx_bytes(&input_docx, "agreement.docx").expect("parse input docx");
    let rep = lint_corpus(&corpus);
    assert!(
        rep.findings.iter().any(|f| f.code == "L001"),
        "expected L001: {:?}",
        rep.findings
    );
    assert!(
        rep.findings.iter().any(|f| f.code == "L015"),
        "expected L015: {:?}",
        rep.findings
    );
    assert!(
        rep.findings.iter().any(|f| f.code == "L017"),
        "expected L017: {:?}",
        rep.findings
    );

    let annotated =
        annotate_docx_bytes(&input_docx, "agreement.docx", &rep.findings).expect("annotate docx");

    // Roundtrip: re-parsing the annotated .docx must work and yield identical findings!
    let reparsed = parse_docx_bytes(&annotated, "agreement.docx").expect("reparse annotated docx");
    let rep2 = lint_corpus(&reparsed);
    assert_eq!(rep.findings.len(), rep2.findings.len());

    // Validate the ZIP with Python's zipfile.testzip() and XML well-formedness via ElementTree!
    let tmp_path =
        std::env::temp_dir().join(format!("juris_annot_docx_{}.docx", std::process::id()));
    std::fs::write(&tmp_path, &annotated).expect("write temp annotated docx");
    let py_check = std::process::Command::new("python3")
        .arg("-c")
        .arg(
            r#"
import sys, zipfile, xml.etree.ElementTree as ET
zf = zipfile.ZipFile(sys.argv[1], 'r')
assert zf.testzip() is None, "CRC/ZIP corruption detected"
names = set(zf.namelist())
for req in ['[Content_Types].xml', 'word/_rels/document.xml.rels', 'word/styles.xml', 'word/comments.xml', 'word/document.xml']:
    assert req in names, f"missing {req}"
    ET.fromstring(zf.read(req))
ct = zf.read('[Content_Types].xml').decode()
assert '/word/comments.xml' in ct
rels = zf.read('word/_rels/document.xml.rels').decode()
assert 'relationships/comments' in rels
comments = zf.read('word/comments.xml').decode()
assert 'Existing human review note.' in comments
assert 'w:id="7"' in comments
assert 'w:id="8"' in comments
assert '[L001 | Error]' in comments
assert '[L015 | Warning]' in comments
assert '[L017 | Error]' in comments
doc = zf.read('word/document.xml').decode()
# Verify <w:pPr> remains strictly before <w:commentRangeStart> inside styled paragraph
p_idx = doc.index('<w:ind w:left="720"/>')
ppr_end = doc.index('</w:pPr>', p_idx)
crs_pos = doc.index('<w:commentRangeStart', p_idx)
assert ppr_end < crs_pos, "commentRangeStart must come AFTER </w:pPr>!"
print("OOXML_VALID_OK")
"#,
        )
        .arg(&tmp_path)
        .output()
        .expect("run python3 zipfile/ElementTree check");
    let _ = std::fs::remove_file(&tmp_path);
    assert!(
        py_check.status.success(),
        "Python OOXML verification failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&py_check.stdout),
        String::from_utf8_lossy(&py_check.stderr)
    );
}

fn build_multi_entry_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for &(name, payload) in entries {
        let nb = name.as_bytes();
        let nlen = u16::try_from(nb.len()).unwrap();
        let dlen = u32::try_from(payload.len()).unwrap();
        let offset = u32::try_from(out.len()).unwrap();
        out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u32.to_le_bytes());
        out.extend_from_slice(&dlen.to_le_bytes());
        out.extend_from_slice(&dlen.to_le_bytes());
        out.extend_from_slice(&nlen.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(nb);
        out.extend_from_slice(payload);

        cd.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
        cd.extend_from_slice(&20_u16.to_le_bytes());
        cd.extend_from_slice(&20_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u32.to_le_bytes());
        cd.extend_from_slice(&dlen.to_le_bytes());
        cd.extend_from_slice(&dlen.to_le_bytes());
        cd.extend_from_slice(&nlen.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u32.to_le_bytes());
        cd.extend_from_slice(&offset.to_le_bytes());
        cd.extend_from_slice(nb);
    }
    let cd_offset = u32::try_from(out.len()).unwrap();
    let cd_size = u32::try_from(cd.len()).unwrap();
    let count = u16::try_from(entries.len()).unwrap();
    out.extend_from_slice(&cd);
    out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out
}

#[test]
fn already_enacted_identical_insertion_suppresses_l004_while_real_collision_still_fires() {
    let base_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0"><main><title identifier="/us/usc/t16">
  <section identifier="/us/usc/t16/s2201"><num value="2201">§ 2201.</num><heading>Emergency conservation program</heading>
    <subsection identifier="/us/usc/t16/s2201/c"><num value="c">(c)</num><heading>Wildfire determination</heading>
      <chapeau>A wildfire that causes damage eligible for a payment under subsection (a) includes—</chapeau>
      <paragraph identifier="/us/usc/t16/s2201/c/1"><num value="1">(1)</num><content>a wildfire that is not caused naturally, if the damage is caused by the spread of the wildfire due to natural causes; and</content></paragraph>
      <paragraph identifier="/us/usc/t16/s2201/c/2"><num value="2">(2)</num><content>a wildfire that is caused by the Federal Government.</content></paragraph>
    </subsection>
  </section>
  <section identifier="/us/usc/t16/s2202"><num value="2202">§ 2202.</num><heading>Payments to agricultural producers</heading>
    <subsection identifier="/us/usc/t16/s2202/d"><num value="d">(d)</num><heading>Existing program rules</heading>
      <content>The Secretary shall administer emergency conservation grants under existing program criteria.</content>
    </subsection>
  </section>
</title></main></uscDoc>"#;

    // 1. Companion bill inserting identical already-enacted § 2201(c) -> 0 L004 errors!
    let enacted_bill_xml = r#"<bill><form><legis-num>S. 629</legis-num></form><legis-body>
      <section><enum>2.</enum><text>Section 2201 of title 16, United States Code, is amended by adding at the end the following:
        <quoted-block>
          <subsection><enum>(c)</enum><header>Wildfire determination</header>
            <text>A wildfire that causes damage eligible for a payment under subsection (a) includes—</text>
            <paragraph><enum>(1)</enum><text>a wildfire that is not caused naturally, if the damage is caused by the spread of the wildfire due to natural causes; and</text></paragraph>
            <paragraph><enum>(2)</enum><text>a wildfire that is caused by the Federal Government.</text></paragraph>
          </subsection>
        </quoted-block></text></section>
    </legis-body></bill>"#;

    // 2. Genuine L004 collision inserting a DIFFERENT § 2202(d) -> MUST still fire L004!
    let colliding_bill_xml = r#"<bill><form><legis-num>H.R. 9999</legis-num></form><legis-body>
      <section><enum>2.</enum><text>Section 2202 of title 16, United States Code, is amended by adding at the end the following:
        <quoted-block>
          <subsection><enum>(d)</enum><header>Unrelated flood relief</header>
            <text>The Secretary shall establish a separate flood mitigation fund for coastal levees.</text>
          </subsection>
        </quoted-block></text></section>
    </legis-body></bill>"#;

    let base = parse_xml_str(base_xml, "usc16.xml", &[]).unwrap();

    let enacted_bill = parse_xml_str(enacted_bill_xml, "s629.xml", &[]).unwrap();
    let rep_enacted = lint_bill_against_corpus(&base, &enacted_bill);
    assert!(
        !rep_enacted
            .findings
            .iter()
            .any(|f| f.kind == LintKind::DuplicateDesignation),
        "already-enacted verbatim provision should not raise L004: {:?}",
        rep_enacted.findings
    );

    let colliding_bill = parse_xml_str(colliding_bill_xml, "hr9999.xml", &[]).unwrap();
    let rep_colliding = lint_bill_against_corpus(&base, &colliding_bill);
    assert!(
        rep_colliding
            .findings
            .iter()
            .any(|f| f.kind == LintKind::DuplicateDesignation
                && f.target.as_deref() == Some("/us/usc/t16/s2202/d")),
        "genuine L004 collision must still fire: {:?}",
        rep_colliding.findings
    );

    // 3. Cross-level Roman range `clauses (i) through (v)` (1-char start/end!) must expand to 5 Roman numerals, not 14 letters!
    let roman_base_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0"><main><title identifier="/us/usc/t33">
  <section identifier="/us/usc/t33/s3203"><num value="3203">§ 3203.</num>
    <subsection identifier="/us/usc/t33/s3203/d"><num value="d">(d)</num>
      <paragraph identifier="/us/usc/t33/s3203/d/5"><num value="5">(5)</num>
        <subparagraph identifier="/us/usc/t33/s3203/d/5/A"><num value="A">(A)</num><content>A.</content></subparagraph>
        <subparagraph identifier="/us/usc/t33/s3203/d/5/B"><num value="B">(B)</num><content>B.</content></subparagraph>
        <subparagraph identifier="/us/usc/t33/s3203/d/5/C"><num value="C">(C)</num><content>C.</content></subparagraph>
        <subparagraph identifier="/us/usc/t33/s3203/d/5/D"><num value="D">(D)</num><content>D.</content></subparagraph>
        <subparagraph identifier="/us/usc/t33/s3203/d/5/E"><num value="E">(E)</num><content>E.</content></subparagraph>
      </paragraph>
    </subsection>
  </section>
</title></main></uscDoc>"#;
    let roman_bill_xml = r#"<bill><form><legis-num>S. 3923</legis-num></form><legis-body>
      <section><enum>105.</enum><text>Section 3203(d)(5) of title 33, United States Code, is amended—</text>
        <clause><enum>(i)</enum><text>by redesignating subparagraphs (A) through (E) as clauses (i) through (v), respectively;</text></clause>
        <clause><enum>(ii)</enum><text>by adding at the end the following:
          <quoted-block><subparagraph><enum>(B)</enum><header>Regional differences</header><text>Allow regional differences.</text></subparagraph></quoted-block></text></clause>
      </section>
    </legis-body></bill>"#;
    let roman_base = parse_xml_str(roman_base_xml, "usc33.xml", &[]).unwrap();
    let roman_bill = parse_xml_str(roman_bill_xml, "s3923.xml", &[]).unwrap();
    let rep_roman = lint_bill_against_corpus(&roman_base, &roman_bill);
    assert!(
        !rep_roman
            .findings
            .iter()
            .any(|f| f.kind == LintKind::DuplicateDesignation),
        "redesignating subparagraphs (A)-(E) as clauses (i)-(v) frees subparagraph (B): {:?}",
        rep_roman.findings
    );

    // 4. Splitting an unnumbered subsection inline into `(1)` + adding `(2)` must not emit fake L005
    let unnum_base_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0"><main><title identifier="/us/usc/t42">
  <section identifier="/us/usc/t42/s2232"><num value="2232">§ 2232.</num>
    <subsection identifier="/us/usc/t42/s2232/b"><num value="b">(b)</num>
      <content>The Advisory Committee on Reactor Safeguards shall review each application.</content>
    </subsection>
  </section>
</title></main></uscDoc>"#;
    let unnum_bill_xml = r#"<bill><form><legis-num>H.R. 9613</legis-num></form><legis-body>
      <section><enum>2.</enum><text>Section 2232(b) of title 42, United States Code, is amended—</text>
        <paragraph><enum>(1)</enum><text>by striking "The Advisory Committee" and inserting "(1) Except as provided in paragraph (2), the Advisory Committee"; and</text></paragraph>
        <paragraph><enum>(2)</enum><text>by adding at the end the following:
          <quoted-block><paragraph><enum>(2)</enum><text>The Committee may decline review.</text></paragraph></quoted-block></text></paragraph>
      </section>
    </legis-body></bill>"#;
    let unnum_base = parse_xml_str(unnum_base_xml, "usc42.xml", &[]).unwrap();
    let unnum_bill = parse_xml_str(unnum_bill_xml, "hr9613.xml", &[]).unwrap();
    let rep_unnum = lint_bill_against_corpus(&unnum_base, &unnum_bill);
    assert!(
        !rep_unnum
            .findings
            .iter()
            .any(|f| f.kind == LintKind::DesignationGap),
        "inline designation of unnumbered prose as (1) followed by adding (2) must not emit L005: {:?}",
        rep_unnum.findings
    );

    // 5. `<quoted-block>` self-wrapper (`in subsection (a)` inserting `<subsection>(a)<paragraph>(1)` then adding `(2)`)
    //    and `is amended, in subsection (g)—` comma lead-in must not emit fake L005!
    let wrap_base_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0"><main><title identifier="/us/usc/t7">
  <section identifier="/us/usc/t7/s6922"><num value="6922">§ 6922.</num>
    <subsection identifier="/us/usc/t7/s6922/a"><num value="a">(a)</num>
      <content>In this section, the Secretary shall administer food defense.</content>
    </subsection>
  </section>
  <section identifier="/us/usc/t7/s7653"><num value="7653">§ 7653.</num>
    <subsection identifier="/us/usc/t7/s7653/f"><num value="f">(f)</num>
      <paragraph identifier="/us/usc/t7/s7653/f/1"><num value="1">(1)</num><content>P1.</content></paragraph>
      <paragraph identifier="/us/usc/t7/s7653/f/2"><num value="2">(2)</num><content>P2.</content></paragraph>
    </subsection>
  </section>
</title></main></uscDoc>"#;
    let wrap_bill_xml = r#"<bill><form><legis-num>H.R. 11270</legis-num></form><legis-body>
      <section><enum>12301.</enum><text>Section 221 of the Act (7 U.S.C. 6922) is amended—</text>
        <paragraph><enum>(1)</enum><text>in subsection (a)—</text>
          <subparagraph><enum>(A)</enum><text>by striking the subsection designation and inserting the following:
            <quoted-block><subsection><enum>(a)</enum><header>Definitions</header><paragraph><enum>(1)</enum><text>The</text></paragraph></subsection></quoted-block></text></subparagraph>
          <subparagraph><enum>(B)</enum><text>by adding at the end the following:
            <quoted-block><paragraph><enum>(2)</enum><text>Critical infrastructure.</text></paragraph></quoted-block></text></subparagraph>
        </paragraph>
      </section>
      <section><enum>10218.</enum><text>Section 407 of the Act (7 U.S.C. 7653) is amended, in subsection (f)—</text>
        <paragraph><enum>(1)</enum><text>by adding at the end the following:
          <quoted-block><paragraph><enum>(3)</enum><text>P3.</text></paragraph></quoted-block></text></paragraph>
      </section>
    </legis-body></bill>"#;
    let wrap_base = parse_xml_str(wrap_base_xml, "usc07.xml", &[]).unwrap();
    let wrap_bill = parse_xml_str(wrap_bill_xml, "hr11270.xml", &[]).unwrap();
    let rep_wrap = lint_bill_against_corpus(&wrap_base, &wrap_bill);
    assert!(
        !rep_wrap
            .findings
            .iter()
            .any(|f| f.kind == LintKind::DesignationGap),
        "self-wrapper quoted block and `is amended, in subsection` must not emit L005: {:?}",
        rep_wrap.findings
    );
}
