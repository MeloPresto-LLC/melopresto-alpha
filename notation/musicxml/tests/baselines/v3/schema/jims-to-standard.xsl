<?xml version="1.0" encoding="UTF-8"?>
<!--
  Deterministic projection from JiMS-extended MusicXML (urn:jims:musicxml:3;
  V3 adds jims:change and the explicit jims:none reference, both stripped here
  like every other JiMS element) to unchanged upstream MusicXML.

  The projection TRANSPORTS, it never computes: standard pitch, display,
  staff, and direction fallback data were produced by the JiMS Kernel and
  already sit beside the JiMS elements; this stylesheet removes the JiMS
  namespace, preserves everything else including unknown foreign namespaces,
  and records explicit lossy-projection metadata. It fails closed for
  strict-fallback documents: a jims:pitch without its Kernel-produced
  standard pitch sibling terminates the transformation. Running it on its
  own output is the identity.
-->
<xsl:stylesheet version="2.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:jims="urn:jims:musicxml:3"
    exclude-result-prefixes="jims">
  <xsl:output method="xml" encoding="UTF-8" indent="no"/>

  <xsl:variable name="has-jims" select="boolean(//*[namespace-uri()='urn:jims:musicxml:3'])"/>
  <xsl:variable name="strict" select="boolean(//jims:provenance[@fallback-profile='strict'])"/>
  <xsl:variable name="anchor">
    <xsl:choose>
      <xsl:when test="//jims:staff-state/jims:reference/*[not(self::jims:none)]">explicit-reference</xsl:when>
      <xsl:otherwise>inferred-re0-d4</xsl:otherwise>
    </xsl:choose>
  </xsl:variable>

  <!-- Identity, minus JiMS namespace nodes. -->
  <xsl:template match="@*|node()">
    <xsl:copy copy-namespaces="no">
      <xsl:apply-templates select="@*|node()"/>
    </xsl:copy>
  </xsl:template>

  <xsl:template match="*[namespace-uri()='urn:jims:musicxml:3']"/>
  <xsl:template match="@*[namespace-uri()='urn:jims:musicxml:3']"/>

  <!-- A direction-type whose only content is JiMS vanishes with it, and a
       direction with no surviving direction-type vanishes whole: upstream
       MusicXML forbids the empty husks. Recorded lossy behavior. -->
  <xsl:template match="direction-type[* and not(*[namespace-uri()!='urn:jims:musicxml:3'])]"/>
  <xsl:template match="direction[direction-type and not(direction-type[*[namespace-uri()!='urn:jims:musicxml:3']])]"/>

  <!-- Fail closed: strict-fallback documents must carry the Kernel's
       standard projection beside every JiMS identity. -->
  <xsl:template match="note[jims:pitch][not(pitch)]">
    <xsl:choose>
      <xsl:when test="$strict">
        <xsl:message terminate="yes">strict-fallback document has a jims:pitch without its Kernel-produced standard pitch</xsl:message>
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
        <xsl:when test="$has-jims">
          <miscellaneous>
            <xsl:apply-templates select="miscellaneous/@*|miscellaneous/node()"/>
            <miscellaneous-field name="jims-lossy-projection">Lossy projection from a JiMS-extended document (urn:jims:musicxml:3); JiMStaff semantics were removed. The original is authoritative.</miscellaneous-field>
            <miscellaneous-field name="jims-fallback-anchor"><xsl:value-of select="$anchor"/></miscellaneous-field>
          </miscellaneous>
        </xsl:when>
        <xsl:otherwise>
          <xsl:apply-templates select="miscellaneous"/>
        </xsl:otherwise>
      </xsl:choose>
    </xsl:copy>
  </xsl:template>
</xsl:stylesheet>
