#!/usr/bin/env python3
"""
Run an XSLT transformation SaxonC HE and outputs to stdout.
"""

import sys
import argparse
from saxonche import PySaxonProcessor

# Don't print stack trace with exception.
sys.tracebacklimit = 0


def _catalog_path():
    """The XML catalog Saxon resolves external DTDs through (offline, like
    xmllint with XML_CATALOG_FILES): $XML_CATALOG_FILES when set, else the
    schema catalog beside this harness. Real-world MusicXML (MuseScore, Finale,
    Sibelius) carries a DOCTYPE pointing at musicxml.org, which now redirects;
    without a catalog Saxon fetches the redirect target and fails."""
    import os
    env = os.environ.get("XML_CATALOG_FILES")
    if env:
        return env.split()[0]
    here = os.path.dirname(os.path.abspath(__file__))
    candidate = os.path.normpath(os.path.join(here, "..", "schema", "catalog.xml"))
    return candidate if os.path.exists(candidate) else None

def transform(xml_file: str, xsl_file: str) -> str:
    with PySaxonProcessor(license=False) as proc:
        catalog = _catalog_path()
        if catalog:
            proc.set_catalog(catalog)
        xslt_executable = proc.new_xslt30_processor()
        executable = xslt_executable.compile_stylesheet(stylesheet_file=xsl_file)
        source = proc.parse_xml(xml_file_name=xml_file)
        return executable.transform_to_string(xdm_node=source)

def main():
    parser = argparse.ArgumentParser(
        description='Transform XML using XSLT.'
    )
    parser.add_argument(
        'xsl_file',
        help='Path to the XSL transformation'
    )
    parser.add_argument(
        'xml_file',
        help='Path to the XML file to transform'
    )
    args = parser.parse_args()
    result = transform(args.xml_file, args.xsl_file)
    print(result)

if __name__ == '__main__':
    main()