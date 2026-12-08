# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0

"""Confidence-gated stock MusicXML to MeloPresto-MusicXML conversion."""

from .analysis import ConversionError, convert_document

__all__ = ["ConversionError", "convert_document"]
