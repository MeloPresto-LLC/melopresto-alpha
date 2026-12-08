<?xml version="1.0" encoding="UTF-8"?>
<sch:schema xmlns:sch="http://purl.oclc.org/dsdl/schematron">

  <sch:title>MeloPresto extension semantics</sch:title>

  <sch:p>Current version-5 rules validate the spelled composition reference and relative events in urn:melopresto:musicxml:5. Historical version-4 rules below retain their original change-summary and shared-state meaning. Musical consistency is checked against pinned Kernel vectors, never a second pitch implementation.</sch:p>

  <sch:ns prefix="melo" uri="urn:melopresto:musicxml:4"/>
  <sch:ns prefix="melo5" uri="urn:melopresto:musicxml:5"/>
  <sch:ns prefix="xs" uri="http://www.w3.org/2001/XMLSchema"/>

  <sch:pattern id="melo-v5-canonical-reference">
    <sch:rule context="score-partwise[.//melo5:staff-state]">
      <sch:assert test="count(melo5:reference-timeline) = 1">Version 5 requires exactly one composition reference timeline.</sch:assert>
      <sch:assert test="not(.//melo:*)">A version-5 composition must not mix historical absolute-reference records with canonical configuration.</sch:assert>
    </sch:rule>
    <sch:rule context="melo5:reference-timeline">
      <sch:assert test="parent::score-partwise and count(melo5:initial-pitch) = 1">The sole initial pitch belongs to the score root.</sch:assert>
      <sch:assert test="not(*[not(self::melo5:initial-pitch or self::melo5:relative-key-change)])">Only an initial spelling and relative events are reference authority.</sch:assert>
    </sch:rule>
    <sch:rule context="melo5:initial-pitch">
      <sch:assert test="matches(@step, '^[A-G]$') and @alter castable as xs:int and @octave castable as xs:int and count(@*) = 3">An initial pitch stores step, alteration and octave (Middle C = C4), never a MIDI number.</sch:assert>
    </sch:rule>
    <sch:rule context="melo5:relative-key-change">
      <sch:assert test="@numerator castable as xs:long and @denominator castable as xs:unsignedLong and number(@numerator) &gt; 0 and number(@denominator) &gt; 0">Relative events require a positive exact score time.</sch:assert>
      <sch:assert test="@n-per castable as xs:int and @n-gen castable as xs:int and (number(@n-per) != 0 or number(@n-gen) != 0) and count(@*) = 4">A relative event stores one nonzero signed lattice vector; no absolute destination or direction is stored.</sch:assert>
      <sch:assert test="not(preceding-sibling::melo5:relative-key-change) or (xs:decimal(@numerator) * xs:decimal(preceding-sibling::melo5:relative-key-change[1]/@denominator) &gt; xs:decimal(preceding-sibling::melo5:relative-key-change[1]/@numerator) * xs:decimal(@denominator))">Relative events must be strictly ordered, comparing rational times exactly.</sch:assert>
    </sch:rule>
    <sch:rule context="attributes[melo5:staff-state]">
      <sch:assert test="not(staff-details/staff-lines)">Staff line geometry is derived from the Kernel.</sch:assert>
    </sch:rule>
    <sch:rule context="melo5:staff-state">
      <sch:assert test="not(*[local-name() = 'reference' or local-name() = 'reference-timeline'])">Staff configuration must not duplicate reference authority.</sch:assert>
    </sch:rule>
  </sch:pattern>

  <!-- The Tone Diamond point: x from 0 to 100, y from -100 to 100, inside the diamond (|y|/2 <= x <= 100 - |y|/2). The Kernel checks the same rule through dt_tuning::DtTuning. -->
  <sch:pattern id="melo-v5-tone-diamond">
    <sch:rule context="melo5:tone-diamond">
      <sch:assert test="@x castable as xs:decimal and @y castable as xs:decimal and count(@*) = 2">A Tone Diamond point stores exactly the decimals x and y.</sch:assert>
      <sch:assert test="not(@x castable as xs:decimal and @y castable as xs:decimal) or (xs:decimal(@x) &gt;= 0 and xs:decimal(@x) &lt;= 100 and xs:decimal(@y) &gt;= -100 and xs:decimal(@y) &lt;= 100)">Tone Diamond x=<sch:value-of select="@x"/> y=<sch:value-of select="@y"/>: x runs from 0 to 100 and y from -100 to 100.</sch:assert>
      <sch:assert test="not(@x castable as xs:decimal and @y castable as xs:decimal) or (xs:decimal(@x) &gt;= abs(xs:decimal(@y)) div 2 and xs:decimal(@x) &lt;= 100 - abs(xs:decimal(@y)) div 2)">Tone Diamond x=<sch:value-of select="@x"/> y=<sch:value-of select="@y"/> lies outside the diamond.</sch:assert>
    </sch:rule>
  </sch:pattern>

  <!-- A MeloPresto Staff never treats standard fixed staff-lines as authoritative. -->
  <sch:pattern id="melo-no-fixed-lines">
    <sch:rule context="attributes[melo:staff-state]">
      <sch:assert test="not(staff-details/staff-lines)">
        attributes with a melo:staff-state must not also claim standard fixed staff-lines; MeloPresto Staff line geometry is derived from the Kernel.
      </sch:assert>
    </sch:rule>
  </sch:pattern>

  <!-- Version 1 fixes the period at 1200 cents. -->
  <sch:pattern id="melo-period-v1">
    <sch:rule context="melo:period-cents">
      <sch:assert test="abs(number(.) - 1200) &lt; 0.000001">
        melo:period-cents=<sch:value-of select="."/> must equal 1200 for MeloPresto Staff version 1.
      </sch:assert>
    </sch:rule>
  </sch:pattern>

  <!-- Joined trajectory segments agree at shared endpoints. -->
  <sch:pattern id="melo-trajectory-continuity">
    <sch:rule context="melo:segment[following-sibling::melo:segment]">
      <sch:assert test="abs(number(following-sibling::melo:segment[1]/@start-cents) - number(@end-cents)) &lt; 0.000001">
        trajectory discontinuity: segment ends at <sch:value-of select="@end-cents"/> cents but the next segment starts at <sch:value-of select="following-sibling::melo:segment[1]/@start-cents"/>.
      </sch:assert>
    </sch:rule>
  </sch:pattern>

  <!-- Interpolation arity: cubic carries exactly two controls, linear none. -->
  <sch:pattern id="melo-interpolation-controls">
    <sch:rule context="melo:segment[@interpolation='cubic-bezier']">
      <sch:assert test="count(melo:control) = 2">
        a cubic-bezier segment carries exactly two control points, found <sch:value-of select="count(melo:control)"/>.
      </sch:assert>
    </sch:rule>
    <sch:rule context="melo:segment[@interpolation='linear']">
      <sch:assert test="count(melo:control) = 0">
        a linear segment carries no control points, found <sch:value-of select="count(melo:control)"/>.
      </sch:assert>
    </sch:rule>
  </sch:pattern>

  <!-- V3 change events (owner decisions 2026-08-16). Placement: a melo:change
       sits inside an attributes element immediately after a melo:staff-state
       (its own state); a change never opens the sequence and never follows
       another change. Kinds: fixed key, mode, scale order, unique. Presence:
       an atomic child exists exactly when its kind is listed. Content
       agreement with the two states is NOT checked here — that is the
       Kernel-pinned tuple oracle (tests/melo_change_events.py); this
       schematron never classifies a change. -->
  <sch:pattern id="melo-change-placement">
    <sch:rule context="melo:change">
      <sch:assert test="parent::attributes">
        melo:change must sit inside an attributes element (the change measure's attributes).
      </sch:assert>
      <sch:assert test="preceding-sibling::*[1][self::melo:staff-state]">
        melo:change must immediately follow the melo:staff-state it summarizes.
      </sch:assert>
      <sch:assert test="count(preceding-sibling::melo:staff-state) &gt;= 1">
        melo:change requires a preceding melo:staff-state in the same attributes.
      </sch:assert>
    </sch:rule>
  </sch:pattern>

  <sch:pattern id="melo-change-kinds">
    <sch:rule context="melo:change/melo:kind">
      <sch:assert test="not(preceding-sibling::melo:kind[. = current()])">
        melo:kind <sch:value-of select="."/> is repeated; each kind appears once.
      </sch:assert>
      <sch:assert test="not(. = 'key' and preceding-sibling::melo:kind)">
        melo:kind key must come first (fixed order key, mode, scale).
      </sch:assert>
      <sch:assert test="not(. = 'mode' and preceding-sibling::melo:kind[. = 'scale'])">
        melo:kind mode must precede scale (fixed order key, mode, scale).
      </sch:assert>
    </sch:rule>
    <sch:rule context="melo:change">
      <sch:assert test="boolean(melo:key-change) = boolean(melo:kind[. = 'key'])">
        melo:key-change is present exactly when melo:kind key is listed.
      </sch:assert>
      <sch:assert test="boolean(melo:mode-change) = boolean(melo:kind[. = 'mode'])">
        melo:mode-change is present exactly when melo:kind mode is listed.
      </sch:assert>
      <sch:assert test="boolean(melo:scale-change) = boolean(melo:kind[. = 'scale'])">
        melo:scale-change is present exactly when melo:kind scale is listed.
      </sch:assert>
    </sch:rule>
  </sch:pattern>

  <!-- Note staff targets agree with numbered staff states. -->
  <sch:pattern id="melo-staff-targets">
    <sch:rule context="note[staff][ancestor::part//melo:staff-state[@number]]">
      <sch:assert test="ancestor::part//melo:staff-state[@number = current()/staff]">
        note targets staff <sch:value-of select="staff"/> but no melo:staff-state carries that number.
      </sch:assert>
    </sch:rule>
  </sch:pattern>

  <!-- Strict fallback profile: every MeloPresto identity carries its Kernel-produced standard projection. -->
  <sch:pattern id="melo-strict-fallback">
    <sch:rule context="note[melo:pitch][//melo:provenance[@fallback-profile='strict']]">
      <sch:assert test="pitch">
        strict-fallback documents require the Kernel-produced standard pitch beside every melo:pitch.
      </sch:assert>
    </sch:rule>
  </sch:pattern>

  <!-- Owner rule 2026-08-19 (multi-part documents): several MeloPresto parts are
       allowed and mixed MeloPresto + stock parts are allowed, but every MeloPresto part
       carries ONE shared melo:staff-state timeline — the same exact score
       times with the same states (compared as written, whitespace
       normalized; a Kernel-canonicalizing reader may equate spellings such
       as 700 and 700.0, and Kernel-written exports are always canonical).

       NARROWED by owner ruling 2026-08-22 and corrected in Milestone 10: the
       comparison omits only the PER-STAFF field melo:extent. A four-voice SATB
       score gives each voice its own drawn frame, while tonic ambit is one
       song-wide melody fact and must agree. Every other musical fact — scale, collection rotation,
       mode rotation, generator cents, period cents, embedding, and the
       reference, which fixes what pitch Do sounds at — must still match.

       The excluded set is the MeloPresto Kernel's, not this schema's: it is
       MELO_STAFF_STATE_PER_STAFF_FIELDS in crate melo-api
       (Libraries/melo/crates/melo-api/src/lib.rs), whose projection op
       melo_musicxml_shared_state_v3_xml produces the comparable form that
       readers actually use. Kernel commit a9ad21108c at the time of writing.
       If the Kernel ever classifies a further field as per-staff, this
       pattern must be re-synced with it — the Kernel is the authority and
       this is a transcription of its answer. This pattern compares fields;
       tests/melo_shared_timeline.py additionally compares MusicXML cursor
       offsets, including mid-measure positions. -->
  <sch:pattern id="melo-shared-timeline">
    <sch:rule context="part[.//melo:staff-state]">
      <sch:let name="mine" value="string-join(for $s in .//melo:staff-state return concat($s/ancestor::measure[1]/@number, '#', normalize-space(string-join(($s//text()[normalize-space()][not(ancestor::melo:extent)], $s//@*[not(ancestor::melo:extent)]), '|'))), '&#xA7;')"/>
      <sch:assert test="every $p in //part[.//melo:staff-state] satisfies string-join(for $s in $p//melo:staff-state return concat($s/ancestor::measure[1]/@number, '#', normalize-space(string-join(($s//text()[normalize-space()][not(ancestor::melo:extent)], $s//@*[not(ancestor::melo:extent)]), '|'))), '&#xA7;') = $mine">
        every MeloPresto part of a document shares one melo:staff-state timeline apart from the per-staff field melo:extent; part <sch:value-of select="@id"/> differs from another MeloPresto part in a shared musical field.
      </sch:assert>
    </sch:rule>
  </sch:pattern>

</sch:schema>
