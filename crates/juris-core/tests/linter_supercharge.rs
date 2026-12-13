#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use juris_core::{
    ActCrosswalk, GlobalStatusIndex, LintKind, LintSeverity, XmlSchemaKind, baseline_finding_keys,
    build_usc_index, lint_bill_against_corpus, lint_bill_against_corpus_with_backrefs, lint_corpus,
    lint_corpus_with_global_index, load_backrefs_from_index, load_corpus_from_index,
    parse_docx_bytes, parse_xml_str, referenced_usc_titles,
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
