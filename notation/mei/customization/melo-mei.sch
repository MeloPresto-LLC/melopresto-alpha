<?xml version="1.0" encoding="UTF-8"?>
<!--
  MeloPresto MEI cross-namespace Schematron - SOURCE, hand-authored.
  Transpiled by `make schemas` (tools/transpile.py, schxslt2) to
  schema/melo-mei.sch.xsl and run by `make test` / tools/validate_mei.py.
  Enforces links, cardinality, timing presence, uniqueness, and taxonomy
  membership; exact numeric projections (extent-to-ambitus, tstamp) are
  proven by the deterministic Python validator, which is part of the same
  gate.
-->
<schema xmlns="http://purl.oclc.org/dsdl/schematron" queryBinding="xslt2">
  <ns prefix="mei" uri="http://www.music-encoding.org/ns/mei"/>
  <ns prefix="jm" uri="urn:melopresto:mei:1"/>
  <ns prefix="jx" uri="urn:melopresto:musicxml:5"/>

  <pattern id="melo-tonic-ambit">
    <rule context="/mei:mei">
      <assert test="count(//mei:score/mei:annot[@type='melo-tonic-ambit']) le 1">
        At most one work-level tonic-ambit assertion is allowed.</assert>
    </rule>
    <rule context="mei:annot[@type='melo-tonic-ambit']">
      <assert test=". = ('tonic-bounded','tonic-centered')">
        Tonic ambit must be tonic-bounded or tonic-centered.</assert>
      <assert test="@class = concat('#melo.ambit.', .)">
        Tonic-ambit class pointer must match its value.</assert>
      <assert test="every $t in //jx:tonic-ambit satisfies $t = current()">
        Every embedded staff-state tonic-ambit copy must equal the
        authoritative work-level assertion.</assert>
    </rule>
    <rule context="jx:tonic-ambit">
      <assert test="count(//mei:score/mei:annot[@type='melo-tonic-ambit']) = 1">
        A work carrying MeloPresto tonic-ambit state must declare exactly one
        work-level tonic-ambit assertion.</assert>
    </rule>
  </pattern>

  <pattern id="melo-melody-part">
    <rule context="mei:annot[@type='melo-melody-part']">
      <assert test=". = ('soprano','alto','tenor','bass')">
        Melody part must be one of the SATB roles.</assert>
      <assert test="count(//mei:score/mei:annot[@type='melo-melody-part']) = 1">
        Exactly one melody-part designation is allowed.</assert>
      <assert test="not(@plist) or (some $sd in //mei:staffDef satisfies
                    concat('#', $sd/@xml:id) = @plist)">
        Melody-part pointer must resolve to a staffDef.</assert>
      <assert test="@plist or not(//mei:staffDef/mei:label[lower-case(normalize-space(.)) = current()/text()])">
        Melody-part must point at the staffDef whose label carries the
        designated role when one exists.</assert>
    </rule>
  </pattern>

  <pattern id="melo-state-links">
    <rule context="jm:state">
      <assert test="some $a in //mei:annot[@type='melo-tonal-state'] satisfies
                    concat('#', $a/@xml:id) = @annot">
        Every MeloPresto state record must link to a tonal-state annotation.</assert>
    </rule>
    <rule context="mei:annot[@type='melo-tonal-state']">
      <assert test="count(//jm:state[@annot = concat('#', current()/@xml:id)]) = 1">
        Tonal-state annotation without exactly one state record linking to it
        (jm:state/@annot) is a stale or unlinked assertion.</assert>
      <assert test="@tstamp or @startid">Tonal-state annotation requires
        standard timing.</assert>
      <assert test="@staff">Tonal-state annotation must name its staff.</assert>
    </rule>
  </pattern>

  <pattern id="melo-note-identities">
    <rule context="jm:note">
      <assert test="some $n in //mei:note satisfies
                    concat('#', $n/@xml:id) = @ref">
        Every MeloPresto note-identity record must resolve to a native note.</assert>
    </rule>
    <rule context="jm:part">
      <assert test="some $sd in //mei:staffDef satisfies
                    concat('#', $sd/@xml:id) = @ref">
        Every MeloPresto part record must resolve to a staffDef.</assert>
    </rule>
  </pattern>

  <pattern id="melo-chord-names">
    <rule context="mei:harm[tokenize(@type, '\s+') = 'melo-chord-name']">
      <assert test="normalize-space(.) != ''">Chord name must be nonempty.</assert>
      <assert test="not(matches(., '\s'))">Chord name admits no whitespace.</assert>
      <assert test="matches(., '^[^\s~/]+(/[1-7]|/(P1|m2|M2|m3|M3|m4|M4|m5|M5|m6|M6|m7|M7|A1|d2|A2|d3|A3|d4|A4|d5|A5|d6|A6|A7|d7|d8|AA1|AA2|AA3|AA4|AA5|AA6|AA7|dd2|dd3|dd4|dd5|dd6|dd7|dd8))?$')">A bass suffix uses /1 through /7 for a modal degree, or a simple interval name measured from the application base for an exceptional bass; a note syllable is never a bass.</assert>
      <assert test="not(contains(., '~'))">The superseded tilde spelling is
        rejected without a compatibility alias.</assert>
      <assert test="(@startid and not(@tstamp)) or (@tstamp and not(@startid))">
        Chord timing uses startid on an attack or exact tstamp between
        attacks, never both.</assert>
      <assert test="some $e in //jm:harmony/jm:event satisfies
                    concat('#', @xml:id) = $e/@harm">
        Every chord name must carry its exact rational timing record.</assert>
    </rule>
    <rule context="jm:harmony/jm:event">
      <assert test="some $h in //mei:harm satisfies
                    concat('#', $h/@xml:id) = @harm">
        Every exact harmony timing record must resolve to a harm.</assert>
    </rule>
  </pattern>

  <pattern id="melo-ambitus">
    <rule context="mei:staffDef[some $p in //jm:part satisfies
                                $p/@ref = concat('#', @xml:id)
                                and $p/jm:state]">
      <assert test="mei:ambitus[count(mei:ambNote) = 2]">
        A MeloPresto part with tonal state must carry its conventional extent as a
        native ambitus with two bounds.</assert>
    </rule>
  </pattern>

  <pattern id="melo-adjudications">
    <rule context="mei:annot[@type='melo-adjudication']">
      <assert test="starts-with(@class, '#melo.outcome.')">
        Adjudication class must name a declared outcome category.</assert>
      <assert test="some $c in //mei:category satisfies
                    concat('#', $c/@xml:id) = @class">
        Adjudication category must be declared in the taxonomy.</assert>
      <assert test="@resp and (some $r in //mei:respStmt/mei:persName satisfies
                    concat('#', $r/@xml:id) = @resp)">
        Every adjudication must name a declared responsible agent.</assert>
      <assert test="@tstamp or @startid">Every adjudication requires standard
        timing.</assert>
      <assert test="mei:p/mei:ptr[@type='melo-source-analysis']/@target">
        Every adjudication must point at its source analysis.</assert>
      <assert test="some $j in //jm:adjudication satisfies
                    $j/@annot = concat('#', @xml:id)">
        Every adjudication annotation must carry its exact MeloPresto record.</assert>
    </rule>
    <rule context="jm:adjudication">
      <assert test="some $a in //mei:annot[@type='melo-adjudication'] satisfies
                    concat('#', $a/@xml:id) = @annot">
        Every MeloPresto adjudication record must resolve to its annotation.</assert>
      <assert test="jm:o/jm:num[@n='confidence']">
        Every adjudication must record confidence.</assert>
      <assert test="not(//mei:annot[concat('#',@xml:id)=current()/@annot]
                        [@class=('#melo.outcome.ambiguous','#melo.outcome.insufficient-evidence')])
                    or jm:o/jm:a[@n='reasons']/*">
        An uncertain decision must record at least one reason.</assert>
    </rule>
  </pattern>

  <pattern id="melo-record-shape">
    <rule context="jm:record">
      <assert test="count(//jm:record) = 1">Exactly one MeloPresto record per
        file.</assert>
    </rule>
    <rule context="jm:review">
      <assert test="@schema != ''">The review record must name its register
        schema.</assert>
    </rule>
  </pattern>

  <pattern id="melo-sources">
    <rule context="jm:source-supplement/jm:source">
      <assert test="some $s in //mei:sourceDesc/mei:source satisfies
                    concat('#', $s/@xml:id) = @ref">
        Every source supplement must resolve to a native source.</assert>
    </rule>
    <rule context="mei:source[@type=('score','analysis')]">
      <assert test="mei:bibl/mei:identifier[@type='uri']">
        Score and analysis sources must carry a stable identifier.</assert>
    </rule>
  </pattern>
</schema>
