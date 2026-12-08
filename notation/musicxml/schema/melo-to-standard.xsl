<?xml version="1.0" encoding="UTF-8"?>
<!--
  Deterministic projection from MeloPresto-extended MusicXML (urn:melopresto:musicxml:4;
  V4 adds opaque chord names; V3 added melo:change and the explicit melo:none reference
  like every other MeloPresto element) to unchanged upstream MusicXML.

  The projection TRANSPORTS, it never computes: standard pitch, display,
  staff, and direction fallback data were produced by the MeloPresto Kernel and
  already sit beside the MeloPresto elements; this stylesheet removes the MeloPresto
  namespace, preserves everything else including unknown foreign namespaces,
  and records explicit lossy-projection metadata. It fails closed for
  strict-fallback documents: a melo:pitch without its Kernel-produced
  standard pitch sibling terminates the transformation. Running it on its
  own output is the identity.
-->
<xsl:stylesheet version="2.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:melo="urn:melopresto:musicxml:4"
    xmlns:melo5="urn:melopresto:musicxml:5"
    exclude-result-prefixes="melo melo5">
  <xsl:output method="xml" encoding="UTF-8" indent="no"/>

  <xsl:variable name="has-melo" select="boolean(//*[(namespace-uri()='urn:melopresto:musicxml:5' or namespace-uri()='urn:melopresto:musicxml:4')])"/>
  <xsl:variable name="strict" select="boolean((//melo5:provenance | //melo:provenance)[@fallback-profile='strict'])"/>
  <xsl:variable name="anchor">
    <xsl:choose>
      <xsl:when test="//melo5:reference-timeline">spelled-initial-with-relative-events</xsl:when>
      <xsl:when test="//melo:staff-state/melo:reference/*[not(self::melo:none)]">explicit-reference</xsl:when>
      <xsl:otherwise>inferred-re0-d4</xsl:otherwise>
    </xsl:choose>
  </xsl:variable>

  <!-- Identity, minus MeloPresto namespace nodes. -->
  <xsl:template match="@*|node()">
    <xsl:copy copy-namespaces="no">
      <xsl:apply-templates select="@*|node()"/>
    </xsl:copy>
  </xsl:template>

  <xsl:template match="*[(namespace-uri()='urn:melopresto:musicxml:5' or namespace-uri()='urn:melopresto:musicxml:4')]"/>
  <xsl:template match="@*[(namespace-uri()='urn:melopresto:musicxml:5' or namespace-uri()='urn:melopresto:musicxml:4')]"/>

  <!-- MeloPresto chord semantics cannot be represented by standard MusicXML's
       parsed harmony vocabulary. Preserve the exact visible label as words
       at the same offset, staff, and placement without claiming equivalence. -->
  <xsl:template match="harmony[melo5:chord-name or melo:chord-name]">
    <xsl:if test="not(@print-object='no')">
      <direction>
        <xsl:copy-of select="@placement | @system | @id"/>
        <direction-type><words><xsl:copy-of select="@default-x | @default-y | @relative-x | @relative-y | @font-family | @font-style | @font-size | @font-weight | @color"/><xsl:value-of select="(melo5:chord-name | melo:chord-name)"/></words></direction-type>
        <xsl:apply-templates select="offset | staff"/>
      </direction>
    </xsl:if>
  </xsl:template>

  <!-- A direction-type whose only content is MeloPresto vanishes with it, and a
       direction with no surviving direction-type vanishes whole: upstream
       MusicXML forbids the empty husks. Recorded lossy behavior. -->
  <xsl:template match="direction-type[* and not(*[not(namespace-uri()='urn:melopresto:musicxml:5' or namespace-uri()='urn:melopresto:musicxml:4')])]"/>
  <xsl:template match="direction[direction-type and not(direction-type[*[not(namespace-uri()='urn:melopresto:musicxml:5' or namespace-uri()='urn:melopresto:musicxml:4')]])]"/>

  <!-- Fail closed: strict-fallback documents must carry the Kernel's
       standard projection beside every MeloPresto identity. -->
  <xsl:template match="note[melo5:pitch or melo:pitch][not(pitch)]">
    <xsl:choose>
      <xsl:when test="$strict or melo5:pitch">
        <xsl:message terminate="yes">strict-fallback document has a melo:pitch without its Kernel-produced standard pitch</xsl:message>
      </xsl:when>
      <xsl:otherwise>
        <xsl:copy copy-namespaces="no"><xsl:apply-templates select="@*|node()"/></xsl:copy>
      </xsl:otherwise>
    </xsl:choose>
  </xsl:template>

  <!-- Record the lossy projection in standard identification metadata. -->
  <xsl:template match="identification">
    <xsl:copy copy-namespaces="no">
      <xsl:apply-templates select="@*"/>
      <xsl:apply-templates select="node()[not(self::miscellaneous)]"/>
      <xsl:choose>
        <xsl:when test="$has-melo">
          <miscellaneous>
            <xsl:apply-templates select="miscellaneous/@*|miscellaneous/node()"/>
            <miscellaneous-field name="melo-lossy-projection">Lossy projection from a MeloPresto-extended document (version 5 or version 4); MeloPresto semantics were removed. The original is authoritative.</miscellaneous-field>
            <miscellaneous-field name="melo-fallback-anchor"><xsl:value-of select="$anchor"/></miscellaneous-field>
          </miscellaneous>
        </xsl:when>
        <xsl:otherwise>
          <xsl:apply-templates select="miscellaneous"/>
        </xsl:otherwise>
      </xsl:choose>
    </xsl:copy>
  </xsl:template>

  <!-- A V5 input without optional identification still receives a visible loss record. -->
  <xsl:template match="score-partwise[melo5:reference-timeline][not(identification)]">
    <xsl:copy copy-namespaces="no">
      <xsl:apply-templates select="@* | work | movement-number | movement-title"/>
      <identification><miscellaneous>
        <miscellaneous-field name="melo-lossy-projection">Lossy projection from MeloPresto MusicXML version 5; spelling and relative-key authority were removed. The original is authoritative.</miscellaneous-field>
        <miscellaneous-field name="melo-fallback-anchor"><xsl:value-of select="$anchor"/></miscellaneous-field>
      </miscellaneous></identification>
      <xsl:apply-templates select="node()[not(self::work or self::movement-number or self::movement-title)]"/>
    </xsl:copy>
  </xsl:template>
</xsl:stylesheet>
